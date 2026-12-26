import type zh from '../zh-Hant/songs';
import type { Same } from '../index';
export default {
  web: { ph: '曲名・歌手名（ライブラリにない曲も検索）', title: 'ネット上の曲', tag: 'ネット', note: '予約するとバックグラウンドで準備し、歌えるようになると予約リストに入ります。歌い終わると削除されます。', note_keep: '予約するとバックグラウンドで準備し、歌えるようになると予約リストに入ります。歌い終わった後もライブラリに残ります。', getting: '準備中 {n}%', adding: '追加中 {n}%', keep: 'ライブラリに追加', keep_now: 'ライブラリに残す', open: '{p}で開く', searching: 'YouTubeとBilibiliを検索中', failed: '{p}を検索できません。追加ページで確認', failed_h: '現在{p}を検索できません。', none: '「{q}」はライブラリにもネットにも見つかりませんでした' },
  search: '曲を検索', search_ph: '曲名・歌手名・ローマ字', search_hint: '曲名か歌手名を入力', clear: '検索をクリア', add: '予約', away: 'ライブラリのPCにある曲です。予約すると、このPCにダウンロードします。', fetching: '「{title}」をダウンロード中です。完了後に自動で予約します', sing: '歌う', add_next: '割り込み', queued: '「{title}」を{n}番目に予約しました', queued_now: 'まもなく「{title}」が始まります', queued_next: '「{title}」を次の曲に予約しました', favorite: 'お気に入りに追加', unfavorite: 'お気に入りから削除', details: '曲の詳細', edit: '歌詞と音程を編集',
  sort: { label: '並べ替え', recent: '最近歌った順', added: '追加順', title: '曲名', artist: '歌手名', played: '歌った回数', difficulty: '難易度' },
  all_langs: '言語', lang: '言語', filter_label: '絞り込み', random: 'ランダム選曲',
  filter: { all: 'すべて', favorites: 'お気に入り', unsung: '未歌唱', review: '要確認' },
  difficulty: '難易度', bpm: 'BPM', duration: '長さ', range: '音域', your_range: 'あなたの音域', key_fit: 'おすすめ：{key}', key_ok: '原曲キーが合っています', key_used: 'おすすめのキー', key_unknown: '何曲か歌うと、おすすめのキーが出ます',
  best: '自己ベスト', plays: '歌唱{n}回', never: '未歌唱', leaderboard: 'ランキング', no_scores: '成績がありません', not_ready: '処理中', simple: 'かんたんモード。音楽・動画・歌詞のみで、採点はありません', no_melody: '音程データなし、採点なし', needs_review: '歌詞の確認が必要',
  empty: 'ライブラリに曲がありません', empty_hint: 'YouTubeやBilibiliのリンクを貼り付けるか、PCの音楽ファイルを選択します。', first: '最初の曲を追加', no_match: '「{q}」に一致する曲がありません', search_online: 'オンラインで検索', import_link: 'このリンクを追加', import_now: '追加', load_failed: 'ライブラリを読み込めません',
  keys: { move: '選曲', add: '予約', next: '割り込み', search: '検索' }, preview_on: '試聴オン', preview_off: '試聴オフ', recent_added: '最近追加した曲', fits_you: 'あなたの音域に合う曲', singer: '歌う人',
  listen: { title: '歌詞と試聴', play: '試聴を再生', pause: '試聴を一時停止', busy: '歌っている人がいます。再生を押したときだけ音が出ます', mic: 'マイクがオンのため、試聴の音が入ってしまいます。先にマイクをオフにしてください' },
  no_artist: '歌手名なし', preview_volume: '試聴の音量', fresh: '新着', in_queue: '予約{n}番目', now: '演奏中', more_songs: '曲を追加', estimated: '推定', sung: '{n}回歌唱', sung_more: '{n}回以上歌唱', unsung_you: 'まだ歌っていない曲です', best_here: '自己ベスト（ここでの最高得点）', top: '最高得点', someone: '削除済みのユーザー',
  group: { today: '今日', yesterday: '昨日', week: '7日以内', month: '30日以内', older: 'それ以前', never: '未歌唱', level: '難易度{n}', no_level: '難易度なし' }, reason: { range: '音域が広い', leaps: '音の跳躍が大きい', speed: '言葉が速い', runs: 'こぶしが多い', long_notes: 'ロングトーンが多い' },
  side: { title: 'マイクとスマホ', mic: 'マイク', phone: 'スマホマイク', join: 'ルームに参加', test: 'マイクテスト', test_stop: 'テスト終了', devices: 'デバイスを変更' },
  pick: { start: '複数の曲を選択', n: '{n}曲を選択中', none: '曲を押して選択', export: '書き出し', add: 'マイリストに追加', end: '選択を終了', toggle: '選択' },
} satisfies Same<typeof zh>;
