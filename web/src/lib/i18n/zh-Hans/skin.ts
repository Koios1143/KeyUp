import type { Same } from '..';
import type zh from '../zh-Hant/skin';
export default {
  title: 'Skin', import: '导入 skin', create: '用当前外观创建', new_name: '我的 skin', builtin: '内置', by: '{name} 制作', no_author: '没有写作者', version: '版本 {v}',
  parts: { ranks: '评级图', judges: '判定图', stage_backgrounds: '舞台背景', list_background: '歌曲列表背景', lyric_font: '歌词字体', sounds: '音效', colors: '配色', song_row: '歌曲列', lyrics: '歌词', pitch: '音高线', css: 'CSS' },
  all: '全部', some: '{n} 张，其余内置', pictures: '{n} 张', fonts: '{n} 个', sounds_n: '{n} 个', colors_n: '{n} 色', shape: '圆角与玻璃', style: '{n} 项设置', own: '用我自己的', has: '这个 skin 改了这些', nothing: '这个 skin 还没有内容。点“编辑”加入图片、颜色或 CSS。',
  edit: '编辑', export: '导出', remove: '删除', done: '完成',
  apply_to: '应用到', host: '这台的舞台', host_hint: '所有人在这台主机上看到的样子', account: '只有我的账号', device: '只有这台设备', rest: '关掉的项目会用你自己的设置', builtin_rest: '使用你自己的外观设置',
  used_host: '这台的舞台', used_me: '你的账号',
  applied_host: '这台的舞台已改用“{name}”。', applied_me: '你的画面已改用“{name}”。', host_plain: '这台的舞台已改回内置外观。', me_plain: '你的画面已改回自己的外观设置。', me_host: '你的画面跟随这台的舞台。',
  drop: '松开后导入', importing: '正在导入“{name}”', imported: '已导入“{name}”。', created: '已创建“{name}”。', load_failed: '读不到 skin 列表。', empty: '导入别人做好的 .kuskin 文件，或用当前外观创建一个。', empty_member: '所有者导入 skin 后会出现在这里。',
  bad_type: '“{name}”不是 .kuskin 文件。', bad_size: '“{name}”超过 100 MB。', in_file: '有问题的文件：{file}', failed: '无法导入“{name}”。{why}',
  delete_q: '要删除“{name}”吗？', delete_h: '文件会从这台主机移除，正在使用它的画面会改回原来的外观。此操作无法撤销。', deleted: '已删除“{name}”。',
  preview: '预览', preview_song: '示例歌曲', preview_artist: '示例歌手', preview_line: '今天也一起唱歌吧', preview_next: '下一句从这里开始',
  off_tab: '这个标签页已关掉 skin。', on_tab: '已打开 skin。', open: '选择 skin', locked: '这一项由 skin 决定。', note: '当前的 skin“{name}”决定了：{parts}。这里的设置在关掉那些项目后才看得出来。', use_own: '改用我自己的', using_own: '已改用你自己的设置。',
  escape: '画面看不清楚时，按 Ctrl + F9 可以关掉 skin，再按一次打开。手机可以在网址后面加上 ?skin=off。', escape_off: '这个标签页关掉了 skin，选好的 skin 不会显示。', turn_on: '打开',
  volume: '音效音量', volume_off: '关闭',
  ed: {
    title: '编辑 skin', name: '名称', author: '作者', version: '版本', about: '名称与作者', info_hint: '导出的文件里会写上这些。',
    add: '加入', replace: '更换', take_out: '移除“{name}”', play: '试听“{name}”', auto: '修改会自动保存。', saving: '正在保存', saved: '已保存',
    ranks_hint: 'PNG 或 WebP，背景透明，高度 256 px 以上。没有放的评级会用内置的文字。', judges_hint: 'PNG 或 WebP，背景透明。宽度大约是高度的三倍时最合适。', stage_hint: '在准备、成绩与没有视频的歌曲显示。JPEG、PNG 或 WebP。', list_hint: '取代歌曲列表后面的封面。', font_hint: 'WOFF2、TTF 或 OTF。字体里没有的字会用内置的黑体。请确认字体的授权允许分享。', images_hint: '给 style.css 使用的图片与字体。', sounds_hint: 'FLAC、WAV、MP3、M4A 或 Ogg，最长 10 秒。唱歌时不会播放。',
    back_n: '背景 {n}', images: 'CSS 用的文件', copy: '复制文件名', copied: '已复制 {name}',
    sound: { select: '选歌', confirm: '点歌', countdown: '开始前倒数', start: '进入准备画面', result: '成绩出来', rank_up: '刷新纪录' },
    theme: '颜色与样式', theme_hint: '打开的项目由 skin 决定，没打开的用每个人自己的设置。', colors: '五个主题色', radius: '圆角', glass: '玻璃的不透明度', blur: '玻璃的模糊', font: '内置的歌词字体', row: '歌曲列的样式', layout: '歌词排版', scale: '歌词大小', outline: '描边粗细', outline_color: '描边颜色', unsung: '还没唱的字', idle: '还没唱的不透明度', sung: '唱过的字', shadow: '字的阴影', line: '音高线的样式', note: '音符颜色', note_width: '音符粗细', trail: '歌声颜色', trail_width: '歌声粗细', glow: '唱对时的光', perfect: 'PERFECT 的颜色', great: 'GREAT 的颜色', good: 'GOOD 的颜色',
    css: 'style.css', css_hint: '元素用 data-skin 指定，例如 [data-skin="song-title"]。只能使用这个 skin 里的文件，不能连到外部。设置页、登录页与对话框不会应用。', css_ok: '没有问题，已保存。', css_bad: '有 {n} 处不能使用，还没保存。', css_line: '第 {n} 行', template: '下载模板',
    rule: { unbalanced: '括号、引号或注释没有结束', at_rule: '不支持 {x}', function: '不支持 {x}', url: '只能使用 skin 里的文件，例如 url(images/a.png)', missing: '这个 skin 没有 {x}', font_name: '字体名称要以 skin- 开头', reserved: '{x} 是对话框与通知用的，不能更改', too_large: 'style.css 最多 512 KB' },
  },
} satisfies Same<typeof zh>;
