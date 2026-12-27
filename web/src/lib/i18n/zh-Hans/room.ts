import type zh from '../zh-Hant/room';
import type { Same } from '../index';

export default {
  title: '房间', gone: '找不到房号 {code}，可能已更换，或房间已关闭。', code: '房号', scan: '扫描二维码加入', copy: '复制链接', copied: '已复制链接', copy_failed: '无法复制。请长按网址手动复制。', share: '分享', share_text: '加入房间 {name}，房号 {code}', link_local_only: '这个网址只能在这台电脑上打开。请所有者到设置中打开局域网连接。',
  members: '房间成员', members_count: '{n} 人', you: '你', host: '房主', away: '已离线', kind: { stage: '舞台', remote: '遥控', singer: '演唱', viewer: '观看' }, latency: '延迟 {ms} 毫秒', latency_none: '尚未测量', quality: { unknown: '连接中', good: '连接良好', fair: '连接一般', poor: '连接不佳' }, relay: '通过中继', mic_on: '麦克风已开', mic_off: '麦克风已关', ask_mute: '将 {name} 静音', ask_unmute: '请 {name} 打开麦克风', undo_mute: '取消 {name} 的静音', undone_mute: '已取消 {name} 的静音', asked_mute: '已将 {name} 静音', asked_unmute: '已发送请求', asked: '房主请你打开麦克风', muted_by_host: '房主已将你静音。可以自行取消静音。',
  remove: '将 {name} 移出房间', remove_ask: '要将 {name} 移出房间吗？', remove_hint: '对方会立即离开，5 分钟内无法再加入。', remove_go: '移出房间', removed: '已将 {name} 移出房间', removed_title: '你已离开房间', closed_title: '房间已关闭', to_local: '回到本机房间',
  renew: '更换房号', renew_ask: '要更换房号吗？', renew_hint: '房间里的人不受影响；其他人需要使用新的房号或二维码。', renewed: '新的房号是 {code}',
  close: '关闭房间', close_ask: '要关闭“{name}”吗？', close_hint: '所有人都会离开，待唱列表会被删除，无法恢复。', close_about: '结束聚会后可以关闭房间，所有人都会离开。', closed_done: '房间已关闭，已回到本机房间。',
  mode: '演唱模式', mode_host_only: '由房主选择演唱模式。', modes: { local: '本机', together: '一起唱', turns: '轮流', split: '接力', chain: '合唱' },
  together_hint: '大家在等待室按准备，都好了就开始。', enter_lobby: '进入等待室',
  modes_more: '其他玩法',
  mode_hint: { together: '每个人在自己的设备上同时唱同一首歌，比分数。唱的人听不到彼此，旁观的人听得到大家。', turns: '每次一人演唱，其他人听到的歌声和伴奏是对齐的。', split: '点歌时默认接力，每首歌都可以改。每个人唱不同的句子，各自播放伴奏，听到彼此的声音会稍晚。', chain: '按顺序叠加歌声。后面的人能听到前面所有人，前面的人听不到后面的人。' }, local_sound: '这个房间的声音只从{name}播放，加入的人用来点歌和遥控。不在同一地点的人要一起唱，请使用线上房间。',
  order: '合唱顺序', order_hint: '延迟较低、节奏稳定的人适合排在前面。', order_lead: '领唱', order_delay: '晚 {ms} 毫秒', order_pos: '第 {n} 位', move: '调整 {name} 的顺序，可用上下方向键', order_host_only: '你可以调整自己的顺序。', order_wait: '这首歌结束后，可以调整自己的顺序。', order_host: '由房主安排顺序。', no_singers: '还没有人加入通话。',
  call: '通话', call_hint: '加入后可以和其他成员聊天。演唱时只会听到歌手的声音。', join_call: '加入通话', leave_call: '离开通话', call_full: '通话最多 6 人，当前已满。', open_stage: '打开舞台', stage_hint: '每个人都要在自己的设备上打开舞台，才会听到伴奏。', needs_https: '通话需要 HTTPS 连接。', sound_blocked: '浏览器暂停了声音', sound_enable: '打开声音', connecting: '连接中', reconnecting: '正在重连', no_one: '当前没有其他人在通话中。',
  check: '设备检查', mic: '麦克风', mic_default: '系统默认', output: '音箱或耳机', output_test: '播放测试音', record: '录音 3 秒并播放', recording: '录音中', playing: '播放中', mic_quiet: '没有收到声音。请确认麦克风没有静音，且设备选择正确。', mic_ok: '收音正常', mic_loud: '音量过大，可能爆音。请降低麦克风音量。', speakers: '使用音箱播放', speakers_hint: '打开回声消除，避免对方听到自己的声音。使用耳机时请关闭，音质较好。', volume: '其他人的音量', headphones: '建议使用有线耳机。蓝牙耳机会增加 100 毫秒以上的延迟。', mute: '静音', unmute: '取消静音', heard: '你的声音约 {ms} 毫秒后传到对方。', my_delay: '你的伴奏当前晚 {ms} 毫秒，用来对齐前面的歌声。',
  advanced: '高级连接设置', quality_label: '通话音质', quality_std: '标准 128 kbps', quality_max: '最高 510 kbps', stun: 'STUN 服务器', stun_hint: '用来获取公网地址。默认使用 Cloudflare 的公开服务器，声音不会经过它。', turn: 'TURN 服务器', turn_hint: '直接连接失败时的中继。例如 turn:example.com:3478', turn_user: 'TURN 账号', turn_pass: 'TURN 密码', ice_bad: '格式不正确。应为 {kind}:主机名:端口', ice_saved: '已保存，下次连接时生效。', ice_scope: '设置只保存在这台设备上。主机设置了连接服务器时，以主机为准。', ice_managed: '连接服务器由主机统一设置。',
  create: '创建在线房间', create_hint: '让不在同一地点的人一起唱。', create_name: '房间名称', create_default: '{name}的房间', create_go: '创建房间', create_need_account: '登录后才能创建房间。', nav_single: '邀请', enter: '加入其他房间', enter_code: '房号', enter_go: '加入', leave: '离开房间', leave_hint: '离开后回到本机房间。', leave_local_hint: '这台设备会停止控制这个房间。之后可以重新加入。', rejoin: '重新加入', full: '房间已满。',
  away_room: { playing: '{name}正在播放', back: '回到那个房间', paused: '主机原本在播的歌已暂停' },
  sound: {
    title: '声音要从哪里出来？', host: '{name}的音箱', host_h: '和那边的人一起听，这台设备不会有声音。', here: '这台设备', here_h: '开一个在线房间，音乐从这里播放。', opening: '正在准备',
    sign_in_h: '需要先登录，登录后会接着开始。', off_h: '{name}没开在线房间，只能从那边播放。', keep: '关闭这个标签页前，会按这次的选择。', slow: '没有连上新的房间，请再试一次。', line: '声音在 {name} 播放', go: '在这台设备唱',
  },
  join: { title: '加入{name}', enter: '加入房间', here: '{n} 人在房间里', empty: '当前没有其他人', as: '以 {name} 加入', other: '使用其他名称', name: '显示名称（选填）', name_hint: '房间里的人会看到这个名称，之后可以在“我的”中修改。', go: '加入', joining: '加入中', joined: '已加入“{name}”', sign_in: '登录账号', no_guests: '这个房间不允许访客加入。请先登录。', wrong: '找不到房号 {code}', wrong_hint: '房号可能有误或已更换，或房间已关闭。请重新扫描屏幕上的二维码，或输入新的房号。', failed: '无法加入房间', now: '正在播放' },
} satisfies Same<typeof zh>;
