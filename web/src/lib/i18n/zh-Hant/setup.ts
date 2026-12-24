export default {
  title: '初始設定', step: '第 {n} 步，共 {total} 步', next: '下一步', skip: '略過', finish: '完成設定', back: '上一步', more: '往下還有內容',
  code: { title: '輸入設定碼', hint: '你正在從其他裝置設定。設定碼顯示在主機的畫面或主控台。', label: '設定碼', wrong: '設定碼不正確。', many: '嘗試太多次，請稍後再試。', go: '繼續', other: '從其他裝置設定', other_hint: '在手機開啟 {url}，輸入設定碼 {code}。' },
  scenario: {
    title: '這台主機要怎麼用？', hint: '這會決定預設值，之後都能修改。', needs: '需要',
    console: { l: '主機接電視', h: '在客廳或包廂使用，大家用手機點歌。', n: '電視、喇叭、麥克風' }, personal: { l: '自己使用', h: '在這台電腦前唱歌與練習。', n: '耳機或喇叭、麥克風（選用）' }, server: { l: '架設伺服器', h: '主機不接螢幕，大家用自己的裝置連線演唱。', n: '長時間開機的電腦或 NAS' },
  },
  owner: { title: '建立擁有者帳號', hint: '擁有者可以修改設定與管理使用者。', name: '名稱', name_default: '擁有者', pin: 'PIN（選填）', pin_need: 'PIN', pin_personal: '6 位以上的數字。之後可以在設定中加上。', pin_shared: '6 位以上的數字。沒有 PIN 時，擁有者只能在這台主機上登入。', pin_remote: '6 位以上的數字。從其他裝置設定時必須填寫。', again: '重新整理後 PIN 已清除，要使用請再輸入一次。' },
  model: { title: '選擇處理歌曲的模型', hint: '匯入歌曲時用來分離人聲、核對歌詞與分析旋律。', detecting: '正在偵測硬體', recommended: '建議', langs: '演唱語言', langs_hint: '只下載選取語言需要的模型。', when: '下載時間', now: '設定完成後下載（約 {size}）', now_hint: '下一步會列出全部項目，確認後才下載。', plan_failed: '無法取得下載清單。可以重試，或之後再到設定下載。', later: '稍後再下載', later_hint: '匯入歌曲之前，到設定的「模型」下載。', nospace: '剩餘空間只有 {free}，不足以下載 {need}。請選擇較低的等級，或稍後再下載。', failed: '無法偵測硬體，請自行選擇。', gpu: '{name}，{gb} GB', nogpu: '沒有獨立顯示卡', host: '由另一台電腦處理', host_h: '交給有顯示卡的電腦。這台負責播放、麥克風與評分。', host_where: '在那台電腦的「設定 → 分享運算」查看。', host_later: '沒有配對碼可以留空，之後到設定的「模型」連接。', simple: '只用簡易模式', simple_h: '不分離人聲、不評分，只放音樂、影片和歌詞。不下載模型。', ram: '記憶體 {n} GB', disk: '剩餘空間 {n} GB' },
  audio: { title: '聲音與麥克風', hint: '選擇麥克風的接法與聲音裝置，之後可以在設定的「音訊」修改。', output: '輸出裝置', mic: '麥克風', no_mic: '不使用麥克風' },
  done: { title: '設定完成', hint: '用手機掃描 QR 碼，就能點歌與遙控。', hint_local: '現在可以匯入歌曲或選歌。', hint_first: '曲庫還沒有歌曲，可以匯入第一首歌。', hint_songs: '曲庫已有 {n} 首歌，現在就能點歌。', pair_failed: '無法連接另一台電腦，可能是配對碼過期或連不到。請重新連接：', import: '匯入歌曲', songs: '前往歌曲', url: '或在瀏覽器輸入' },
  busy: '正在儲存設定', partial: '部分設定沒有套用，請到「設定」檢查。', taken: '這台主機已經完成設定', taken_hint: '請用擁有者帳號登入。', failed: '無法完成設定',
};
