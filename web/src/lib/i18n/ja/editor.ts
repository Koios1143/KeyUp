import type zh from '../zh-Hant/editor';
import type { Same } from '../index';
/** 歌曲資料頁與編輯器。 */
export default {
  title: '編集', timeline: 'タイムライン', timeline_help: 'マウスかペンで文字と音符をドラッグします。キーボード：カンマとピリオドで文字を移動、方向キーで微調整、Shift＋?でショートカット一覧を表示。', minimap: '曲全体の位置', panel: '編集項目', position: '現在位置',
  tab: { lyrics: '歌詞', conflicts: '相違', conflicts_n: '相違 {n}', offset: 'ずれ' },
  need_login: '編集にはログインが必要です', need_login_hint: 'ゲストは歌詞と音程を変更できません。', load_failed: '譜面データを読み込めません', missing: 'この曲には歌詞がありません', missing_hint: '歌詞を検索するか貼り付けるか、モデルに聞き取らせることができます。完了後に自動で同期します。', missing_simple: '歌詞を検索するか、貼り付けられます。',
  untimed: { title: 'この歌詞には時間情報がありません', text: '歌唱時はスクロールできるテキストとして表示します。曲に合わせて色を変えるには、聴きながらタップして同期します。タップしていない部分は均等に割り当てます。' },
  saving: '保存中', saved: '保存済み', unsaved: '未保存', undo: '元に戻す：{what}', redo: 'やり直す：{what}', undo_none: '元に戻す操作はありません', redo_none: 'やり直す操作はありません', discard: '破棄', draft_restored: '前回の未保存の変更を復元しました', draft_kept: '変更をこの端末に保持しました。まだ保存していません', draft_full: 'ブラウザの保存領域が不足し、変更を自動で保持できません。早めに保存してください。',
  tool: { select: '選択（V）', draw: '音符を描く（B）' }, snap: { label: 'スナップ', off: 'なし', edge: '文字と音符', edge_simple: '文字', '1': '1拍', '2': '1/2拍', '4': '1/4拍', '8': '1/8拍' }, ripple: '後ろの文字も移動（R）', with_notes: '行と一緒に音符も移動', zoom_in: '拡大', zoom_out: '縮小',
  loop: '選択範囲をリピート（L）', guide: '音符のガイド音を再生', source_label: '再生する音声', stem: { original: '原曲', lead: 'リード', instrumental: '伴奏', backing: 'コーラス' }, no_audio: '音声を再生できません。ファイルがあるか確認してください。',
  part: { label: 'パート', a: 'A', b: 'B', c: 'C', d: 'D', all: '全員' }, background: 'コーラス', spoken: '語り', spoken_hint: 'セリフやラップの行に使います。歌唱時は音程バーを表示せず、リズムだけを採点します。', lane_bg: '{part} Cho',
  section: { intro: '前奏', verse: 'Aメロ', pre_chorus: 'Bメロ', chorus: 'サビ', bridge: 'Cメロ', solo: '間奏', outro: '後奏', other: 'その他' },
  line_text: '歌詞', translation: '翻訳', play_line: 'この行を再生', merge_next: '次の行と結合', delete_line: 'この行を削除', add_line: '行を追加', add_line_at: '{time}から開始', add_line_after: '選択した行の後に追加', add_line_last: '最後に追加', add: '追加', no_room: '空きが足りません。文字を減らすか、前後の行を移動してください。', no_lines: '歌詞がありません。行を追加するか、「歌詞が違う」で全体を貼り付けられます。', tag: { conflict: '相違', check: '要確認' },
  word: '文字', ruby: 'ふりがな', roman: 'ローマ字', split: '分割', merge: '結合', split_line: 'ここで改行', n_words: '{n}文字を選択中', n_notes: '音符を{n}個選択中', on_word: '対応：「{word}」', no_word: '対応する文字なし', snap_f0: 'ボーカルに合わせる', fix_octave: 'オクターブを修正', assign: '文字に対応付け', align_notes: '音符にそろえる', spread: '均等に割り当て', pick_hint: '文字か音符を選ぶと、ここで編集できます。', pick_hint_simple: '文字か行を選ぶと、ここで編集できます。', odd: '1オクターブずれている可能性のある音符：{n}個', odd_show: '表示', odd_fix: 'すべて修正',
  tap: { start: 'タップで同期', hit: '下線の文字に合わせてタップ', hint: '伸ばす音は、歌い終わるまで押し続けます。', back: '1文字戻る', latency: '遅延補正', finish: '完了' },
  conflict: { none: '歌詞とモデルの聞き取りが一致しています。確認が必要な箇所はありません。', left: '未確認があと{n}か所', done: 'すべて確認しました', prev: '前の箇所', next: '次の箇所', play: 'この部分を再生', gone: 'この行は削除されています', choose: '正しい歌詞を選択', source: '歌詞', heard: 'モデルの聞き取り', sure: '確度：高', maybe: '確度：中', unsure: '確度：低', empty: '内容なし', all_source: '残り{n}か所も歌詞を採用', all_heard: 'すべて聞き取りを採用', used_source: '歌詞を採用', used_heard: '聞き取りを採用', todo: '未確認' },
  source: { paste_hint: 'テキスト、LRC、文字単位のLRC、TTML、ASS、SRTに対応しています。', format: '形式：{name}', too_big: '歌詞が512 KBを超えています。歌詞ファイルか確認してください。', longer: 'この曲より{n}秒長い', shorter: 'この曲より{n}秒短い', percent_simple: '歌詞を変更中 {n}%', percent: '同期し直し中 {n}%', gpu: 'GPUの空き待ち', done: '新しい歌詞に変更しました' },
  origin: { none: '入手元不明', lrclib: 'LRCLIB', amll: 'AMLL', netease: 'NetEase Cloud Music', qq: 'QQ Music', kugou: 'KuGou Music', embedded: 'ファイル内蔵', user: '手動入力', model: 'モデルの聞き取り' },
  sync: { word: '文字単位', line: '行単位', none: '時間情報なし' }, format: { plain: 'テキスト', lrc: 'LRC', elrc: '文字単位のLRC', ttml: 'TTML', ass: 'ASS字幕', srt: 'SRT字幕', yrc: '文字単位の歌詞', ultrastar: 'UltraStar' },
  offset: { label: '全体のずれ', hint: '歌詞が全体的に早い、または遅いときに調整します。再生しながら、文字と歌声が合うまで動かします。', later: '歌詞を{n}秒遅らせています', earlier: '歌詞を{n}秒早めています', zero: 'ずれなし', minus: '{n}秒早く', plus: '{n}秒遅く', reset: '0に戻す' },
  leave: { title: '保存していない変更があります', text: 'この端末に保持しておき、次に開いたときに続きから編集できます。', save: '保存して閉じる', keep: '保持して閉じる', discard: '変更を破棄' }, clash: { title: 'この曲はほかの人が更新しました', text: '編集を始めた後に、新しい版が保存されました。上書きすると、相手の内容は失われます。相手の版に切り替えた場合は、「元に戻す」で自分の内容に戻せます。', diff: '相違：歌詞{lines}行、音符{notes}個', mine: '自分の内容で上書き', theirs: '相手の版を使う' }, stale: { title: '保存していない変更があります', text: 'この端末に{time}の変更が残っていますが、その後に曲が更新されています。', use: '自分の変更を使う', drop: '破棄' },
  op: { text: '歌詞の編集', spoken: '語りの切り替え', reading: '読みの編集', translation: '翻訳の編集', part: 'パートの変更', time: 'タイミングの調整', move_line: '行の移動', merge_line: '行の結合', split_line: '行の分割', delete_line: '行の削除', add_line: '行の追加', delete_word: '文字の削除', split: '文字の分割', merge: '文字の結合', add_note: '音符の追加', move_note: '音符の移動', resize: '音符の長さの調整', pitch: '音程の調整', delete_note: '音符の削除', snap_f0: 'ボーカルに合わせる', octave: 'オクターブの修正', assign: '文字への対応付け', offset: '全体のずれ', tap: 'タップで同期', conflict: '相違の確認', conflict_all: 'すべての相違の確認', restore: '未保存の変更の復元', discard: '変更の破棄', theirs: '相手の版の使用', source: '歌詞の変更' },
  keys: { title: 'ショートカット', wheel: 'ホイール', drag: 'ドラッグ', group: { play: '再生', select: '選択と微調整', edit: '歌詞', note: '音符', view: '表示', file: 'ファイル' }, play: '再生／一時停止', play_selection: '選択範囲を再生', loop: '選択範囲をリピート', rate: '遅く／速く', follow: '再生位置に合わせて画面を移動', next: '前／次の文字・音符', updown: '半音上下に移動（音符が未選択なら前後の行へ）', nudge: '10 ms移動', nudge_big: '50 ms移動', octave_step: '音符を1オクターブ上下に移動', set_edge: '再生位置を開始／終了に設定', edit: '文字を編集', split: '分割', merge: '結合', split_line: 'この文字の前で改行', delete: '削除', tap: 'タップで同期', ripple: '後ろの文字も移動するか切り替え', tools: '選択ツール／音符を描く', snap_f0: 'ボーカルの音程に合わせる', octave: 'オクターブを修正', assign: '文字に対応付け', zoom: '拡大／縮小', fit: '選択範囲全体を表示', zoom_wheel: 'カーソルを中心に拡大・縮小', pitch_wheel: '音程を上下にスクロール', no_snap: '一時的にスナップをオフ', undo: '元に戻す', redo: 'やり直す', save: '保存', select_all: '音符をすべて選択', help: 'この一覧を表示' },
  legend: { title: '凡例', curve: '原曲ボーカルの音程', unsure: '確度が低く、確認が必要', free: '文字に対応していない音符', conflict: '歌詞の相違' },
  /** 歌曲庫裡的歌歌詞不對。 */
  wrong: {
    title: '歌詞が違う', add: '歌詞を追加', lead: '歌詞全体、曲名、言語が違う場合：', report: '歌詞の間違いを報告', listed: '「要確認」に登録済み', reported: '「{title}」を報告しました。「要確認」に表示されます', reported_where: '報告しました。スマホやPCの曲メニューから修正できます',
    hint: '修正したら「適用」を押します。処理が終わるまでは、元の歌詞で歌えます。', check: 'この曲は「要確認」に入っています。間違いがなければ「問題なし」を押します。', lose: 'この曲には、手動で編集した歌詞、同期、音程があります。適用すると置き換わりますが、後で「元に戻す」で戻せます。',
    apply: '適用', applied: '「{title}」に適用しました', model_hint: '適用すると、モデルの聞き取りを歌詞として使います。', working: '処理中 {n}%', models: 'モデルをダウンロードするか選択してください', after_song: '完了しました。この曲が終わると新しい歌詞に切り替わります', meanwhile: 'このページを離れても処理は続きます。終わるまでは、元の歌詞で歌えます。',
    done: '「{title}」を新しい内容に変更しました', failed: '{why}元の歌詞は変更していません。', newer: 'ほかの人がこの曲を変更したため、最新の内容を読み込みました。もう一度確認してください。', to_song: '曲の詳細に戻る',
    undo: '元に戻す', can_undo: '前回変更する前の曲名、歌手名、歌詞に戻せます', undone: '元に戻しました', undo_q: '前回の変更を元に戻しますか？', undo_h: 'この曲には、手動で編集した歌詞、同期、音程があります。元に戻すと失われます。', undo_busy: 'この曲は演奏中です。終わってから元に戻してください。',
  },
  info: {
    load_failed: '曲を読み込めません', edit: '歌詞と音程を編集', practice: '練習', edit_meta: '情報を編集', field: { title: '曲名', artist: '歌手名', tags: 'タグ', tags_hint: '「、」で区切ります' }, title_required: '曲名を入力してください。',
    about: '曲の情報', album: 'アルバム', year: '年', key: '調', tags: 'タグ', source: '入手元', uploader: '投稿者', added: '追加日', open_source: '元のページを開く', platform: { youtube: 'YouTube', bilibili: 'Bilibili', local: 'ローカルファイル', other: 'その他' },
    state: 'データの状態', ready: { stems: 'ボーカル分離', lyrics: '歌詞', timing: '文字単位の同期', melody: '音程データ', video: '動画' }, done: '完了', missing: 'なし', processing: '処理中 {n}%', lyric_source: '歌詞の入手元', trust: { lyrics: '正確さ：', timing: '正確さ：', melody: '正確さ：', high: '高', mid: '中（一部の確認を推奨）', low: '低（確認を推奨）' }, conflicts: '歌詞に未確認の箇所が{n}か所あります', resolve: '確認',
    once: '1回だけ予約した曲です。歌い終わると削除されます。', upgrade: '通常モードで処理し直す', upgrade_text: 'ボーカルを分離し、歌詞を文字単位で同期して、音程データを作成します。完了すると採点と練習ができ、ガイドボーカルの音量も調整できます。数分かかりますが、その間も歌えます。', sync: '歌詞の表示', synced: '曲に合わせて色が変わる', static: 'スクロールするテキスト',
    sections: '曲の構成', range: '音域', scores: '成績', best: '自己ベスト', recent: '最近の歌唱', ranking: 'ランキングを見る', no_scores: 'まだ歌っていない曲です。', full_range: '最低 {low}、最高 {high}', export: '歌詞を書き出す', reprocess: '再処理', delete: '曲を削除', deleted: '「{title}」を削除しました', delete_text: '「{title}」の音声、動画、歌詞、音程データを削除します。元に戻せません。歌唱履歴は残ります。',
    redo: { text: '選んだ工程だけをやり直します。ほかの内容は残ります。', warn: '手動で編集した同期や音程は置き換えられます。', start: '処理を開始', started: '再処理を開始しました', view: '状況を見る', separate: 'ボーカルを分離し直す', align: '文字単位で同期し直す', melody: '音程データを作り直す' },
  },
} satisfies Same<typeof zh>;
