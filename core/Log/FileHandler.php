<?php
namespace Core\Log;

/**
 * 按天分文件的结构化日志（JSON Lines），便于 WebUI 与 grep 双重检索。
 *
 * 两个曾经真实存在的隐患（本次修复）：
 *
 *  1. **只增不减**：原先没有任何轮转/清理，app.debug = true 时每个 HTTP 请求、
 *     每条事件都会写一行，长期运行可长到数 GB。磁盘满了会连带拖垮 MySQL/PHP
 *     的临时文件写入，表现成「整机卡死」而不是「日志写不进去」。
 *
 *  2. **整文件读入内存**：原先 read() 用 file() 一次性把整天日志读进 PHP 数组。
 *     实测 86MB 的 jsonl 会产生 ~208MB 峰值内存；面板日志页刷新一次就把
 *     常驻进程的内存顶到 swap，swap 只有 1G 的机器直接抖动（高 CPU + iowait）。
 *     现在改成**从文件尾部按块倒着读**，凑够 limit 条就停，内存与文件大小无关。
 */
final class FileHandler implements Handler
{
    /** 单个 jsonl 文件上限，超过即轮转（默认 32MB） */
    public const DEFAULT_MAX_BYTES = 33554432;

    /** 保留的轮转备份个数（不含当前文件） */
    public const DEFAULT_MAX_BACKUPS = 3;

    /** 保留的最多天数；超过的整天日志会被清理（0 = 不清理） */
    public const DEFAULT_MAX_DAYS = 30;

    /** 倒着读的块大小；64KB 足够放下几十上百行，又不会一次吃掉太多内存 */
    private const TAIL_CHUNK_BYTES = 65536;

    /** 清理旧日志的最小间隔（秒），避免每次写日志都扫盘 */
    private const SWEEP_INTERVAL = 3600;

    /** 本进程上次扫盘时间（静态，避免同进程多次实例重复扫） */
    private static int $lastSweep = 0;

    private int $maxBytes;
    private int $maxBackups;
    private int $maxDays;

    public function __construct(
        private string $dir,
        private bool $enabled = true,
        ?int $maxBytes = null,
        ?int $maxBackups = null,
        ?int $maxDays = null,
    ) {
        $this->maxBytes   = $maxBytes   ?? self::DEFAULT_MAX_BYTES;
        $this->maxBackups = $maxBackups ?? self::DEFAULT_MAX_BACKUPS;
        $this->maxDays    = $maxDays    ?? self::DEFAULT_MAX_DAYS;
    }

    public function handle(array $record): void {
        if (!$this->enabled) {
            return;
        }
        $day = date('Y-m-d', (int)$record['ts']);
        $dir = rtrim($this->dir, '/') . '/' . substr($day, 0, 7);
        if (!is_dir($dir) && !@mkdir($dir, 0775, true) && !is_dir($dir)) {
            return;
        }
        $file = $dir . '/' . $day . '.jsonl';
        $this->rotateIfNeeded($file);

        $line = json_encode($record, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES) . "\n";
        \Core\Fs::append($file, $line);

        $this->sweepOldDays();
    }

    /**
     * 读取某天的记录（WebUI 日志页），新 → 旧。
     *
     * 只从文件尾部凑 limit 条，不做整文件读取；当前文件不够时再补轮转备份。
     */
    public function read(string $day, int $limit = 200, ?string $level = null): array {
        $limit = max(1, $limit);
        $file = rtrim($this->dir, '/') . '/' . substr($day, 0, 7) . '/' . $day . '.jsonl';
        $min = $level !== null && $level !== '' ? (Logger::LEVELS[strtolower($level)] ?? 0) : 0;

        $out = [];
        $this->tailRecords($file, $limit, $min, $out);
        if (count($out) >= $limit) {
            return $out;
        }
        // 当前文件不够（刚轮转过 / 当天写满）：按时间倒序补备份
        foreach ($this->backupsOf($file) as $backup) {
            $this->tailRecords($backup, $limit, $min, $out);
            if (count($out) >= $limit) {
                break;
            }
        }
        return $out;
    }

    /** 可用日志日期（倒序） */
    public function days(int $limit = 30): array {
        $root = rtrim($this->dir, '/');
        if (!is_dir($root)) {
            return [];
        }
        $days = [];
        foreach (scandir($root) ?: [] as $month) {
            if ($month === '.' || $month === '..') {
                continue;
            }
            $monthDir = $root . '/' . $month;
            if (!is_dir($monthDir)) {
                continue;
            }
            foreach (scandir($monthDir) ?: [] as $file) {
                // 只认主文件名（YYYY-MM-DD.jsonl），轮转备份不算新的一天
                if (preg_match('/^(\d{4}-\d{2}-\d{2})\.jsonl$/', $file, $m)) {
                    $days[] = $m[1];
                }
            }
        }
        $days = array_values(array_unique($days));
        rsort($days);
        return array_slice($days, 0, $limit);
    }

    // ------------------------------------------------------------ 内部

    /**
     * 从文件尾部倒着收集记录，凑够 $limit 条即停。
     *
     * 关键点：内存峰值只与「块大小 + limit」有关，与文件多大无关。
     * 原先 file() 会把整天日志整个装进数组，大文件直接把进程顶到 swap。
     *
     * @param list<array> $out 追加写入（新 → 旧）
     */
    private function tailRecords(string $file, int $limit, int $min, array &$out): void {
        if (!is_file($file)) {
            return;
        }
        $fp = @fopen($file, 'rb');
        if ($fp === false) {
            return;
        }
        $size = (int)@filesize($file);
        if ($size <= 0) {
            fclose($fp);
            return;
        }

        $pos = $size;
        // 已读区块最左端可能是半行，留到下一次（更靠前）的块拼起来再解析
        $carry = '';

        while ($pos > 0 && count($out) < $limit) {
            $len = min(self::TAIL_CHUNK_BYTES, $pos);
            $pos -= $len;
            if (fseek($fp, $pos) !== 0) {
                break;
            }
            $chunk = (string)fread($fp, $len);
            // carry 是「之前读到的、更靠右的残行开头」，要接在新块后面
            $text = $chunk . $carry;
            $parts = explode("\n", $text);
            // 第一个元素在不处于文件开头时是半行
            $carry = (string)array_shift($parts);

            for ($i = count($parts) - 1; $i >= 0; $i--) {
                $line = $parts[$i];
                if ($line === '') {
                    continue;
                }
                $record = json_decode($line, true);
                if (!is_array($record)) {
                    continue;
                }
                if ($min > 0 && (Logger::LEVELS[$record['level'] ?? 'info'] ?? 0) < $min) {
                    continue;
                }
                $out[] = $record;
                if (count($out) >= $limit) {
                    break;
                }
            }
        }

        // 读到文件头：carry 是完整的第一行
        if ($pos === 0 && $carry !== '' && count($out) < $limit) {
            $record = json_decode($carry, true);
            if (is_array($record) && ($min <= 0 || (Logger::LEVELS[$record['level'] ?? 'info'] ?? 0) >= $min)) {
                $out[] = $record;
            }
        }

        fclose($fp);
    }

    /** 轮转备份（按时间倒序：新的在前） */
    private function backupsOf(string $file): array {
        $backups = array_values(array_filter(glob($file . '.*') ?: [], 'is_file'));
        rsort($backups, SORT_STRING);
        return $backups;
    }

    private function rotateIfNeeded(string $file): void {
        if ($this->maxBytes <= 0) {
            return;
        }
        clearstatcache(true, $file);
        $size = @filesize($file);
        if ($size === false || $size <= $this->maxBytes) {
            return;
        }
        if (!@rename($file, $file . '.' . date('Ymd-His'))) {
            // 别的进程刚轮转过：直接继续写，不要因此丢日志
            return;
        }
        $this->pruneBackups($file);
    }

    private function pruneBackups(string $file): void {
        $backups = $this->backupsOf($file);
        $excess = count($backups) - max(0, $this->maxBackups);
        if ($excess <= 0) {
            return;
        }
        // backupsOf 已按时间倒序，末尾是最旧的
        foreach (array_slice($backups, -$excess) as $old) {
            @unlink($old);
        }
    }

    /**
     * 清理超过保留天数的日志（含轮转备份）。
     *
     * 只在写日志时按小时触发一次，不对读路径产生额外 scan。
     */
    private function sweepOldDays(): void {
        if ($this->maxDays <= 0) {
            return;
        }
        $now = time();
        if ($now - self::$lastSweep < self::SWEEP_INTERVAL) {
            return;
        }
        self::$lastSweep = $now;

        $root = rtrim($this->dir, '/');
        if (!is_dir($root)) {
            return;
        }
        $cutoff = $now - $this->maxDays * 86400;

        foreach (scandir($root) ?: [] as $month) {
            if ($month === '.' || $month === '..') {
                continue;
            }
            $monthDir = $root . '/' . $month;
            if (!is_dir($monthDir)) {
                continue;
            }
            $kept = 0;
            foreach (glob($monthDir . '/*') ?: [] as $file) {
                if (!is_file($file)) {
                    continue;
                }
                // 主文件与备份都以 YYYY-MM-DD 开头
                if (!preg_match('/^(\d{4})-(\d{2})-(\d{2})/', basename($file), $m)) {
                    $kept++;
                    continue;
                }
                $ts = strtotime($m[1] . '-' . $m[2] . '-' . $m[3]);
                if ($ts !== false && $ts < $cutoff) {
                    @unlink($file);
                    continue;
                }
                $kept++;
            }
            if ($kept === 0) {
                @rmdir($monthDir);
            }
        }
    }
}
