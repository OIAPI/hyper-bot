<?php
namespace App\Plugins;

use Swoole\Timer;
use Swoole\Coroutine\System;
use App\BaseApp;
use Controller\Attr\Rule;
use Utils\Utils;
use Utils\CoroutineCurl as curl;
use Utils\Env;
use Utils\Logger;
use Utils\Operate;
use Utils\Cache;
use Utils\Markdown;
use Utils\CommandParser;
use Utils\TaskManager as task;

/**
 * @name idea
 * @description 有脑子的时候写的
 * @author 作者
 * @lastUpdate 2024-11-4
 * @cover 图标
 * @version 1.1.2
 */

class idea extends BaseApp {
	#[Rule('/^开启报时$/', permission: 'admin', name: '开启报时')]
	public function TimerStart() {
		$Timer = cache::get("Timer", []);
		if(isset($Timer[$this->group])) {
			return $this->api->message->sendMsg(group: $this->group, message: '报时已开启！请不要重复发送！');
		} else {
			// array_push($Timer, $this->group);
			$group = $this->group;
			
			$Timer[$this->group] = Timer::tick(1000, function() use ($group) {
				if(date('i') % 30 == 0 && date('s') == '00') {
					return cache::api()->message->sendGreyTip($group, 'API就用oiapi.net！', '报时啦！！' . date('Y-m-d H:i:s'));
				}
			});
			cache::set("Timer", $Timer);
			return $this->api->message->sendMsg(group: $this->group, message: '报时已开启！');
		}
	}
	#[Rule('/^关闭报时$/', permission: 'admin', name: '关闭报时')]
	public function closeTimer() {
		$Timer = cache::get("Timer", []);
		if(isset ($Timer[$this->group])) {
			if(Timer::clear($Timer[$this->group])) {
				unset($Timer[$this->group]);
				cache::set("Timer", $Timer);
				return $this->api->message->sendMsg(group: $this->group, message: '报时已关闭');
			} else {
				return $this->api->message->sendMsg(group: $this->group, message: '报时关闭失败');
			}
		} else {
			return $this->api->message->sendMsg(group: $this->group, message: '当前未开启报时');
		}
	}
	#[Rule('/^撤回测试$/', permission: 'admin', name: '撤回测试')]
	public function delMsg() {
		$message = $this->api->message;
		$send = $message->sendMsg(group: $this->group, message: '这条消息将会在5秒后撤回' . date('H:i:s'));
		// print_r($send);
		$after = Timer::after(5000, function($group) {
			\Utils\cache::$api->message->sendMsg(group: $group, message: date('H:i:s'));
		}, $this->group);
		if(!isset($send->data->message_id)) {
			Timer::clear($after);
			return $message->sendMsg(group: $this->group, message: '代发寄');
		}
		$this->del($send->data->message_id, 5);
	}
	#[Rule('/^测试回调$/', permission: 'admin', name: '测试回调')]
	public function Hello() {
		$message = $this->api->message;
		$group = $this->group;
		$qq = $this->qq;
		cache::set("func", function() use ($message, $group, $qq) {
			if($qq == \Utils\cache::$param->user_id) {
				return $message->sendMsg(group: $group, message: '回调');
			} else {
				return $message->sendMsg(group: $group, message: '回调2');
			}
		});
		$message->sendMsg(group: $group, message: 'OK了');
	}
	#[Rule('/^运行时间$/', name: '运行时间')]
	public function runTimer() {
		$Redis = $this->api->Redis;
		$Redis->select(Env::get('Redis.select'));
		$runTimer = $Redis->get('runTimer');
		return $this->api->message->sendMsg(group: $this->group, message: 'server run time ' . utils::formatTime(time() - $runTimer));
	}
	#[Rule('/^土豆$/', name: '土豆', permission: 'admin')]
	public function getStatus() {
		$this->api->message->sendMsg(group: $this->group, message: '请稍等...');
		$cpuInfo = System::exec('lscpu | grep "Model name"')['output'];
		$info = "CPU型号: " . trim(explode(':', $cpuInfo)[1]) . "\n";
		$rs = System::exec('top -b -n 2 | grep -E "(Cpu|Mem|Tasks)"')['output'];
		$sys_info = explode("\n",$rs);
		// print_r($sys_info);exit;
		$cpu_info = explode(",",$sys_info[1]); //CPU占有量 数组
		$mem_info = explode(",",$sys_info[2]); //内存占有量 数组
		//正在运行的进程数
		//CPU占有量
		$cpu_usage = trim(trim($cpu_info[0], '%Cpu(s):  '), '%us'); //百分比
		//内存占有量
		$mem_total = trim(trim($mem_info[0], 'KiB Mem : '), 'total') * 1024 * 1024;
		$mem_used = trim($mem_info[2], 'used') * 1024 * 1024;
		$mem_usage = round(100 * intval($mem_used) / intval($mem_total), 2); //百分比
		$info .= 'CPU 占用：' . $cpu_usage . "%\n";
		$info .= '内存占用：' . utils::b2Size(intval($mem_total)) . '/';
		$info .= utils::b2Size(intval($mem_used)) . '/';
		$info .= $mem_usage . "%\n";
		// Memory Information
		// Number of Processes
		$processCount = System::exec('ps aux | wc -l')['output'];
		$processCount = trim($processCount) - 1; // Subtract 1 for the header row
		$info .= "进程数量: " . $processCount . "\n";
		
		// Disk Information
		$diskInfo = System::exec('df -h | grep "/$"')['output'];
		$diskParts = explode("\n", $diskInfo)[0];
		$diskDetails = array_values(array_filter(explode(' ', $diskParts)));
		$info .= "硬盘分区: " . $diskDetails[0] . "\n";
		$info .= "硬盘占用: {$diskDetails[1]}/{$diskDetails[2]}/{$diskDetails[3]}/{$diskDetails[4]}\n";
		$info .= "硬盘挂载: " . $diskDetails[5] . "";
		// var_dump($diskDetails);
		return $this->api->message->sendMsg(group: $this->group, message: $info);
	}
	#[Rule('/^tip ?([\s\S]+)$/', permission: 'admin', name: 'tip + 内容')]
	public function tip() {
		$message = $this->api->message;
		$match = $this->app['match'];
		preg_match($match, $this->raw, $tip);
		$tip = $tip[1];
		$tipTime = cache::get('tipTime', 0);
		// $tipTime = isset($time[$this->group])? $time[$this->group] : 0;
		if(!$tipTime || time() - $tipTime >= 60*3) {
			$curl = new curl;
			$curl->get('oiapi.net/api/aword?type=text');
			$send = $message->sendgreytip($this->group, $tip, $curl->result);
			cache::set('tipTime', time());
			return;
		} else {
			return $message->sendMsg(group: $this->group, message: '请在' . (60*3-(time()-$tipTime)) . '秒后再发');
		}
	}
	#[Rule('/^性别鉴定 ?(.+)$/')]
	public function gender() {
		$message = $this->api->message;
		$match = $this->app['match'];
		preg_match($match, $this->raw, $name);
		return $message->sendMsg(group: $this->group, message: "她 ({$name[1]}) 的性别是 女♀");
	}
	#[Rule('/^(\[cq:(reply|image).*)?转 ?(大|中|小) ?(\[cq:image.*)?$/i')]
	public function Image2F() {
		$match = $this->app['match'];
		$message = $this->api->message;
		preg_match($match, $this->raw, $f);
		// print_r()
		switch($f[3]) {
			case '小':
				$target = 40;
			break;
			case '中':
				$target = 120;
			break;
			default:
				$target = 9999;
		}
		$messages = [];
		foreach($this->input->message as $v) {
			switch($v->type) {
				case 'reply':
					$id = $v->data->id;
					$msg = $message->getMsg($id);
					foreach($msg->data->message as $val) {
						if($val->type == 'image') {
							// print_r($val);
							$info = utils::scaleImage($val->data->width, $val->data->height, $target);
							array_push($messages, $message->structureImage($val->data->url, width: $info[0], height: $info[1]));
						}
					}
				break;
				case 'image':
					$info = utils::scaleImage($v->data->width, $v->data->height, $target);
					array_push($messages, $message->structureImage($v->data->url, width: $info[0], height: $info[1]));
				break;
			}
		}
		if($messages) {
			return $message->sendMsg(group: $this->group, message: $messages);
		} else {
			return $message->sendMsg(group: $this->group, message: "请携带图片或回复图片");
		}
	}
	#[Rule('/^Linux搜索 ?([0-9a-z\-\_]+)$/i', name: 'Linux搜索 + 命令')]
	public function LinuxSearch() {
		// $message = $this->api->message;
		$redis = $this->api->redis;
		$match = $this->app['match'];
		preg_match($match, $this->raw, $command);
		$redis->set("{$this->group}.{$this->qq}.LinuxCommon", $command[1]);
		$redis->set("{$this->group}.{$this->qq}.LinuxPage", 1);
		$url = "https://oiapi.net/API/LinuxCommon/?command={$command[1]}&page=1&n=&type=";
		$curl = new curl;
		$curl->get($url);
		$result = $curl->Object();
		$markdown = new markdown($this->group, $result->message);
		if($result->code == 1) {
			$markdown->Add("\n\n\n**Linux选择 + 序号**\n**Linux [上下]一页**");
		}
		// return $message->sendMsg(group: $this->group, message:);
		return $markdown->send();
	}
	#[Rule('/^Linux ?(上|下)一页$/i', name: 'Linux上一页 | Linux下一页')]
	public function LinuxNext() {
		$redis = $this->api->redis;
		$page = $redis->get("{$this->group}.{$this->qq}.LinuxPage") ?: 1;
		$command = $redis->get("{$this->group}.{$this->qq}.LinuxCommon");
		if(empty($command) || is_null($command) || $command === false) return $message->sendMsg(group: $this->group, message: "请先发送：Linux搜索 + 命令");
		if(str_contains($this->raw, "上")) {
			if($page <= 1) return $message->sendMsg(group: $this->group, message: "当前已经是第一页");
			$page -= 1;
		} else {
			$page += 1;
		}
		$redis->set("{$this->group}.{$this->qq}.LinuxPage", $page);
		$url = "https://oiapi.net/API/LinuxCommon/?command={$command}&page={$page}&n=&type=text";
		$curl = new curl;
		$curl->get($url);
		$result = $curl->Object();
		$markdown = new markdown($this->group, $result->message);
		if($result->code == 1) {
			$markdown->Add("\n\n\n**Linux选择 + 序号**\n**Linux [上下]一页**");
		}
		return ($markdown->send());
	}
	#[Rule('/^Linux ?选择 ?([0-9]{1,2})$/i', name: 'Linux选择 + 序号')]
	public function LinuxGet() {
		$match = $this->app['match'];
		preg_match($match, $this->raw, $n);
		$n = intval($n[1]);
		$n = $n >= 1 && $n <= 10 ? $n : 0;
		if(!$n) return $message->sendMsg(group: $this->group, message: "请输入正确的选择，并且为1~10");
		$redis = $this->api->redis;
		$page = $redis->get("{$this->group}.{$this->qq}.LinuxPage") ?: 1;
		$command = $redis->get("{$this->group}.{$this->qq}.LinuxCommon");
		if(empty($command) || is_null($command) || $command === false) return $message->sendMsg(group: $this->group, message: "请先发送：Linux搜索 + 命令");
		$url = "https://oiapi.net/API/LinuxCommon/?command={$command}&page={$page}&n={$n}&type=text";
		$curl = new curl;
		$curl->get($url);
		$markdown = new markdown($this->group, $curl->result);
		// return $message->sendMsg(group: $this->group, message:);
		return print_r($markdown->send());
	}
	#[Rule('/^Linux ?列表$/i', name: 'Linux列表')]
	public function LinuxList() {
		$redis = $this->api->redis;
		$page = $redis->get("{$this->group}.{$this->qq}.LinuxPage") ?: 1;
		$command = $redis->get("{$this->group}.{$this->qq}.LinuxCommon");
		if(empty($command) || is_null($command) || $command === false) return $message->sendMsg(group: $this->group, message: "请先发送：Linux搜索 + 命令");
		$url = "https://oiapi.net/API/LinuxCommon/?command={$command}&page={$page}&n=&type=text";
		$curl = new curl;
		$curl->get($url);
		$result = $curl->Object();
		$markdown = new markdown($this->group, $result->message);
		if($result->code == 1) {
			$markdown->Add("\n\n\n**Linux选择 + 序号**\n**Linux [上下]一页**");
		}
		// return $message->sendMsg(group: $this->group, message:);
		return $markdown->send();
	}
	#[Rule("/^开始填充$/", "开始填充")]
	public function guess() {
		$message = $this->api->message;
		$redis = $this->api->redis;
		$url = "https://oiapi.net/API/GuessContent";
		$curl = new curl;
		$curl->addheaders("content-Type: application/json");
		if($redis->exists("{$this->group}.guess.info")) {
			$guess = json_decode($redis->get("{$this->group}.guess.guess"), true) ?: [];
			$info = json_decode($redis->get("{$this->group}.guess.info"), true) ?: [];
			$post = json_encode([
				"content" => $info["content"],
				"guess" => json_encode($guess, 320),
				"num" => mb_strlen($info["content"]),
				"docs" => "* 该单词的长度为" . mb_strlen($info["content"]) . "，发送 填充 + 内容 即可",
			], 320);
			// Logger::message(print_r($post, true));
			$curl->post($url, $post);
			if(!$curl->error) {
				return $message->sendMsg(group: $this->group, message: $message->structureImage("base64://" . base64_encode($curl->result)));
			} else {
				Logger::error('guess 意外错误：' . $curl->error);
				return $message->sendMsg(group: $this->group, message: "出现了意外的错误，请检查日志");
			}
		}
		$files = operate::read_all(__temp__ . "/cache/EnglishDict", "json");
		$file = $files[array_rand($files)]["file"];
		$word = file($file);
		$word = json_decode(trim($word[array_rand($word)]));
		$info = [
			"content" => strtolower($word->headWord),
			"pos" => current($word->content->word->content->trans)->pos ?: "n",
			"cn" => current($word->content->word->content->trans)->tranCn,
		];
		$len = mb_strlen($info["content"]);
		if($len > 10 || $len < 3 || str_contains($info["content"], "-")) return $this->guess();
		$post = json_encode([
			"content" => $info["content"],
			"num" => $len,
			"docs" => "* 该单词的长度为{$len}，发送 填充 + 内容 即可",
		], 320);
		$curl->post($url, $post);
		if(!$curl->error) {
			$redis->set("{$this->group}.guess.content", strtolower($info["content"]));
			$redis->set("{$this->group}.guess.guess", '[]');
			$redis->set("{$this->group}.guess.info", json_encode($info, 320));
			return $message->sendMsg(group: $this->group, message: $message->structureImage("base64://" . base64_encode($curl->result)));
		} else {
			Logger::error('guess 意外错误：' . $curl->error);
			return $message->sendMsg(group: $this->group, message: "出现了意外的错误，请检查日志");
		}
	}
	//|[\x{4e00}-\x{9fff}]+
	#[Rule("/^填充 ?([a-z]{3,10})$/u", name: "填充 + 内容")]
	public function guessContent() {
		$match = $this->app["match"];
		$message = $this->api->message;
		$redis = $this->api->redis;
		if($redis->exists("{$this->group}.guess.content")) {
			$guess = json_decode($redis->get("{$this->group}.guess.guess"), true) ?: [];
			$info = json_decode($redis->get("{$this->group}.guess.info"), true) ?: [];
			$content = $redis->get("{$this->group}.guess.content");
			preg_match($match, $this->raw, $c);
			if($c && isset($c[1])) {
				if(mb_strlen($c[1]) == mb_strlen($content)) {
					array_push($guess, strtolower($c[1]));
					$curl = new curl;
					$curl->addheaders("content-Type: application/json");
					$url = "https://oiapi.net/API/GuessContent";
					$post = json_encode([
						"num" => mb_strlen($content),
						"content" => strtolower($content),
						"guess" => json_encode($guess, 320),
						"docs" => "* 该单词的长度为" . mb_strlen($content) . "，发送 填充 + 内容 即可" . (count($guess) >= 2 ? "\n* 以 " . substr($content, 0, 1) . "开头Ta的解释是：{$info['cn']}" : ""),
					], 320);
					$curl->post($url, $post);
					file_put_contents("./guess.json", print_r($curl, true));
					if(!$curl->error) {
						$header = utils::header2json($curl->opt["Header"]);
						// print_r($header);
						if(isset($header["GuessContent"])) {
							$redis->del("{$this->group}.guess.content");
							$redis->del("{$this->group}.guess.guess");
							$redis->del("{$this->group}.guess.info");
							$msg = [
								$message->structureText("{$info['content']} 是正确答案！恭喜！\n中释：{$info['pos']}. {$info['cn']}"),
								$message->structureImage("base64://" . base64_encode($curl->result)),
							];
							return $message->sendMsg(group: $this->group, message: $msg);
						} else {
							$redis->set("{$this->group}.guess.guess", json_encode($guess, 320));
							$message->sendMsg(group: $this->group, message: $message->structureImage("base64://" . base64_encode($curl->result)));
							if(count($guess) >= mb_strlen($content)) {
								$redis->del("{$this->group}.guess.content");
								$redis->del("{$this->group}.guess.guess");
								$redis->del("{$this->group}.guess.info");
								return $message->sendMsg(group: $this->group, message: "本次填充已超出\n\n正确答案是：{$info['content']} ; {$info['pos']}. {$info['cn']}\n请重新发送：开始填充");
							}
						}
					}
				} else {
					return $message->sendMsg(group: $this->group, message: "填充字符长度有问题！");
				}
			} else {
				return $message->sendMsg(group: $this->group, message: "出现了意外的错误，这条不知为何会被触发");
			}
		} else {
			return $message->sendMsg(group: $this->group, message: "还没有开始填充，请发送 开始填充");
		}
	}
	#[Rule("/^发图 ?(.+)$/", name: "发图 + 图片链接")]
	public function ToImage() {
		$match = $this->app["match"];
		$message = $this->api->message;
		preg_match($match, $this->raw, $url);
		return $message->sendMsg(group: $this->group, message: $message->structureImage($url[1], subType: 0));
	}
	#[Rule('/^Yargs ?(.+)$/i')]
	public function cm() {
		$match = $this->app["match"];
		preg_match($match, $this->raw, $c);
		$parser = CommandParser::getInstance();
		$parser->option('name', [
			'alisa' => 'n',
			'desc' => '名字',
		]);
		$parser->option('age', [
			'alisa' => 'a',
			'desc' => '年龄',
			'default' => 18,
			'type' => 'int',
		]);
		$parser->option('help', [
			'alisa' => 'h',
			'desc' => '获取帮助',
		]);
		$c = $parser->parse($c[1]);
		return $this->api->message->sendMsg(group: $this->group, message: $this->api->message->structureText(print_r($c, true)));
	}
	// #[Rule('/^图来$/')]
	public function WhoLooks() {
		// $match = $this->app['match'];
		$Node = $this->api->Message->structureNode(name: $this->nickname, uin: $this->qq, content: $this->api->Message->structureTextPro("https://oiapi.net/", "看什么看", "OIAPI：腾讯SUB", "https://oiapi.net/api/WhoWatching/?a=" . utils::uuid()));
		$id = $this->api->Message->sendForwardMsg($Node)->data;
		$data = $this->api->Message->structureLongMsg($id);
		return $this->api->Message->sendMsg(group: $this->group, message: $data);
	}
	#[Rule('/^\/?php ?([\s\S]+)$/', name: '/php + php代码', permission: 4)]
	public function php() {
		$match = Utils::match($this->app['match'], $this->raw);
		$url = 'http://172.18.0.2:58080';
		$post = [
			'code' => $match[1],
		];
		$curl = new curl;
		$curl->addheaders('Content-Type', 'application/x-www-form-urlencoded');
		$curl->post($url, http_build_query($post));
		return $this->api->message->sendGroupMsg($this->group, ($curl->result ?? '无返回内容'));
	}
	#[Rule('/^群荣誉$/', name: '群荣誉')]
	public function groupHonor() {
		$group = $this->api->groupInfo;
		$message = $this->api->message;
		return $message->sendGroupMsg($this->group, print_r($group->getGroupHonorInfo($this->group), true));
	}
	protected function initSetGroupReaction() {
		$this->api->message->setGroupReaction($this->group, $this->message_id, $this->reaction);
	}
	#[Rule('/^宵禁$/', permission: 4, name: '宵禁')]
	public function WholeBan() {
		// if($this->qq == 2354452553) {
			$group = $this->api->groupSetup;
			$e = $group->setGroupWholeBan($this->group, true);
			return $this->api->message->sendMsg(group: $this->group, message: '🤡');
		// } else {
			// return $this->api->message->sendMsg(group: $this->group, message: '🤣👉🏻🤡');
		// }
	}
	#[Rule('/^解除宵禁$/', permission: 4, name: '解除宵禁')]
	public function notWholeBan() {
		// if($this->qq == 2354452553) {
			$group = $this->api->groupSetup;
			$group->setGroupWholeBan($this->group, false);
			return $this->api->message->sendMsg(group: $this->group, message: '🤡');
		// } else {
			// return $this->api->message->sendMsg(group: $this->group, message: '🤣👉🏻🤡');
		// }
	}
	#[Rule('/^码来 ?(.*)$/', permission: 4, name: '码来+域名')]
	public function QR_code() {
		$message = $this->api->message;
		$match = Utils::match($this->app['match'], $this->raw);
		$domain = isset($match[1]) && $match[1] ? $match[1] : 'y.qq.com';
		$url = "https://api.oiapi.net/api/QQ_Cookie";
		$post = json_encode([
			'format' => $domain,
		]);
		$curl = new curl;
		$curl->addheaders('content-type: application/json');
		$curl->post($url, $post);
		if($res = $curl->object()) {
			if($res->code !== 1) return $message->sendGroupMsg($this->group, $res->message);
			$message->sendGroupMsg($this->group, [
				$message->structureText("正在登陆：{$domain}\n请扫描二维码授权"),
				$message->structureImage($res->data->url, subType: 0),
			]);
			Timer::tick(1000, function($id, $message, $res, $url, $domain, $curl) {
				$url .= '/verifyQR';
				$post = json_encode([
					'format' => $domain,
					'qrsig' => $res->data->qrsig,
				]);
				// $message->sendGroupMsg($this->group, $post);
				$curl->post($url, $post);
				if($result = $curl->object()) {
					switch($result->code) {
						case -5:
						case -4:
							return;
							break;
						case 1:
							$message->sendGroupMsg($this->group, '获取成功！但是打印在控制台了！');
							print_r($result->data);
							return Timer::clear($id);
							break;
						default:
							$message->sendGroupMsg($this->group, $result->message);
							return Timer::clear($id);
					}
				}
				$message->sendGroupMsg($this->group, '接口可能寄了');
				return Timer::clear($id);
			}, $message, $res, $url, $domain, $curl);
		}
	}
	#[Rule('/^玩什么(。)?$/', name: '玩什么')]
	public function playWhat() {
		$list = ['王者荣耀', '金铲铲之战', '洛克王国：世界', '看电视', '打视频聊天'];
		shuffle($list);
		$index = mt_rand(0, count($list) - 1);
		$play = $list[$index];
		$message = $this->api->message;
		return $message->sendGroupMsg($this->group, $play);
	}
	/**
	 * 测试任务管理器
	 */
	// #[Rule('/^task$/i', permission: 8)]
	public function task(): void
	{
		$tm = task::getInstance();
		$message = $this->api->message;
		$group = $this->group;
	
		// 任务2：每5秒执行
		$tm->add('task_2', [$message, 'sendGroupMsg'], 3600, false, true, [$group, "一个小时过去啦"]);
		/**
		$t = (Timer::list());
		foreach($t as $id) {
			var_dump($id);
		}
		print_r($tm->status());
		*/
		$tm->after('after_3', [$tm, 'stop'], 86400, params: ['task_2']);
	}
}