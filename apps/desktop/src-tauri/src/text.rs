//! 視窗外的文案（系統匣與系統對話框）。網頁內的文案在 web/src/lib/i18n。
pub const OPEN: &str = "開啟";
pub const OPEN_STAGE: &str = "開啟舞台";
pub const CLOSE_STAGE: &str = "關閉舞台";
pub const JOIN: &str = "手機加入 QR 碼";
pub const STAGE_DISPLAY: &str = "舞台顯示器";
pub const AUTO: &str = "自動選擇";
pub const STAGE_WINDOW: &str = "舞台使用獨立視窗";
pub const FULLSCREEN: &str = "舞台全螢幕";
pub const STAGE_ON_START: &str = "啟動後開啟舞台";
pub const KEEP_AWAKE: &str = "匯入或演唱時不讓電腦睡眠";
pub const AUTOSTART: &str = if cfg!(windows) { "登入 Windows 時啟動" } else { "登入時啟動" };
pub const OPTIONS: &str = "桌面程式選項";
pub const FOLDERS: &str = "開啟資料夾";
pub const LIBRARY: &str = "曲庫";
pub const DATA: &str = "設定與資料";
pub const LOGS: &str = "記錄檔";
pub const QUIT: &str = "結束";
pub const STAGE: &str = "舞台";
pub const AWAKE_REASON: &str = "正在匯入歌曲或演唱";
pub const CONTINUE: &str = "繼續";
pub const CANCEL: &str = "取消";
pub const FIREWALL_TITLE: &str = "允許手機連線";
pub const FIREWALL_BODY: &str = "接下來 Windows 可能會詢問是否允許這個程式使用網路。\n\n要讓同一個 Wi-Fi 的手機點歌，請選「允許」。選「取消」不影響在這台電腦上演唱，之後可以在 Windows 防火牆設定中更改。";
pub const MOVE_TITLE: &str = "更改資料夾";
pub const IMPORT_TITLE: &str = "無法匯入檔案";
pub const OPEN_BY_HAND: &str = "這個系統無法直接開啟歌曲檔。請把檔案拖進匯入頁，或按「選擇檔案」。";
pub const PICK_MEDIA: &str = "影片與音樂";
pub fn move_body(to: &str) -> String { format!("資料將改放在：\n{to}\n\n程式會重新啟動。原本資料夾裡的歌曲和設定不會搬移，也不會刪除。") }
pub fn import_failed(code: &str, names: &str) -> String {
    let why = match code {
        "unauthorized" => "請先登入，再匯入檔案。",
        "forbidden" => "只有擁有者可以直接匯入這台電腦上的檔案。",
        "unsupported_format" => "不支援這種檔案格式。",
        "not_found" => "找不到檔案。",
        "rate_limited" => "匯入次數過多，請稍後再試。",
        "disk_full" => "硬碟空間不足。",
        "worker_unavailable" => "匯入功能目前無法使用，請到設定檢查模型。",
        _ => "請查看記錄檔。",
    };
    format!("{why}\n\n{names}")
}
#[cfg(all(windows, feature = "embedded"))]
pub const NO_RUNTIME: &str = "找不到程式附帶的 Microsoft Visual C++ 執行階段，模型無法執行。\n\n請重新安裝；使用可攜版時，請把 zip 完整解壓縮。\n簡易模式與已經處理好的歌曲仍可使用。";
#[cfg(windows)]
pub const NO_WEBVIEW: &str = "這台電腦沒有 Microsoft Edge WebView2 執行階段，無法顯示畫面。\n\n請到 https://go.microsoft.com/fwlink/p/?LinkId=2124703 下載安裝，再重新開啟程式。";
