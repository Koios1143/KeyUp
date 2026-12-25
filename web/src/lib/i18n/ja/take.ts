import type zh from '../zh-Hant/take';
import type { Same } from '../index';
export default {
  open: '動画を書き出す', title: '動画を書き出す', preview: '動画のプレビュー', play: '再生', pause: '一時停止', seek: '再生位置', loading: '音声を読み込み中 {n}%', load_failed: '音声を読み込めませんでした', voice_only: '歌声だけ再生できます。動画は書き出せません。', away: 'この曲のファイルはこのパソコンから削除されているため、歌声だけを再生できます。もう一度ダウンロードすると、伴奏の再生と動画の書き出しができます。', fetch: '曲をもう一度ダウンロード', fetching: '曲をダウンロード中', fetch_failed: '曲をダウンロードできませんでした。曲を保存しているパソコンに接続できるか確認してください。',
  picture: '画面', shape: '動画の向き', wide: '横', tall: '縦', card: '歌手カード', lane: '音程ライン', score: '点数', end: '最後に成績を表示', advanced: '詳細設定', res: '解像度', fps: 'フレームレート',
  sound: '音声', instrumental: '伴奏', backing: 'コーラス', lead: 'ガイドボーカル', fill: '録音がない行をガイドボーカルで補う', singers: '歌った人', volume: '{name} の音量', mute: '{name} をミュート', unmute: '{name} のミュートを解除', delay: 'タイミング', delay_of: '{name} のタイミング', delay_hint: '歌声が伴奏より遅れているときはマイナスにします。', effect: 'エフェクト', effect_of: '{name} のエフェクト', same: '歌ったときと同じ', fx_off: 'エフェクトなし', reset: 'リセット',
  next: '次の人', together: '全員', average: 'リレー平均',
  audio: '音声だけダウンロード', audio_making: '音声を作成中 {n}%', audio_failed: '音声を作成できませんでした',
  make: 'MP4 を書き出す', checking: 'この端末を確認中', mixing: '音声をミックス中', drawing: '動画を作成中 {n}%', finishing: 'ファイルを仕上げています', left_min: '残り約 {n} 分', left_sec: '残り約 {n} 秒', keep: '別のタブに切り替えてもかまいませんが、このページは閉じないでください。', cancel: 'キャンセル', stop_ask: '書き出しを中止しますか？', stop_hint: '作成済みの部分は残りません。', stop: '中止する', go_on: '続ける',
  done: '動画が完成しました', done_info: '{len}、{size} MB', no_video: 'この端末では曲の動画をデコードできないため、背景にジャケットを使いました。', save: '保存', share: '共有', share_failed: '共有できませんでした。保存してください。', again: '設定を変えて書き出す',
  fail: { insecure: 'ブラウザーの動画エンコード機能は安全な接続でのみ使えます。KeyUp を実行しているパソコンでこの成績を開くか、https のアドレスを使ってください。', browser: 'このブラウザーでは動画を作成できません。ブラウザーを更新するか、パソコンの Chrome か Edge を使ってください。', h264: 'この端末では、このサイズの H.264 動画をエンコードできません。詳細設定で 720p を選ぶか、別の端末を使ってください。', sound: '受け取った音声ファイルを使えません。もう一度お試しください。', space: '空き容量が足りません。空きを増やしてからもう一度お試しください。', encode: 'エンコード中にエラーが発生しました。もう一度試すか、詳細設定で 720p を選んでください。' }, failed: '動画は完成していません', audio_ok: '音声はダウンロードできます。',
  rights: '曲と動画は通常、著作権で保護されています。公開すると、ブロックやミュートされることがあります。',
} satisfies Same<typeof zh>;
