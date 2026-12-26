import type zh from '../zh-Hant/take';
import type { Same } from '../index';
export default {
  open: '导出视频', title: '导出视频', preview: '视频预览', play: '播放', pause: '暂停', seek: '播放位置', loading: '加载声音 {n}%', load_failed: '无法加载声音', listen: '听录音', no_music: '无法载入伴奏，目前只能播放歌声。', private: '这次演唱有录音，只有演唱者和主机所有者能听。请改用演唱时的账号登录。', voice_only: '只能播放歌声，不能导出视频。', away: '这首歌的文件已经从这台移除，目前只能播放歌声。重新下载后可以播放伴奏和导出视频。', fetch: '重新下载歌曲', fetching: '正在下载歌曲', fetch_failed: '无法下载歌曲，请确认存放歌曲库的电脑能连上。',
  picture: '画面', shape: '形状', square: '方形', wide: '横屏', tall: '竖屏', card: '歌手卡片', lane: '音高线', score: '分数', end: '结尾成绩', advanced: '高级', res: '分辨率', fps: '帧率',
  size: '歌词大小', small: '小', medium: '中', large: '大', place: '歌词位置', bottom: '下方', middle: '中间', side: '并排', roman: '罗马拼音', both: '有假名的汉字也标拼音',
  back: '背景', back_auto: '自动', back_blur: '模糊', back_own: '自己的图片', back_hint: '图片只存在这个浏览器，不会上传。', dim: '压暗', back_change: '更换图片', back_remove: '移除', back_bad: '无法读取这个文件。请选择 JPEG、PNG 或 WebP 图片。', back_big: '这张图片太大，请先缩小再选。', back_unkept: '浏览器无法保存这张图片，关闭标签页后要重新选择。',
  sound: '声音', instrumental: '伴奏', backing: '和声', lead: '原唱', fill: '没有录音的句子用原唱补上', singers: '歌手', volume: '{name} 的音量', mute: '静音 {name}', unmute: '取消 {name} 的静音', delay: '时间', delay_of: '{name} 的时间', align: '自动对齐', aligning: '正在对齐', align_done: '已对齐伴奏', align_none: '没有找到明显的时间差，保持不变', align_failed: '无法自动对齐', align_maybe: '可能差 {ms}，套用后先听听看', align_use: '套用', delay_hint: '歌声比伴奏慢时调成负值。', effect: '效果', effect_of: '{name} 的效果', same: '和演唱时相同', fx_off: '无效果', reset: '重置',
  next: '下一位', together: '一起唱', average: '接力平均',
  kind: '要导出什么', song: '整首歌', clip: '片段', only: '只有声音', only_hint: 'M4A 或 FLAC', format: '格式',
  range: '导出范围', from: '开始', to: '结束', length: '长度', move: '移动整段', chorus: '副歌', seconds: '{n} 秒', whole: '整首', fade: '首尾淡入淡出',
  still: '封面图片', still_hint: '使用预览当前的画面，大小和视频相同。', still_save: '保存图片', still_failed: '无法保存图片',
  exports: '导出进度', queued: '排队中', more: '还有 {n} 个在排队', paused: '有人在唱歌，先暂停', dismiss: '收起',
  make: '导出 {f}', checking: '正在检查这台设备', mixing: '正在混音', drawing: '正在制作视频 {n}%', finishing: '正在完成文件', left_min: '约剩 {n} 分钟', left_sec: '约剩 {n} 秒', keep: '可以关闭这个画面继续点歌，但不要关闭标签页。', cancel: '取消', stop_ask: '停止导出？', stop_hint: '已经完成的部分不会保留。', stop: '停止导出', go_on: '继续导出',
  done: '视频完成', done_info: '{len}，{size} MB', no_video: '这台设备无法解码歌曲的视频，背景改用封面。', save: '下载', share: '分享', share_failed: '无法分享，请改用下载。',
  fail: { insecure: '浏览器只在安全连接下提供视频编码功能。请在运行 KeyUp 的电脑上打开这个成绩，或改用 https 网址。', browser: '这个浏览器不能制作视频。请更新浏览器，或改用电脑上的 Chrome、Edge。', h264: '这台设备不能编码这个大小的 H.264 视频。请在高级设置里选择 720p，或改用其他设备。', sound: '收到的声音文件无法使用，请再试一次。', space: '存储空间不足，请清理空间后再试一次。', encode: '编码途中发生错误。请再试一次，或在高级设置里选择 720p。' }, failed: '视频没有完成', audio_ok: '仍然可以导出声音。',
  rights: '歌曲与视频通常受著作权保护，公开上传可能会被屏蔽或静音。',
} satisfies Same<typeof zh>;
