<?php
namespace App\Plugins;
use Utils\Utils;
use Utils\CoroutineCurl as curl;
use App\BaseApp;
use Controller\Attr\Rule;
use Utils\Logger;
use Utils\Env;
use Utils\Cache;

/**
 * @name draw
 * @description 抽奖 没什么好说的
 * @author 作者
 * @lastUpdate 2025-09-14
 * @cover 图标
 * @version 1.0
 */

class Draw extends BaseApp {
	public string $key;
	public int $drawLike = 3;
	const time = 5; //冷却时间，单位秒
	
	#[Rule('/^1$/', permission: 8)]
	public function test() {
		$message = $this->api->message;
		// $message->groupPokr($this->group, $this->qq);
		$message->sendLike($this->qq, 20);
		return $this->JayMusic();

	}
	
	#[Rule('/^\/?抽奖$/', name: '抽奖       (每日三次机会)')]
	public function Main() {
		$drawtime = cache::get('drawtime', 0);
		$date = date('Ymd');
		$this->key = "{$this->group}_{$this->qq}_draw";
		$message = $this->api->message;
		$keys = $this->get($this->key);
		if($drawtime && time() - $drawtime < self::time) return $message->sendMsg(group: $this->group, message: '冷却中！请在' . (self::time - (time() - $drawtime))  . '秒后抽奖');
		if(isset($keys[0]) && $keys[0] == $date) {
			if($keys[1] < 1) return $message->sendMsg(group: $this->group, message: '今天的抽奖次数已经用光了');
			$this->drawLike = intval($keys[1] - 1);
		} else {
			$this->drawLike = intval($this->drawLike - 1);
		}
		$this->set($this->key, [
			$date,
			intval($this->drawLike),
		]);
		cache::set('drawtime', time());
		return match(mt_rand(1, 20)) {
			1 => $this->QQRedPaper(),
			2 => $this->space(),
			6 => $this->JayMusic(),
			default => $this->forbidden()
		};
	}
	#[Rule('/^\/?(超级)?抽罚$/', name: '抽罚       (给 M 准备的)')]
	public function fb() {
		$match = Utils::match($this->app['match'], $this->raw);
		return $this->Forbidden(isset($match[1]) && $match[1]);
	}
	
	#[Rule('/^超级抽奖$/', name: '超级抽奖       (每日三次机会合而为一，中奖概率翻三倍)')]
	public function Main2() {
		$drawtime = cache::get('drawtime', 0);
		$date = date('Ymd');
		$this->key = "{$this->group}_{$this->qq}_draw";
		$message = $this->api->message;
		$keys = $this->get($this->key);
		if($drawtime && time() - $drawtime < self::time) return $message->sendMsg(group: $this->group, message: '冷却中！请在' . (self::time - (time() - $drawtime))  . '秒后抽奖');
		if(isset($keys[0]) && $keys[0] == $date) {
			if($keys[1] < 1) return $message->sendMsg(group: $this->group, message: '今天的抽奖次数已经用光了');
			if($keys[1] < 3) return $message->sendMsg(group: $this->group, message: "今天的抽奖次数不够3次了\n当前剩余次数{$keys[1]}");
			$this->drawLike = intval($keys[1] - 3);
		} else {
			$this->drawLike = intval($this->drawLike - 3);
		}
		$this->set($this->key, [
			$date,
			intval($this->drawLike),
		]);
		cache::set('drawtime', time());
		return match(mt_rand(1, 25)) {
			1, 16, 8 => $this->QQRedPaper(),
			2 => $this->space(),
			6, 20 => $this->JayMusic(),
			default => $this->forbidden()
		};
	}
	/**
	 * @desc QQ红包奖励
	 */
	private function QQRedPaper() {
		$message = $this->api->message;
		$rand = mt_rand(1, 10);
		$message->sendMsg(group: $this->group, message: "抽到红包奖励，奖励红包" . ($rand / 100) . '元');
		$cq = $this->api->cqHttp;
		$Cookie = Utils::Cookie2json($cq->getCookies('mqq.tenpay.com')->data->cookies);
		if(!isset($Cookie['uin'])) $Cookie['uin'] = $this->input->self_id;
		// print_r($Cookie);
		// var_dump($cq->getCookies('qun.qq.com'));
		$curl = new curl;
		$post = json_encode([
			'uin' => str_replace('o', '', $Cookie['uin']),
			'p_skey' => $Cookie['p_skey'],
			'password' => '200202',
			'group' => $this->group,
			'grab' => $this->qq,
			'format' => 4,
			'mount' => $rand,
			// 'num' => 3,
			'title' => '抽奖红包',
			// 'recv' => 1,
		], 320);
		$curl->addheaders("content-type", "application/json");
		$curl->post('https://oiapi.net/api/QQRedPaper', $post);
		// print_r($post);
		print_r($curl->string());
		if($res = $curl->Object()) {
			if($res->code != 1) {
				$message->sendMsg(group: $this->group, message: $res->message);
			}
		} else {
			$message->sendMsg(group: $this->group, message: $curl->error);
		}
	}
	/**
	 * @desc 禁言奖励
	 */
	private function Forbidden(bool $super = false) {
		$message = $this->api->message;
		if($this->sender->role == 'admin') {
			return $message->sendMsg(group: $this->group, message: "抽到禁言奖励，但是你是管理。所以约等于没有奖。");
		} else if($this->sender->role == 'owner') {
			return $message->sendMsg(group: $this->group, message: "抽到禁言奖励，但是你是群主。所以约等于没有奖。");
		} else {
			$rand = $super ? mt_rand(1, 2592000) : mt_rand(10, 120);
			$message->sendMsg(group: $this->group, message: "抽到禁言奖励，奖励禁言{$rand}秒");
			$groupSetup = $this->api->groupSetup;
			$groupSetup->setGroupBan($this->group, $this->qq, $rand);
		}
	}
	/**
	 * @desc 落空奖励
	 */
	private function Space() {
		$message = $this->api->message;
		$message->sendMsg(group: $this->group, message: '没抽到任何东西！');
		// $this->set($this->get($this->key));
	}
	/**
	 * @desc 周董音乐奖励
	 */
	private function JayMusic() {
		$message = $this->api->message;
		$message->sendMsg(group: $this->group, message: '奖励你一首周董的高质量音乐');
		$url = 'http://oiapi.net/api/Kuwo';
		$curl = new curl;
		$post = json_encode([
			'msg' => '周杰伦',
			'limit' => 40,
			'e' => 'oiapi',
			// 'key' => 'oiapi-4bfc05c3-67c7-f303-15e6-039fbb4d156f',
			'br' => 1,
			'n' => mt_rand(1, 20),
		], 320);
		$curl->addheaders('content-type', 'application/json');
		// $message->sendMsg(group: $this->group, message: print_r($post, true));
		if($res = $curl->post($url, $post)->Object()) {
			// print_r($res);
			if($res->code == 1) {
				$ark = 'http://oiapi.net/api/QQMusicJSONArk';
				$postArk = json_encode([
					'url' => $res->data->url,
					'jump' => "https://www.kuwo.cn/play_detail/{$res->data->id}", //$res->data->music,
					'song' => $res->data->song,
					'singer' => $res->data->singer,
					'cover' => $res->data->picture,
					'format' => 'kuwo',
				], 320);
				if($result = $curl->post($ark, $postArk)->Object()) {
					if($result->code != 1) return $message->sendMsg(group: $this->group, message: '这首歌没了，你成功的抽到了空气');
					return $message->sendMsg(group: $this->group, message: $message->structureJSON(json_encode($result->data, 320)));
				}
			} else {
				return $message->sendMsg(group: $this->group, message: $res->message);
			}
		} else {
			return $message->sendMsg(group: $this->group, message: '这首歌没了，你成功的抽到了空气3');
		}
	}
	public function Get(string|null|bool $key) {
		$Redis = $this->Redis();
		return ($Redis->exists($key) ? json_decode($Redis->get($key), true) : []);
	}
	public function Set($key, array $val) {
		$Redis = $this->Redis();
		return $Redis->set($key, Utils::json($val));
	}
	public function Redis() {
		$Redis = $this->api->Redis;
		$Redis->select(Env::get('Redis.select'));
		return $Redis;
	}
	#[Rule('/^\/?(抽签|运势)$/', name: '抽签')]
	public function Yun() {
		$message = $this->api->message;
		$message->sendMsg(group: $this->group, message: $message->structureImage('http://oiapi.net/api/Yun/?let=' . $this->qq));
	}
	protected function initSetGroupReaction() {
		$this->api->message->setGroupReaction($this->group, $this->message_id, $this->reaction);
	}
}