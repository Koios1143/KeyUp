export default {
  title: '歌單', mine: '我的歌單', shared: '其他人分享的歌單', create: '新增歌單', create_do: '建立', name: '歌單名稱', name_required: '請輸入歌單名稱', edit: '編輯歌單', visibility: '誰可以使用', cover_hint: '封面由前四首歌組成，調整順序就會改變。',
  vis: { private: '只有自己', shared: '大家可看', open: '大家可編輯' }, vis_hint: { private: '其他人看不到這張歌單。', shared: '同一台主機的人都能查看與點歌，只有你能修改。', open: '同一台主機的成員都能加歌、排序與移除。' },
  empty: '還沒有歌單', empty_hint: '把要唱的歌先排好，到時候可以整張加入待唱清單。', empty_guest: '目前沒有共享的歌單', sign_in_hint: '登入後可以建立自己的歌單。', load_failed: '無法載入歌單', gone: '找不到這張歌單', gone_hint: '可能已被刪除，或不再分享。', back: '所有歌單',
  summary: '{n} 首，{t}', by: '{name} 建立', ready: '{ready} / {n} 首可以唱', no_songs: '這張歌單還沒有歌曲', no_songs_hint: '從曲庫加入，或匯入新的歌曲。', no_songs_view: '建立者還沒有加入歌曲。',
  play: '全部點歌', shuffle: '隨機點歌', export: '匯出', add_songs: '加入歌曲', import: '匯入新歌曲', select: '選取', select_done: '完成', select_all: '全選', select_none: '取消全選', selected: '已選 {n} 首', select_one: '選取「{title}」', add_selected: '點歌', remove_selected: '移除', to_other: '加入其他歌單',
  queued_n: '已加入 {n} 首到待唱清單', queued_some: '已加入 {n} 首，另外 {m} 首因重複、已達上限或清單已滿而未加入', queued_none: '沒有加入任何歌曲', not_ready: '尚未可以播放', nothing_ready: '還沒有可以唱的歌曲',
  delete: '刪除歌單', delete_q: '刪除「{name}」？', delete_h: '無法復原。歌曲仍會保留在曲庫。', deleted: '已刪除「{name}」', removed: '已從歌單移除「{title}」', removed_n: '已從歌單移除 {n} 首', undo: '復原', more: '「{title}」的更多操作', move: '調整「{title}」的順序，可用上下方向鍵',
  dup: '有 {n} 首重複的歌曲', dup_clean: '移除重複', dup_h: '保留每首歌最前面的一筆。', key_auto: '自動', key_hint: '從這張歌單點歌時使用。自動會依演唱者的音域建議。', key_use_auto: '改回自動', next: '插播', remove: '從歌單移除',
  failed: '匯入失敗', see_import: '查看匯入', readonly: '只有建立者可以修改這張歌單。', readonly_guest: '訪客只能查看與點歌。',
  search: '搜尋曲庫', search_none: '曲庫沒有符合「{q}」的歌曲', in_list: '已在歌單', add_one: '加入「{title}」', add_again: '再加一次「{title}」', added: '已加入「{title}」', more_results: '顯示更多',
  add_to: '加入歌單', add_to_n: '將 {n} 首歌加入歌單', new_and_add: '建立並加入', added_to: '已加入「{name}」', added_to_n: '已加入 {n} 首到「{name}」', exists: '「{name}」已經有這首歌', exists_n: '「{name}」已經有其中 {n} 首', add_anyway: '仍要加入', skip_dups: '略過重複的歌', no_editable: '還沒有可以加入的歌單', guest_add: '登入後才能把歌曲加入歌單。',
  exp: { title: '匯出歌曲檔', hint: '產生一個 .kara 檔。在另一台電腦匯入後可以直接演唱，不需要重新處理。', video: '包含影片', original: '包含原曲', original_hint: '保留後可以在另一台電腦重新分離人聲。', size: '{n} 首，大約 {size}', skipped: '還在處理的 {n} 首不會包含。', go: '匯出', started: '已開始下載', started_some: '已開始下載，有 {n} 首無法匯出', guest: '登入後才能匯出。' },
};
