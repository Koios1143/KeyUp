import type zh from '../zh-Hant/playlists';
import type { Same } from '../index';
export default {
  title: 'マイリスト', mine: '自分のマイリスト', shared: 'ほかの人の共有マイリスト', create: 'マイリストを作成', create_do: '作成', name: 'マイリスト名', name_required: 'マイリスト名を入力してください', edit: 'マイリストを編集', visibility: '公開範囲', cover_hint: '先頭の4曲のジャケットが表紙になります。順番を変えると表紙も変わります。',
  vis: { private: '自分のみ', shared: '全員が閲覧', open: '全員が編集' }, vis_hint: { private: 'ほかの人には表示されません。', shared: '同じホストの全員が閲覧と予約をできます。編集できるのは自分だけです。', open: '同じホストのメンバー全員が、曲の追加、並べ替え、削除をできます。' },
  empty: 'マイリストがありません', empty_hint: '歌う曲を並べておくと、まとめて予約できます。', empty_guest: '共有されているマイリストはありません', sign_in_hint: 'ログインすると、自分のマイリストを作成できます。', load_failed: 'マイリストを読み込めません', gone: 'マイリストが見つかりません', gone_hint: '削除されたか、共有が終了した可能性があります。', back: 'マイリスト一覧',
  summary: '{n}曲、{t}', by: '作成者：{name}', ready: '{n}曲中{ready}曲を歌えます', no_songs: '曲がありません', no_songs_hint: 'ライブラリの曲か、新しい曲を追加できます。', no_songs_view: '作成者がまだ曲を追加していません。',
  play: 'すべて予約', shuffle: 'シャッフル予約', export: '書き出し', add_songs: 'ライブラリから追加', import: '新しい曲を追加', select: '選択', select_done: '完了', select_all: 'すべて選択', select_none: '選択を解除', selected: '{n}曲を選択中', select_one: '「{title}」を選択', add_selected: '予約', remove_selected: '削除', to_other: '別のマイリストに追加',
  queued_n: '{n}曲を予約しました', queued_some: '{n}曲を予約しました。重複、上限、または予約リストの満杯により、{m}曲は予約できませんでした', queued_none: '予約した曲はありません', not_ready: 'まだ再生できません', nothing_ready: '歌える曲がまだありません',
  delete: 'マイリストを削除', delete_q: '「{name}」を削除しますか？', delete_h: '元に戻せません。曲はライブラリに残ります。', deleted: '「{name}」を削除しました', removed: '「{title}」をマイリストから削除しました', removed_n: '{n}曲をマイリストから削除しました', undo: '元に戻す', more: '「{title}」のその他の操作', move: '「{title}」の順番を変更。上下の方向キーでも操作できます',
  dup: '重複が{n}曲あります', dup_clean: '重複を削除', dup_h: '各曲とも、最も上にあるものを残します。', key_auto: '自動', key_hint: 'このマイリストから予約するときに使います。「自動」では、歌う人の音域に合うキーになります。', key_use_auto: '自動に戻す', next: '割り込み', remove: 'リストから削除',
  failed: '追加失敗', see_import: '追加の状況を見る', readonly: 'このマイリストを編集できるのは作成者のみです。', readonly_guest: 'ゲストは閲覧と予約のみできます。',
  search: 'ライブラリを検索', search_none: '「{q}」に一致する曲がありません', in_list: '追加済み', add_one: '「{title}」を追加', add_again: '「{title}」をもう一度追加', added: '「{title}」を追加しました', more_results: 'もっと見る',
  add_to: 'マイリストに追加', add_to_n: '{n}曲をマイリストに追加', new_and_add: '作成して追加', added_to: '「{name}」に追加しました', added_to_n: '{n}曲を「{name}」に追加しました', exists: 'この曲はすでに「{name}」にあります', exists_n: '{n}曲はすでに「{name}」にあります', add_anyway: 'それでも追加', skip_dups: '重複をスキップ', no_editable: '追加できるマイリストがありません', guest_add: 'マイリストへの追加にはログインが必要です。',
  exp: { title: '曲ファイルの書き出し', hint: '.karaファイルを作成します。別のPCで追加すると、処理し直さずにすぐ歌えます。', video: '動画を含める', original: '原曲を含める', original_hint: '含めておくと、別のPCでボーカルを分離し直せます。', size: '{n}曲、約{size}', skipped: '処理中の{n}曲は含まれません。', go: '書き出す', started: 'ダウンロードを開始しました', started_some: 'ダウンロードを開始しました。{n}曲は書き出せませんでした', guest: '書き出しにはログインが必要です。' },
} satisfies Same<typeof zh>;
