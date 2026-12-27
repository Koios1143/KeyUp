import type zh from '../zh-Hant/songs';
import type { Same } from '../index';

export default {
  web: { ph: '歌名或歌手，曲库没有的也能找到', title: '网络上的歌', tag: '在线', note: '点歌后在后台准备，可以唱时自动加入待唱列表，唱完删除。', note_keep: '点歌后在后台准备，可以唱时自动加入待唱列表，唱完留在曲库。', getting: '准备中 {n}%', adding: '添加中 {n}%', keep: '添加到曲库', keep_now: '留在曲库', open: '在 {p} 打开', searching: '正在 YouTube 与 Bilibili 搜索', failed: '无法搜索 {p}，到导入页查看', failed_h: '目前无法搜索 {p}。', none: '曲库和网络上都没有找到“{q}”' },
  search: '搜索歌曲', search_ph: '歌名、歌手或首字母', search_hint: '输入歌名或歌手', clear: '清除搜索', add: '点歌', away: '存放在曲库电脑，点歌后会先下载到本机。', fetching: '正在下载“{title}”，完成后自动加入待唱列表', sing: '开始演唱', add_next: '插播', queued: '已点“{title}”，第 {n} 首', queued_now: '“{title}”即将开始', queued_next: '“{title}”已排到下一首', favorite: '加入收藏', unfavorite: '取消收藏', details: '歌曲信息', edit: '编辑歌词与音高',
  sort: { label: '排序', recent: '最近演唱', added: '最近加入', title: '歌名', artist: '歌手', played: '演唱次数', difficulty: '难度' },
  all_langs: '全部语言', lang: '语言', filter_label: '筛选', random: '随机选歌',
  filter: { all: '全部', favorites: '收藏', unsung: '未唱过', review: '待检查' },
  difficulty: '难度', bpm: 'BPM', duration: '长度', range: '音域', your_range: '你的音域', key_fit: '建议音调 {key}', key_ok: '原调适合你', key_used: '建议的音调', key_unknown: '唱过几首歌后会建议音调',
  best: '个人最佳', plays: '演唱 {n} 次', never: '尚未演唱', leaderboard: '排行', no_scores: '还没有成绩', not_ready: '处理中', simple: '简易模式，只有音乐、视频与歌词，不评分', no_melody: '没有音高谱，不评分', needs_review: '歌词待检查',
  empty: '曲库没有歌曲', empty_hint: '粘贴 YouTube 或 Bilibili 的链接，或选择电脑里的音乐文件。', first: '导入第一首歌', no_match: '曲库里没有找到“{q}”', search_online: '在线搜索', import_link: '导入这个链接', import_now: '导入', load_failed: '无法加载曲库',
  keys: { move: '选歌', add: '点歌', next: '插播', search: '搜索' }, preview_on: '试听开', preview_off: '试听关', recent_added: '最近加入', fits_you: '适合你的音域', singer: '演唱者',
  listen: { title: '歌词与试听', play: '播放试听', pause: '暂停试听', busy: '有人在唱歌，按播放才会出声', mic: '麦克风开着，试听的声音会被收进去。先关闭麦克风' },
  no_artist: '未填歌手', preview_volume: '试听音量', fresh: '新', in_queue: '待唱第 {n} 首', now: '播放中', more_songs: '导入更多歌曲', estimated: '估计', sung: '唱过 {n} 次', sung_more: '唱过 {n} 次以上', unsung_you: '你还没唱过这首歌', best_here: '个人最佳，也是这里的最高分', top: '保持最高分', someone: '已删除的用户',
  group: { today: '今天', yesterday: '昨天', week: '7 天内', month: '30 天内', older: '更早', never: '尚未演唱', level: '难度 {n}', no_level: '没有难度' }, reason: { range: '音域宽', leaps: '音程跨度大', speed: '咬字快', runs: '转音多', long_notes: '长音多' },
  side: { title: '麦克风与手机', mic: '麦克风', phone: '手机麦克风', join: '加入房间', test: '试音', test_stop: '停止试音', devices: '更换设备' },
  pick: { start: '选择多首歌曲', n: '已选 {n} 首', none: '点歌曲即可选中', export: '导出', add: '加入歌单', end: '结束选择', toggle: '选择' },
} satisfies Same<typeof zh>;
