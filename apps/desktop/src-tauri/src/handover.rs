//! 把使用者點兩下的 `.kara` 交給匯入頁，和拖進那一頁的結果相同：不必先複製，內容由網頁分段讀取。
use std::path::PathBuf;
use tauri::WebviewWindow;

#[cfg(windows)]
pub fn give(w: &WebviewWindow, files: Vec<PathBuf>, failed: impl FnOnce() + Send + 'static) {
    let r = w.with_webview(move |v| {
        if let Err(e) = unsafe { post(&v, &files) } {
            tracing::warn!("hand over files: {e}");
            failed();
        }
    });
    if let Err(e) = r {
        tracing::error!("hand over files: {e}");
    }
}
/// 每個檔案變成網頁裡唯讀的 FileSystemFileHandle，由 bridge.js 接收。
#[cfg(windows)]
unsafe fn post(v: &tauri::webview::PlatformWebview, files: &[PathBuf]) -> windows_core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_FILE_SYSTEM_HANDLE_PERMISSION_READ_ONLY, ICoreWebView2_23,
        ICoreWebView2Environment14, ICoreWebView2ObjectCollectionView,
    };
    use windows_core::{HSTRING, IUnknown, Interface};
    unsafe {
        let page: ICoreWebView2_23 = v.controller().CoreWebView2()?.cast()?;
        let env: ICoreWebView2Environment14 = v.environment().cast()?;
        let mut items = vec![];
        for f in files {
            items.push(Some(
                env.CreateWebFileSystemFileHandle(
                    &HSTRING::from(f.as_path()),
                    COREWEBVIEW2_FILE_SYSTEM_HANDLE_PERMISSION_READ_ONLY,
                )?
                .cast::<IUnknown>()?,
            ));
        }
        let mut list = None;
        env.CreateObjectCollection(items.len() as u32, items.as_mut_ptr(), &mut list)?;
        let list: ICoreWebView2ObjectCollectionView =
            list.ok_or_else(windows_core::Error::empty)?.cast()?;
        page.PostWebMessageAsJsonWithAdditionalObjects(
            &HSTRING::from(r#"{"karaFiles":true}"#),
            &list,
        )
    }
}
/// 網頁要求選擇檔案時，直接回答這些檔案，不顯示選擇視窗。網頁只拿得到這幾個檔案的內容。
#[cfg(target_os = "linux")]
pub fn give(w: &WebviewWindow, files: Vec<PathBuf>, failed: impl FnOnce() + Send + 'static) {
    use std::{cell::Cell, rc::Rc, time::Duration};
    use webkit2gtk::{FileChooserRequestExt, WebViewExt, glib::object::ObjectExt};
    let page = w.clone();
    let r = w.with_webview(move |v| {
        // GTK 的字串必須是 UTF-8。
        let Some(paths) =
            files.iter().map(|f| f.to_str().map(str::to_owned)).collect::<Option<Vec<_>>>()
        else {
            return failed();
        };
        let (v, asked) = (v.inner(), Rc::new(Cell::new(false)));
        let answer = {
            let asked = asked.clone();
            move |_: &webkit2gtk::WebView, r: &webkit2gtk::FileChooserRequest| {
                // 只回答第一次，之後由使用者自己選。
                if asked.replace(true) {
                    return false;
                }
                r.select_files(&paths.iter().map(String::as_str).collect::<Vec<_>>());
                true
            }
        };
        let id = v.connect_run_file_chooser(answer);
        if let Err(e) = page.eval("window.__karaHost?.choose()") {
            tracing::warn!("hand over files: {e}");
        }
        glib::timeout_add_local_once(Duration::from_secs(3), move || {
            v.disconnect(id);
            if !asked.replace(true) {
                tracing::warn!("hand over files: the page did not ask for them");
                failed();
            }
        });
    });
    if let Err(e) = r {
        tracing::error!("hand over files: {e}");
    }
}
/// 其他系統的網頁元件沒有對應的功能，改請使用者把檔案拖進匯入頁。
#[cfg(not(any(windows, target_os = "linux")))]
pub fn give(_: &WebviewWindow, _: Vec<PathBuf>, failed: impl FnOnce() + Send + 'static) {
    failed();
}
