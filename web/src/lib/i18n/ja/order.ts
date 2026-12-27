import type zh from '../zh-Hant/order';
import type { Same } from '../index';
export default {
  title: '選曲', link_failed: 'このリンクを読み込めません。{why}', search_failed: '{p} を検索できません。もう一度検索', search_again: 'もう一度検索', library: 'ライブラリ', web: 'ネット', web_note: '初めての曲は準備に約2分かかります',
  nth: '{n}番目', nth_label: '「{title}」は{n}番目です。表示', playing: '演奏中',
  placed: '{n}番目に予約しました', placed_next: '次の曲に予約しました',
  soon: '約{n}分で歌えます。順番までに準備が終わらない場合は、後ろの曲を先に歌います。', later: '準備が終わると歌えます。順番までに終わらない場合は、後ろの曲を先に歌います。', kept: '歌い終わった後もライブラリに残ります。',
  keep: '歌い終わったらライブラリに残す', keep_h: '次回は準備なしで歌えます', to_next: '次に歌う', cast: '歌う人を選ぶ',
  
  status: { failed: '準備できませんでした', ready: '歌えます', checked: '歌詞確認済み', checking: '歌声を聴いて歌詞を確認中', preparing: '準備中', mins: '約{n}分', unsure: '歌詞が不確かです。選んでください', no_lyrics: '歌詞なし', hidden: '歌詞は非表示' },
  count: '{n} / {m}曲', left: 'あと{n}曲予約できます', left_none: '予約の上限です。1曲歌うと次を予約できます', full: '予約リストがいっぱいです',
  lyrics: {
    title: '歌詞を選ぶ', heard: '歌声と比べた結果', unheard: 'まだ歌声と比べていません。曲の長さが近い順です', match: '一致 {n}%', current: '使用中', same: '長さは同じ', longer: '{n}秒長い', shorter: '{n}秒短い',
    sync: { word: '1文字ごと', line: '1行ごと', none: '時間なし' }, use: 'これを使う', preview: 'プレビュー', preview_close: '閉じる', choose: '選択', transcribe: '歌声から書き起こす', transcribe_h: '正しい歌詞が見つからないとき', hide: '歌詞を表示しない', hide_h: '動画に字幕があるとき', show: '歌詞を表示する',
    paste: '自分で貼り付ける', paste_h: 'テキストまたはLRC', paste_do: '貼り付け', paste_ph: '歌詞全体を貼り付け', more: 'ほかの歌詞を探す', more_ph: '曲名か歌手名', searching: '歌詞を検索中', found_none: 'ほかの歌詞は見つかりませんでした',
    applied: '「{name}」の歌詞に変更しました', pasted: '貼り付けた歌詞に変更しました', hidden: '歌詞を非表示にしました', shown: '歌詞を表示します', working: '「{name}」の歌詞に変更中　{n}%', working_own: '歌詞を変更中　{n}%', working_h: '終わると自動で切り替わります。閉じてもかまいません。', failed: 'この歌詞に変更できませんでした。{why}',
    edited: 'この歌詞は手動で編集されています。ほかの歌詞を選ぶと編集内容は失われます。', undo: '直前の変更を元に戻す', undone: '元に戻しました', full: '曲名や言語を直す、ほかの歌詞を検索', no_access: 'この曲の歌詞を変更できるのはメンバーです。', load_failed: '歌詞を読み込めません',
  },
  list: { title: '曲を選ぶ', limit: '一度に追加できるのは{n}曲までです（オーナーの設定）。', limit_left: 'あと{n}曲予約できます。', in_library: 'ライブラリにあります', picked: '{n} / {m}曲を選択', picked_free: '{n}曲を選択', add: '予約に追加', reading: 'リストを読み込み中', reading_link: 'リンクを読み込み中', none: 'このリンクに予約できる曲はありません', added: '{n}曲を予約しました', from_list: 'この動画は再生リストの曲です', open_list: 'リストから曲を選ぶ', dup: '予約済み' },
} satisfies Same<typeof zh>;
