//! Text outside the windows (tray and system dialogs), in the order Traditional Chinese, Simplified
//! Chinese, English, Japanese. Text inside the web pages is in web/src/lib/i18n; the wording must
//! be consistent.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const CODES: [&str; 4] = ["zh-Hant", "zh-Hans", "en", "ja"];
static NOW: AtomicUsize = AtomicUsize::new(0);
fn now() -> usize {
    NOW.load(Relaxed)
}
/// Changes the language. `None`: follow the operating system.
pub fn choose(code: Option<&str>) {
    NOW.store(code.and_then(index).unwrap_or_else(|| guess(&system())), Relaxed);
}
pub fn code() -> &'static str {
    CODES[now()]
}
pub fn known(code: &str) -> bool {
    index(code).is_some()
}
fn index(code: &str) -> Option<usize> {
    CODES.iter().position(|c| *c == code)
}
fn guess(l: &str) -> usize {
    let l = l.to_lowercase().replace('_', "-");
    match l.get(..2) {
        Some("zh") if ["hans", "-cn", "-sg"].iter().any(|x| l.contains(x)) => 1,
        Some("zh") => 0,
        Some("ja") => 3,
        _ => 2,
    }
}
#[cfg(windows)]
fn system() -> String {
    // The low 10 bits are the language and the rest is the region; among Chinese, only mainland
    // China and Singapore use Simplified.
    let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    match (id & 0x3ff, id >> 10) {
        (4, 2 | 4) => "zh-cn",
        (4, _) => "zh-tw",
        (0x11, _) => "ja",
        _ => "en",
    }
    .into()
}
#[cfg(target_os = "macos")]
fn system() -> String {
    // The output is a list whose first entry is the current language.
    let out = std::process::Command::new("defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    out.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find(|x| !x.is_empty())
        .unwrap_or("en")
        .into()
}
#[cfg(not(any(windows, target_os = "macos")))]
fn system() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

macro_rules! words { ($($(#[$m:meta])* $name:ident: $a:literal, $b:literal, $c:literal, $d:literal;)*) => { $($(#[$m])* pub fn $name() -> &'static str { [$a, $b, $c, $d][now()] })* } }
words! {
    open: "開啟", "打开", "Open", "開く";
    open_stage: "開啟舞台", "打开舞台", "Open stage", "ステージを開く";
    close_stage: "關閉舞台", "关闭舞台", "Close stage", "ステージを閉じる";
    join: "手機加入 QR 碼", "手机加入二维码", "QR code for phones", "スマホ参加用QRコード";
    stage_display: "舞台顯示器", "舞台显示器", "Stage display", "ステージのディスプレイ";
    auto: "自動選擇", "自动选择", "Automatic", "自動";
    stage_window: "舞台使用獨立視窗", "舞台使用独立窗口", "Stage in its own window", "ステージを別ウィンドウで表示";
    fullscreen: "舞台全螢幕", "舞台全屏", "Stage in full screen", "ステージを全画面表示";
    stage_on_start: "啟動後開啟舞台", "启动后打开舞台", "Open stage at launch", "起動時にステージを開く";
    keep_awake: "匯入或演唱時不讓電腦睡眠", "导入或演唱时不让电脑睡眠", "Keep awake while importing or singing", "追加中と歌唱中はスリープしない";
    autostart_windows: "登入 Windows 時啟動", "登录 Windows 时启动", "Start when I sign in to Windows", "Windowsのサインイン時に起動";
    autostart_other: "登入時啟動", "登录时启动", "Start at login", "ログイン時に起動";
    options: "桌面程式選項", "桌面程序选项", "Desktop options", "デスクトップアプリの設定";
    folders: "開啟資料夾", "打开文件夹", "Open folder", "フォルダーを開く";
    library: "曲庫", "曲库", "Library", "ライブラリ";
    data: "設定與資料", "设置与数据", "Settings and data", "設定とデータ";
    logs: "記錄檔", "日志", "Logs", "ログ";
    quit: "結束", "退出", "Quit", "終了";
    stage: "舞台", "舞台", "Stage", "ステージ";
    awake_reason: "正在匯入歌曲或演唱", "正在导入歌曲或演唱", "Importing songs or singing", "曲の追加中または歌唱中";
    proceed: "繼續", "继续", "Continue", "続ける";
    cancel: "取消", "取消", "Cancel", "キャンセル";
    firewall_title: "允許手機連線", "允许手机连接", "Allow phones to connect", "スマホの接続を許可";
    firewall_body: "接下來 Windows 可能會詢問是否允許這個程式使用網路。\n\n要讓同一個 Wi-Fi 的手機點歌，請選「允許」。選「取消」不影響在這台電腦上演唱，之後可以在 Windows 防火牆設定中更改。", "接下来 Windows 可能会询问是否允许此程序使用网络。\n\n要让同一个 Wi-Fi 的手机点歌，请选“允许”。选“取消”不影响在这台电脑上演唱，之后可以在 Windows 防火墙设置中更改。", "Windows may now ask whether this app can use the network.\n\nChoose Allow so phones on the same Wi-Fi can request songs. Singing on this computer works either way, and you can change this later in Windows Firewall settings.", "このあとWindowsから、ネットワークの使用を許可するか確認される場合があります。\n\n同じWi-Fiのスマホから予約するには「許可」を選びます。「キャンセル」を選んでも、このパソコンでは歌えます。あとからWindowsファイアウォールの設定で変更できます。";
    no_decoder_title: "無法播放影片", "无法播放视频", "Videos can’t be played", "動画を再生できません";
    no_decoder: "這台電腦沒有 H.264 解碼器，舞台不會顯示歌曲的影片。演唱和評分不受影響。\n\n安裝後重新開啟程式：\nArch：sudo pacman -S gst-libav gst-plugins-bad\nDebian、Ubuntu：sudo apt install gstreamer1.0-libav gstreamer1.0-plugins-bad", "这台电脑没有 H.264 解码器，舞台不会显示歌曲的视频。演唱和评分不受影响。\n\n安装后重新打开程序：\nArch：sudo pacman -S gst-libav gst-plugins-bad\nDebian、Ubuntu：sudo apt install gstreamer1.0-libav gstreamer1.0-plugins-bad", "This computer has no H.264 decoder, so the stage won’t show song videos. Singing and scoring still work.\n\nInstall it, then reopen the app:\nArch: sudo pacman -S gst-libav gst-plugins-bad\nDebian, Ubuntu: sudo apt install gstreamer1.0-libav gstreamer1.0-plugins-bad", "H.264デコーダーがないため、ステージに曲の動画が表示されません。歌唱と採点には影響しません。\n\nインストールしてからアプリを開き直してください。\nArch：sudo pacman -S gst-libav gst-plugins-bad\nDebian、Ubuntu：sudo apt install gstreamer1.0-libav gstreamer1.0-plugins-bad";
    move_title: "更改資料夾", "更改文件夹", "Change folder", "フォルダーの変更";
    import_title: "無法匯入檔案", "无法导入文件", "Couldn’t import files", "ファイルを追加できません";
    open_by_hand: "這個系統無法直接開啟歌曲檔。請把檔案拖進匯入頁，或按「選擇檔案」。", "此系统无法直接打开歌曲文件。请把文件拖到导入页，或点“选择文件”。", "This system can’t open song files directly. Drag the file onto the Import page, or use Choose files.", "このシステムでは曲ファイルを直接開けません。追加ページにドラッグするか、「ファイルを選択」から追加します。";
    pick_media: "影片與音樂", "视频与音乐", "Video and music", "動画と音楽";
    move_to: "資料將改放在：\n{to}\n\n程式會重新啟動。原本資料夾裡的歌曲和設定不會搬移，也不會刪除。", "数据将改放在：\n{to}\n\n程序会重新启动。原文件夹里的歌曲和设置不会移动，也不会删除。", "Data will be stored in:\n{to}\n\nThe app will restart. Songs and settings in the current folder are neither moved nor deleted.", "データの保存先：\n{to}\n\nアプリが再起動します。元のフォルダーの曲と設定は、移動も削除もされません。";
    no_sign_in: "請先登入，再匯入檔案。", "请先登录，再导入文件。", "Sign in before importing files.", "ログインしてから追加してください。";
    owner_only: "只有擁有者可以直接匯入這台電腦上的檔案。", "只有所有者可以直接导入这台电脑上的文件。", "Only the owner can import files directly from this computer.", "このパソコンのファイルを直接追加できるのはオーナーだけです。";
    bad_format: "不支援這種檔案格式。", "不支持此文件格式。", "This file format isn’t supported.", "対応していないファイル形式です。";
    not_found: "找不到檔案。", "找不到文件。", "File not found.", "ファイルが見つかりません。";
    too_many: "匯入次數過多，請稍後再試。", "导入次数过多，请稍后再试。", "Too many imports. Try again later.", "追加の回数が多すぎます。しばらくしてからもう一度お試しください。";
    disk_full: "硬碟空間不足。", "磁盘空间不足。", "Not enough disk space.", "ディスクの空き容量が足りません。";
    no_worker: "匯入功能目前無法使用，請到設定檢查模型。", "导入功能目前无法使用，请到设置检查模型。", "Import isn’t available. Check the models in Settings.", "追加機能を使えません。設定でモデルを確認してください。";
    see_logs: "請查看記錄檔。", "请查看日志。", "Check the logs.", "ログを確認してください。";
    more_files: "另外 {n} 個", "另外 {n} 个", "{n} more", "ほか{n}件";
    screen: "螢幕 {n}（{w}×{h}）", "屏幕 {n}（{w}×{h}）", "Display {n} ({w}×{h})", "ディスプレイ{n}（{w}×{h}）";
    crashed: "程式發生錯誤，必須關閉。", "程序出错，必须关闭。", "The app ran into an error and has to close.", "エラーが発生したため、アプリを終了します。";
    crash_log: "錯誤記錄：\n{path}", "错误日志：\n{path}", "Error log:\n{path}", "エラーログ：\n{path}";
    #[cfg(all(windows, feature = "embedded"))]
    no_runtime: "找不到程式附帶的 Microsoft Visual C++ 執行階段，模型無法執行。\n\n請重新安裝；使用可攜版時，請把 zip 完整解壓縮。\n簡易模式與已經處理好的歌曲仍可使用。", "找不到程序自带的 Microsoft Visual C++ 运行时，模型无法运行。\n\n请重新安装；使用便携版时，请完整解压 zip。\n简易模式与已经处理好的歌曲仍可使用。", "The Microsoft Visual C++ runtime that ships with this app is missing, so models can’t run.\n\nReinstall the app. If you use the portable version, extract the whole zip.\nSimple mode and songs that are already processed still work.", "アプリに付属のMicrosoft Visual C++ランタイムが見つからないため、モデルを実行できません。\n\n再インストールしてください。ポータブル版はzipをすべて展開してください。\nかんたんモードと処理済みの曲は使えます。";
    #[cfg(windows)]
    no_webview: "這台電腦沒有 Microsoft Edge WebView2 執行階段，無法顯示畫面。\n\n請到 https://go.microsoft.com/fwlink/p/?LinkId=2124703 下載安裝，再重新開啟程式。", "这台电脑没有 Microsoft Edge WebView2 运行时，无法显示界面。\n\n请到 https://go.microsoft.com/fwlink/p/?LinkId=2124703 下载安装，再重新打开程序。", "This computer doesn’t have the Microsoft Edge WebView2 runtime, which the app needs to show its window.\n\nInstall it from https://go.microsoft.com/fwlink/p/?LinkId=2124703, then open the app again.", "Microsoft Edge WebView2ランタイムがないため、画面を表示できません。\n\nhttps://go.microsoft.com/fwlink/p/?LinkId=2124703 からインストールしてから、アプリを開き直してください。";
}
pub fn autostart() -> &'static str {
    if cfg!(windows) { autostart_windows() } else { autostart_other() }
}
pub fn move_body(to: &str) -> String {
    move_to().replace("{to}", to)
}
pub fn others(n: usize) -> String {
    more_files().replace("{n}", &n.to_string())
}
pub fn display(n: usize, w: u32, h: u32) -> String {
    screen()
        .replace("{n}", &n.to_string())
        .replace("{w}", &w.to_string())
        .replace("{h}", &h.to_string())
}
pub fn import_failed(code: &str, names: &str) -> String {
    let why = match code {
        "unauthorized" => no_sign_in(),
        "forbidden" => owner_only(),
        "unsupported_format" => bad_format(),
        "not_found" => not_found(),
        "rate_limited" => too_many(),
        "disk_full" => disk_full(),
        "worker_unavailable" => no_worker(),
        _ => see_logs(),
    };
    format!("{why}\n\n{names}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows_the_system_language() {
        for (l, n) in [
            ("zh-TW", 0),
            ("zh-Hant-HK", 0),
            ("zh_CN.UTF-8", 1),
            ("zh-Hans-TW", 1),
            ("ja_JP", 3),
            ("en-US", 2),
            ("de", 2),
            ("", 2),
        ] {
            assert_eq!(guess(l), n, "{l}");
        }
        assert!(known("ja") && !known("fr"));
    }
}
