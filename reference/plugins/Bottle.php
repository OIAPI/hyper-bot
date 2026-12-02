<?php
namespace App\Plugins;

use App\BaseApp;
use Utils\CoroutineCurl as curl;
use Utils\Utils;
use Utils\Yargs;
use Controller\Attr\Rule;

/**
 * @name 漂流瓶
 * @description 集成了：随机、丢、捡、回复
 * @author 作者
 * @lastUpdate 时间
 * @cover 图标
 * @version 1.0
 */

class Bottle extends BaseApp {
	private $url = 'http://oiapi.net/api/DriftBottle';
	#[Rule('/^\/?Bottle[\s\S]*$/i', name: 'Bottle')]
	public function options() {
		$Yargs = Yargs::getInstance('/bottle');
		$Yargs->Command('bottle', '漂流瓶')
			->option('get', [
				'alias' => 'g',
				'required' => true,
				'type' => 'int',
				'desc' => '查看瓶子，参数 int $id',
			])
			->option('random', [
				'alias' => 'r',
				'required' => false,
				'desc' => '获取随机瓶子',
			])
			->option('send', [
				'alias' => 's',
				'required' => false,
				'type' => 'boolean',
				'desc' => '发送瓶子',
			])
			->option('name', [
				'alias' => 'n',
				'required' => false,
				'type' => 'string',
				'desc' => '发送瓶子的昵称',
				'default' => '当前QQ昵称',
			])
			->option('content', [
				'alias' => 'c',
				'required' => true,
				'type' => 'string',
				'desc' => '发送瓶子的内容',
			])
			->option('reply', [
				'alias' => 'p',
				'required' => false,
				'type' => 'string',
				'desc' => '回复瓶子，可以传id和-i参数',
			])
			->option('id', [
				'alias' => 'i',
				'required' => false,
				'type' => 'int',
				'desc' => '回复瓶子的id',
			])
			->option('info', [
				'alias' => 'f',
				'required' => false,
				'desc' => '查询漂流瓶数据',
			])
			->positional('format', [
				'alias' => 'f',
				'required' => false,
				'type' => 'string',
				'desc' => '元',
				// 'default' => 'info',
				'choices' => ['info', 'i', 'f', 'random', 'rand', 'r'],
			])
			;
		$raw = trim($this->raw, '/');
		// print_r($Yargs);
		try {
			$Command = $Yargs->parse($raw);
			// print_r($Command);
			if(isset($Command['arguments']['format']) && $Command['arguments']['format']){
				switch ($Command['arguments']['format']) {
					case 'info':
					case 'i':
					case 'f':
						return $this->info();
						break;
					case 'random':
					case 'rand':
					case 'r':
						return $this->random();
						break;
					default:
						break;
				}
			}
			// if(isset($Command['arguments']['get'])) {
				// // if(!isset($Command['options'][]))
				// echo 123456789;
			// }
			foreach($Command['options'] as $k => $val) {
				switch($k) {
					case 'g':
						return $this->get($val);
						break;
					case 'r':
						return $this->random();
						break;
					case 's':
						$nickname = $Command['options']['n'] ?? $this->nickname;
						$content = $Command['options']['c'] ?? null;
						if(is_null($content)) return $this->api->message->sendMsg(group: $this->group, message: '至少输入content');
						return $this->send($nickname, $content);
						break;
					case 'p':
						$nickname = $Command['options']['n'] ?? $this->nickname;
						$p = $Command['options']['p'];
						if(!is_numEric($p)) {
							$id = $Command['options']['i'] ?? null;
						} else {
							$id = intval($p) ?? null;
						}
						$content = $Command['options']['c'] ?? null;
						if(is_null($id)) return $this->api->message->sendMsg(group: $this->group, message: '请输入 id');
						if(is_null($content)) return $this->api->message->sendMsg(group: $this->group, message: '至少输入content');
						return $this->reply($id, $nickname, $content);
						break;
					case 'f':
						return $this->info();
						break;
					default:
						// return $this->api->message->sendMsg(group: $this->group, message: trim($Yargs->getHelp()));
				}
			}
			return $this->api->message->sendMsg(group: $this->group, message: trim($Yargs->getHelp()));
		} catch (\Exception $e) {
			return $this->api->message->sendMsg(group: $this->group, message: trim($Yargs->getHelp()));
		}
	}
	private function get(int $id) {
		$message = $this->api->message;
		if($id < 0) return $message->sendMsg(group: $this->group, message: '请输入正确的id');
		$url = $this->url . '/get';
		$post = json_encode(['id' => $id]);
		$curl = new curl;
		$curl->addheaders('Content-type: application/json');
		$curl->post($url, $post);
		if($res = $curl->object()) {
			if($res->code !== 1) return $message->sendMsg(group: $this->group, message: $res->message);
			return $message->sendGroupForwardMsg(group: $this->group, message: $this->full($res->data));
		}
		return $message->sendMsg(group: $this->group, message: '请求失败');
	}
	private function send(string $nickname, string $content) {
		$message = $this->api->message;
		$url = $this->url . '/send';
		$post = json_encode(['nickname' => $nickname, 'content' => $content], 320);
		$curl = new curl;
		$curl->addheaders('Content-type: application/json');
		$curl->post($url, $post);
		if($res = $curl->object()) {
			if($res->code !== 1) return $message->sendMsg(group: $this->group, message: $res->message);
			return $message->sendMsg(group: $this->group, message: "发送成功，请收好id：{$res->data->id}");
		}
		return $message->sendMsg(group: $this->group, message: '请求失败');
	}
	private function reply(int $id, string $nickname, string $content) {
		$message = $this->api->message;
		if($id < 0) return $message->sendMsg(group: $this->group, message: '请输入正确的id');
		$url = $this->url . '/reply';
		$post = json_encode(['nickname' => $nickname, 'content' => $content, 'id' => $id], 320);
		$curl = new curl;
		$curl->addheaders('Content-type: application/json');
		$curl->post($url, $post);
		if($res = $curl->object()) {
			if($res->code !== 1) return $message->sendMsg(group: $this->group, message: $res->message);
			return $message->sendMsg(group: $this->group, message: "回复发送成功，回复id：{$id}");
		}
		return $message->sendMsg(group: $this->group, message: '请求失败');
	}
	
	private function random() {
		$message = $this->api->message;
		$url = $this->url . '/random';
		$curl = new curl;
		$curl->get($url);
		if($res = $curl->object()) {
			if($res->code !== 1) return $message->sendMsg(group: $this->group, message: $res->message);
			return $message->sendGroupForwardMsg(group: $this->group, message: $this->full($res->data));
		}
		return $message->sendMsg(group: $this->group, message: '请求失败');
	}
	private function full(object $res) {
		$node = [];
		$message = $this->api->message;
		$str = [
			"═══════════════\n",
			"📝 帖子 # ID . {$res->id}\n",
			"👤 作者: {$res->nickname}\n",
			"💬 内容: {$res->content}\n",
			"⏰ 时间: {$res->create_time}\n",
			"═══════════════",
		];
		array_push($node, $message->structureNode(name: $this->nickname, uin: $this->qq, content: join('', $str)));
		$str = [];
		if($res->replies) {
			array_push($node, $message->structureNode(name: $this->nickname, uin: $this->qq, content: "💭 共有回复 (" . count($res->replies) . "条):"));
			foreach($res->replies as $val) {
				$str[] = "───────────\n";
				$str[] = "   👤 " . $val->nickname . " 说:\n";
				$str[] = "   💬 " . $val->content . "\n";
				$str[] = "   ⏰ " . $val->create_time . "\n";
				$str[] = "─────────";
				array_push($node, $message->structureNode(name: $this->nickname, uin: $this->qq, content: trim(join('', $str))));
				$str = [];
			}
		}
		return $node;
	}
	private function info() {
		$message = $this->api->message;
		$url = $this->url . '/info';
		$curl = new curl;
		$curl->get($url);
		if($res = $curl->object()) {
			return $message->sendMsg(group: $this->group, message: $res->message);
		}
		return $message->sendMsg(group: $this->group, message: '请求失败');
	}
	protected function initSetGroupReaction() {
		$this->api->message->setGroupReaction($this->group, $this->message_id, $this->reaction);
	}
}