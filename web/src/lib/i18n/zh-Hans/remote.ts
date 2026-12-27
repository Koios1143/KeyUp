import type zh from '../zh-Hant/remote';
import type { Same } from '../index';

export default {
  turn: { now: '轮到你', in: '{n} 秒后换你', singing: '{name} 演唱中' },
  title: '遥控', to_songs: '点歌', start_queue: '开始播放', idle: '暂无播放', idle_hint: '点歌后会在这里显示歌词和控制项。', idle_queue: '待唱列表有 {n} 首歌。',
  ready: '准备中，即将开始', result: '正在显示成绩', next_song: '下一首', no_stage: '舞台尚未打开，歌曲不会播放。请在电视或电脑上打开舞台。', no_lyrics: '这首歌没有歌词', lyrics_failed: '无法加载歌词', lyrics_sign_in: '登录后才会显示歌词，用访客登录也可以', lyrics_open: '显示完整歌词', lyrics: '歌词', follow: '回到当前歌词', lyrics_seek: '从这句开始',
  seek: '播放位置', singing: '演唱', singers: '演唱者', singers_none: '未指定', singers_hint: '点名字即可换人，分数记在对方名下。', singers_add: '再加一位', singers_drop: '移除“{name}”', swap_mics: '对调麦克风', sing: { now: '换我唱', join: '一起唱', whose: '接替谁', yours: '你用麦克风 {n}', phone: '你用自己的手机' }, part: '{part} 部', mix: '混音', fill_in: '自动补原唱', fill_in_hint: '停止演唱时由原唱接上',
  move: '调整“{title}”的顺序，可用上下方向键', moved: '已移到第 {n} 首', by: '{name} 点歌', swipe_delete: '删除',
  react: '反应', react_show: '显示表情按钮', react_show_hint: '把表情送到舞台画面。只影响这台设备。', reaction: { clap: '鼓掌', fire: '超燃', heart: '爱心', laugh: '笑翻', party: '庆祝', cry: '感动' }, more: '更多', lockscreen: '在锁屏显示控制', lockscreen_hint: '通过播放无声音频保持控制，不会播放歌曲。', room: '房间 {code}',
  limit: '你最多可以同时点 {max} 首，唱完一首后可以再点。', limit_personal: '所有者把你的上限设为同时 {max} 首，唱完一首后可以再点。',
  limit_shared: '已达到每人点歌上限。同一网络中未登录的人合并计算，登录后分开计算。',
  reason: { reactions: '演唱的人关闭了这首歌的反应。', viewer: '当前是观看身份，无法控制播放。', disrupt: '切歌、重唱和拖动进度限{who}或正在演唱的人使用。', adjust: '调整别人的歌限{who}使用。', offline: '连接已断开，恢复后即可操作。', },
  off_by_host: '主机已关闭手机遥控', off_hint: '仍然可以浏览歌曲。主机重新打开后，点“重试”即可加入。',
  not_joined: '尚未加入房间', not_joined_hint: '扫描屏幕上的二维码，或输入房号。',
  guard: { title: '防啸叫', hint: '自动：从音箱播出时打开，使用耳机时关闭。', auto: '自动', on: '开', off: '关', active: '检测到啸叫，已自动抑制。如果持续出现，请让麦克风离音箱远一点，或调低音量。' },
  mics: { title: '麦克风音量与效果', mine: '你正在使用', used: '{name} 使用中', free: '没有人使用', take: '我用这支', give: '不用了', gain: '麦克风增益' },
  mic: {
    title: '手机麦克风', open: '用手机当麦克风', what: '声音会传到舞台，用来评分和录音，不会从音箱播出。', enable: '打开麦克风', disable: '关闭麦克风', mute: '静音', unmute: '取消静音', muted: '已静音', mode: '收音方式', always: '持续收音', hold: '按住演唱', holding: '收音中', hold_hint: '按住按钮时才会收音，松开即静音。', level: '音量', device: '麦克风', asking: '请在浏览器的提示中允许使用麦克风。',
    waiting: '正在连接到舞台', reconnecting: '连接不稳，正在重新连接', no_answer: '舞台没有响应。请确认舞台页面已打开，并在同一网络。', on: '麦克风已打开', latency: '延迟 {ms} 毫秒，评分时会扣除。', latency_wait: '正在测量延迟', latency_high: '延迟 {ms} 毫秒，偏高。靠近路由器或改用 5 GHz 可以改善。',
    direct: { connecting: '正在连接到主机', latency: '从手机到主机延迟 {ms} 毫秒，评分时会扣除。', weak: '网络不稳，声音会中断。请靠近路由器，或改用接在主机上的麦克风。', what: '声音会传到主机，用来评分和录音。打开后可以选择是否从音箱播出。', muted: '房主已将你静音，暂时不会收音。', speaker: '从音箱播出', speaker_hint: '手机太靠近音箱会产生啸叫。', howl: '手机靠近音箱时会产生刺耳的啸叫。打开前请先调低麦克风音量，或离音箱远一点。', howl_ok: '从音箱播出', speaker_ms: '声音到主机已延迟 {ms} 毫秒，从音箱听到的会更晚一些。', closed: { unauthorized: '你当前不在这个房间里。请重新加入房间。', audio_device_unavailable: '主机没有使用内置音频，请重新打开麦克风。', too_many_microphones: '主机上的麦克风数量已达到上限。请其他人先关闭手机麦克风。', replaced: '你在另一个设备或标签页打开了麦克风，这里已停止收音。', unsupported: '这个浏览器不支持手机麦克风。请改用最新版 Chrome 或 Safari。', not_local: '手机和主机不在同一局域网，不能当麦克风。请连到主机的 Wi-Fi，再打开主机的局域网网址。', feature_disabled: '主机已停用手机麦克风。', invalid: '连接出错。请重新打开麦克风。' } },
    score_only: '主机设置为只收音评分，不会从音箱播出。',
    no_stage: '舞台尚未打开，无法接收声音。', early: '舞台还没打开。可以先打开麦克风，舞台打开后会自动连接。', early_on: '麦克风已准备好。舞台打开后会自动连接。', stage_gone: '舞台已关闭，手机麦克风也已关闭。', off_by_host: '主机已停用手机麦克风。', native: '主机正在使用内置音频播放，只能使用接在主机上的麦克风。手机可以在遥控页调整麦克风音量和效果。',
    insecure: '需要改用安全连接', insecure_why: '浏览器只允许 HTTPS 网页使用麦克风。点歌和遥控不受影响。', insecure_go: '改用安全连接打开', insecure_step: '主机使用自签名证书时，浏览器会显示“连接不是私密连接”。这是正常情况：点“高级”，再点“继续前往”。只需操作一次。', insecure_none: '主机没有可用的局域网 HTTPS 网址。请所有者到设置的“网络与手机”中打开局域网连接和 HTTPS。', same_net: '手机要和主机连接同一个 Wi-Fi 或局域网。', far: '改用局域网网址', far_why: '当前是通过外部网址打开的，手机麦克风连不上主机。请连到主机的 Wi-Fi，再打开下面的网址。点歌和遥控不受影响。', far_away: '人不在主机旁边时，请改用在线房间。每个人用自己的设备播放和收音，评分不受网络延迟影响。', far_go: '前往在线房间',
    error: { insecure: '浏览器只允许 HTTPS 网页使用麦克风。', denied: '没有麦克风权限。请在浏览器的网站设置中允许使用麦克风，然后刷新页面。', missing: '找不到麦克风。请连接麦克风后再试。', busy: '麦克风正被其他程序使用。请关闭该程序后再试。', unsupported: '这个浏览器不支持麦克风。请改用最新版 Chrome 或 Safari。' },
  },
} satisfies Same<typeof zh>;
