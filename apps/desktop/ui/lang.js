// Texts of the windows that belong to the desktop app itself. The source is English, followed by
// Traditional Chinese, Simplified Chinese and Japanese.
const WORDS = {
  Starting: ["啟動中", "启动中", "起動中"],
  Retry: ["重試", "重试", "再試行"],
  "Use another folder": [
    "改用其他資料夾",
    "改用其他文件夹",
    "別のフォルダーを使う",
  ],
  "Open logs": ["開啟記錄檔", "打开日志", "ログを開く"],
  "Error details": ["錯誤內容", "错误内容", "エラーの内容"],
  "Folder not found": [
    "找不到資料夾",
    "找不到文件夹",
    "フォルダーが見つかりません",
  ],
  "Couldn’t start": ["無法啟動", "无法启动", "起動できません"],
  "Songs and settings are stored in {path}, which can’t be opened right now. If it’s on an external drive, connect the drive and retry.":
    [
      "歌曲和設定放在 {path}，目前無法開啟。如果在外接硬碟上，請接上後重試。",
      "歌曲和设置放在 {path}，目前无法打开。如果在移动硬盘上，请连接后重试。",
      "曲と設定の保存先 {path} を開けません。外付けドライブの場合は、接続してから再試行してください。",
    ],
  "The server didn’t start. Retry, and check the logs if it still fails.": [
    "伺服器沒有啟動。請重試；如果仍然失敗，請查看記錄檔。",
    "服务器没有启动。请重试；如果仍然失败，请查看日志。",
    "サーバーが起動しませんでした。再試行しても起動しない場合は、ログを確認してください。",
  ],
  "Can’t write to this folder. Choose another location.": [
    "無法寫入這個資料夾，請選擇其他位置。",
    "无法写入此文件夹，请选择其他位置。",
    "このフォルダーには書き込めません。別の場所を選んでください。",
  ],
  "QR code for phones": [
    "手機加入 QR 碼",
    "手机加入二维码",
    "スマホ参加用QRコード",
  ],
  "Scan to join": [
    "掃描 QR 碼加入",
    "扫描二维码加入",
    "QRコードを読み取って参加",
  ],
  "QR code with the join address": [
    "加入網址的 QR 碼",
    "加入网址的二维码",
    "参加用URLのQRコード",
  ],
  Room: ["房號", "房间号", "ルーム番号"],
  "Open firewall settings": [
    "開啟防火牆設定",
    "打开防火墙设置",
    "ファイアウォールの設定を開く",
  ],
  "Only this computer can connect": [
    "目前只有這台電腦可以連線",
    "目前只有这台电脑可以连接",
    "接続できるのはこのパソコンだけです",
  ],
  "Turn on “Local network access” under Network in Settings to let phones on the same Wi-Fi join.":
    [
      "在設定的「網路與手機」開啟「區域網路連線」後，同一個 Wi-Fi 的手機就能加入。",
      "在设置的“网络与手机”开启“局域网连接”后，同一个 Wi-Fi 的手机就能加入。",
      "設定の「ネットワーク」で「LAN接続」をオンにすると、同じWi-Fiのスマホから参加できます。",
    ],
  "Open settings": ["開啟設定", "打开设置", "設定を開く"],
  "Windows Firewall is blocking this app, so phones can’t connect. Allow it on private networks in the firewall settings.":
    [
      "Windows 防火牆封鎖了這個程式，手機連不上。請在防火牆設定中允許它使用私人網路。",
      "Windows 防火墙阻止了此程序，手机连不上。请在防火墙设置中允许它使用专用网络。",
      "Windowsファイアウォールでブロックされているため、スマホから接続できません。ファイアウォールの設定で、プライベートネットワークでの使用を許可してください。",
    ],
  "The phone must be on the same Wi-Fi as this computer. If Windows asks about network access, choose Allow.":
    [
      "手機要和這台電腦在同一個 Wi-Fi。如果 Windows 詢問是否允許連線，請選「允許」。",
      "手机要和这台电脑连同一个 Wi-Fi。如果 Windows 询问是否允许连接，请选“允许”。",
      "スマホをこのパソコンと同じWi-Fiに接続します。Windowsから許可を求められたら「許可」を選びます。",
    ],
  "The phone must be on the same Wi-Fi as this computer. If it can’t connect, check that the router isn’t isolating devices.":
    [
      "手機要和這台電腦在同一個 Wi-Fi。連不上時，請確認路由器沒有開啟裝置隔離。",
      "手机要和这台电脑连同一个 Wi-Fi。连不上时，请确认路由器没有开启 AP 隔离。",
      "スマホをこのパソコンと同じWi-Fiに接続します。つながらない場合は、ルーターのプライバシーセパレーターがオフか確認してください。",
    ],
  "The phone must be on the same Wi-Fi as this computer. A firewall is on. If the phone can’t connect, run this in a terminal:":
    [
      "手機要和這台電腦在同一個 Wi-Fi。這台電腦開著防火牆，連不上時請在終端機執行：",
      "手机要和这台电脑连同一个 Wi-Fi。这台电脑开着防火墙，连不上时请在终端运行：",
      "スマホをこのパソコンと同じWi-Fiに接続します。ファイアウォールが有効です。つながらない場合は、ターミナルで次を実行してください：",
    ],
  "Couldn’t get the join address": [
    "無法取得加入網址",
    "无法获取加入网址",
    "参加用URLを取得できません",
  ],
  "The server isn’t responding. Retrying.": [
    "伺服器沒有回應，正在重試。",
    "服务器没有响应，正在重试。",
    "サーバーが応答しません。再試行しています。",
  ],
  "Desktop options": [
    "桌面程式選項",
    "桌面程序选项",
    "デスクトップアプリの設定",
  ],
  Running: ["執行", "运行", "動作"],
  "Start at login": ["登入時啟動", "登录时启动", "ログイン時に起動"],
  "Show a tray icon": [
    "顯示系統匣圖示",
    "显示系统托盘图标",
    "通知領域にアイコンを表示",
  ],
  "Keeps running after the window is closed. Quit from the icon’s menu.": [
    "關閉視窗後繼續執行，從圖示的選單結束。",
    "关闭窗口后继续运行，从图标的菜单退出。",
    "ウィンドウを閉じても動作を続けます。終了はアイコンのメニューから行います。",
  ],
  "Keep awake while importing or singing": [
    "匯入或演唱時不讓電腦睡眠",
    "导入或演唱时不让电脑睡眠",
    "追加中と歌唱中はスリープしない",
  ],
  "The display still turns off as set in the system.": [
    "螢幕關閉的時間仍依照系統設定。",
    "屏幕关闭的时间仍按系统设置。",
    "画面が消えるまでの時間はシステムの設定に従います。",
  ],
  Stage: ["舞台", "舞台", "ステージ"],
  "Open stage at launch": [
    "啟動後開啟舞台",
    "启动后打开舞台",
    "起動時にステージを開く",
  ],
  "Useful when this computer is only for singing.": [
    "這台電腦專門用來唱歌時適合開啟。",
    "这台电脑专门用来唱歌时适合开启。",
    "カラオケ専用のパソコンに向いています。",
  ],
  "Full screen": ["全螢幕", "全屏", "全画面表示"],
  "Separate window": ["使用獨立視窗", "使用独立窗口", "別ウィンドウで表示"],
  "With a second display, the main window stays free for picking songs.": [
    "接了第二個螢幕時，主視窗留著點歌。",
    "连接第二个屏幕时，主窗口留着点歌。",
    "2台目のディスプレイがあるとき、メインウィンドウで選曲を続けられます。",
  ],
  Display: ["顯示器", "显示器", "ディスプレイ"],
  Folder: ["資料夾", "文件夹", "フォルダー"],
  Open: ["開啟", "打开", "開く"],
  Change: ["更改", "更改", "変更"],
  Automatic: ["自動選擇", "自动选择", "自動"],
  "Display {n} ({w}×{h})": [
    "螢幕 {n}（{w}×{h}）",
    "屏幕 {n}（{w}×{h}）",
    "ディスプレイ{n}（{w}×{h}）",
  ],
  "Couldn’t save.": ["無法儲存。", "无法保存。", "保存できません。"],
  "Couldn’t read the current options.": [
    "無法讀取目前的選項。",
    "无法读取目前的选项。",
    "現在の設定を読み込めません。",
  ],
};
const COLUMN = { "zh-Hant": 0, "zh-Hans": 1, ja: 2 }[window.__lang];
const t = (s, p = {}) =>
  (WORDS[s]?.[COLUMN] ?? s).replace(/\{(\w+)\}/g, (_, k) => p[k] ?? "");
if (COLUMN !== undefined) {
  document.documentElement.lang = window.__lang;
  document.title = t(document.title);
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const n = walk.currentNode,
      s = n.data.trim();
    if (WORDS[s]) n.data = n.data.replace(s, t(s));
  }
  for (const e of document.querySelectorAll("[alt]")) e.alt = t(e.alt);
}
