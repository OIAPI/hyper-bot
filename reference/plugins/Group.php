<?php
namespace App\Plugins;

use Controller\Attr\Notice;
use Controller\Attr\Request;
use Controller\Attr\Rule;
use App\BaseApp;
use Utils\Logger;
use Utils\Utils;

/**
 * @name help
 * @description 群的一些操作
 * @author oiapi
 * @lastUpdate 2025-01-01
 * @cover 图标
 * @version 1.0
 */

class group extends BaseApp {
	#[Notice('group_increase')]
	public function groupAdd() {
		$message = $this->api->message;
		if($this->group == '130558695') $message->sendGroupMsg($this->group, '本站所有接口包括数据全都来源于网络，有任何疑问以及问题，本人概不负责。');
		if($this->group != 511582292) {
			if($this->input->operator_id) {
				$message->sendMsg(group: $this->group, message: "{$this->input->operator_id} 同意了 {$this->qq} 加入本群");
			} else {
				$message->sendMsg(group: $this->group, message: "{$this->qq} 加入了本群");
			}
		}
		$key = "{$this->group}.{$this->qq}.request";
		if($res = json_decode($this->Redis->get($key))) {
			$this->Redis->del($key);
			$key = "{$this->group}.{$res->id}.request";
			$this->Redis->del($key);
		}
	}
	#[Notice('group_decrease')]
	public function groupDelete() {
		$message = $this->api->message;
		if($this->group != 511582292) {
			switch($this->input->sub_type) {
				case 'kick':
					return $message->sendMsg(group: $this->group, message: "{$this->qq} 被 {$this->input->operator_id} 踢出了本群，到底发生了什么呢？");
				break;
				default:
					return $message->sendMsg(group: $this->group, message: "{$this->qq} 退出了本群");
			}
		}
	}
	/**
	#[Notice('friend_add')]
	public function friendAdd() {
		return $this->__initFriendList();
	}
	*/
	#[Request]
	public function request() {
		$message = $this->api->message;
		$comment = $this->input->comment ?? '';
		$bool = false;
		print_r($this->input);
		if($this->group == 637615159 || $this->group == 130558695 || $this->group == 511582292) $bool = true;
		if($this->group != 511582292) {
			if($this->input->invitor_id) {
				$msg = "{$this->input->invitor_id} 邀请 {$this->qq} 进入本群";
			} else {
				$msg = "{$this->qq} 正在申请进群";
			}
		}
		$handle = $this->api->handle;
		if($bool === true) {
			if (preg_match('/oiapi(\.net)?/i', $comment)) {
				$handle->setGroupAddRequest($this->input->flag, $this->input->sub_type, true);
				return $this->group != 511582292 ? $message->sendMsg(group: $this->group, message: "{$this->qq} 申请入群时，问题答案相符合，已自动同意！") : '';
			} else {
				
			}
		}
		if($this->group == 511582292) return;
		$msg .= ($this->input->comment ? "\n 入群信息：{$this->input->comment}" : '');
		$key = "{$this->group}.{$this->qq}.request";
		$result = $message->sendMsg(group: $this->group, message: $msg);
		$this->Redis->set($key, json_encode([
			'sub_type' => $this->input->sub_type,
			'flag' => $this->input->flag,
			'qq' => $this->qq,
			'id' => $result->data->message_id,
		]));
		$key = "{$this->group}.{$result->data->message_id}.request";
		return $this->Redis->set($key, json_encode([
			'sub_type' => $this->input->sub_type,
			'flag' => $this->input->flag,
			'qq' => $this->qq,
			'id' => $result->data->message_id,
		]));
	}
	#[Rule('/^(\[cq:reply.*)?同意 ?(\d*)$/i', permission: 3, name: '同意')]
	public function OkAdd() {
		$message = $this->api->message;
		$handle = $this->api->handle;
		$key = "{$this->group}.{$this->qq}.request";
		// print_r($this->input->message);
		if($this->input->message[0]->type == 'reply') {
			$key = "{$this->group}.{$this->input->message[0]->data->id}.request";
		} else if(preg_match($this->app['match'], $this->raw, $rep)){
			if(isset($rep[2]) && $rep[2] && utils::is_uin($rep[2])) {
				$key = "{$this->group}.{$rep[2]}.request";
			} else {
				return $message->sendMsg(group: $this->group, message: "输入账号有误");
			}
		} else {
			return $message->sendMsg(group: $this->group, message: "请回复或携带账号");
		}
		if($this->Redis->exists($key)) {
			$res = json_decode($this->Redis->get($key));
			// print_r($res);
			if(!isset($res->flag) || !$res->flag) return $message->sendMsg(group: $this->group, message: "本次数据已丢失，请手动处理");
			($handle->setGroupAddRequest($res->flag, $res->sub_type, true));
			return $message->sendMsg(group: $this->group, message: "已处理 {$res->qq} 的入群申请，如无反应请手动处理");
		} else {
			return $message->sendMsg(group: $this->group, message: "缓存中并不存在此消息，请检查是否有误");
		}
	}
	#[Rule('/^(\[cq:reply.*)?拒绝 ?(.*)$/i', permission: 3, name: '拒绝')]
	public function NoAdd() {
		$message = $this->api->message;
		$handle = $this->api->handle;
		$key = "{$this->group}.{$this->qq}.request";
		$response = null;
		if($this->input->message[0]->type == 'reply') {
			$key = "{$this->group}.{$this->input->message[0]->data->id}.request";
			preg_match($this->app['match'], $this->raw, $rep);
			if(isset($rep[2]) && $rep[2]) $response = $rep[2];
			unset($rep);
		} else if(preg_match($this->app['match'], $this->raw, $rep)){
			if(isset($rep[2]) && $rep[2] && utils::is_uin($rep[2])) {
				$key = "{$this->group}.{$rep[2]}.request";
			} else {
				return $message->sendMsg(group: $this->group, message: "输入账号有误");
			}
		} else {
			return $message->sendMsg(group: $this->group, message: "请回复或携带账号");
		}
		if($this->Redis->exists($key)) {
			$res = json_decode($this->Redis->get($key));
			$handle->setGroupAddRequest($res->flag, $res->sub_type, false, $response);
			return $message->sendMsg(group: $this->group, message: "已处理 {$res->qq} 的入群申请，如无反应请手动处理");
		} else {
			return $message->sendMsg(group: $this->group, message: "缓存中并不存在此消息，请检查是否有误");
		}
	}
}