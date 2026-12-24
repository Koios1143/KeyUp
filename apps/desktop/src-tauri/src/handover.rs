//! 把使用者點兩下的 `.kara` 交給匯入頁，和拖進那一頁的結果相同：不必先複製，內容由網頁分段讀取。
use std::path::PathBuf;
use tauri::WebviewWindow;

#[cfg(windows)]
pub fn give(w: &WebviewWindow, files: Vec<PathBuf>, failed: impl FnOnce() + Send + 'static) {
    let r = w.with_webview(move |v| if let Err(e) = unsafe { post(&v, &files) } { tracing::warn!("hand over files: {e}"); failed(); });
    if let Err(e) = r { tracing::error!("hand over files: {e}"); }
}
/// 每個檔案變成網頁裡唯讀的 FileSystemFileHandle，由 bridge.js 接收。
#[cfg(windows)]
unsafe fn post(v: &tauri::webview::PlatformWebview, files: &[PathBuf]) -> windows_core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{COREWEBVIEW2_FILE_SYSTEM_HANDLE_PERMISSION_READ_ONLY, ICoreWebView2_23, ICoreWebView2Environment14, ICoreWebView2ObjectCollectionView};
    use windows_core::{HSTRING, IUnknown, Interface};
    unsafe {
        let page: ICoreWebView2_23 = v.controller().CoreWebView2()?.cast()?;
        let env: ICoreWebView2Environment14 = v.environment().cast()?;
        let mut items = vec![];
        for f in files { items.push(Some(env.CreateWebFileSystemFileHandle(&HSTRING::from(f.as_path()), COREWEBVIEW2_FILE_SYSTEM_HANDLE_PERMISSION_READ_ONLY)?.cast::<IUnknown>()?)); }
        let mut list = None;
        env.CreateObjectCollection(items.len() as u32, items.as_mut_ptr(), &mut list)?;
        let list: ICoreWebView2ObjectCollectionView = list.ok_or_else(windows_core::Error::empty)?.cast()?;
        page.PostWebMessageAsJsonWithAdditionalObjects(&HSTRING::from(r#"{"karaFiles":true}"#), &list)
    }
}
/// 其他系統的網頁元件沒有對應的功能，改請使用者把檔案拖進匯入頁。
#[cfg(not(windows))]
pub fn give(_: &WebviewWindow, _: Vec<PathBuf>, failed: impl FnOnce() + Send + 'static) { failed(); }
