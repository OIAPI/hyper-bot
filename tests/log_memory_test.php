<?php
declare(strict_types=1);
/**
 * 大日志内存回归：读取路径的内存峰值必须与文件大小**无关**。
 *
 * 曾经的缺陷：FileHandler::read() 用 file() 整文件读入，
 * 86MB 的 jsonl 会产生 ~208MB 峰值；面板日志页刷新一次就把常驻进程
 * 顶到 swap（swap 只有 1G 的机器直接抖动、CPU 飙高）。
 * LogsController::messages() 同样是整文件读入 + 全量排序，32MB 日志峰值 ~265MB。
 *
 * 这里用 20MB 文件压测，要求峰值增量远小于文件大小。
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

$tmp = sys_get_temp_dir() . '/hyper-logmem-' . getmypid();
@mkdir($tmp . '/2026-11', 0775, true);
$file = $tmp . '/2026-11/2026-11-28.jsonl';

// 造 ~20MB（不轮转，模拟一天写满的旧行为）
$line = json_encode(['ts'=>1795833000,'level'=>'debug','channel'=>'app',
    'message'=>'http request {"method":"GET","path":"/webui/api/overview"}','context'=>[]], JSON_UNESCAPED_UNICODE) . "\n";
$fh = fopen($file, 'wb');
$w = 0; $target = 20 * 1024 * 1024;
while ($w < $target) { fwrite($fh, str_repeat($line, 1000)); $w += strlen($line) * 1000; }
fclose($fh);
$sizeMb = filesize($file) / 1048576;
printf("  日志文件 %.1f MB\n", $sizeMb);

$h = new FileHandler($tmp, true, 512 * 1024 * 1024, 3, 30); // 阈值放大，确保不轮转
$before = memory_get_usage(true);
$rows = $h->read('2026-11-28', 200);
$peakDelta = (memory_get_peak_usage(true) - $before) / 1048576;

check('read 返回 200 条', count($rows) === 200, (string)count($rows));
// 整文件读入约等于 1x~2.5x 文件大小；尾部读取应远小于此
check('读取内存峰值 < 文件大小的 25%', $peakDelta < $sizeMb * 0.25,
    sprintf('peak=%.1fMB size=%.1fMB', $peakDelta, $sizeMb));

// 记录必须是最新的（尾部），不是最旧的（头部）
$firstTs = (int)($rows[0]['ts'] ?? 0);
check('返回的是最新记录（尾部）', $firstTs === 1795833000, (string)$firstTs);

@system('rm -rf ' . escapeshellarg($tmp));
echo "\n" . ($fail === 0 ? '全部通过' : "失败 {$fail} 项") . "，通过 {$pass} 项\n";
exit($fail === 0 ? 0 : 1);
