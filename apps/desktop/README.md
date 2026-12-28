# Desktop app

Tauri 2. Runs `kara-server` inside the same process, and the window loads `http://127.0.0.1:<port>`. All screens come from `web/`; this folder has only the splash screen, the window for joining with a phone and the desktop app options (`ui/`).

| File | Contents |
|---|---|
| `src/shell.rs` | Startup, shutdown, sleep prevention, watching for port number and display changes |
| `src/windows.rs` | Main window, stage window, display selection, permissions |
| `src/backend.rs` | The boundary with the server (`Backend`, `Running`) |
| `src/bridge.js` | The `window.karaDesktop` injected into web pages |
| `src/links.rs`, `src/firewall.rs`, `src/paths.rs`, `src/prefs.rs`, `src/logs.rs` | Links and files, firewall status, folders, preferences, logs |
| `src/handover.rs` | Hands a double-clicked `.kara` to the Import page: with a read-only file handle on Windows; on Linux the app answers the page's request to choose a file |
| `src/tray.rs` | System tray icon, off by default |
| `windows/hooks.nsh` | Extra installation and uninstallation steps |

## Features available to web pages

They exist only in the desktop app, so check `'karaDesktop' in window` before use. All functions return a Promise.

| Method | Description |
|---|---|
| `window` | `"main"` or `"stage"` (a string, not a method) |
| `state()` | Version, platform, `portable`, folders, `displays`, `stage_display`, `stage_fullscreen`, `stage_separate`, `stage_on_start`, `stage_open`, `keep_awake`, `tray`, `autostart`, `firewall` (`allowed`, `blocked`, `undecided`, `ufw`, `firewalld`, `unknown`) |
| `set(patch)` | Changes `stage_*`, `keep_awake`, `tray` and `autostart` above. `stage_display` is a display id or `"auto"`. Unrecognized fields fail |
| `openStage()`, `closeStage()` | |
| `setFullscreen(on)` | The current window |
| `showJoin()`, `showOptions()` | The window with the QR code for joining by phone, and the desktop app options window |
| `pickFolder(start?)`, `pickFiles()` | System picker dialogs. `null` and `[]` when canceled |
| `importFiles(paths)` | Imports by path without copying the files. Returns `{ done, failed, code }` |
| `openFolder('library' \| 'data' \| 'logs')` | |
| `changeDataFolder()` | Choose a folder, confirm, restart. Returns `false` when canceled; fails when `data_dir_fixed` |
| `firewallSettings()`, `restart()` | |
| `update.state()`, `update.check()`, `update.install()`, `update.page()` | App update state, check, installation and download page |

Behavior that needs no changes to the web pages:

- With two or more displays, or with "Separate window" turned on, going to `/stage` in the main window opens the stage window instead, and the main window stays on its page.
- A web page's `requestFullscreen()` makes the whole window fullscreen. F11 toggles it.
- Files dropped outside the Import page switch to the Import page, which then handles them.
- The computer does not sleep while importing, downloading playlists from a compute host or playing a song, and for another 5 minutes afterwards. The desktop app does not stop the display from turning off; the stage page keeps the screen on during singing with the web Wake Lock.
- Double-clicking a `.kara` file opens the Import page and lists its contents; it is imported only after the user confirms. If the user has not signed in yet, the file is kept until then.
- Ctrl+, or `karaoke://options` opens the desktop app options.
- The system tray icon, starting at login and opening the stage at startup are all off by default.
- External links open in the system browser.

## Security

- Commands are granted only to the current origin of the server (`windows::grant`), and only to the `main` and `stage` windows. Windows cannot navigate to other sites.
- Web pages cannot pass folder paths to change the data location or open folders; both go through a system dialog or fixed options.
- `karaoke://` links can open only the listed pages.
- The firewall is not modified, and no administrator rights are requested.

## Development and testing

```powershell
../../scripts/dev.ps1 -Demo -Desktop
cargo test --manifest-path src-tauri/Cargo.toml --no-default-features   # Does not compile the server, faster
cargo run --manifest-path src-tauri/Cargo.toml -- --data-dir ../../.cache/desktop-dev --port 0 --demo
```

Build output goes to the root `target/`, shared with the other packages (`.cargo/config.toml`). The desktop app has its own `Cargo.lock`; after the server's dependencies change, the first build updates it automatically.

`KARAOKE_DESKTOP_URL=http://127.0.0.1:5173` makes the window connect to an already running server instead; only local addresses are accepted. `KARAOKE_LOG` is the log level.

Icons are generated from `web/public/icon.svg`: `pnpm tauri icon ../../web/public/icon.svg -o src-tauri/icons`, then delete `ios`, `android`, `Square*` and `StoreLogo.png`.

The product name is in `kara-core::PRODUCT_NAME`. When renaming, also change `productName` in `tauri.conf.json` and `web/public/manifest.webmanifest` together with `manifest.zh-Hant.webmanifest`, `manifest.zh-Hans.webmanifest` and `manifest.ja.webmanifest` next to it; a test checks `productName`.

## Phone app

For now the web version (PWA) is the main option, and no Android or iOS version is built. This development machine has no Android SDK or NDK, so an APK has never actually been built.

Findings of the evaluation:

- A phone is not suited to running the server and the import flow, so a phone app would only be a shell that connects to the host. Compared with the PWA, it would add: recording without installing a certificate, finding the host automatically (mDNS), and the share menu.
- The desktop app cannot be compiled directly into a phone version: the system tray, single instance and global window management do not exist there. A separate `apps/mobile` would have to be created, holding only a splash screen (enter a URL, scan a QR code, list the hosts found) and the same `web/dist`.
- The web pages would load from `http://tauri.localhost`, which is not the origin of the host. `BASE` in `web/src/lib/api/client.ts` and the WebSocket address would have to be configurable, and the host would need `--allow-origin http://tauri.localhost`.
- There are reports of unresolved problems with recording in WKWebView on iOS, and installing on a phone requires a paid developer account.

Environment needed for Android:

```sh
# JDK 17, Android SDK Platform 36, Build-Tools, Platform-Tools, NDK (side by side), CMake
export JAVA_HOME=... ANDROID_HOME=... NDK_HOME="$ANDROID_HOME/ndk/<version>"
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
pnpm tauri android init
pnpm tauri android build --apk --target aarch64
```

`AndroidManifest.xml` needs `RECORD_AUDIO`, `MODIFY_AUDIO_SETTINGS` and `INTERNET`; connecting to an http host on the local network requires allowing cleartext traffic in `network_security_config`; `minSdkVersion` 24.

## Known limitations

- The installers have no operating system code signature. Update files are signed separately with the project's key (`src/update.rs`): a check runs after startup and then daily, and a download starts only with the user's consent. The portable version and the `.deb` only lead to the download page.
- Crash logs contain only Rust errors. For crashes caused by web components or graphics drivers, see Windows Event Viewer.
- Changing folders does not move the old data.
- macOS has only the configuration files and has not been tested on real hardware. Linux has been used for actual singing only on Arch (Hyprland, NVIDIA graphics card).
- Wayland does not let programs set window positions: the display of the stage can be chosen only in fullscreen, and window positions are not remembered.
