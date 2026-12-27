import type zh from '../zh-Hant/scene';
import type { Same } from '../index';
export default {
  title: '利用シーン', now: '使用中', open: '利用シーン：{name}', pick: 'シーンを選ぶ',
  name: { personal: 'ひとりで歌う', console: 'リビング', party: 'パーティー', friends: '離れた友だちと', server: 'サーバー' },
  about: { personal: 'PCでひとり練習や採点', console: 'テレビやスピーカーにつなぎ、スマホで予約', party: '大勢で交代、次の曲へ自動で進む', friends: 'それぞれの家から同じ曲を一緒に歌う', server: '常に動かして、ほかの端末から使う' },
  needs: { personal: 'イヤホンかスピーカー、マイク（任意）', console: 'テレビ、スピーカー、マイク', party: 'テレビ、スピーカー、マイク', friends: '全員にイヤホンとマイク', server: '常時起動しているPCかNAS' },
  change: '切り替えると次の{n}項目が変わります。ほかの設定は変わりません。', same: '今の設定と同じです。切り替えても何も変わりません。', using: '今使っているシーンです。設定はすべて初期値です。', custom: '今使っているシーンです。{n}項目が初期値と異なります。',
  keep: '「{name}」で変えた設定は保存され、戻したときに復元されます。', again: '前回「{name}」を使ったときの設定です。', closes: '開いているオンラインルームは閉じ、招待リンクも使えなくなります。', opens: '切り替えると「一緒に歌う」ルームが開き、すぐに友だちを招待できます。',
  go: '「{name}」に切り替える', tune: 'この{n}項目を調整', reset: '初期値に戻す', more: 'ほかの設定', done: '「{name}」に切り替えました', restored: '初期値に戻しました', no_room: '切り替えましたが、ルームを開けませんでした：{e}', owner: '利用シーンを切り替えられるのは所有者だけです', change_it: 'シーンを変更',
  item: { play: '音楽を鳴らす場所', start: '起動後の画面', monitor: '自分の声を聞く', online_rooms: '外からの接続', lan: '同じWi-Fiの端末', https: 'スマホの暗号化接続', phone_remote: 'スマホで予約と操作', guests: 'アカウントのない人', approve_accounts: '新しく登録した人', fair_queue: '予約の順番', max_per_person: '1人が予約できる曲数', autoplay: '1曲が終わったら', show_result_ms: '採点結果の表示時間', microphone: 'このPCのマイク', public_api: 'ほかのアプリ用のAPI' },
  play: { here: 'このPCのスピーカー', stage: 'ステージを開いた端末', each: '各自の端末' },
  start: { songs: '選曲', stage: 'ステージ', room: 'ルーム' },
  monitor: { off: 'オフ', software: 'オン（イヤホンを使用）', hardware: 'オーディオIFから出力' },
  https: { off: 'オフ', self_signed: 'オン（スマホをマイクにできます）', custom: '自分の証明書を使う', tailscale: 'Tailscaleの証明書を使う' },
  on: { online_rooms: '招待リンクがあれば参加可', lan: '接続できる', phone_remote: 'オン', guests: '予約できる', approve_accounts: '承認後に使える', fair_queue: '全員で交代', autoplay: '次の曲を自動再生', microphone: '使う', public_api: 'オン' },
  off: { online_rooms: '許可しない', lan: '接続できない', phone_remote: 'オフ', guests: '参加できない', approve_accounts: 'すぐに使える', fair_queue: '予約した順', autoplay: '止まって待つ', microphone: '使わない', public_api: 'オフ' },
} satisfies Same<typeof zh>;
