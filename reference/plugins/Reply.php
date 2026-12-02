<?php
namespace App\Plugins;

use App\BaseApp;
use Controller\Attr\Rule;
use Controller\Enum\PermRule;
use Utils\Cache;
use Utils\Utils;
use Utils\CommandParser;
use Swoole\Coroutine\System;
use Utils\CoroutineCurl;

/**
 * @name 词条回复
 * @description 根据词条回复内容
 * @author 作者
 * @lastUpdate 时间
 * @cover 图标
 * @version 1.0
 */
 
class reply extends BaseApp {
	private bool $reply = false;
	private array $parse = [];
	private function redisClient() {
		return $this->Redis;
	}
	#[Rule('/^\/?reply[\s\S]+$/')]
	public function help() {
		$this->reply = true;
		
		preg_match($this->app["match"], $this->raw, $s);
		$Redis = $this->redisClient();
		$Permission = PermRule::ADMIN;
		$memberPermission = $this->PermRule($Redis->exists('memberPermission.' . $this->qq) ? $Redis->get('memberPermission.' . $this->qq) : 'default');
		$parse = CommandParser::getInstance();
		$Parser = $parse->parse($s[0]);
		$this->parse = $Parser;
		switch(strtolower($Parser["arguments"][0])) {
			case "add":
				if(!$this->comparePermission($memberPermission, $Permission)) return;
				return $this->add();
			break;
			case "del":
				if(!$this->comparePermission($memberPermission, $Permission)) return;
				return $this->del11();
			break;
			case "clear":
				if(!$this->comparePermission($memberPermission, $Permission)) return;
				return $this->delall();
			break;
			case "list":
				return $this->replyList();
			break;
			default:
				$result = [
					"以下是/reply参数：",
					'',
					"	add 指令 回复(可代码)		//添加指令",
					"	del 指令(或顺序)		//删除指令",
					"	clear		//清空",
					"	help		//帮助",
					'',
					'///////可用代码///////',
					'',
					'	$handle		//message api',
					'	$qq		//发言人账号',
					'	$group		//发言群号',
					'	$raw_message		//原消息，带CQ码',
					'',
					'__end__',
				];
				$this->reply = false;
				$this->api->message->setGroupReaction($this->group, $this->message_id, $this->reaction);
				return $this->api->message->sendMsg(group: $this->group, message: join("\n", $result));
		}
	}
	#[Rule('/^添加回复 ?(.+?)>([\s\S]+)$/', permission: 6)]
	public function add() {
		$this->api->message->setGroupReaction($this->group, $this->message_id, $this->reaction);
		if($this->reply === false) {
			$match = $this->app["match"];
			preg_match($match, $this->raw, $reply);
		} else {
			$reply = $this->parse["arguments"];
		}
		if($this->addReply($reply[1], $reply[2])) {
			$this->api->message->sendMsg(group: $this->group, message: "OK");
			System::sleep(0.5);
			return $this->update();
		} else {
			return $this->api->message->sendMsg(group: $this->group, message: "不OK");
		}
	}
	#[Rule('/^删除回复 ?(.+)$/', permission: 6)]
	public function del11() {
		$this->api->message->setGroupReaction($this->group, $this->message_id, $this->reaction);
		if($this->reply === false) {
			$match = $this->app["match"];
			preg_match($match, $this->raw, $reply);
		} else {
			$reply = $this->parse["arguments"];
		}
		if($this->delReply($reply[1])) {
			$this->update();
			return $this->api->message->sendMsg(group: $this->group, message: "OK");
		} else {
			return $this->api->message->sendMsg(group: $this->group, message: "回复不存在");
		}
	}
	#[Rule("/^删除所有回复$/", permission: 6)]
	public function delall(){
		$this->api->message->setGroupReaction($this->group, $this->message_id, $this->reaction);
		$this->redisClient()->del("reply");
		$this->update();
		return $this->api->message->sendMsg(group: $this->group, message: "OK");
	}
	#[Rule('/^回复列表$/')]
	public function replyList() {
		$this->api->message->setGroupReaction($this->group, $this->message_id, $this->reaction);
		$reply = $this->getReplys();
		$keys = array_keys($reply);
		return $this->api->message->sendMsg(group: $this->group, message: ($keys ? utils::array2List($reply) : "暂时还没有回复"));
	}
	#[Rule("/[\s\S]+/")]
	public function reply() {
		$reply = $this->getReplys();
		$keys = array_keys($reply);
		if(!$keys) return ;//$this->api->message->sendMsg(group: $this->group, message: "没有回复");
		$raw_message = $this->raw;
		$handle = $this->api->message;
		$qq = $this->qq;
		$group = $this->group;
		foreach($reply as $match => $value) {
			if(preg_match('/' . $match . '/', $this->raw)) {
				$handle->setGroupReaction($this->group, $this->message_id, $this->reaction);
				if($this->isPhpCode($value)) {
					try {
						$code = preg_replace('/return\s*return/', 'return', "return {$value};");
						$code = preg_replace('/^return\s*<\?/', '<\?', "{$code};");
						// var_dump($code);
						$eval = @eval("{$code}");
						// $fn = 
					} catch (\Exception $e) {
						return $handle->sendMsg(group: $group, message: $e->getMessage());
					} catch (\Throwable $e) {
						return $handle->sendMsg(group: $group, message: $e->getMessage());
					} catch (\Error $e) {
						return $handle->sendMsg(group: $group, message: $e->getMessage());
					}
					return $eval ? $handle->sendMsg(group: $group, message: ($eval ?: "执行反回了空")) : null;
				} else {
					return $handle->sendMsg(group: $group, message: $value);
				}
			}
		}
	}
	public static function Replys() {
		
	}
	private function getReplys() {
		if(cache::$replys) return cache::$replys;
		$redis = $this->redisClient();
		$Replys = $redis->get("reply") ?
				(json_decode($redis->get("reply"), true) ?: array()) :
				[];
		cache::$replys = $Replys;
		return $Replys;
	}
	private function exists(string|int $str) {
		$Replys = $this->getReplys();
		$keys = array_keys($Replys);
		return is_int($str) ? isset($keys[$str - 1]) : isset($Replys[$str]);
	}
	private function up(array $reply) {
		return $this->redisClient()->set("reply", json_encode($reply));
	}
	private function addReply(string $str, string $rep) {
		$reply = $this->getReplys();
		$reply[$str] = $rep;
		return $this->up($reply);
	}
	private function delReply(string|int $str) {
		$str = is_numEric($str) ? intval($str) : $str;
		if(!$this->exists($str)) return false;
		$reply = $this->getReplys();
		$keys = array_keys($reply);
		if(is_int($str)) {
			unset($reply[$keys[$str - 1]]);
			return $this->up($reply);
		}
		unset($reply[$str]);
		return $this->up($reply);
	}
	
	private function getReply(string $str) {
		if(!$this->exists($str)) return false;
		return $this->getReplys()[$str];
	}
	private function isPhpCode($content) {
		// 检测PHP开放/闭合标签
		if(preg_match('/unlink|system|exec|exit|die|shell|shutdown|exec|system|passthru|shell_exec|popen|proc_open|pcntl_exec|eval|assert|create_function|include|include_once|require|require_once|unserialize|serialize|base64_decode|base64_encode|escapeshellcmd|escapeshellarg|parse_str|putenv|dl\s*\(|mail|mb_send_mail|imap_open|imagecolortransparent|imageftbbox|imagettftext|phpinfo|fopen|file_put_contents|fwrite|chmod|symlink|link|tempnam|tmpfile|highlight_file|show_source|readfile|readlink|stream_socket_server|fsockopen|pfsockopen|proc_close|proc_get_status|proc_nice|proc_terminate|ini_set|ini_alter|ini_restore/is', $content, $a)) {
			// var_dump($a);
			return false;
		}
		if (preg_match('/<\?php|<\?=|<\?|\?>/i', $content)) {
			return true;
		}
		// 检测常见PHP关键字
		$keywords = ['return ', 'function\s*\(', 'class ', 'echo ', 'if\s*\(', 'for', 'fn\s*\(', 'array\s*\(', 'else', 'clone', 'print', 'str_', 'this->', 'match', 'curl', 'file_', 'use', 'fn\s*=>', ];
		foreach ($keywords as $keyword) {
			if (preg_match('/' . $keyword . '/i', $content)) {
				return true;
			}
		}
		
		return false;
	}
	private function update() {
		cache::$replys = null;
		$this->getReplys();
	}

}