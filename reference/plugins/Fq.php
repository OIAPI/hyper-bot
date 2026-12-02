<?php
namespace App\Plugins;

use Swoole\Timer;
use Swoole\Coroutine\System;
use App\BaseApp;
use Controller\Attr\Rule;
use Utils\Utils;
use Utils\CoroutineCurl as curl;
use Utils\Env;
use Utils\Logge;
use Utils\Operate;
use Utils\Cache;
use Utils\Markdown;
use Utils\CommandParser;
use Utils\Number;

/**
 * @name Fq
 * @description 番茄小说
 * @author OIAPI.NET
 * @lastUpdate 2025-07-04
 * @cover 图标
 * @version 1.0
 */

class Fq extends BaseApp {
	private string $url = "http://oiapi.net/api/FqRead";
	#[Rule('/book_id=([\d]{13,32})/')]
	public function book_id() {
		$match = $this->app['match'];
		$match = Utils::match($match, $this->raw);
		$id = $match[1];
		$post = [
			"id" => $id,
		];
		$curl = new curl;
		$curl->addheaders("content-type", "application/json");
		$curl->post($this->url, json_encode($post));
		if($res = $curl->object()) {
			if($res->code === 1) {
				$this->setId($id);
				$Node = [];
				$messages = [];
				foreach($res->data as $k => $v) {
					array_push($Node, match($k) {
						"id" => $this->api->message->structureText("小说ID：{$v}"),
						"title" => $this->api->message->structureText("书名：《{$v}》"),
						"author" => $this->api->message->structureText("作者：{$v}"),
						"docs" => $this->api->message->structureText("{$v}"),
						"serial" => $this->api->message->structureText("连载至第" . Utils::ChineseNumerals($v) . "章"),
						"word_number" => $this->api->message->structureText("字数：" . Utils::ChineseNumerals($v) . '字'),
						"read_count" => $this->api->message->structureText("读者：" . Utils::ChineseNumerals($v) . '人'),
						default => $this->api->message->structureImage($v, subType: 0)
					});
					array_push($messages, $this->api->message->structureNode(name: $this->nickname, uin: $this->qq, content: $Node));
					$Node = [];
				}
				return $this->api->message->sendGroupForwardMsg($this->group, $messages);
			}
			return $this->api->message->sendMsg(group: $this->group, message: $res->message);
		}
	}
	#[Rule('/^番茄第 ?([0-9零一二三四五六七八九十百千万亿]+)章$/')]
	public function getContent() {
		$match = $this->app['match'];
		$match = Utils::match($match, $this->raw);
		$Number = new Number;
		$chapter = $Number->c2n($match[1]);
		$post = [
			"id" => $this->getId(),
			'chapter' => strval($chapter),
		];
		$curl = new curl;
		$curl->addheaders("content-type", "application/json");
		$curl->post($this->url, json_encode($post, 320));
		// print_r($curl);
		print_r($curl->string());
		if($res = $curl->object()) {
			$messages = [];
			foreach(array_chunk(explode("\n\n", $res->data->items[0]->content), 6) as $text) {
				array_push($messages, $this->api->message->structureNode(name: $this->nickname, uin: $this->qq, content: [$this->api->message->structureText(join("\n\n", $text))]));
			}
			return $this->api->message->sendGroupForwardMsg($this->group, $messages);
		}
	}
	#[Rule('/^番茄搜 ?(.+)$/')]
	public function search() {
		$match = $this->app['match'];
		$match = Utils::match($match, $this->raw);
		$keyword = $match[1];
		$post = [
			"keyword" => $keyword
		];
		$curl = new curl;
		$curl->addheaders("content-type", "application/json");
		$curl->post($this->url, json_encode($post));
		if($res = $curl->object()) {
			if($res->code === 1) {
				$this->api->message->sendMsg(group: $this->group, message: '共搜索到' . Utils::ChineseNumerals(count($res->data?->items)) . '条数据，正在发送请稍等…');
				$this->setS($res->data);
				$messages = [];
				foreach($res->data?->items as $data) {
					print_r($data);
					array_push($messages, $this->api->message->structureNode(name: $this->nickname, uin: $this->qq, content: [
						$this->api->message->structureImage($data->thumb, subType: 0),
						$this->api->message->structureText("小说ID：{$data->id}\n"),
						$this->api->message->structureText("书名：《{$data->title}》\n"),
						$this->api->message->structureText("作者：{$data->author}\n"),
						$this->api->message->structureText("连载至第" . Utils::ChineseNumerals($data->serialCount) . "章\n"),
						$this->api->message->structureText("字数：" . Utils::ChineseNumerals($data->wordCount) . "字\n"),
						$this->api->message->structureText("读者：" . Utils::ChineseNumerals($data->readCount) . "人\n"),
						// $this->api->message->structureText("标签：" . join('，', $data->tags)),
						$this->api->message->structureText("\n\n{$data->abstract}"),
					]));
				}
				return $this->api->message->sendGroupForwardMsg($this->group, $messages);
			}
			return $this->api->message->sendMsg(group: $this->group, message: $res->message);
		}
	}
	#[Rule('/^番茄选 ?([0-9零一二三四五六七八九十百千万亿]+)$/u')]
	public function searchSelect() {
		$match = $this->app['match'];
		$match = Utils::match($match, $this->raw);
		$Number = new Number;
		$n = $Number->c2n($match[1]) - 1;
		
		if($n < 0) $n = 0;
		$data = $this->getS();
		if(isset($data[$n])) {
			$this->raw = "book_id={$data[$n]['id']}";
			$this->app['match'] = '/book_id=([\d]{13,32})/';
			return $this->book_id();
		}
		return $this->api->message->sendMsg(group: $this->group, message: "选择不存在");
	}
	private function getBK() {
		return "{$this->group}.{$this->qq}.book_id";
	}
	private function getSR() {
		return "{$this->group}.{$this->qq}.book_search";
	}
	private function setId($id) {
		return $this->Redis->set($this->getBK(), $id);
	}
	
	private function getId() {
		return $this->Redis->get($this->getBK());
	}
	private function setS($data) {
		return $this->Redis->set($this->getSR(), json_encode($data, 320));
	}
	
	private function getS() {
		return json_decode($this->Redis->get($this->getSR()), true) ?: [];
	}
	protected function initSetGroupReaction() {
		$this->api->message->setGroupReaction($this->group, $this->message_id, $this->reaction);
	}
}