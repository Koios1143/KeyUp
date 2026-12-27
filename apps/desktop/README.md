# 桌面程式

Tauri 2。把 `kara-server` 跑在同一個程序內，視窗載入 `http://127.0.0.1:<埠>`。畫面全部來自 `web/`，這裡只有啟動畫面、手機加入視窗和桌面程式選項（`ui/`）。

| 檔案 | 內容 |
|---|---|
| `src/shell.rs` | 啟動、收尾、防睡眠、監看埠號與螢幕變化 |
| `src/windows.rs` | 主視窗、舞台視窗、螢幕選擇、權限 |
| `src/backend.rs` | 與伺服器的邊界（`Backend`、`Running`） |
| `src/bridge.js` | 注入網頁的 `window.karaDesktop` |
| `src/links.rs`、`src/firewall.rs`、`src/paths.rs`、`src/prefs.rs`、`src/logs.rs` | 連結與檔案、防火牆狀態、資料夾、偏好、記錄 |
| `src/handover.rs` | 把點兩下的 `.kara` 交給匯入頁：Windows 用唯讀檔案代號，Linux 由程式回答網頁的選檔要求 |
| `src/tray.rs` | 系統匣圖示，預設關閉 |
| `windows/hooks.nsh` | 安裝與移除的附加步驟 |

## 網頁可以使用的功能

只在桌面程式裡存在，使用前先檢查 `'karaDesktop' in window`。全部回傳 Promise。

| 方法 | 說明 |
|---|---|
| `window` | `"main"` 或 `"stage"`（字串，不是方法） |
| `state()` | 版本、資料夾、`displays`、`stage_display`、`stage_fullscreen`、`stage_separate`、`stage_on_start`、`stage_open`、`keep_awake`、`tray`、`autostart`、`firewall`（`allowed`、`blocked`、`undecided`、`ufw`、`firewalld`、`unknown`） |
| `set(patch)` | 修改上面 `stage_*`、`keep_awake`、`tray`、`autostart`。`stage_display` 為螢幕 id 或 `"auto"`。不認得的欄位會失敗 |
| `openStage()`、`closeStage()` | |
| `setFullscreen(on)` | 目前這個視窗 |
| `showJoin()`、`showOptions()` | 手機加入 QR 碼視窗、桌面程式選項視窗 |
| `pickFolder(start?)`、`pickFiles()` | 系統選擇視窗。取消時為 `null`、`[]` |
| `importFiles(paths)` | 以路徑匯入，不複製檔案。回傳 `{ done, failed, code }` |
| `openFolder('library' \| 'data' \| 'logs')` | |
| `changeDataFolder()` | 選資料夾、確認、重新啟動。取消回 `false`；`data_dir_fixed` 時會失敗 |
| `firewallSettings()`、`restart()` | |

不需要改網頁就有的行為：

- 有兩個以上的螢幕或開啟「舞台使用獨立視窗」時，主視窗前往 `/stage` 會改為開啟舞台視窗，主視窗留在原頁。
- 網頁的 `requestFullscreen()` 會讓整個視窗全螢幕。F11 切換。
- 在匯入頁以外放下檔案，會切到匯入頁並交給它處理。
- 匯入、從運算主機下載歌單、歌曲播放時，電腦不會睡眠，結束後再等 5 分鐘。桌面程式不阻止螢幕關閉；舞台頁在演唱時會用網頁的 Wake Lock 讓螢幕保持開啟。
- 點兩下 `.kara` 會開啟匯入頁並列出內容，由使用者確認後才匯入。還沒登入時會先留著。
- Ctrl+, 或 `karaoke://options` 開啟桌面程式選項。
- 系統匣圖示、登入時啟動、啟動後開啟舞台預設都關閉。
- 外部連結用系統瀏覽器開啟。

## 安全

- 命令只授權給伺服器目前的來源（`windows::grant`），而且只有 `main`、`stage` 兩個視窗。視窗不能導向其他網站。
- 網頁不能指定資料夾路徑來更改資料位置或開啟資料夾；都經過系統視窗或固定選項。
- `karaoke://` 連結只能開啟列出的頁面。
- 不修改防火牆，不要求系統管理員權限。

## 開發與測試

```powershell
../../scripts/dev.ps1 -Demo -Desktop
cargo test --manifest-path src-tauri/Cargo.toml --no-default-features   # 不編譯伺服器，較快
cargo run --manifest-path src-tauri/Cargo.toml -- --data-dir ../../.cache/desktop-dev --port 0 --demo
```

編譯輸出和其他套件共用根目錄的 `target/`（`.cargo/config.toml`）。桌面程式有自己的 `Cargo.lock`；伺服器的相依改變後，第一次編譯會自動更新它。

`KARAOKE_DESKTOP_URL=http://127.0.0.1:5173` 讓視窗改接已經在執行的伺服器，只接受本機位址。`KARAOKE_LOG` 為記錄等級。

圖示由 `web/public/icon.svg` 產生：`pnpm tauri icon ../../web/public/icon.svg -o src-tauri/icons`，然後刪除 `ios`、`android`、`Square*`、`StoreLogo.png`。

產品名稱在 `kara-core::PRODUCT_NAME`。改名時還要改 `tauri.conf.json` 的 `productName` 和 `web/public/manifest.webmanifest`；前者有測試檢查。

## 手機 App

目前以網頁版（PWA）為主，沒有建置 Android 或 iOS 版。這台開發機沒有 Android SDK 與 NDK，所以沒有實際建置過 APK。

評估結果：

- 手機不適合執行伺服器與匯入流程，手機 App 只會是連到主機的外殼。相較於 PWA，多出來的是：不需要安裝憑證就能收音、自動尋找主機（mDNS）、分享選單。
- 桌面程式不能直接編譯成手機版：系統匣、單一執行、全域視窗管理都不存在。要另外建立 `apps/mobile`，只放啟動畫面（輸入網址、掃描 QR、列出找到的主機）與同一份 `web/dist`。
- 網頁從 `http://tauri.localhost` 載入，不是主機的來源。需要讓 `web/src/lib/api/client.ts` 的 `BASE` 與 WebSocket 位址可以設定，並在主機加上 `--allow-origin http://tauri.localhost`。
- iOS 的 WKWebView 收音有尚未解決的問題回報，需要付費的開發者帳號才能安裝到手機。

Android 需要的環境：

```sh
# JDK 17、Android SDK Platform 36、Build-Tools、Platform-Tools、NDK（side by side）、CMake
export JAVA_HOME=... ANDROID_HOME=... NDK_HOME="$ANDROID_HOME/ndk/<版本>"
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
pnpm tauri android init
pnpm tauri android build --apk --target aarch64
```

`AndroidManifest.xml` 要加 `RECORD_AUDIO`、`MODIFY_AUDIO_SETTINGS`、`INTERNET`；連到區網的 http 主機要在 `network_security_config` 允許明文連線；`minSdkVersion` 24。

## 已知限制

- 安裝檔沒有作業系統的數位簽章。更新檔另外用專案的金鑰簽章（`src/update.rs`）：啟動後與之後每天檢查一次，使用者同意才下載。免安裝版與 `.deb` 只會帶到下載頁面。
- 當機記錄只包含 Rust 的錯誤。網頁元件或顯示卡驅動造成的當機，請看 Windows 事件檢視器。
- 更改資料夾不會搬移舊資料。
- macOS 只有設定檔，沒有在實機上測試。Linux 只在 Arch（Hyprland、NVIDIA 顯示卡）上實際唱過。
- Wayland 不讓程式決定視窗的位置：舞台只有全螢幕時能指定螢幕，也不會記得視窗的位置。
