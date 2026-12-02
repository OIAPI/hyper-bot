<?php
namespace App\Plugins;

use App\BaseApp;
use Controller\Attr\Rule;
use Utils\CoroutineCurl as curl;
use Swoole\Coroutine\System;
use Swoole\Timer;

/**
 * @name Msg
 * @description 词条类，乱七八糟的东西
 * @author 作者
 * @lastUpdate 2024-11-4
 * @cover 图标
 * @version 0.6
 */

class msg extends BaseApp {
	// #[Rule('/(煞笔|沙比|杀币|傻逼)/is')]
	public function cai() {
		return $this->api->message->sendMsg(group: $this->group, message: '菜就多练');
	}
	#[Rule('/^(报表|宝(宝|贝))$/', name: '报表')]
	public function reportForms() {
		$url = 'https://oiapi.net/v1/admin/reports/summary?days=7';
		$message = $this->api->message;
		/*
		$number = function ($number) {
			$units = [
				1000000000 => ' b',
				100000000 => ' e',
				1000000	 => ' m',
				10000	 => ' w',
				1000	  => ' k',
			];
			
			foreach ($units as $unit => $label) {
				if ($number >= $unit) {
					return round($number / $unit, 2) . $label;
				}
			}
			return $number;
		};
		*/
		$curl = new curl;
		$curl->addheaders('x-api-key', 'oak_4QJCVv0AWD_MyI01O9qLxe0HX2ukcZyv7C0KaJJoqmYX1NpuViT');
		$curl->get($url);
		$res = $curl->object();
		// print_r($curl);
		$result = $res->data?->message;//"地址：https://docs.oiapi.net/\n总调用：{$number($res->data->api->calls)} 次\n错误次数：{$number($res->data->api->errors)} 次\n错误占比：{$res->data->api->errorRate}%\n今日爬虫：{$res->data->traffic->bots} 个";
		// $res = str_replace('http://oiapi.net', '<http://oiapi.net>', $curl->result);
		// return $message->sendMsg(group: $this->group, message: "http://oiapi.net/\n没了");
		return $message->sendMsg(group: $this->group, message: $result);
	}
	#[Rule('/^nailong|奶龙|宝批龙$/is', name: '奶龙')]
	public function nailong() {
		$message = $this->api->message;
		return $message->sendMsg(group: $this->group, message: $message->structureImage('http://oiapi.net/api/FunBoxEmoji/nailong'));
	}
	#[Rule('/^龙图$/is', name: '龙图')]
	public function long() {
		$message = $this->api->message;
		return $message->sendMsg(group: $this->group, message: $message->structureImage('http://oiapi.net/api/FunBoxEmoji/'));
	}
	#[Rule('/^柴郡(猫)?(郡主)?$/is', name: '柴郡')]
	public function Cheshire() {
		$message = $this->api->message;
		return $message->sendMsg(group: $this->group, message: $message->structureImage('http://oiapi.net/api/FunBoxEmoji/Cheshire'));
	}
	#[Rule('/^(\[cq:(reply|Image).*)?镜像.* ?(\[cq:image.*)?$/is', name: '镜像+图片')]
	public function mirror() {
		$url = 'http://oiapi.net/api/MirrorImage';
		if(str_contains($this->raw, 'right')) $url .= '?right=1';
		$message = $this->api->message;
		if($this->input->message[0]->type == 'reply') {
			$id = $this->input->message[0]->data->id;
			// $message->sendMsg(group: $this->group, message: '你好'.$id);
			if($msg = $message->getMsg($id)) {
				foreach($msg->data->message as $v) {
					if($v->type == 'image') {
						$Image = $v->data->url;
						break;
					}
				}
			} else {
				return $message->sendMsg(group: $this->group, message: '这条消息已经消失不见咯');
			}
		} else {
			foreach($this->input->message as $v) {
				if($v->type == 'image') {
					$Image = $v->data->url;
					break;
				}
			}
		}
		if(isset($Image) && $Image) {
			$message->sendMsg(group: $this->group, message: '请稍等…');
			$curl = new curl;
			$post = [
				'url' => $Image
			];
			$curl->addheaders("content-type", "application/json");
			$curl->timeout(30);
			$curl->post($url, json_encode($post, 320));
			return $message->sendMsg(group: $this->group, message: $message->structureImage('base64://' . base64_encode($curl->result)));
		} else {
			return $message->sendMsg(group: $this->group, message: '请携带图片或回复图片');
		}
	}
	#[Rule('/v\.douyin\.com|www\.iesdouyin\.com/')]
	public function douyin() {
		$message = $this->api->message;
		$match = [
			'/(https:\/\/v\.douyin\.com\/([^\s\/]+))/i' => 1,
			'/(https:\/\/www.iesdouyin.com\/share\/(note|reflow|video)\/\d+)/i' => 1,
		];
		$u = null;
		foreach($match as $k => $v) {
			if(preg_match($k, $this->raw, $l)) {
				$u = $l[$v];
				break;
			}
		}
		if(isset($u)) {
			$messages = [];
			// $u = "https://v.douyin.com/{$id}";
			$curl = new curl();
			$curl->timeout(30);
			$curl->addheaders('x-api-key', 'oak_4QJCVv0AWD_MyI01O9qLxe0HX2ukcZyv7C0KaJJoqmYX1NpuViT');
			$curl->get("https://oiapi.net/api/DouYinAjax/?url={$u}");
			print_r($curl);
			$res = $curl->Object();
			// $message->sendMsg(group: $this->group, message: print_r($curl, true));
			if($res && $res->code === 1) {
				$data = $res->data;
				$r = [];
				$r[] = $message->structureImage($data->cover, subType: 0);
				$r[] = $message->structureText("\n标题：{$data->desc}");
				$r[] = $message->structureText("\n作者：" . $data->nickname);
				$r[] = $message->structureText("\n在线地址：" . $data->share_url);
				if(isset($data->images) && $data->images) {
					$message->sendMsg(group: $this->group, message: '图集解析成功，正在发送，请稍等…');
					$r[] = $message->structureText("\n音频播放地址：" . $data->url);
					// $messages[] = $r;
					$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: $r);
					$videos = isset($data->videos);
					foreach(array_chunk($data->images, 80) as $key => $val) {
						foreach($val as $k => $v) {
							// echo $k;
							$images = [$message->structureImage($v, subType: 0)];
							if($videos) $images[] = $message->structureText($data->videos[$k]);
							$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: $images);
							// break;
						}
						$message->sendGroupForwardMsg($this->group, $messages);
						$messages = [];
					}
					if(isset($data->comment) && $data->comment) {
						$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: $message->structureText('========评论开始========'));
						$messages = array_merge($messages, $this->comment($data->comment));
						// print_r($messages);
						$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: $message->structureText('========评论结束========'));
						// file_put_contents(__DIR__ . '/a.json', print_r($messages, true));
					}
					($message->sendGroupForwardMsg($this->group, $messages));
					$messages = [];
				} else if(isset ($data->video) && $data->video) {
					$message->sendMsg(group: $this->group, message: '直播解析成功，正在发送，请稍等…');
					$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: $r);
					foreach($data->video as $k => $v) {
						$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: $message->structureText("{$k}：{$v}"));
					}
				} else {
					$message->sendMsg(group: $this->group, message: '视频解析成功，正在发送，请稍等…');
					$r[] = $message->structureText("\n无水印播放地址：" . $data->url);
					$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: $r);
					$music = [];
					
					// $music[] = $message->structureText("音频信息：\n");
					$music[] = $message->structureImage($data->music->cover);
					$music[] = $message->structureText("作者：{$data->music->author}\n");
					$music[] = $message->structureText("标题：{$data->music->title}\n");
					$music[] = $message->structureText("播放地址：{$data->music->url}");
					$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: $music);
					if(isset($data->comment) && $data->comment) {
						$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: '========评论开始========');
						$messages = array_merge($messages, $this->comment($data->comment));
						$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: '========评论结束========');
					}
					$msg = $message->structureVideo($data->url, cover: 'https://oiapi.net/static/images/favicon/1024.png', c: 3);
				}
				if(isset($msg) && $msg) $message->sendmsg(group: $this->group, message: $msg);
				if ($messages) ($message->sendGroupForwardMsg($this->group, $messages));
				return;
			}
		}
	}
	private function comment($data) {
		$message = $this->api->message;
		$messages = [];
		foreach($data as $val) {
			$comment = $this->val($val);
			$messages[] = $message->structureNode(name: ($this->nickname), uin: $this->qq, content: $comment);
		}
		// file_put_contents(__DIR__ . '/a.json', json_encode($messages));
		return $messages;
	}
	private function val($val, $t = '', $e = '') {
		$message = $this->api->message;
		$comment = array_merge(
			[
				$message->structureImage($val->user->avatar ?: 'http://oiapi.net/static/images/favicon/640.png'),
				$message->structureText("\n{$t}IP：{$val->ip}"),
			],
			$this->t2u("\n@{$val->user->nickname}：{$val->content}", $val->emoji, $t, $e)
		);
		if($val->images) {
			array_push($comment, $message->structureText("\n"));
			foreach($val->images as $i) {
				array_push($comment, $message->structureImage($i->url));
			}
		}
		// var_dump($comment);
		if(isset($val->reply) && $val->reply) {
			$reply = [];
			foreach($val->reply as $a) {
				$comment = array_merge($comment, $this->val($a, '	├', '	└'));
			}
			// array_push($comment, $reply);
		}
		return $comment;
	}
	private function e2u($name, $list) {
		foreach($list as $val) {
			if($val->name == $name) return $val->url ?: null;
		}
		return '';
	}
	private function t2u($text, $list, $l = '', $e = '') {
		$result = [];
		$message = $this->api->message;
		$pattern = '/(\[.+?\])/';
		$parts = preg_split($pattern, $text, -1, PREG_SPLIT_DELIM_CAPTURE);
		// 提前获取最后一位的索引（兼容索引数组，且只计算一次，更高效）
		$lastKey = count($parts) - 1;
		// print_r($parts);
		foreach ($parts as $key => $part) {
			$part = trim($part);
			if (empty($part)) continue;
	
			// 先判断是否为最后一位，确定当前用 $l 还是 $e
			$currentTag = ($key === $lastKey) ? $e : $l;
	
			if (preg_match($pattern, $part, $match)) {
				$emoji = $match[1];
				if ($emoji == '[图片表情]') continue;
				$url = $this->e2u($emoji, $list);
				if($url) {
					if($currentTag) $result[] = $message->structureText(PHP_EOL . $currentTag . '┐');
					$result[] = $message->structureImage($url, cache: 0);
				} else {
					$result[] = $message->structureText(PHP_EOL . $currentTag . $part);
				}
			} else {
				$result[] = $message->structureText(PHP_EOL . $currentTag . $part);
			}
		}
		return $result;
	}
	#[Rule('/^\[cq:reply.*大表情.*$/i', name: '大表情+回复表情')]
	public function bigFace() {
		$message = $this->api->message;
		if($this->input->message[0]->type == 'reply') {
			$id = $this->input->message[0]->data->id;
			// $message->sendMsg(group: $this->group, message: '你好'.$id);
			if($msg = $message->getMsg($id)) {
				if(isset($msg->data->message)) {
					$current = current($msg->data->message);
					if($current->type != 'mface') {
						return $message->sendMsg(group: $this->group, message: '请回复大表情');
					} else {
						$emoji = $current->data->emoji_package_id;
						$url = 'https://oiapi.net/API/QQEmoji/?id=' . $emoji;
						$curl = new curl;
						$curl->timeout(10);
						$curl->get($url);
						if($res = $curl->Object()) {
							if($res->code === 1) {
								$message->sendMsg(group: $this->group, message: '解析中，请稍等…');
								$node = $m = [];
								$m[] = $message->structureText("表情作品：{$res->data->name}\n表情简介：{$res->data->description}");
								$node[] = $message->structurenode(name: $this->nickname, uin: $this->qq, content: $m);
								foreach($res->data->images as $v) {
									$m = array();
									array_push($m, $message->structureImage($v->url));
									array_push($m, $message->structureText("表情：{$v->name}\n规格：{$v->width}*{$v->height}\n图片链接：{$v->url}"));
									array_push($node, $message->structureNode(name: $this->nickname, uin: $this->qq, content: $m));
								}
								return $message->sendGroupForwardMsg($this->group, $node);
							} else {
								return $message->sendMsg(group: $this->group, message: $res->message);
							}
						} else {
							return $message->sendMsg(group: $this->group, message: 'api错误');
						}
					}
				} else {
					return $message->sendMsg(group: $this->group, message: '消息获取失败，数据库中未检索到此消息，请重新发送。');
				}
			} else {
				return $message->sendMsg(group: $this->group, message: print_r($id));
			}
		} else {
			return $message->sendMsg(group: $this->group, message: '请回复大表情');
		}
	}
	#[Rule("/^访问 ?([\s\S]+)/")]
	public function curl() {
		preg_match($this->app["match"], $this->raw, $url);
		$curl = new curl;
		$curl->location(true);
		$curl->get(trim($url[1]));
		$node = $this->api->message->structureNode(name: $this->nickname, uin: $this->qq, content: [$this->api->message->structureText($curl->error ? $curl->error : $curl->result)]);
		// print_r($node);
		return $this->api->message->sendGroupForwardMsg($this->group, $node);
		// return $this->api->message->sendMsg(group: $this->group, message: $node);
	}
	#[Rule('/(\[cq:(reply|Image).*)?幻影坦克.* ?(\[cq:image.*)?$/is', name: '幻影坦克+图片*2')]
	public function PhantomTank() {
		$url = 'http://oiapi.net/api/PhantomTank';
		$message = $this->api->message;
		$images = [];
		if($this->input->message[0]->type == 'reply') {
			$id = $this->input->message[0]->data->id;
			// $message->sendMsg(group: $this->group, message: '你好'.$id);
			if($msg = $message->getMsg($id)) {
				foreach($msg->data->message as $v) {
					if($v->type == 'image') {
						array_push($images, $v->data->url);
					}
				}
			} else {
				return $message->sendMsg(group: $this->group, message: '这条消息已经消失不见咯');
			}
		}
		foreach($this->input->message as $v) {
			if($v->type == 'image') {
				array_push($images, $v->data->url);
			}
		}
		if(count($images) > 1) {
			$message->sendMsg(group: $this->group, message: '请稍等…');
			$curl = new curl;
			$post = [
				'urls' => $images
			];
			$curl->addheaders("content-type", "application/json");
			$curl->timeout(30);
			$curl->post($url, json_encode($post, 320));
			// print_r($curl->result);
			return $message->sendMsg(group: $this->group, message: $message->structureImage('base64://' . base64_encode($curl->result), subType: 0));
		} else {
			return $message->sendMsg(group: $this->group, message: '请携带图片 * 2或回复图片 * 2');
		}
	}
	#[Rule('/^(\[cq:(reply|Image).*)?滚.* ?(\[cq:image.*)?$/is', name: '滚+图片')]
	public function gun() {
		$url = 'http://oiapi.net/api/Face_rotate';
		// if(str_contains($this->raw, 'right')) $url .= '?right=1';
		$message = $this->api->message;
		if($this->input->message[0]->type == 'reply') {
			$id = $this->input->message[0]->data->id;
			// $message->sendMsg(group: $this->group, message: '你好'.$id);
			if($msg = $message->getMsg($id)) {
				foreach($msg->data->message as $v) {
					if($v->type == 'image') {
						$Image = $v->data->url;
						break;
					}
				}
			} else {
				return $message->sendMsg(group: $this->group, message: '这条消息已经消失不见咯');
			}
		} else {
			foreach($this->input->message as $v) {
				if($v->type == 'image') {
					$Image = $v->data->url;
					break;
				}
			}
		}
		if(isset($Image) && $Image) {
			$message->sendMsg(group: $this->group, message: '请稍等…');
			$curl = new curl;
			$post = [
				'url' => $Image,
				'type' => 'image',
			];
			$curl->addheaders("content-type", "application/json");
			$curl->timeout(30);
			$curl->post($url, json_encode($post, 320));
			return $message->sendMsg(group: $this->group, message: $message->structureImage('base64://' . base64_encode($curl->result)));
		} else {
			return $message->sendMsg(group: $this->group, message: '请携带图片或回复图片');
		}
	}
	protected function initSetGroupReaction() {
		$this->api->message->setGroupReaction($this->group, $this->message_id, $this->reaction);
	}
}