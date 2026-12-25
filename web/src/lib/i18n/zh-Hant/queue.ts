export default {
  which: { title: '這是哪首歌？', hint: '不回答也會照常處理，可以唱時自動加入待唱清單。', own: '都不是，自己輸入', no_artist: '沒有讀到歌手', artist_h: '不確定可以留空', done: '歌名已設為「{title}」' },
  ask: { add: '點這首歌？', next: '插播這首歌？', always: '以後直接點歌，不再詢問' },
  tabs: '清單內容', waiting: '待唱', history: '紀錄', empty: '待唱清單沒有歌曲', empty_hint: '點歌後會依序排在這裡。', to_songs: '選歌', no_history: '還沒有演唱紀錄', no_history_hint: '唱完或切掉的歌會列在這裡，可以再次點歌。',
  total: '{n} 首，約 {t}', ends: '預計 {t} 結束', hour_min: '{h} 小時 {m} 分', min: '{m} 分鐘', now: '正在播放', ready: '準備中', left: '剩餘 {t}', paused: '已暫停', at: '約 {t}', at_label: '預計 {t} 開始',
  undo: '復原', shuffle: '洗牌', save_as: '存成歌單', lock: '暫停點歌', unlock: '恢復點歌', clear: '清空', clear_q: '清空待唱清單的 {n} 首歌？', clear_h: '清空後仍可復原。', locked: '已暫停點歌', locked_member: '訪客目前不能點歌，成員不受影響。', locked_owner: '目前只有擁有者能點歌。', locked_guest: '主持人已暫停點歌，請稍後再試。',
  open_item: '設定「{title}」', settings: '這首歌的設定', requested: '{name} 點歌', play_now: '立即播放', play_next: '移到下一首', remove: '刪除', removed: '已刪除「{title}」', is_next: '已經是下一首',
  singers: '演唱者', singers_hint: '最多 4 人，依選取順序分配分部。', guest_add: '加入訪客', guest_name: '訪客名稱', guest_rename: '更改{name}的名稱', guest_full: '訪客人數已達上限，請從清單選擇現有的訪客。', part: '{part} 部', share_mic: '共用一支麥克風', share_mic_hint: '輪流使用同一支麥克風時開啟。所有人得到同一個分數。', share_mic_host: '主機設定為所有人共用一支麥克風。', more: '更多', scoring: '評分', scoring_hint: '關閉後不顯示音高與分數，也不列入成績。', no_melody: '這首歌沒有音高譜，不能評分。', scoring_off: '主機關閉了評分。', simple: '簡易模式的歌沒有音高譜，不能評分。', rate_tag: '速度 {n}%', key_tag: 'Key {k}', no_score_tag: '不評分',
  open_n: '待唱清單，{n} 首', processing: '處理中', processing_n: '處理中 {n}%', joining: '完成後自動加入待唱清單', wait_gpu: '等待顯示卡', wait_queue: '排隊中', wait_model: '下載模型中', wait_choice: '缺少模型，等待選擇', wait_host: '連不上處理新歌的電腦，等待恢復', wait_library: '連不上歌曲庫，等待恢復', fetching_n: '下載中 {n}%',
  again: '再次點歌', skipped: '已切歌', sung_at: '{t} 演唱',
  save_name: '歌單名稱', save_name_queue: '{d} 待唱清單', save_name_history: '{d} 演唱紀錄', saving: '儲存中', saved: '已存成歌單「{name}」', open_list: '開啟歌單', save_failed: '無法儲存歌單，請再試一次。',
  reason: { viewer: '目前是觀看身分，只能查看清單。', offline: '連線中斷，恢復後即可操作。', item: '調整別人點的歌限{who}使用。', remove: '刪除別人點的歌限{who}使用。', insert: '插播限{who}使用。', skip: '有人正在演唱，切歌限{who}使用。', reorder: '調整順序限{who}使用。', clear: '清空清單限{who}使用。', lock: '暫停點歌限{who}使用。', save: '登入後才能存成歌單。' },
};
