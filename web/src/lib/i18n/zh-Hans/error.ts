import type zh from '../zh-Hant/error';
import type { Same } from '../index';

export default {
  not_found: '找不到这个项目，可能已被删除。', invalid_input: '输入的内容不正确，请检查后再试。', unauthorized: '请先登录。', forbidden: '你没有权限执行此操作。', conflict: '数据已被其他人更新，请刷新。', rate_limited: '操作太频繁，请稍后再试。', offline: '连接失败，请检查网络。',
  source_unavailable: '视频无法访问，可能已下架或设为私密。', source_needs_login: '这个视频需要登录。请在设置中导入该网站的 Cookies。', source_geo_blocked: '这个视频在当前地区无法观看。', source_tool_outdated: '下载工具需要更新。请在设置中更新后再试。', unsupported_format: '不支持这个文件格式。',
  disk_full: '存储空间不足。请腾出空间后再试。', gpu_out_of_memory: '显存不足。请关闭其他使用显卡的程序，或改用较小的模型。', model_missing: '尚未下载需要的模型。请在设置中下载。', model_failed: '模型处理失败。请重试，或查看日志。', worker_unavailable: '模型服务没有响应，正在重新启动。', lyrics_not_found: '找不到歌词。可以手动粘贴。',
  audio_device_unavailable: '无法使用音频设备。请检查连接，或选择其他设备。', feature_disabled: '这项功能已停用。可以在设置中开启。', file_held: '下载的文件被其他程序占用，通常是杀毒软件正在检查。请稍后再试，已下载的文件会保留。', cancelled: '已取消。', internal: '发生意外错误。请重试。',
  queue_duplicate: '这首歌已在待唱列表中。', queue_limit: '你点的歌已达到上限。唱完一首后可以再点。', queue_full: '待唱列表已满。', queue_locked: '点歌已暂停。', song_not_ready: '这首歌还在处理，完成后就能点。', room_full: '房间人数已满。',
  room_limit: '你创建的在线房间已达到上限。请先关闭用不到的房间。', removed_from_room: '房主已将你移出房间，5 分钟内无法再加入。', room_closed: '房主已关闭这个房间。',
  file_too_large: '文件太大。请选择较小的文件。', song_too_long: '这首歌超过长度上限。', background_limit: '轮播背景最多 200 个文件。请先删除用不到的。',
  room_code_required: '从外部网络加入需要正确的房号。房号显示在舞台上。', approval_pending: '账号正在等待所有者批准。批准前可以用访客的权限点歌和演唱。', pin_too_short: '允许其他设备连接时，所有者的 PIN 至少要 6 位数字。', too_many_connections: '这个设备或网络的连接数过多。请关闭其他标签页后再试。', tools_missing: '需要先下载搜索和视频工具。', upload_quota: '你上传的文件已达到上限。等导入完成后再试。',
  skin_invalid: '这个 skin 文件读不出来，可能已损坏或缺少内容。', skin_newer: '这个 skin 是用较新版本的 KeyUp 制作的。请先更新 KeyUp。', skin_css: 'style.css 里有不能使用的写法。', skin_limit: 'Skin 或文件的数量已达上限。请先删除用不到的。', skin_sound: '无法使用这个音效。请用 FLAC、WAV、MP3、M4A 或 Ogg，最长 10 秒。',
} satisfies Same<typeof zh>;
