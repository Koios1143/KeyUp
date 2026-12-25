import type zh from '../zh-Hant/queue';
import type { Same } from '../index';
export default {
  which: { title: 'どの曲ですか？', hint: '答えなくてもそのまま処理し、歌えるようになると自動で予約します。', own: 'どれでもない（自分で入力）', no_artist: '歌手名は不明', artist_h: 'わからない場合は空欄でかまいません', done: '曲名を「{title}」にしました' },
  ask: { add: 'この曲を予約しますか？', next: 'この曲を割り込み予約しますか？', always: '次回から確認せずに予約する' },
  tabs: 'リストの表示', waiting: '予約', history: '履歴', empty: '予約がありません', empty_hint: '予約した曲が順番に並びます。', to_songs: '選曲', no_history: '歌唱履歴がありません', no_history_hint: '歌った曲と途中で止めた曲が並び、ここからもう一度予約できます。',
  total: '{n}曲、約{t}', ends: '{t}終了予定', hour_min: '{h}時間{m}分', min: '{m}分', now: '演奏中', ready: '準備中', left: '残り{t}', paused: '一時停止中', at: '{t}ごろ', at_label: '{t}開始予定',
  undo: '元に戻す', shuffle: 'シャッフル', save_as: 'マイリストに保存', lock: '予約を停止', unlock: '予約を再開', clear: '全削除', clear_q: '予約リストの{n}曲をすべて削除しますか？', clear_h: '削除後も元に戻せます。', locked: '予約停止中', locked_member: '現在、ゲストは予約できません。メンバーは予約できます。', locked_owner: '現在、予約できるのはオーナーのみです。', locked_guest: '主催者が予約を停止しています。時間をおいて再試行してください。',
  open_item: '「{title}」の設定', settings: 'この曲の設定', requested: '{name}が予約', play_now: '今すぐ演奏', play_next: '次に演奏', remove: '予約取消', removed: '「{title}」の予約を取り消しました', is_next: '次に演奏します',
  singers: '歌う人', singers_hint: '4人まで。選んだ順にパートを割り当てます。', guest_add: 'ゲストを追加', guest_name: 'ゲストの名前', guest_rename: '{name}の名前を変更', guest_full: 'ゲストの人数が上限に達しています。一覧から選んでください。', part: 'パート{part}', share_mic: '1本のマイクを共用', share_mic_hint: '1本のマイクを交代で使うときにオンにします。全員が同じ得点になります。', share_mic_host: 'ホストの設定で、全員が1本のマイクを共用します。', more: 'その他', scoring: '採点', scoring_hint: 'オフにすると音程バーと得点を表示せず、成績にも残しません。', no_melody: '音程データがない曲のため、採点できません。', scoring_off: 'ホストが採点をオフにしています。', simple: 'かんたんモードの曲には音程データがなく、採点できません。', rate_tag: 'テンポ{n}%', key_tag: 'キー {k}', no_score_tag: '採点なし',
  open_n: '予約リスト、{n}曲', processing: '処理中', processing_n: '処理中 {n}%', joining: '完了後に自動で予約します', wait_gpu: 'GPUの空き待ち', wait_queue: '順番待ち', wait_model: 'モデルをダウンロード中', wait_choice: 'モデルがありません。選択待ち', wait_host: '新しい曲を処理するPCに接続できません。復旧待ち', wait_library: 'ライブラリに接続できません。復旧待ち', fetching_n: 'ダウンロード中 {n}%',
  again: 'もう一度予約', skipped: '途中で停止', sung_at: '{t}に歌唱',
  save_name: 'マイリスト名', save_name_queue: '{d}の予約リスト', save_name_history: '{d}の歌唱履歴', saving: '保存中', saved: 'マイリスト「{name}」に保存しました', open_list: 'マイリストを開く', save_failed: 'マイリストを保存できませんでした。もう一度お試しください。',
  reason: { viewer: '観覧で参加しているため、リストの閲覧のみできます。', offline: '接続が切れています。復旧すると操作できます。', item: 'ほかの人の予約を調整できるのは{who}のみです。', remove: 'ほかの人の予約を取り消せるのは{who}のみです。', insert: '割り込み予約できるのは{who}のみです。', skip: '歌っている人がいます。演奏停止できるのは{who}のみです。', reorder: '順番を変更できるのは{who}のみです。', clear: 'リストを全削除できるのは{who}のみです。', lock: '予約を停止できるのは{who}のみです。', save: 'マイリストへの保存にはログインが必要です。' },
} satisfies Same<typeof zh>;
