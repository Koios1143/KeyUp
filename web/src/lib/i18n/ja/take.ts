import type zh from '../zh-Hant/take';
import type { Same } from '../index';
export default {
  open: '動画を書き出す', title: '動画を書き出す', preview: '動画のプレビュー', play: '再生', pause: '一時停止', seek: '再生位置', loading: '音声を読み込み中 {n}%', load_failed: '音声を読み込めませんでした', listen: '録音を聴く', no_music: '伴奏を読み込めませんでした。今は歌声だけ再生できます。', private: 'この歌唱には録音がありますが、聴けるのは歌った人とホストのオーナーだけです。歌ったときのアカウントでログインしてください。', voice_only: '歌声だけ再生できます。動画は書き出せません。', away: 'この曲のファイルはこのパソコンから削除されているため、歌声だけを再生できます。もう一度ダウンロードすると、伴奏の再生と動画の書き出しができます。', fetch: '曲をもう一度ダウンロード', fetching: '曲をダウンロード中', fetch_failed: '曲をダウンロードできませんでした。曲を保存しているパソコンに接続できるか確認してください。',
  picture: '画面', shape: '形', square: '正方形', wide: '横', tall: '縦', card: '歌手カード', lane: '音程ライン', score: '点数', end: '最後に成績を表示', advanced: '詳細設定', res: '解像度', fps: 'フレームレート',
  size: '歌詞の大きさ', small: '小', medium: '中', large: '大', place: '歌詞の位置', bottom: '下', middle: '中央', side: '横並び', roman: 'ローマ字', both: 'ふりがな付きの漢字にも表示',
  back: '背景', back_auto: '自動', back_blur: 'ぼかし', back_own: '画像', back_hint: '画像はこのブラウザーだけに保存され、アップロードされません。', dim: '暗くする', back_change: '画像を変更', back_remove: '削除', back_bad: 'このファイルは読み込めません。JPEG、PNG、WebP の画像を選んでください。', back_big: 'この画像は大きすぎます。小さくしてから選び直してください。', back_unkept: 'ブラウザーに画像を保存できませんでした。タブを閉じると選び直す必要があります。',
  sound: '音声', instrumental: '伴奏', backing: 'コーラス', lead: 'ガイドボーカル', fill: '録音がない行をガイドボーカルで補う', singers: '歌った人', volume: '{name} の音量', mute: '{name} をミュート', unmute: '{name} のミュートを解除', delay: 'タイミング', delay_of: '{name} のタイミング', align: '自動で合わせる', aligning: '合わせています', align_done: '伴奏に合わせました', align_none: 'はっきりしたずれは見つかりませんでした。変更していません', align_failed: '自動で合わせられませんでした', align_maybe: '{ms} ずれている可能性があります。適用したら聴いて確かめてください', align_use: '適用', delay_hint: '歌声が伴奏より遅れているときはマイナスにします。', effect: 'エフェクト', effect_of: '{name} のエフェクト', same: '歌ったときと同じ', fx_off: 'エフェクトなし', reset: 'リセット',
  next: '次の人', together: '全員', average: 'リレー平均',
  kind: '書き出すもの', song: '曲全体', clip: 'クリップ', only: '音声のみ', only_hint: 'M4A か FLAC', format: '形式',
  range: '書き出す範囲', from: '開始', to: '終了', length: '長さ', move: '範囲を移動', chorus: 'サビ', seconds: '{n} 秒', whole: '全体', fade: '前後をフェード',
  still: 'カバー画像', still_hint: 'プレビューに表示中の画面を、動画と同じサイズで保存します。', still_save: '画像を保存', still_failed: '画像を保存できませんでした',
  exports: '書き出しの状況', queued: '待機中', more: 'ほか {n} 件が待機中', paused: '歌っている人がいるため一時停止中', dismiss: '閉じる',
  make: '{f} を書き出す', checking: 'この端末を確認中', mixing: '音声をミックス中', drawing: '動画を作成中 {n}%', finishing: 'ファイルを仕上げています', left_min: '残り約 {n} 分', left_sec: '残り約 {n} 秒', keep: 'この画面を閉じて曲を選んでもかまいませんが、タブは閉じないでください。', cancel: 'キャンセル', stop_ask: '書き出しを中止しますか？', stop_hint: '作成済みの部分は残りません。', stop: '中止する', go_on: '続ける',
  done: '動画が完成しました', done_info: '{len}、{size} MB', no_video: 'この端末では曲の動画をデコードできないため、背景にジャケットを使いました。', save: 'ダウンロード', share: '共有', share_failed: '共有できませんでした。ダウンロードしてください。',
  fail: { insecure: 'ブラウザーの動画エンコード機能は安全な接続でのみ使えます。KeyUp を実行しているパソコンでこの成績を開くか、https のアドレスを使ってください。', browser: 'このブラウザーでは動画を作成できません。ブラウザーを更新するか、パソコンの Chrome か Edge を使ってください。', h264: 'この端末では、このサイズの H.264 動画をエンコードできません。詳細設定で 720p を選ぶか、別の端末を使ってください。', sound: '受け取った音声ファイルを使えません。もう一度お試しください。', space: '空き容量が足りません。空きを増やしてからもう一度お試しください。', encode: 'エンコード中にエラーが発生しました。もう一度試すか、詳細設定で 720p を選んでください。' }, failed: '動画は完成していません', audio_ok: '音声は書き出せます。',
  rights: '曲と動画は通常、著作権で保護されています。公開すると、ブロックやミュートされることがあります。',
} satisfies Same<typeof zh>;
