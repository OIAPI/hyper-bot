<?php
declare(strict_types=1);
/**
 * 日志文件规模回归：轮转上限、备份裁剪、保留天数、尾部读取。
 * 每个场景用独立进程内的新实例，并显式重置 lastSweep 静态守卫。
 */
$root = '/storage/emulated/0/model/hyper.lkaa.top';
require $root . '/Include.php';

use Core\Log\FileHandler;

$pass = 0; $fail = 0;
function check(string $name, bool $ok, string $detail = ''): void {
    global $pass, $fail;
    if ($ok) { $pass++; echo "  OK   {$name}\n"; }
    else { $fail++; echo "  FAIL {$name}" . ($detail !== '' ? "（{$detail}）" : '') . "\n"; }
}
/** 重置「每小时最多扫一次」的静态守卫，让测试能重复触发 */
function resetSweep(): void {
    $p = new ReflectionProperty(FileHandler::class, 'lastSweep');
    $p->setValue(null, 0);
}

$tmp = sys_get_temp_dir() . '/hyper-logrot-' . getmypid();
@mkdir($tmp, 0775, true);
$rec = ['ts' => 1795833000, 'level' => 'debug', 'channel' => 'app',
        'message' => str_repeat('a', 200), 'context' => []];

// ---- 1. 轮转：单文件不超过上限，备份数受限 ----
$h = new FileHandler($tmp, true, 65536, 3, 30);
for ($i = 0; $i < 4000; $i++) {
    $rec['ts'] = 1795833000 + $i;
    $h->handle($rec);
}
$files = glob($tmp . '/2026-11/*') ?: [];
$main = $tmp . '/2026-11/2026-11-28.jsonl';
check('主文件存在', is_file($main));
check('主文件不超过上限', !is_file($main) || filesize($main) <= 65536, (string)@filesize($main));
$backups = array_values(array_filter($files, fn($f) => preg_match('/\.jsonl\.\d{8}-\d{6}$/', basename($f)) === 1));
check('备份数不超过 3', count($backups) <= 3, (string)count($backups));
check('总文件数受限（不无限增长）', count($files) <= 4, (string)count($files));

// ---- 2. 尾部读取：只要最近 N 条、顺序正确 ----
$rows = $h->read('2026-11-28', 100);
$seqs = array_map(fn($r) => (int)round($r['ts'] - 1795833000), $rows);
check('read 返回 100 条', count($rows) === 100, (string)count($rows));
check('最新一条在最前', ($seqs[0] ?? -1) === 3999, (string)($seqs[0] ?? -1));
check('严格倒序连续', (function (array $s): bool {
    for ($i = 1; $i < count($s); $i++) { if ($s[$i] !== $s[$i - 1] - 1) return false; }
    return true;
})($seqs));

// ---- 3. 保留天数：过期日志被清理 ----
@symlink('/nonexistent', '/nonexistent'); // noop
@mkdir($tmp . '/2026-08', 0775, true);
$oldFile = $tmp . '/2026-08/2026-08-01.jsonl';
file_put_contents($oldFile, "old\n");
$daysOld = 60;
touch($oldFile, time() - $daysOld * 86400);
resetSweep();
$h2 = new FileHandler($tmp, true, 65536, 3, 30);
$h2->handle($rec);
check('超过保留天数的日志被删除', !is_file($oldFile));
check('过期月份空目录被清理', !is_dir($tmp . '/2026-08'));

// ---- 4. 保留天数内不误删 ----
@mkdir($tmp . '/2026-11', 0775, true);
$recent = $tmp . '/2026-11/2026-11-27.jsonl';
file_put_contents($recent, json_encode(['ts'=>1795833000,'level'=>'info','channel'=>'app','message'=>'keep','context'=>[]]) . "\n");
touch($recent, time() - 2 * 86400);
resetSweep();
$h3 = new FileHandler($tmp, true, 65536, 3, 30);
$h3->handle($rec);
check('保留期内的日志不被误删', is_file($recent));

// ---- 5. days() 不把轮转备份当新的一天 ----
$days = $h->days(60);
$dup = array_diff_assoc($days, array_unique($days));
check('days 无重复日期', $dup === [], implode(',', $dup));

@system('rm -rf ' . escapeshellarg($tmp));
echo "\n" . ($fail === 0 ? '全部通过' : "失败 {$fail} 项") . "，通过 {$pass} 项\n";
exit($fail === 0 ? 0 : 1);
