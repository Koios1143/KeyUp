import type zh from '../zh-Hant/error';
import type { Same } from '../index';
export default {
  not_found: '見つかりません。すでに削除された可能性があります。', invalid_input: '入力内容が正しくありません。確認してもう一度お試しください。', unauthorized: 'ログインが必要です。', forbidden: 'この操作を行う権限がありません。', conflict: 'ほかの人が内容を更新しました。再読み込みしてください。', rate_limited: '操作が多すぎます。時間をおいて再試行してください。', offline: '接続できません。ネットワークを確認してください。',
  source_unavailable: '動画にアクセスできません。削除されたか、非公開になった可能性があります。', source_needs_login: 'この動画の視聴にはログインが必要です。設定でこのサイトのCookieを登録してください。', source_geo_blocked: 'この動画は、現在の地域では視聴できません。', source_tool_outdated: 'ダウンロードツールの更新が必要です。設定で更新してから再試行してください。', unsupported_format: '対応していないファイル形式です。',
  disk_full: '空き容量が不足しています。空きを増やしてから再試行してください。', gpu_out_of_memory: 'GPUのメモリが不足しています。GPUを使うほかのアプリを終了するか、小さいモデルに変更してください。', model_missing: '必要なモデルがありません。設定でダウンロードしてください。', model_failed: 'モデルの処理に失敗しました。再試行するか、ログを確認してください。', worker_unavailable: 'モデルサービスが応答しないため、再起動しています。', lyrics_not_found: '歌詞が見つかりません。手動で貼り付けられます。',
  audio_device_unavailable: 'オーディオデバイスを使用できません。接続を確認するか、別のデバイスを選択してください。', feature_disabled: 'この機能はオフになっています。設定でオンにできます。', file_held: 'ダウンロードしたファイルをほかのアプリが使用しています。多くはウイルス対策ソフトの検査によるものです。時間をおいて再試行してください。ファイルは保持されます。', cancelled: 'キャンセルしました。', internal: '予期しないエラーが発生しました。再試行してください。',
  queue_duplicate: 'この曲はすでに予約されています。', queue_limit: '予約できる曲数の上限に達しています。1曲歌うと、また予約できます。', queue_full: '予約リストがいっぱいです。', queue_locked: '現在、予約を停止しています。', song_not_ready: 'この曲は処理中です。完了すると予約できます。', room_full: 'ルームが満員です。',
  room_limit: '作成できるオンラインルームの上限に達しています。使わないルームを閉じてください。', removed_from_room: '主催者がルームから退出させました。5分間は再参加できません。', room_closed: '主催者がルームを閉じました。',
  file_too_large: 'ファイルが大きすぎます。小さいファイルを選択してください。', song_too_long: 'この曲は長さの上限を超えています。', background_limit: 'スライドショーに使えるファイルは200個までです。不要なものを削除してください。',
  room_code_required: '外部ネットワークからの参加には、正しいルーム番号が必要です。番号はステージに表示されます。', approval_pending: 'オーナーの承認待ちです。承認まではゲストの権限で予約と歌唱ができます。', pin_too_short: 'ほかの端末から接続できる場合、オーナーのPINは6桁以上にしてください。', too_many_connections: 'この端末またはネットワークからの接続が多すぎます。ほかのタブを閉じて再試行してください。', tools_missing: '先に検索と動画用のツールをダウンロードする必要があります。', upload_quota: 'アップロードの上限に達しています。曲の追加が終わってから再試行してください。',
} satisfies Same<typeof zh>;
