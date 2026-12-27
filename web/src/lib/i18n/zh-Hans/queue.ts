import type zh from '../zh-Hant/queue';
import type { Same } from '../index';

export default {
  which: { title: '这是哪首歌？', hint: '不回答也会照常处理，可以唱时自动加入待唱列表。', own: '都不是，自己输入', no_artist: '没有读到歌手', artist_h: '不确定可以留空', done: '歌名已设为“{title}”' },
  ask: { add: '点这首歌？', next: '插播这首歌？', always: '以后直接点歌，不再询问' },
  cast: { title: '谁来唱', max: '最多 {n} 人。', same: '和上次相同：{names}', mode: '怎么唱', together: '一起唱', relay: '接力', together_hint: '每个人都唱整首。', duet_hint: '按歌曲原本的声部演唱。', relay_hint: '每个人唱不同的句子，分别计分。', order: '分句方式', orders: { line: '每句换人', section: '每段换人', random: '随机', custom: '自己选' }, assign: '分配句子', assign_hint: '点选句子，再点要唱的人。', give: '已选 {n} 句，点要唱的人。', no_lyrics: '这首歌没有歌词，不能接力。', locked: '开始演唱后不能重新分配句子，可以换人唱同一部分。', will_record: '接力会录音，开唱前可以关闭。' },
  reactions: { label: '显示大家的反应', hint: '演唱时，舞台会出现别人用手机发送的表情。' },
  record: { label: '录音', now: '录音中', only: '只录 {name}', on: '这次会录音。不想被录音的人，按一下自己的名字。', nobody: '还没有人同意录音。要录的人，按一下自己的名字。', on_one: '这次会录音，唱完可以重听或导出视频。', off: '开启后，唱完可以重听或导出视频。', host_off: '主机关闭了录音，要由拥有者开启。', host_off_owner: '主机关闭了录音。在这里开启会一并开启主机的设置。', only_self: '要由{name}本人改回录音。', not_yours: '不能更改{name}的录音。', name_yes: '{name}：录音', name_no: '{name}：不录音' },
  tabs: '列表内容', waiting: '待唱', history: '记录', empty: '待唱列表没有歌曲', empty_hint: '点歌后会依次排在这里。', to_songs: '选歌', no_history: '还没有演唱记录', no_history_hint: '唱完或切掉的歌会显示在这里，可以再次点歌。',
  total: '{n} 首，约 {t}', ends: '预计 {t} 结束', hour_min: '{h} 小时 {m} 分', min: '{m} 分钟', now: '正在播放', ready: '准备中', left: '剩余 {t}', paused: '已暂停', at: '约 {t}', at_label: '预计 {t} 开始',
  undo: '撤销', shuffle: '打乱', save_as: '存为歌单', lock: '暂停点歌', unlock: '恢复点歌', clear: '清空', clear_q: '清空待唱列表的 {n} 首歌？', clear_h: '清空后仍可撤销。', locked: '已暂停点歌', locked_member: '访客暂时不能点歌，成员不受影响。', locked_owner: '当前只有所有者可以点歌。', locked_guest: '房主已暂停点歌，请稍后再试。',
  open_item: '设置“{title}”', settings: '这首歌的设置', requested: '{name} 点歌', play_now: '立即播放', play_next: '移到下一首', remove: '删除', removed: '已删除“{title}”', is_next: '已经是下一首',
  singers: '演唱者', guest_add: '加入访客', guest_name: '访客名称', guest_rename: '更改{name}的名称', guest_full: '访客人数已达到上限，请从列表中选择现有访客。', share_mic: '共用一支麦克风', share_mic_relay: '共用同一支麦克风时开启。按句子分别计分，录音是同一份。', share_mic_hint: '轮流使用同一支麦克风时打开。所有人得到同一个分数。', share_mic_host: '主机设置为所有人共用一支麦克风。', more: '更多', scoring: '评分', scoring_hint: '关闭后不显示音高和分数，也不计入成绩。', no_melody: '这首歌没有音高谱，不能评分。', scoring_off: '主机已关闭评分。', simple: '简易模式的歌没有音高谱，不能评分。', rate_tag: '速度 {n}%', key_tag: '音调 {k}', no_score_tag: '不评分',
  open_n: '待唱列表，{n} 首', processing: '处理中', processing_n: '处理中 {n}%', joining: '完成后自动加入待唱列表', wait_gpu: '等待显卡', wait_queue: '排队中', wait_model: '模型下载中', wait_choice: '缺少模型，等待选择', wait_host: '连不上处理新歌的电脑，等待恢复', wait_library: '连不上曲库电脑，等待恢复', fetching_n: '下载中 {n}%',
  again: '再次点歌', skipped: '已切歌', sung_at: '{t} 演唱',
  save_name: '歌单名称', save_name_queue: '{d} 待唱列表', save_name_history: '{d} 演唱记录', saving: '保存中', saved: '已存为歌单“{name}”', open_list: '打开歌单', save_failed: '无法保存歌单，请再试一次。',
  reason: { viewer: '当前是观看身份，只能查看列表。', offline: '连接已断开，恢复后即可操作。', item: '调整别人点的歌限{who}使用。', remove: '删除别人点的歌限{who}使用。', insert: '插播限{who}使用。', skip: '有人正在演唱，切歌限{who}使用。', reorder: '调整顺序限{who}使用。', clear: '清空列表限{who}使用。', lock: '暂停点歌限{who}使用。', save: '登录后才能存为歌单。' },
} satisfies Same<typeof zh>;
