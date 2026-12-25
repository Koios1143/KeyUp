import type zh from '../zh-Hant/setup';
import type { Same } from '../index';

export default {
  title: '初始设置', step: '第 {n} 步，共 {total} 步', next: '下一步', skip: '跳过', finish: '完成设置', back: '上一步', more: '下方还有内容',
  code: { title: '输入设置码', hint: '你正在从其他设备设置。设置码显示在主机的屏幕或控制台。', label: '设置码', wrong: '设置码不正确。', many: '尝试次数过多，请稍后再试。', go: '继续', other: '从其他设备设置', other_hint: '在手机上打开 {url}，输入设置码 {code}。' },
  scenario: {
    title: '这台主机要怎么用？', hint: '这会决定默认值，之后都能修改。', needs: '需要',
    console: { l: '主机接电视', h: '在客厅或包厢使用，大家用手机点歌。', n: '电视、音箱、麦克风' }, personal: { l: '个人使用', h: '在这台电脑前唱歌和练习，手机和其他设备无法连接。', n: '耳机或音箱、麦克风（可选）' }, server: { l: '架设服务器', h: '主机不接屏幕，大家用自己的设备连接演唱。', n: '长期开机的电脑或 NAS' },
  },
  split: {
    title: '任务怎么分配？', hint: '一台电脑就能完成所有任务。有其他电脑时，可以把歌曲的存放和处理分开，之后都能修改。',
    one: { l: '全部在本机', h: '歌曲存放在本机，新歌也由本机处理。' }, split: { l: '和其他电脑分工', h: '分别选择歌曲放在哪台电脑、新歌由哪台处理。' },
    here: '本机', other: '另一台', library: '曲库电脑', songs: '存放歌曲', work: '处理新歌', open: '协助其他电脑',
    songs_here: '歌曲存放在本机硬盘。', songs_other: '这里会列出那台电脑的歌，下载后断开连接也能唱。本机添加的歌会存到那台电脑。',
    work_here: '用本机的显卡或处理器分离人声、核对歌词和分析音高。', work_library: '把新歌交给曲库电脑。曲库电脑也可以再转交给其他电脑。', work_other: '把新歌交给指定的电脑，完成后送回本机。',
    weak: '本机没有合适的显卡，处理一首歌的时间会比较长。如果家里有装了 NVIDIA 显卡的电脑，建议交给那台处理。', where: '在那台电脑的“设置 → 多机分工”中查看。', later: '现在没有可以留空，之后到设置的“多机分工”中连接。',
  },
  owner: { title: '创建所有者账号', hint: '所有者可以修改设置和管理用户。', name: '名称', name_default: '所有者', pin: 'PIN（选填）', pin_need: 'PIN', pin_personal: '6 位以上的数字。之后可以在设置中添加。', pin_shared: '6 位以上的数字。没有 PIN 时，所有者只能在这台主机上登录。', pin_remote: '6 位以上的数字。从其他设备设置时必须填写。', again: '刷新后 PIN 已清除，如需使用请重新输入。' },
  model: { title: '选择处理歌曲的方式', hint: '导入歌曲时用来分离人声、核对歌词和分析旋律。', detecting: '正在检测硬件', langs: '演唱语言', langs_hint: '只下载所选语言需要的模型。', when: '下载时间', now: '设置完成后下载（约 {size}）', now_hint: '下一步会列出全部项目，确认后才下载。', plan_failed: '无法获取下载列表。可以重试，或之后再到设置中下载。', later: '稍后再下载', later_hint: '导入歌曲之前，到设置的“模型”中下载。', nospace: '剩余空间只有 {free}，不够下载 {need}。请选择较小的处理方式，或稍后再下载。', failed: '无法检测硬件，请自行选择。', gpu: '{name}，{gb} GB', nogpu: '没有独立显卡', title_away: '下载播放工具', hint_away: '新歌由另一台电脑处理，本机不需要模型。', away: '仍需要播放和搜索用的工具。', simple: '只用简易模式', simple_h: '不分离人声、不评分，只播放音乐、视频和歌词。不下载模型。', ram: '内存 {n} GB', disk: '剩余空间 {n} GB' },
  audio: { title: '声音与麦克风', hint: '选择麦克风的接法和声音设备，之后可以在设置的“音频”中修改。', output: '输出设备', mic: '麦克风', no_mic: '不使用麦克风' },
  done: { title: '设置完成', hint: '用手机扫描二维码，就能点歌和遥控。', hint_local: '现在可以导入歌曲或选歌。', hint_first: '曲库还没有歌曲，可以导入第一首歌。', hint_songs: '曲库已有 {n} 首歌，现在就能点歌。', pair_failed: '无法连接另一台电脑，可能是配对码已过期或网络不通。请重新连接：', import: '导入歌曲', songs: '前往歌曲', open: '其他电脑要使用本机时，在这里生成配对码：', url: '或在浏览器输入' },
  busy: '正在保存设置', partial: '部分设置未生效，请到“设置”中检查。', taken: '这台主机已经完成设置', taken_hint: '请用所有者账号登录。', failed: '无法完成设置',
} satisfies Same<typeof zh>;
