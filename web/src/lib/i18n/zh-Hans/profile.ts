import type zh from '../zh-Hant/profile';
import type { Same } from '../index';

export default {
  pending: { title: '等待所有者批准', text: '现在就能点歌和演唱，权限和访客相同。批准后会自动开放其他功能，无需重新登录。', done: '账号已批准', created: '账号已创建，正在等待所有者批准。现在就能点歌和演唱。', tag: '等待批准' },
  safety: { failed: '有人输错了 PIN', failed_text: '你的账号被输错 PIN {n} 次，最近一次是{t}。如果不是你或你认识的人，请更改 PIN。', weak: '所有者的 PIN 太短', weak_text: '其他设备可以连接这台主机，PIN 至少要 6 位数字。', seen: '知道了', view: '查看' },
  title: '个人页', lv: 'Lv', guest: '访客', level: '等级 {n}', xp: '再 {n} XP 升级', load_failed: '无法加载数据', not_found: '找不到这位用户', private: '这位用户没有公开成绩',
  pattern: { plain: '斜面', waves: '声纹', grooves: '唱片', notes: '音高谱', beams: '舞台灯', tiles: '瓷砖', scales: '青海波', facets: '折面', discs: '叠圆' },
  layout: { banner: '横版', portrait: '竖版', compact: '精简' },
  badge: {
    first_song: { name: '首次演唱', desc: '完成第一首歌' }, songs_10: { name: '累计 10 首', desc: '累计演唱 10 首歌' }, songs_50: { name: '累计 50 首', desc: '累计演唱 50 首歌' }, songs_200: { name: '累计 200 首', desc: '累计演唱 200 首歌' }, songs_1000: { name: '累计 1000 首', desc: '累计演唱 1000 首歌' },
    unique_25: { name: '曲目 25', desc: '演唱过 25 首不同的歌' }, unique_100: { name: '曲目 100', desc: '演唱过 100 首不同的歌' }, hours_10: { name: '演唱 10 小时', desc: '累计演唱时间达 10 小时' }, hours_50: { name: '演唱 50 小时', desc: '累计演唱时间达 50 小时' },
    score_90: { name: '90 分', desc: '任一歌曲得分达 90' }, score_95: { name: '95 分', desc: '任一歌曲得分达 95' }, score_98: { name: '最高评级', desc: '任一歌曲获得 SSS+ 评级' }, pitch_95: { name: '音准 95', desc: '单曲音准达 95' }, stability_95: { name: '稳定性 95', desc: '单曲稳定性达 95' }, expression_90: { name: '强弱 90', desc: '单曲强弱达 90' }, rhythm_95: { name: '节奏 95', desc: '单曲节奏达 95' }, all_85: { name: '六项 85', desc: '同一首歌的六个评分项目都达 85' },
    no_miss: { name: '全句命中', desc: '完整唱完一首歌且没有任何 MISS' }, combo_50: { name: '连续 50 句', desc: '单曲连续 50 句没有 MISS' }, vibrato_20: { name: '颤音 20 次', desc: '单曲检测到 20 次颤音' }, hard_85: { name: '困难评分 85', desc: '以困难评分标准获得 85 分' }, level_8: { name: '高难度歌曲', desc: '在难度 8 以上的歌获得 80 分' },
    languages_3: { name: '三种语言', desc: '演唱过三种语言的歌' }, languages_5: { name: '五种语言', desc: '演唱过五种语言的歌' }, range_24: { name: '两个八度', desc: '演唱音域达两个八度' }, duet_1: { name: '首次合唱', desc: '与其他人合唱一首歌' }, duet_20: { name: '合唱 20 首', desc: '累计与其他人合唱 20 首歌' },
    streak_7: { name: '连续 7 天', desc: '连续 7 天都有演唱' }, streak_30: { name: '连续 30 天', desc: '连续 30 天都有演唱' }, day_20: { name: '单日 20 首', desc: '同一天演唱 20 首歌' }, repeat_10: { name: '反复练习', desc: '同一首歌演唱 10 次' }, improve_10: { name: '进步 10 分', desc: '同一首歌的得分比第一次高 10 分' }, import_10: { name: '导入 10 首', desc: '导入 10 首歌到曲库' },
  },
  crop: { title: '调整图片', hint: '拖动可移动，滚轮或双指缩放', zoom: '缩放', left: '向左转 90 度', right: '向右转 90 度', use: '使用这张图片', bad: '无法读取这张图片。请使用 JPG、PNG 或 WebP 文件。' },
  login: {
    title: '选择用户', create: '创建账号', guest: '以访客身份使用', back: '返回', has_pin: '需要 PIN', empty: '这台主机还没有账号', load_failed: '无法加载用户', scroll: '用户',
    pin_title: '输入 PIN', pin_wrong: 'PIN 不正确', pin_clear: '删除一个数字', pin_ok: '登录', pin_count: '已输入 {n} 位', pin_text: 'PIN', pin_letters: '使用普通键盘', pin_digits: '使用数字键盘', locked: '尝试次数过多，请稍后再试。', host_only: '这个账号没有设置 PIN，只能在主机上登录。',
    name: '名称', name_hint: '最多 24 个字', name_need: '请输入名称', name_taken: '这个名称已经有人使用', color: '颜色', custom: '自定颜色', optional: '头像与 PIN（选填）', avatar: '选择头像', avatar_change: '更换头像', avatar_remove: '移除头像', pin: 'PIN', pin_hint: '{n} 位以上的数字。从其他设备登录时需要输入。', pin_bad: 'PIN 是 {n} 位以上的数字', code: '房号', code_hint: '从外部网络加入时需要。房号显示在舞台上。', code_bad: '房号不正确', submit: '创建', part_failed: '账号已创建，但头像或颜色没有保存成功。请到个人页再试一次。', disabled: '这台主机不允许创建账号，请联系所有者。', outside: '通过外部网络不能创建账号。请连接主机所在的网络后再创建，或请所有者协助。',
    create_off: '主机已关闭创建账号的功能',
    guest_name: '访客名称（选填）', guest_hint: '访客可以点歌、演唱和评分。超过 24 小时未使用，成绩和收藏就会被删除。', convert_title: '转为账号', convert_hint: '这次的成绩、收藏和徽章都会保留。', convert_submit: '转为账号',
  },
  page: {
    badge_got: '获得徽章：{names}', badge_many: '获得 {n} 个徽章', badge_open: '查看',
    songs: '演唱 {n} 首', unique: '{n} 首不同的歌', hours: '{n} 小时', minutes: '{n} 分钟', streak: '连续 {n} 天', average: '平均 {n} 分', favorite: '喜欢的歌曲', edit: '编辑名片', settings: '演唱设置', need_login: '请先登录', need_login_hint: '登录后可以查看成绩、徽章和名片。',
    recent: '最近演唱', best: '最佳成绩', artists: '常唱歌手', range: '音域', ability: '评分项目', weekly: '每周演唱', badges: '徽章', favorites: '收藏', more: '显示更多', less: '收起', all: '显示全部 {n} 个',
    empty: '还没有演唱记录', empty_hint: '唱完第一首歌后，这里会显示成绩、音域和徽章。', no_score: '未评分', no_favorites: '还没有收藏的歌曲。在歌曲页点爱心即可收藏。', song_gone: '歌曲已删除', times: '{n} 次',
    range_ok: '舒适音域 {a}–{b}', range_full: '最低 {a}，最高 {b}', range_semi: '{n} 个半音', range_none: '唱满约 20 秒后会估算音域。', range_key: '点歌时会根据舒适音域建议音调。', range_alt: '琴键图：舒适音域 {a} 到 {b}，全部音域 {c} 到 {d}',
    avg: '平均', last: '最近 {n} 首', weight: '占 {n}%', gain: '加权后失分最多的是{name}，提高这一项对总分影响最大。', week_of: '{d} 起的一周', week_this: '本周', week_total: '近 12 周共 {n} 首', col_week: '周', col_count: '首数',
    earned: '已获得 {n} / {all}', next: '进行中', earned_at: '{d} 获得', guest_title: '访客数据只会暂时保留', guest_text: '成绩、收藏、徽章和名片超过 24 小时未使用就会被删除。转为账号后会全部保留，也能在其他设备上登录。', guest_do: '转为账号',
  },
  part: { pitch: '音准', stability: '稳定性', expression: '强弱', rhythm: '节奏', long_tone: '长音', technique: '技巧' },
  edit: {
    title: '编辑名片', name: '名称', bio: '自我介绍', bio_hint: '最多 300 个字', color: '颜色', pattern: '图案', pattern_off: '使用横幅图片时不会显示图案。', layout: '版式', title_badge: '称号', no_title: '不显示', badges: '展示徽章', badges_hint: '最多 3 个', badges_none: '获得徽章后可以在这里选择。', song: '喜欢的歌曲', song_find: '搜索曲库', song_clear: '移除',
    avatar: '更换头像', avatar_off: '移除头像', banner: '更换横幅', banner_off: '移除横幅', save: '保存', saved: '名片已更新', image_saved: '图片已更新', name_taken: '这个名称已经有人使用',
  },
  singer: {
    stage_back: '自动回到舞台', stage_back_hint: '这台电脑点歌后，或 30 秒没有操作且待唱清单有歌时，回到舞台。只影响这台设备。',
    confirm_add: '点歌前先确认', confirm_add_hint: '避免误点。关闭后，点击就会直接点歌或插播。',
    fx: '应用我的麦克风效果', fx_hint: '登录后轮到你唱时自动应用。关闭时使用麦克风原来的设置。', fx_mine: '我的效果', fx_edit: '调整', fx_title: '我的麦克风效果', fx_custom: '自定', fx_where: '更改会自动保存。音准修正和变声需要在主机输出人声时才有效。',
    guide: '原唱引导音量', guide_hint: '演唱时原唱的音量。设为 0 就听不到原唱。', fill_in: '自动补原唱', fill_in_hint: '停止演唱时由原唱接上。', record: '保存录音', record_hint: '每次演唱的歌声保存在主机上，只有你、合唱者和主机所有者能听。共用麦克风时，所有人都打开此项才会录音。', record_off: '所有者已关闭录音功能。', record_off_mine: '这台主机的录音功能已关闭。', record_open: '去设置打开', public: '公开成绩', public_hint: '同一台主机的人可以看到你的成绩、音域和徽章，成绩会计入排行。',
    sign_out_failed: '退出登录失败，你仍处于登录状态。请确认能连接主机后再试一次。',
    pin: 'PIN', pin_set: '设置 PIN', pin_change: '更改 PIN', pin_on: '已设置。从其他设备登录时需要输入。', pin_off: '未设置。任何人都能在这台主机上选择你的账号。', pin_new: '新的 PIN', pin_again: '再输入一次', pin_differ: '两次输入的 PIN 不同', pin_note: '更改后，其他设备需要重新登录。', pin_remove: '移除 PIN', pin_saved: 'PIN 已更新', pin_removed: 'PIN 已移除', pin_owner: '开放局域网连接时，所有者必须设置 PIN。', appearance: '外观设置', appearance_hint: '主题颜色、文字大小、歌词与音高样式', switch: '切换用户', host_hint: '使用场景、音频、模型、网络与用户',
  },
  result: {
    title: '演唱成绩', total: '总分', gone: '找不到这条成绩', private: '这位用户没有公开成绩', no_score: '这次没有评分', no_score_hint: '这首歌没有音高谱，或演唱时关闭了评分。', simple_hint: '这首歌只有音乐、视频和歌词，不提供评分。', song_gone: '这首歌已经从曲库删除。', best: '个人最佳', bonus: '技巧加分 {n}', combo: '最长连续 {n} 句', coverage: '唱了 {n}%', partial: '没有唱完整首，不计入排行。', difficulty: { easy: '简单', normal: '普通', hard: '困难' }, scoring: '{d}评分', rate: '速度 {n}×', with: '合唱：{names}', singer_gone: '已删除的用户',
    again: '再唱一次', share: '分享', ranking: '排行', play: '播放录音', pause: '暂停录音', play_line: '播放这一句', practice: '练习这一句', record_failed: '无法播放录音',
    remove: '删除成绩', remove_ask: '删除“{title}”的这条成绩？', remove_hint: '分数、经验值和录音会一起删除，无法恢复。', removed: '已删除成绩', record_remove: '删除录音', record_ask: '删除这次的录音？', record_remove_hint: '成绩会保留，录音删除后无法恢复。和别人共用麦克风时，对方的录音也会一起删除。', record_removed: '已删除录音',
    breakdown: '评分项目', explain: { pitch: '每个音和目标音的差距', stability: '长音是否平稳，不含颤音', expression: '音量变化是否接近原唱', rhythm: '每个音是否准时开始', long_tone: '长音是否唱满时长', technique: '颤音、滑音、转音等技巧' },
    map: '音高', map_hint: '拖动可移动，点击一句查看详情', map_label: '整首歌的音高图，左右方向键移动', target: '目标音', voice: '你的歌声', voice_of: '{name}的歌声', off: '偏离超过 1 个半音', zoom: '缩放', prev: '上一句', next: '下一句', no_chart: '这首歌没有音高谱', no_trace: '没有保存音高数据', octave: '已换算到与目标相同的八度',
    lines: '逐句成绩', all: '全部', weak: '需加强', no_weak: '没有需要加强的句子', cents_high: '平均偏高 {n} 音分', cents_low: '平均偏低 {n} 音分', cents_ok: '音准误差 {n} 音分内', late: '晚 {n} 毫秒', early: '早 {n} 毫秒', on_time: '准时', line_n: '第 {n} 句',
    judge: { perfect: 'PERFECT', great: 'GREAT', good: 'GOOD', miss: 'MISS' },
    tip: { accurate: '音准和节奏都准确', flat: '音偏低，再往上唱一点', sharp: '音偏高，往下收一点', late_start: '进得太晚，提前换气', early_start: '进得太早，等到字亮起再唱', slow_slide: '换音太慢，直接唱到目标音', dropped_tail: '尾音往下掉或提前结束', unstable: '音不稳定，放慢速度练习', short_note: '音没有唱满时长', too_quiet: '音量太小，靠近麦克风', not_sung: '没有唱' }, tip_said: '跟上了节奏', tip_said_short: '有些字没有念到', said: '念白：只看节奏，不比音准',
    techniques: '技巧', no_techniques: '没有检测到技巧', technique: { vibrato: '颤音', scoop: '滑音', fall: '下滑', kobushi: '转音', hold: '长音' }, technique_go: '看下一处',
    compare: '历次成绩', first: '第一次唱这首歌。之后的成绩会显示在这里供比较。', attempt: '第 {n} 次', now: '这次', before: '上一次', best_col: '最佳', change: '与上一次差距', chart_label: '历次总分', open: '查看',
    share_title: '分享成绩', wide: '横版', tall: '竖版', download: '下载图片', send: '分享', making: '正在生成图片', share_failed: '无法生成图片，请重试。', file: '{title} 演唱成绩',
  },
  ranking: {
    title: '排行', all: '全部', month: '本月', you: '你', simple: '这首歌不提供评分', simple_hint: '只有音乐、视频和歌词的歌曲没有成绩和排行。', empty: '这首歌还没有成绩', empty_month: '本月还没有成绩', empty_hint: '唱完整首歌就会计入排行。', mine: '你的排名', mine_n: '第 {n} 名', mine_gap: '距离第 {n} 名 {gap} 分', mine_top: '当前第一名', not_yet: '你还没有这首歌的成绩', count: '{n} 人', best_note: '每人取最高分。不公开成绩的人不会显示。', month_failed: '无法加载本月成绩',
  },
} satisfies Same<typeof zh>;
