/** 歌曲信息页与编辑器。 */
import type zh from '../zh-Hant/editor';
import type { Same } from '../index';

export default {
  title: '编辑', timeline: '时间轴', timeline_help: '用鼠标或触控笔拖动字和音符。键盘：逗号和句号切换字，方向键微调，Shift 加问号查看全部快捷键。', minimap: '整首歌的位置', panel: '编辑项目', position: '当前位置',
  tab: { lyrics: '歌词', conflicts: '冲突', conflicts_n: '冲突 {n}', offset: '时间差' },
  need_login: '登录后才能编辑', need_login_hint: '访客不能修改歌词和音高。', load_failed: '无法加载谱面', missing: '这首歌还没有歌词', missing_hint: '可以搜索、粘贴歌词，或让模型听写。完成后会自动对齐。', missing_simple: '可以搜索或粘贴歌词。',
  untimed: { title: '这份歌词没有时间', text: '演唱时会显示为可滚动的文字。如果要让歌词跟随音乐变色，可以边听边打拍；没有打到的部分会先平均分配。' },
  saving: '保存中', saved: '已保存', unsaved: '未保存', undo: '撤销：{what}', redo: '重做：{what}', undo_none: '没有可撤销的操作', redo_none: '没有可重做的操作', discard: '放弃', draft_restored: '已恢复上次未保存的更改', draft_kept: '更改已保留在这台设备上，尚未保存', draft_full: '浏览器空间不足，无法自动保留更改。请尽快保存。',
  tool: { select: '选择（V）', draw: '画音符（B）' }, snap: { label: '吸附', off: '不吸附', edge: '字与音符', edge_simple: '字', '1': '1 拍', '2': '1/2 拍', '4': '1/4 拍', '8': '1/8 拍' }, ripple: '后面的字一起移动（R）', with_notes: '移动句子时音符一起移动', zoom_in: '放大', zoom_out: '缩小',
  loop: '循环播放所选范围（L）', guide: '播放时一起演奏音符', hum: '只演奏音符，不播放音乐（P）', hum_stop: '停止演奏（P）', hum_these: '演奏', hum_end: '停止', source_label: '播放音轨', stem: { original: '原曲', lead: '主唱', instrumental: '伴奏', backing: '和声' }, no_audio: '无法播放音轨。请确认文件存在。',
  part: { label: '声部', a: 'A', b: 'B', c: 'C', d: 'D', e: 'E', f: 'F', g: 'G', h: 'H', all: '合唱' }, background: '和声', spoken: '念白', spoken_hint: '念白或说唱的句子。演唱时不显示音高，只看有没有跟上节奏。', lane_bg: '{part} 和',
  section: { intro: '前奏', verse: '主歌', pre_chorus: '导歌', chorus: '副歌', bridge: '桥段', solo: '间奏', outro: '尾奏', other: '其他' },
  line_text: '歌词', translation: '翻译', play_line: '播放这句', merge_next: '与下一句合并', delete_line: '删除这句', add_line: '加入一句', add_line_at: '从 {time} 开始', add_line_after: '加在所选句子后面', add_line_last: '加在最后', add: '加入', no_room: '这里的空位不够。请缩短歌词，或先移动前后的句子。', no_lines: '当前没有歌词。可以加入一句，或在“歌词不对”中粘贴整首。', tag: { conflict: '冲突', check: '时间不太确定' }, vague: { text: '听听看，字有没有对上歌声？', ok: '没问题' },
  word: '字', ruby: '注音', roman: '罗马音', split: '拆分', merge: '合并', split_line: '从这里分句', n_words: '已选 {n} 个字', n_notes: '已选 {n} 个音符', on_word: '对应“{word}”', no_word: '没有对应的字', snap_f0: '贴合原唱', fix_octave: '修正八度', assign: '对应到字', align_notes: '对齐音符', spread: '平均分配', pick_hint: '点击字或音符，在这里编辑。', pick_hint_simple: '点击字或句子，在这里编辑。', odd: '{n} 个音符可能差了八度', odd_show: '查看', odd_fix: '全部修正',
  tap: { start: '打拍对齐', hit: '唱到划线字时按下', hint: '长音按住，唱完再松开。', back: '退回一个字', latency: '延迟补偿', finish: '完成' },
  conflict: { none: '歌词和模型听到的内容一致，没有需要处理的地方。', left: '还有 {n} 处待确认', done: '全部确认完毕', prev: '上一处', next: '下一处', play: '播放这一段', gone: '这一句已被删除', choose: '选择正确的歌词', source: '歌词', heard: '模型听到', sure: '把握高', maybe: '把握中等', unsure: '把握低', empty: '没有内容', all_source: '其余 {n} 处都采用歌词', all_heard: '都采用模型听到的', used_source: '采用歌词', used_heard: '采用模型', todo: '待确认' },
  source: { paste_hint: '支持纯文本、LRC、逐字 LRC、TTML、ASS、SRT。', format: '格式：{name}', too_big: '歌词超过 512 KB。请确认是歌词文件。', longer: '比这首歌长 {n} 秒', shorter: '比这首歌短 {n} 秒', percent_simple: '正在更换歌词 {n}%', percent: '正在重新对齐 {n}%', gpu: '等待显卡空出', done: '已换成新的歌词' },
  origin: { none: '来源未知', lrclib: 'LRCLIB', amll: 'AMLL', netease: '网易云音乐', qq: 'QQ 音乐', kugou: '酷狗音乐', embedded: '文件内嵌', user: '手动输入', model: '模型识别' },
  sync: { word: '逐字时间', line: '逐句时间', none: '没有时间' }, format: { plain: '纯文本', lrc: 'LRC', elrc: '逐字 LRC', ttml: 'TTML', ass: 'ASS 字幕', srt: 'SRT 字幕', yrc: '逐字歌词', ultrastar: 'UltraStar' },
  offset: { label: '整体偏移', hint: '歌词整首偏早或偏晚时，在这里调整。边播放边调，直到字和歌声对上。', later: '歌词延后 {n} 秒', earlier: '歌词提前 {n} 秒', zero: '没有偏移', minus: '提前 {n} 秒', plus: '延后 {n} 秒', reset: '重置为 0' },
  leave: { title: '有尚未保存的更改', text: '可以先保留在这台设备上，下次打开时继续。', save: '保存并离开', keep: '保留并离开', discard: '放弃更改' }, clash: { title: '这首歌已被其他人更新', text: '你开始编辑之后，有人保存了新的版本。覆盖会替换对方的内容；改用对方的版本后，仍可用“撤销”找回你的内容。', diff: '不同处：{lines} 句歌词、{notes} 个音符', mine: '用我的内容覆盖', theirs: '改用对方的版本' }, stale: { title: '找到未保存的更改', text: '这台设备保留了 {time} 的更改，但歌曲在那之后已更新。', use: '使用我的更改', drop: '放弃' },
  op: { text: '修改歌词', spoken: '切换念白', reading: '修改注音', translation: '修改翻译', part: '更改声部', time: '调整时间', move_line: '移动句子', merge_line: '合并句子', split_line: '分句', delete_line: '删除句子', add_line: '加入句子', delete_word: '删除字', split: '拆分', merge: '合并', add_note: '加入音符', move_note: '移动音符', resize: '调整音符长度', pitch: '调整音高', delete_note: '删除音符', snap_f0: '贴合原唱', octave: '修正八度', assign: '对应到字', offset: '整体偏移', tap: '打拍对齐', confirm: '确认时间', conflict: '处理冲突', conflict_all: '处理全部冲突', restore: '恢复未保存的更改', discard: '放弃更改', theirs: '改用对方的版本', source: '更换歌词' },
  keys: { title: '快捷键', wheel: '滚轮', drag: '拖动', group: { play: '播放', select: '选择与微调', edit: '歌词', note: '音符', view: '视图', file: '文件' }, play: '播放／暂停', play_selection: '播放所选范围', loop: '循环所选范围', rate: '放慢／加快', follow: '视图跟随播放移动', next: '上一个／下一个字或音符', updown: '上下移半音；未选音符时换句', nudge: '移动 10 毫秒', nudge_big: '移动 50 毫秒', octave_step: '音符上下移八度', set_edge: '将播放位置设为开头／结尾', edit: '编辑文字', split: '拆分', merge: '合并', split_line: '从这个字分句', delete: '删除', tap: '打拍对齐', ripple: '切换后面的字一起移动', play_notes: '演奏选中的音符', tools: '选择工具／画音符', snap_f0: '贴合原唱音高', octave: '修正八度', assign: '对应到字', zoom: '放大／缩小', fit: '显示整个所选范围', zoom_wheel: '以指针为中心缩放', pitch_wheel: '上下滚动音高', no_snap: '暂时不吸附', undo: '撤销', redo: '重做', save: '保存', select_all: '全选音符', help: '打开这份说明' },
  legend: { title: '图例', curve: '原唱的音高', unsure: '模型把握低，建议检查', free: '没有对应到字的音符', conflict: '歌词冲突' },
  /** 曲库里的歌歌词不对。 */
  wrong: {
    title: '歌词不对', add: '加上歌词', lead: '整首歌词、歌名或语言不对时：', report: '反馈歌词不对', listed: '已列入待检查', reported: '已反馈“{title}”，会列在“待检查”', reported_where: '已反馈，可在手机或电脑的歌曲菜单中修改',
    hint: '改好后点“应用”。处理完成之前，仍然可以用原来的歌词演唱。', check: '这首歌列在“待检查”。没有问题时，直接点“正确”。', lose: '这首歌的歌词、对齐或音高手动修改过，应用后会被替换。之后可以点“撤销”找回。',
    apply: '应用', applied: '已应用“{title}”', model_hint: '应用后，会用模型听到的内容当作歌词。', working: '正在处理 {n}%', models: '需要先决定是否下载模型', after_song: '已完成，这首歌唱完后会换成新的歌词', meanwhile: '可以离开这个页面，处理会继续。完成之前，仍然可以用原来的歌词演唱。',
    done: '“{title}”已换成新的内容', failed: '{why}原来的歌词没有改动。', newer: '这首歌刚被其他人修改过，已加载最新的内容。请再确认一次。', to_song: '回到歌曲',
    undo: '撤销', can_undo: '回到上次修改之前的歌名、歌手与歌词', undone: '已撤销', undo_q: '撤销上次的修改？', undo_h: '这首歌当前有手动修改过的歌词、对齐或音高，撤销后会被替换。', undo_busy: '这首歌正在演唱，唱完后再撤销。',
  },
  duet: { title: '这首是对唱吗', auto: '自动判断', yes: '是', no: '不是', auto_h: '由程序判断。', yes_h: '会尝试把两个人的声音分开，各有各的音高。分不开时按普通歌曲处理。', no_h: '整首当成一个人唱。', apply: '应用并重新处理', split: '两人的声音分开', maybe: '这首可能是两个人唱的。下载对唱模型，就能分开两个人的音高。', personal: '这个模型只能用于非商业用途。', unlicensed: '作者没有说明这个模型的许可。', get: '下载（{size}）', getting: '正在下载对唱模型，{p}%', failed: '上次下载失败。', owner: '只有这台主机的所有者可以下载。', ready: '对唱模型已下载。重新处理这首歌，就会分开两个人的音高。', ready_import: '对唱模型已下载，处理时会分开两个人的音高。', redo: '重新处理' },
  info: {
    load_failed: '无法加载歌曲', edit: '编辑歌词与音高', practice: '练习', edit_meta: '修改信息', field: { title: '歌名', artist: '歌手', tags: '标签', tags_hint: '用逗号分隔' }, title_required: '请输入歌名。',
    about: '歌曲信息', album: '专辑', year: '年份', key: '调性', tags: '标签', source: '来源', uploader: '上传者', added: '加入时间', open_source: '打开来源页面', platform: { youtube: 'YouTube', bilibili: 'Bilibili', local: '本机文件', other: '其他' },
    state: '制作状态', ready: { stems: '伴奏与人声分离', lyrics: '歌词', timing: '逐字对齐', melody: '音高谱', video: '视频' }, done: '完成', missing: '没有', lyric_source: '歌词来源', trust: { lyrics: '歌词准确度', timing: '对齐准确度', melody: '音高准确度', high: '高', mid: '中，建议抽查', low: '低，建议检查' }, conflicts: '{n} 处歌词待确认', resolve: '处理',
    once: '这首歌只点一次，唱完后会删除。', upgrade: '用完整模式重新处理', upgrade_text: '会分离人声和伴奏、逐字对齐并生成音高谱。完成后可以评分、练习，也能调整原唱音量。处理需要几分钟，期间仍可演唱。', sync: '歌词显示', synced: '跟随音乐变色', static: '可滚动的文字',
    sections: '段落', range: '音域', scores: '成绩', best: '个人最佳', recent: '最近演唱', ranking: '查看排行', no_scores: '你还没有唱过这首歌。', full_range: '最低 {low}，最高 {high}', export: '导出歌词', reprocess: '重新处理', delete: '删除歌曲', deleted: '已删除“{title}”', delete_text: '会删除“{title}”的音轨、视频、歌词和音高谱，无法恢复。演唱记录会保留。',
    redo: { text: '只重做所选步骤，其他内容保留。', warn: '会替换你手动修改过的对齐或音高。', start: '开始处理', started: '已开始重新处理', view: '查看进度', separate: '重新分离人声与伴奏', align: '重新逐字对齐', melody: '重新生成音高谱' },
  },
} satisfies Same<typeof zh>;
