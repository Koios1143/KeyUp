import type zh from '../zh-Hant/common';
import type { Same } from '../index';
export default {
  /** 組合文字時用的標點。 */
  sep: { and: '、', comma: '／', colon: '：', stop: '。', open: '（', close: '）' },
  nav: 'メインメニュー', songs: '曲', import: '追加', room: 'ルーム', settings: '設定', queue: '予約リスト', stage: 'ステージ', remote: 'リモコン', me: 'マイページ',
  host: 'ホスト', host_playing: 'ホストで曲を再生中です。終わるまで試聴はできません', stage_soon: '{n}秒後にステージへ戻ります', stay: 'このページに残る', open_stage: 'ステージを開く', sign_in: 'ログイン', sign_out: 'ログアウト', cancel: 'キャンセル', confirm: 'OK', save: '保存', close: '閉じる', back: '戻る', delete: '削除', edit: '編集', retry: '再試行', more: 'その他', loading: '読み込み中', on: 'オン', off: 'オフ',
  play: '再生', pause: '一時停止', restart: '最初から', skip: '演奏停止', skip_rest: { intro: '前奏をスキップ', interlude: '間奏をスキップ', outro: '後奏をスキップ' }, key: 'キー', key_original: '原曲キー', rate: 'テンポ', mix: 'ミックス', instrumental: '伴奏', lead: 'ガイドボーカル', backing: 'コーラス', mic: 'マイク',
  now_playing: '演奏中', nothing_playing: '演奏中の曲はありません', up_next: '次の曲', getting: '{size}をダウンロード中です。追加した曲は、完了後に順番に処理します。', getting_done: 'ダウンロードが完了しました。曲を追加できます。', getting_failed: '{n}件をダウンロードできませんでした。', getting_label: 'ダウンロードの進行状況', scanning: 'ダウンロードしたファイルをウイルス対策ソフトが検査している可能性があります。終わると自動で再開します。', getting_open: 'ダウンロード内容を見る', offline: 'サーバーとの接続が切れました。再接続中です', not_sent: '接続が切れているため、操作を送信できませんでした。', sent_later: '接続が切れています。復旧後に「{title}」を予約します。', page_failed: 'ページを読み込めませんでした', page_failed_hint: 'ネットワーク接続を確認して、再試行してください。', cannot_connect: 'サーバーに接続できません', cannot_connect_hint: 'ホストが起動していて、この端末と同じネットワークにあることを確認してください。',
  not_found: 'ページが見つかりません', go_songs: '曲一覧へ', songs_count: '{n}曲',
  lang: { unknown: '不明', zh: '中国語', yue: '広東語', nan: '台湾語', ja: '日本語', en: '英語', ko: '韓国語', other: 'その他' },
} satisfies Same<typeof zh>;
