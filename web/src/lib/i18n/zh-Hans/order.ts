import type zh from '../zh-Hant/order';
import type { Same } from '../index';

export default {
  title: '点歌', link_failed: '读不到这个链接。{why}', search_failed: '搜索不到 {p}，点这里再找一次', search_again: '再找一次', library: '曲库', web: '网络', web_note: '第一次点需要准备约 2 分钟',
  nth: '第 {n} 首', nth_label: '“{title}”排在第 {n} 首，查看', playing: '播放中',
  placed: '已排在第 {n} 首', placed_next: '已排到下一首',
  soon: '约 {n} 分钟后可以唱，还没准备好就轮到时，会先唱后面的歌。', later: '准备好就可以唱，还没准备好就轮到时，会先唱后面的歌。', kept: '唱完会留在曲库。',
  keep: '唱完留在曲库', keep_h: '下次点就不用再准备', to_next: '排到下一首', cast: '选演唱者',
  
  status: { failed: '无法准备这首歌', ready: '可以唱', checked: '歌词已核对', checking: '正在听歌曲核对歌词', preparing: '准备中', mins: '约 {n} 分钟', unsure: '歌词不确定，请选一份', no_lyrics: '没有歌词', hidden: '不显示歌词' },
  count: '{n} / {m} 首', left: '你还可以点 {n} 首', left_none: '你点的歌已达上限，唱完一首才能再点', full: '待唱列表已满',
  lyrics: {
    title: '选歌词', heard: '听过歌声后的比对结果', unheard: '还没有听过歌声，先按歌曲长度排序', match: '相符 {n}%', current: '当前使用', same: '长度相同', longer: '长 {n} 秒', shorter: '短 {n} 秒',
    sync: { word: '逐字', line: '逐句', none: '没有时间' }, use: '用这份', preview: '预览', preview_close: '收起', choose: '选择', transcribe: '按歌声听写', transcribe_h: '找不到正确歌词时使用', hide: '不显示歌词', hide_h: '视频本身有字幕时使用', show: '显示歌词',
    paste: '自己粘贴', paste_h: '纯文本或 LRC', paste_do: '粘贴', paste_ph: '粘贴完整歌词', more: '找其他歌词', more_ph: '歌名或歌手', searching: '正在搜索歌词', found_none: '没有找到其他歌词',
    applied: '已换成“{name}”的歌词', pasted: '已换成你粘贴的歌词', hidden: '已改为不显示歌词', shown: '已恢复显示歌词', working: '正在换上“{name}”的歌词　{n}%', working_own: '正在换上歌词　{n}%', working_h: '完成后自动换上，现在可以关闭。', failed: '无法换上这份歌词。{why}',
    edited: '这份歌词手动修改过，换另一份会取代修改的内容。', undo: '撤销上一次更换', undone: '已撤销', full: '修改歌名、语言或搜索其他歌词', no_access: '这首歌的歌词由成员更换。', load_failed: '无法读取歌词',
  },
  list: { title: '选择歌曲', limit: '一次最多加入 {n} 首，由所有者设置。', limit_left: '你还可以点 {n} 首。', in_library: '已在曲库', picked: '已选 {n} / {m}', picked_free: '已选 {n} 首', add: '加入待唱', reading: '正在读取歌单', reading_link: '正在读取链接', none: '这个链接没有可以点的歌', added: '已加入 {n} 首', from_list: '这个视频属于播放列表', open_list: '选择列表中的歌曲', dup: '已在待唱列表' },
} satisfies Same<typeof zh>;
