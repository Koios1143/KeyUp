import type zh from '../zh-Hant/common';
import type { Same } from '../index';

export default {
  /** 组合文字时用的标点。 */
  sep: { and: '、', comma: '，', colon: '：', stop: '。', open: '（', close: '）' },
  nav: '主菜单', songs: '歌曲', import: '导入', room: '房间', settings: '设置', queue: '待唱列表', stage: '舞台', remote: '遥控', me: '我的',
  host: '主机', host_playing: '主机正在播歌，播完才能试听', stage_soon: '{n} 秒后回到舞台', stay: '留在这里', open_stage: '打开舞台', sign_in: '登录', sign_out: '退出登录', cancel: '取消', confirm: '确定', save: '保存', close: '关闭', back: '返回', delete: '删除', edit: '编辑', retry: '重试', more: '更多', loading: '加载中', on: '开', off: '关',
  play: '播放', pause: '暂停', restart: '重唱', skip: '切歌', skip_rest: { intro: '跳过前奏', interlude: '跳过间奏', outro: '跳过尾奏' }, key: '音调', key_original: '原调', rate: '速度', mix: '混音', instrumental: '伴奏', lead: '原唱', backing: '和声', mic: '麦克风',
  now_playing: '正在播放', nothing_playing: '暂无播放', up_next: '下一首', getting: '正在下载 {size}，完成前导入的歌曲会排队等待。', getting_done: '下载完成，可以开始导入歌曲。', getting_failed: '有 {n} 项未下载完成。', getting_label: '下载进度', scanning: '杀毒软件可能正在检查刚下载的文件，完成后会自动继续。', getting_open: '查看下载内容', offline: '与服务器的连接已断开，正在重新连接', not_sent: '连接已断开，这次操作没有发送。', sent_later: '连接已断开，恢复后会加入“{title}”。', page_failed: '这个页面没有加载完成', page_failed_hint: '请检查网络连接后重试。', cannot_connect: '无法连接到服务器', cannot_connect_hint: '请确认主机已开机，且设备在同一网络。',
  not_found: '找不到这个页面', go_songs: '前往歌曲', songs_count: '{n} 首',
  lang: { unknown: '未知', zh: '普通话', yue: '粤语', nan: '闽南语', ja: '日语', en: '英语', ko: '韩语', other: '其他' },
} satisfies Same<typeof zh>;
