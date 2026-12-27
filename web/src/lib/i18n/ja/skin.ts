import type { Same } from '..';
import type zh from '../zh-Hant/skin';
export default {
  title: 'スキン', import: 'スキンを読み込む', create: '今の見た目から作る', new_name: 'マイスキン', builtin: '標準', by: '作者 {name}', no_author: '作者の記載なし', version: 'バージョン {v}',
  parts: { ranks: 'ランク画像', judges: '判定画像', stage_backgrounds: 'ステージの背景', list_background: '曲リストの背景', lyric_font: '歌詞フォント', sounds: '効果音', colors: '配色', song_row: '曲の行', lyrics: '歌詞', pitch: '音程バー', css: 'CSS' },
  all: 'すべて', some: '{n} 枚、残りは標準', pictures: '{n} 枚', fonts: '{n} 個', sounds_n: '{n} 個', colors_n: '{n} 色', shape: '角丸とガラス', style: '{n} 項目', own: '自分の設定を使用', has: 'このスキンで変わるもの', nothing: 'このスキンにはまだ何もありません。「編集」から画像、色、CSS を追加できます。',
  edit: '編集', export: '書き出す', remove: '削除', done: '完了',
  apply_to: '適用先', host: 'このホストのステージ', host_hint: 'このホストを見る全員に表示されます', account: '自分のアカウントだけ', device: 'この端末だけ', rest: 'オフにした項目は自分の設定を使います', builtin_rest: '自分の外観設定を使います',
  used_host: 'このホストのステージ', used_me: '自分のアカウント',
  applied_host: 'このホストのステージを「{name}」に変更しました。', applied_me: '自分の画面を「{name}」に変更しました。', host_plain: 'このホストのステージを標準の見た目に戻しました。', me_plain: '自分の画面を自分の外観設定に戻しました。', me_host: '自分の画面はこのホストのステージに合わせます。',
  drop: 'ここで放すと読み込みます', importing: '「{name}」を読み込んでいます', imported: '「{name}」を読み込みました。', created: '「{name}」を作りました。', load_failed: 'スキンの一覧を読み込めませんでした。', empty: 'ほかの人が作った .kuskin ファイルを読み込むか、今の見た目から作れます。', empty_member: 'オーナーが読み込んだスキンがここに表示されます。',
  bad_type: '「{name}」は .kuskin ファイルではありません。', bad_size: '「{name}」は 100 MB を超えています。', in_file: '問題のあるファイル：{file}', failed: '「{name}」を読み込めませんでした。{why}',
  delete_q: '「{name}」を削除しますか？', delete_h: 'ファイルはこのホストから削除され、使用中の画面は元の見た目に戻ります。この操作は取り消せません。', deleted: '「{name}」を削除しました。',
  preview: 'プレビュー', preview_song: 'サンプル曲', preview_artist: 'サンプル歌手', preview_line: '今日も一緒に歌おう', preview_next: '次のフレーズはここから',
  off_tab: 'このタブではスキンをオフにしました。', on_tab: 'スキンをオンにしました。', open: 'スキンを選ぶ', locked: 'この項目はスキンが決めています。', note: '今のスキン「{name}」が決めている項目：{parts}。ここでの変更は、その項目をオフにすると反映されます。', use_own: '自分の設定を使う', using_own: '自分の設定に切り替えました。',
  escape: '画面が見づらいときは Ctrl + F9 でスキンをオフにできます。もう一度押すとオンに戻ります。スマホではアドレスの最後に ?skin=off を付けてください。', escape_off: 'このタブではスキンがオフなので、選んでも表示されません。', turn_on: 'オンにする',
  volume: '効果音の音量', volume_off: 'オフ',
  ed: {
    title: 'スキンを編集', name: '名前', author: '作者', version: 'バージョン', about: '名前と作者', info_hint: '書き出したファイルに記載されます。',
    add: '追加', replace: '差し替え', take_out: '「{name}」を外す', play: '「{name}」を試聴', auto: '変更は自動で保存されます。', saving: '保存しています', saved: '保存しました',
    ranks_hint: '背景が透明な PNG か WebP、高さ 256 px 以上。画像がないランクは標準の文字になります。', judges_hint: '背景が透明な PNG か WebP。幅が高さの 3 倍くらいだとちょうど収まります。', stage_hint: '準備画面、結果画面、動画のない曲で表示します。JPEG、PNG、WebP。', list_hint: '曲リストの後ろのジャケットの代わりに表示します。', font_hint: 'WOFF2、TTF、OTF。フォントにない文字は標準のゴシック体になります。共有してよいライセンスか確認してください。', images_hint: 'style.css で使う画像とフォント。', sounds_hint: 'FLAC、WAV、MP3、M4A、Ogg、10 秒まで。歌っている間は鳴りません。',
    back_n: '背景 {n}', images: 'CSS 用のファイル', copy: 'ファイル名をコピー', copied: '{name} をコピーしました',
    sound: { select: '曲を選ぶ', confirm: '曲を予約する', countdown: '開始前のカウント', start: '準備画面が開く', result: '結果が出る', rank_up: '自己ベスト更新' },
    theme: '色とスタイル', theme_hint: 'オンにした項目はスキンが決めます。オフの項目はそれぞれの人の設定を使います。', colors: '5 つのテーマ色', radius: '角丸', glass: 'ガラスの不透明度', blur: 'ガラスのぼかし', font: '標準の歌詞フォント', row: '曲の行のスタイル', layout: '歌詞の並び', scale: '歌詞の大きさ', outline: '縁取りの太さ', outline_color: '縁取りの色', unsung: 'まだ歌っていない文字', idle: '歌う前の不透明度', sung: '歌った文字', shadow: '文字の影', line: '音程バーのスタイル', note: '音符の色', note_width: '音符の太さ', trail: '歌声の色', trail_width: '歌声の太さ', glow: '音が合ったときの光', perfect: 'PERFECT の色', great: 'GREAT の色', good: 'GOOD の色',
    css: 'style.css', css_hint: '要素は data-skin で指定します。例：[data-skin="song-title"]。使えるのはこのスキンの中のファイルだけで、外部には接続できません。設定、ログイン、ダイアログには適用されません。', css_ok: '問題ありません。保存しました。', css_bad: '使えない箇所が {n} つあります。まだ保存していません。', css_line: '{n} 行目', template: 'テンプレートをダウンロード',
    rule: { unbalanced: 'かっこ、引用符、コメントが閉じていません', at_rule: '{x} は使えません', function: '{x} は使えません', url: '使えるのはスキンの中のファイルだけです。例：url(images/a.png)', missing: 'このスキンに {x} はありません', font_name: 'フォント名は skin- で始めてください', reserved: '{x} はダイアログと通知用なので変更できません', too_large: 'style.css は 512 KB までです' },
  },
} satisfies Same<typeof zh>;
