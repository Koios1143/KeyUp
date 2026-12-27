/** 點歌、待唱狀態、選歌詞與整份歌單。 */
export default {
  title: '點歌', link_failed: '讀不到這個連結。{why}', search_failed: '搜尋不到 {p}，按這裡再找一次', search_again: '再找一次', library: '曲庫', web: '網路', web_note: '第一次點要準備約 2 分鐘',
  nth: '第 {n} 首', nth_label: '「{title}」排在第 {n} 首，查看', playing: '播放中',
  placed: '已排在第 {n} 首', placed_next: '已排到下一首',
  soon: '約 {n} 分鐘後可以唱，還沒準備好就輪到時，會先唱後面的歌。', later: '準備好就可以唱，還沒準備好就輪到時，會先唱後面的歌。', kept: '唱完會留在曲庫。',
  keep: '唱完留在曲庫', keep_h: '下次點就不用再準備', to_next: '排到下一首', cast: '選演唱者',
  
  status: { failed: '無法準備這首歌', ready: '可以唱', checked: '歌詞已核對', checking: '正在聽歌曲核對歌詞', preparing: '準備中', mins: '約 {n} 分鐘', unsure: '歌詞不確定，請選一份', no_lyrics: '沒有歌詞', hidden: '不顯示歌詞' },
  count: '{n} / {m} 首', left: '你還可以點 {n} 首', left_none: '你點的歌已達上限，唱完一首才能再點', full: '待唱清單已滿',
  lyrics: {
    title: '選歌詞', heard: '聽過歌聲後的比對結果', unheard: '還沒有聽過歌聲，先依歌曲長度排序', match: '相符 {n}%', current: '目前使用', same: '長度相同', longer: '長 {n} 秒', shorter: '短 {n} 秒',
    sync: { word: '逐字', line: '逐句', none: '沒有時間' }, use: '用這份', preview: '預覽', preview_close: '收起', choose: '選擇', transcribe: '照歌聲聽寫', transcribe_h: '找不到正確歌詞時使用', hide: '不顯示歌詞', hide_h: '影片本身有字幕時使用', show: '顯示歌詞',
    paste: '自己貼上', paste_h: '純文字或 LRC', paste_do: '貼上', paste_ph: '貼上完整歌詞', more: '找其他歌詞', more_ph: '歌名或歌手', searching: '正在搜尋歌詞', found_none: '沒有找到其他歌詞',
    applied: '已換成「{name}」的歌詞', pasted: '已換成你貼上的歌詞', hidden: '已改為不顯示歌詞', shown: '已恢復顯示歌詞', working: '正在換上「{name}」的歌詞　{n}%', working_own: '正在換上歌詞　{n}%', working_h: '完成後自動換上，現在可以關閉。', failed: '無法換上這份歌詞。{why}',
    edited: '這份歌詞手動修改過，換另一份會取代修改的內容。', undo: '復原上一次更換', undone: '已復原', full: '修改歌名、語言或搜尋其他歌詞', no_access: '這首歌的歌詞由成員更換。', load_failed: '無法讀取歌詞',
  },
  list: { title: '選擇歌曲', limit: '一次最多加入 {n} 首，由擁有者設定。', limit_left: '你還可以點 {n} 首。', in_library: '已在曲庫', picked: '已選 {n} / {m}', picked_free: '已選 {n} 首', add: '加入待唱', reading: '正在讀取歌單', reading_link: '正在讀取連結', none: '這個連結沒有可以點的歌', added: '已加入 {n} 首', from_list: '這部影片屬於播放清單', open_list: '選擇清單中的歌曲', dup: '已在待唱清單' },
};
