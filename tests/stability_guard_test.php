<?php
declare(strict_types=1);

/**
 * 稳定性防护回归测试：
 *   - ResilientStore / CachedStore 降级冷却后自动恢复
 *   - PdoStore ztrim 分批主键删除 & PgSQL 57P01 断线识别
 *   - EventLog ztrim 节流
 *   - MessageLog 按天数清理过期消息日志
 *   - QqBot EventClient::$passive 上限保护
 *   - Utils\Logger::debug 遵循 app.debug 配置
 */

$root = dirname(__DIR__);
require $root . '/Include.php';

use Core\App;
use Core\Bot\EventLog;
use Core\Config;
use Core\Store\CachedStore;
use Core\Store\MemoryStore;
use Core\Store\PdoStore;
use Core\Store\ResilientStore;
use Core\Store\Store;
use Protocol\QqBot\EventClient as QqBotClient;
use Utils\Logger;
use Utils\MessageLog;

$pass = 0;
$fail = 0;
$check = static function (string $name, bool $ok, string $detail = '') use (&$pass, &$fail): void {
    if ($ok) {
        $pass++;
        echo "  OK   {$name}\n";
    } else {
        $fail++;
        echo "  FAIL {$name}" . ($detail !== '' ? " ({$detail})" : '') . "\n";
    }
};

$tmp = sys_get_temp_dir() . '/hyper-stability-' . getmypid();
@mkdir($tmp, 0775, true);

try {
    // 1. ResilientStore：失败后暂降级，超过冷却期自动恢复主存储
    $flaky = new class implements Store {
        public bool $broken = true;
        public int $calls = 0;
        public function get(string $key): mixed { $this->calls++; if ($this->broken) throw new \RuntimeException('down'); return 'ok-primary'; }
        public function set(string $key, mixed $value, int $ttl = 0): bool { $this->calls++; if ($this->broken) throw new \RuntimeException('down'); return true; }
        public function del(string ...$keys): int { return 0; }
        public function has(string $key): bool { return false; }
        public function keys(string $prefix = '*'): array { return []; }
        public function incr(string $key, int $by = 1): int { return 0; }
        public function zadd(string $key, float $score, string $member): bool { return false; }
        public function zrange(string $key, int $start, int $stop, bool $rev = false): array { return []; }
        public function zrem(string $key, string ...$members): int { return 0; }
        public function zcard(string $key): int { return 0; }
        public function ztrim(string $key, int $keep): int { return 0; }
    };
    $resilient = new ResilientStore($flaky, new MemoryStore());
    $resilient->set('k1', 'v1');
    $check('ResilientStore 出错后降级', $resilient->degraded() === true);
    $flaky->broken = false;
    $check('冷却期内不频繁探测主存储', $resilient->get('k1') === 'v1' && $flaky->calls === 1);
    $untilProp = new ReflectionProperty(ResilientStore::class, 'degradedUntil');
    $untilProp->setValue($resilient, time() - 1);
    $check('冷却期后自动恢复主存储', $resilient->get('k1') === 'ok-primary' && $resilient->degraded() === false);

    // 2. CachedStore：Redis 缓存故障冷却后自动恢复
    $primary = new MemoryStore();
    $primary->set('ck', 'from-db');
    $badCache = new class implements Store {
        public bool $broken = true;
        public function get(string $key): mixed { if ($this->broken) throw new \RuntimeException('redis down'); return ['v' => 'from-cache']; }
        public function set(string $key, mixed $value, int $ttl = 0): bool { if ($this->broken) throw new \RuntimeException('redis down'); return true; }
        public function del(string ...$keys): int { return 0; }
        public function has(string $key): bool { return false; }
        public function keys(string $prefix = '*'): array { return []; }
        public function incr(string $key, int $by = 1): int { return 0; }
        public function zadd(string $key, float $score, string $member): bool { return false; }
        public function zrange(string $key, int $start, int $stop, bool $rev = false): array { return []; }
        public function zrem(string $key, string ...$members): int { return 0; }
        public function zcard(string $key): int { return 0; }
        public function ztrim(string $key, int $keep): int { return 0; }
    };
    $cached = new CachedStore($primary, $badCache, 30);
    $check('CachedStore 缓存失败回源持久层', $cached->get('ck') === 'from-db');
    $badCache->broken = false;
    $cdProp = new ReflectionProperty(CachedStore::class, 'cacheDownUntil');
    $cdProp->setValue($cached, time() - 1);
    $check('CachedStore 冷却后恢复缓存读取', $cached->get('ck') === 'from-cache');

    // 3. PdoStore：PgSQL 57P01 识别 + >500 条分批主键 ztrim
    $dbFile = $tmp . '/pdo.sqlite';
    $pdo = PdoStore::fromDsn('sqlite:' . $dbFile, '', '', [], 'stab_');
    for ($i = 0; $i < 620; $i++) {
        $pdo->zadd('bigz', (float)$i, 'm-' . $i);
    }
    $removed = $pdo->ztrim('bigz', 50);
    $check('PdoStore ztrim 分批删掉多余记录', $removed === 570 && $pdo->zcard('bigz') === 50, "removed={$removed}");
    $lostRef = new ReflectionMethod(PdoStore::class, 'isConnectionLost');
    $pgErr = new \PDOException('terminating connection due to administrator command');
    $pgErr->errorInfo = ['57P01', 7, 'admin shutdown'];
    $check('PdoStore 识别 PgSQL 57P01 断线', $lostRef->invoke($pdo, $pgErr) === true);

    // 4. EventLog：ztrim 节流（不必每次写入都触发全量裁剪）
    $spyStore = new class implements Store {
        public int $trimCalls = 0;
        private MemoryStore $inner;
        public function __construct() { $this->inner = new MemoryStore(); }
        public function get(string $key): mixed { return $this->inner->get($key); }
        public function set(string $key, mixed $value, int $ttl = 0): bool { return $this->inner->set($key, $value, $ttl); }
        public function del(string ...$keys): int { return $this->inner->del(...$keys); }
        public function has(string $key): bool { return $this->inner->has($key); }
        public function keys(string $prefix = '*'): array { return $this->inner->keys($prefix); }
        public function incr(string $key, int $by = 1): int { return $this->inner->incr($key, $by); }
        public function zadd(string $key, float $score, string $member): bool { return $this->inner->zadd($key, $score, $member); }
        public function zrange(string $key, int $start, int $stop, bool $rev = false): array { return $this->inner->zrange($key, $start, $stop, $rev); }
        public function zrem(string $key, string ...$members): int { return $this->inner->zrem($key, ...$members); }
        public function zcard(string $key): int { return $this->inner->zcard($key); }
        public function ztrim(string $key, int $keep): int {
            $this->trimCalls++;
            return $this->inner->ztrim($key, $keep);
        }
    };
    $trimProp = new ReflectionProperty(EventLog::class, 'writesSinceTrim');
    $trimProp->setValue(null, []);
    for ($i = 0; $i < 10; $i++) {
        EventLog::record(['post_type' => 'message', 'raw_message' => 'hi ' . $i], $spyStore);
    }
    $check('EventLog 连续 10 条未每次 ztrim', $spyStore->trimCalls === 0, 'trimCalls=' . $spyStore->trimCalls);
    for ($i = 10; $i < 55; $i++) {
        EventLog::record(['post_type' => 'message', 'raw_message' => 'hi ' . $i], $spyStore);
    }
    $check('EventLog 达到阈值后触发 ztrim', $spyStore->trimCalls === 1, 'trimCalls=' . $spyStore->trimCalls);

    // 5. MessageLog：按天数清理过期日志
    $msgRoot = $tmp . '/msg';
    MessageLog::configure($msgRoot, 262144, 33554432, 3, 7);
    $sweepProp = new ReflectionProperty(MessageLog::class, 'lastSweep');
    $sweepProp->setValue(null, 0);
    $oldDir = $msgRoot . '/2020/01/01';
    @mkdir($oldDir, 0775, true);
    file_put_contents($oldDir . '/message.log', "{}\n");
    MessageLog::write(['msg' => 'fresh'], 'message');
    $check('MessageLog 清理过期日期目录', !is_dir($oldDir) && !is_dir($msgRoot . '/2020'));

    // 6. QqBot passive 上限保护且不存 raw
    $passiveProp = new ReflectionProperty(QqBotClient::class, 'passive');
    $passiveProp->setValue(null, []);
    $regPassive = new ReflectionMethod(QqBotClient::class, 'registerPassive');
    for ($i = 0; $i < 2100; $i++) {
        $regPassive->invoke(null, 'C2C_MESSAGE_CREATE', [
            'id' => 'm-' . $i,
            'content' => str_repeat('x', 100),
            'author' => ['user_openid' => 'u-' . $i],
        ]);
    }
    $passive = $passiveProp->getValue();
    $lastEntry = end($passive);
    $check('QqBot passive 数量受上限控制', count($passive) <= 2000, 'count=' . count($passive));
    $check('QqBot passive 不缓存冗余 raw 报文', is_array($lastEntry) && !array_key_exists('raw', $lastEntry));

    // 7. Logger::debug 跟随 app.debug
    $realCfg = Config::path();
    $cfgPath = $tmp . '/cfg.ini';
    file_put_contents($cfgPath, "[app]\ndebug = false\n");
    Config::path($cfgPath);
    Config::refresh();
    App::boot();
    $logFile = $tmp . '/dbg.log';
    Logger::setConsole(false);
    Logger::setFile(true);
    Logger::configure($logFile, 1024 * 1024, false);
    Logger::debug('suppressed-when-false');
    $suppressed = !is_file($logFile);
    file_put_contents($cfgPath, "[app]\ndebug = true\n");
    Config::refresh();
    Logger::debug('written-when-true');
    $written = is_file($logFile) && str_contains((string)file_get_contents($logFile), 'written-when-true');
    Config::path($realCfg);
    Config::refresh();
    $check('Logger::debug 跟随 Config app.debug', $suppressed && $written);
} finally {
    @exec('rm -rf ' . escapeshellarg($tmp));
}

echo PHP_EOL . ($fail === 0 ? "全部通过（{$pass} 项）" : "失败 {$fail} 项，通过 {$pass} 项") . PHP_EOL;
exit($fail === 0 ? 0 : 1);
