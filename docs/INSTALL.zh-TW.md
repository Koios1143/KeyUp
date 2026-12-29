# 安裝與部署

[English](INSTALL.md) | 繁體中文

## 快速安裝（Windows）

需要 Windows 10 或 11、網路，以及 30 GB 以上的可用空間。沒有顯示卡也能用，但製作歌曲比較慢。

1. **安裝**：點兩下 `karaoke-<版本>-windows-x64-setup.exe`，依畫面按「下一步」。
   出現「Windows 已保護您的電腦」時，確認檔案來源可信，再按「其他資訊」→「仍要執行」。
2. **開啟 KeyUp，選擇使用情境**：大家一起唱選「客廳」或「派對」，和不在現場的朋友唱選「跟遠方朋友」，只在這台電腦唱選「自己唱」。
3. **建立擁有者帳號**：輸入名稱。PIN 是 6 位以上的數字；要讓手機連線就請設定。
4. **選擇演唱語言與模型**：使用標示「建議」的等級即可。選擇設定完成後下載，下一步會列出全部項目與大小，確認後才開始。
5. **選擇喇叭與麥克風**，完成設定。Windows 詢問是否允許網路連線時，要用手機點歌就按「允許」。
6. **匯入第一首歌**：按「匯入歌曲」，貼上 YouTube 或 Bilibili 網址，或選擇電腦裡的音檔。第一次要等模型與 Python 環境下載完成，依網速可能很久。
7. **手機點歌**：手機連到同一個 Wi-Fi，掃描畫面上的 QR 碼。

不想等下載，或電腦跑不動模型時，在設定 →「匯入」開啟「簡易模式」：新加入的歌不去人聲、不評分，也不需要模型。

遇到問題請看 [README 的常見問題](../README.zh-TW.md#常見問題)。

> **還沒有實際測試**：全新電腦的完整安裝、真實的麥克風、喇叭、擴大機、手機與 iPhone、macOS 與 Linux 桌面版。伺服器版在 Linux、macOS 的安裝步驟與專用主機的步驟，也沒有實際執行的紀錄。

## 詳細說明

- [Windows 桌面版](#windows-桌面版)
- [更新](#更新)
- [macOS 與 Linux 桌面版](#macos-與-linux-桌面版)
- [伺服器版](#伺服器版)
- [Docker 與 NAS](#docker-與-nas)
- [音樂伺服器](#音樂伺服器)
- [HTTPS 與手機麥克風](#https-與手機麥克風)
- [家裡的電腦負責運算](#多台電腦分工)
- [接擴大機或包廂](#接擴大機或包廂)
- [專用主機](#專用主機)
- [手機](#手機)
- [自行建置](#自行建置)
- [數位簽章](#數位簽章)

## Windows 桌面版

安裝檔只安裝到目前的使用者（`%LOCALAPPDATA%\KeyUp`），不需要系統管理員權限，也不會安裝服務或修改防火牆。畫面使用系統內建的 Microsoft Edge WebView2；Windows 11 已內建，Windows 10 沒有時安裝程式會向微軟下載。

模型需要的 Microsoft Visual C++ 執行階段已經附在程式旁邊（`msvcp140*.dll`、`vcruntime140*.dll`），不必另外安裝。使用 zip 版時請完整解壓縮，不要只拿出 exe。

### 會下載什麼

安裝檔只有程式本身。其他東西在需要時才從原作者的網站下載，放在資料夾的 `tools`、`worker-env`、`models`：

| 項目 | 何時 | 大小（約） |
|---|---|---|
| WebView2 | 安裝時，只在電腦沒有時 | 2 MB 的安裝程式，再由它下載 |
| FFmpeg、yt-dlp、Deno | 第一次匯入、搜尋或播放需要時 | 合計 150 MB |
| Python 環境（含 uv） | 有 NVIDIA 顯示卡時需要，隨模型一起下載 | 有 NVIDIA 顯示卡 2.3 GB，沒有 0.5 GB。安裝時要有 9 GB 以上的可用空間 |
| 模型 | 首次設定選擇處理方式後，或在設定的「模型」下載 | 見下表 |

模型的大小依處理方式與演唱語言而定。每種方式都會分開主唱與和聲。預設語言是華語、日文、韓文、英文：

| 處理方式 | 模型（預設四種語言） | 加上工具與 Python 環境（NVIDIA） | 說明 |
|---|---|---|---|
| 快速、均衡（只用處理器） | 約 1.4、2.2 GB | 再加約 0.2 GB | 不需要 Python 環境。歌詞辨識較弱，分離約需歌曲長度三倍的時間 |
| 快速 | 8.2 GB | 約 10.7 GB | 顯示卡記憶體約 4 GB 以上 |
| 均衡 | 9.0 GB | 約 11.4 GB | 顯示卡記憶體約 4 GB 以上 |
| 最佳 | 16.9 GB | 約 19.4 GB | 顯示卡記憶體 10 GB（8 GB 在沒有其他程式使用時也可以）、電腦記憶體 16 GB 以上 |

- 加選台語或粵語：快速與均衡不增加。最佳加台語多 4.7 GB，加粵語多 3.6 GB，兩者都加為 25.2 GB。
- 少選語言可以減少下載。例如只選華語：均衡 5.7 GB、最佳 10.1 GB。
- 使用顯示卡的數字包含讀影片標題的語言模型（1.3 GB），可以在設定 →「模型」→「進階」關閉。
- 其他語言的歌仍可匯入，缺少模型時會先詢問是否下載。
- 分開對唱兩個人聲音的模型是選用的，不包含在上面的大小裡，需要顯示卡。男女對唱用的有 527 MB，禁止商用；同性對唱用的有 630 MB，作者沒有說明授權。在設定 →「模型」→「對唱歌曲（選用）」下載。曲庫裡原有的歌，下載後要在歌曲頁按「重新處理」。

只使用簡易模式（不去人聲、不評分）時，不需要 Python 環境和模型，只需要工具。

Python 環境支援 Windows x64、Linux x86_64 和 Apple 晶片的 Mac。其他平台（例如 ARM 的 NAS、Windows ARM、Intel Mac）不能用顯示卡處理歌曲，可以把製作歌曲交給[另一台電腦](#多台電腦分工)，或使用簡易模式。

安裝檔和 Docker 映像檔都不含模型。每個模型的授權顯示在設定 →「模型」。使用顯示卡的預設組合供個人使用，其中有禁止商用的模型，最佳還有作者未標示授權的模型；要用在營業場所，請見 [README 的「模型與授權」](../README.zh-TW.md#模型與授權)。

大量安裝：`karaoke-<版本>-windows-x64-setup.exe /S` 靜默安裝，`/D=D:\Apps\Karaoke` 指定位置（必須是最後一個參數）。

### 資料放在哪裡

依序採用第一個符合的：

1. `karaoke.exe --data-dir <資料夾>`
2. 環境變數 `KARAOKE_DATA`
3. 執行檔旁邊有名為 `portable` 的檔案：使用同一個資料夾的 `data`
4. 在程式裡選過的資料夾（記在 `%LOCALAPPDATA%\karaoke\location.json`）
5. `%LOCALAPPDATA%\karaoke`

伺服器版只看 `--data`、`KARAOKE_DATA` 和預設位置，不讀 4。

| 內容 | 位置 | 說明 |
|---|---|---|
| `library/` | 可在設定另外指定 | 歌曲，每首約 100–300 MB（估計，依影片畫質而定） |
| `models/`、`worker-env/` | 可在設定的「模型」更改 | 模型與 Python 環境，可重新下載 |
| `worker/`、`tools/` | | 工具，可重新下載 |
| `cache/` | | 下載暫存，可能有數 GB，關閉程式後可以刪除 |
| `karaoke.db`、`settings.json` | | 帳號、成績、設定。**先關閉程式，再備份這兩個檔案和 `library`** |
| `backgrounds/`、`avatars/`、`recordings/` | | 輪播背景、使用者的圖片、錄音。錄音檔只有歌聲，在 KeyUp 播放或匯出時才會加上伴奏。需要時一起備份 |
| `tls/` | | 自簽憑證。刪除後手機要重新安裝憑證 |
| `desktop.json` | | 視窗位置、舞台螢幕 |
| `logs/` | | `desktop.log`、`crash-*.log` |

### 把模型放在其他磁碟

最佔空間的是模型和 Python 環境。要放在其他磁碟，可以在初始設定選擇資料夾，或到設定 →「模型」→「存放位置」更改。歌曲、帳號和設定留在原處。

- 已經下載的檔案會一起搬過去。程式會先複製，確認完整後才刪除舊檔，所以隨時可以停止。搬移期間可以照常唱歌，但不能下載或刪除模型。
- 選擇整個磁碟，或已經有其他檔案的資料夾時，會在裡面建立 `KeyUp` 資料夾。
- 磁碟沒接上時，處理好的歌仍然可以唱，但無法處理新的歌。
- 使用 `--models` 或 `KARAOKE_MODELS` 時，那個資料夾只放模型，而且不能在設定更改。

### 防火牆

選擇「自己唱」時只有本機能連線，不會出現詢問。開放區域網路後，Windows 會自己詢問是否允許。程式不會替你新增規則。選了「取消」之後要改：Windows 安全性 → 防火牆與網路保護 → 允許應用程式通過防火牆 → 勾選 `karaoke` 的「私人」。

Wi-Fi 如果設定為「公用網路」，允許私人網路的規則不會生效。到 設定 → 網路和網際網路 → Wi-Fi → 內容，改為「私人」。

### 開啟檔案與連結

點兩下 `.kara` 歌曲檔會開啟匯入頁並列出裡面的歌，確認後才匯入。程式已經開著時會用同一個視窗。

安裝後，在影音檔按右鍵 →「開啟檔案」會出現這個程式，選擇後直接匯入。原本的預設播放器不會改變。

免安裝版不會寫入登錄檔，所以沒有以上兩項，請把檔案拖進視窗。

`karaoke://` 連結可以從捷徑或其他程式開啟指定頁面：`karaoke://stage`、`karaoke://options`、`karaoke://join/<房號>`、`karaoke://import?url=<網址>`。連結只會開啟頁面，不會自動開始匯入。

### 桌面程式選項

在程式裡按 `Ctrl+,`，或從「執行」開啟 `karaoke://options`。以下預設都關閉：

- 登入 Windows 時啟動
- 顯示系統匣圖示：關閉視窗後繼續執行，從圖示的選單結束
- 啟動後開啟舞台

匯入或演唱時電腦不會睡眠，可以在同一個地方關閉。螢幕關閉的時間依照系統設定，只有舞台正在演唱時會保持開啟。

### 命令列

| 參數 | 說明 |
|---|---|
| `--data-dir <資料夾>` | 使用其他資料夾 |
| `--port <埠號>` | 覆寫設定的埠號，0 為自動選擇 |
| `--autostart` | 登入時啟動用。主視窗縮到工作列；開啟系統匣圖示時不顯示 |
| `--quit` | 讓執行中的程式正常結束 |

## 更新

桌面程式啟動時和每天各向 GitHub 查詢一次有沒有新版本。有的話會詢問要現在更新、稍後，還是略過這個版本，也可以到設定 →「關於」更新。程式會先關閉，裝好後自動重新開啟，歌曲和設定都會保留。不想檢查時，在同一頁關閉「自動檢查新版本」。

- 正在匯入或演唱時不能更新。
- 免安裝版和 `.deb` 套件只會通知，伺服器版不會檢查，都要下載新版後自己取代。
- 0.1.2 以前的版本不會檢查，要手動安裝一次新版。
- 每次更新都用專案的金鑰簽章，並包含版本號。檔案不符就不會安裝。

## macOS 與 Linux 桌面版

| 系統 | 檔案 | 說明 |
|---|---|---|
| macOS 12+，Apple 晶片 | `.dmg` | 尚未簽章與公證。第一次開啟會被擋下，到 系統設定 → 隱私權與安全性 → 強制打開 |
| Debian、Ubuntu 22.04+ | `.deb` | `sudo apt install ./karaoke-*.deb` |
| Arch Linux | 從原始碼建置 | 見下方 |
| 其他 Linux | `.AppImage` | `chmod +x` 後執行；需要 WebKitGTK 4.1 |

**Arch Linux**：從這份原始碼建置套件並安裝，之後由 pacman 管理，播放歌曲影片需要的 GStreamer 外掛也會一併安裝。更新時先 `git pull`，再執行一次相同的指令。

```sh
cd packaging/arch
makepkg -si
```

Arch 套件已在一台電腦（Hyprland、NVIDIA 顯示卡）上建置、安裝並實際唱過。其他版本由 GitHub Actions 設定檔產生，**尚未在實機上測試**。系統需求與畫面操作依文件撰寫，實際情況可能不同。Linux 的網頁元件對影片與音訊的支援較弱，遇到問題時請改用伺服器版加 Chromium。

在 macOS 14 以上、記憶體 16 GB 以上的 Mac，KeyUp 用 GPU 處理歌曲，失敗時自動改用處理器。這項功能只在 GitHub 的虛擬 Mac 上測試，還沒有在真實的 Mac 上試過。不想使用 GPU 時，選擇「快速」預設組，或以 `KARAOKE_MPS=0` 啟動。

在 Linux 上：

- WebKitGTK 需要 GStreamer 外掛才能播放歌曲影片：Arch 為 `gst-libav` 和 `gst-plugins-bad`，Debian、Ubuntu 為 `gstreamer1.0-libav` 和 `gstreamer1.0-plugins-bad`。找不到 H.264 解碼器時，KeyUp 會提醒。
- Wayland 不讓程式決定視窗的位置，所以舞台只有在全螢幕時才會開在你選的螢幕。
- KeyUp 不會修改防火牆。手機連不上而且 ufw 或 firewalld 開著時，QR 碼視窗會列出要執行的指令。

## 伺服器版

一個執行檔，網頁介面包含在裡面。

**Linux（systemd）**

```sh
tar xzf karaoke-server-<版本>-linux-x64.tar.gz
cd karaoke-server
sudo ./install.sh
```

會建立 `karaoke` 使用者與服務，資料在 `/var/lib/karaoke`。額外選項寫在 `/etc/karaoke.env`，例如 `KARAOKE_PORT=8080`，然後 `sudo systemctl restart karaoke`。移除：`sudo ./install.sh --uninstall`。

**macOS**：解壓縮後執行 `./install.sh`，不要用 sudo。

**Windows**：解壓縮後執行 `karaoke-server.exe --headless`。zip 裡的 DLL 要和它放在同一個資料夾。

首次設定只能在主機上進行，或在其他裝置輸入主控台顯示的設定碼。看不到設定碼時：`journalctl -u karaoke | grep 設定碼`。

全部選項：`karaoke-server --help`。

| 環境變數 | 說明 |
|---|---|
| `KARAOKE_DATA`、`KARAOKE_MODELS` | 資料夾、模型資料夾 |
| `KARAOKE_PORT`、`KARAOKE_HTTPS_PORT` | 埠號，預設 7800、7843 |
| `KARAOKE_BIND` | 監聽位址，例如 `0.0.0.0` |
| `KARAOKE_SCENARIO` | 首次啟動的情境：`personal`（自己唱）、`console`（客廳）、`party`（派對）、`friends`（跟遠方朋友）、`server`（伺服器） |
| `KARAOKE_HEADLESS` | `true` 時在主控台顯示設定碼 |
| `KARAOKE_ALLOW_HOST` | 額外允許的網域，以逗號分隔 |
| `KARAOKE_TRUSTED_PROXY` | 在另一台電腦或容器裡的反向代理，以逗號分隔，例如 `192.168.1.5`。只填代理本身的位址，不要填整個網段 |
| `KARAOKE_SHARED_ADDRESS` | 很多人共用的位址，以逗號分隔。來自這些位址的連線一律視為外部。Compose 用它標出 Docker 的閘道；純 TCP 通道在另一台電腦或容器時，也要填通道的位址 |
| `KARAOKE_UNTRUSTED_LOOPBACK` | `true` 時，從本機位址來的連線不視為主機本人。使用純 TCP 通道時必須設定 |

## Docker 與 NAS

映像檔是 `ghcr.io/owenliu0924/keyup`，支援 x86-64 與 ARM64。裡面只有伺服器，模型在第一次設定時選擇。

```sh
docker run -d --name keyup --restart unless-stopped -p 7800:7800 -p 7843:7843 -e KARAOKE_SHARED_ADDRESS=172.17.0.1 -v keyup:/data ghcr.io/owenliu0924/keyup:latest
docker logs keyup | grep "Setup code"
```

開啟 `http://<主機 IP>:7800`，輸入記錄裡的設定碼。使用 Compose：

```sh
curl -LO https://raw.githubusercontent.com/owenliu0924/KeyUp/main/packaging/docker/docker-compose.yml
docker compose up -d
docker compose logs karaoke | grep "Setup code"
```

- 資料存在 volume。要放在指定的資料夾，把 `keyup:/data`（Compose 檔裡是 `data:/data`）改成例如 `/volume1/keyup:/data`，並確認 UID 1000 可以寫入。請保留 30 GB 以上的空間。
- 容器只看得到自己的位址，QR 碼會指向錯誤的地方。請在設定 →「網路與手機」把公開網址填成 `http://<主機 IP>:7800`。
- 聲音從開啟網頁的裝置播放，麥克風也是用那台的。瀏覽器只允許在 HTTPS 使用麥克風：請用 7843 埠，或參考下方的 HTTPS 說明。
- `KARAOKE_SHARED_ADDRESS` 是 Docker 網路的閘道。Docker 會把部分訪客藏在這個位址後面，這些連線一律視為外部。在 Docker Desktop（Windows、macOS）上所有人都是如此，家裡的手機也一樣：訪客要輸入房號（掃描 QR 碼會自動帶入），沒有設定 PIN 的帳號不能從手機登入，所有人共用一份次數限制。Linux 主機以 IPv4 連線時沒有這個限制。
- 不要把 7800 直接開放到網際網路。要對外開放，請使用下方的 Caddy 或 Tailscale，並在路由器只開放 80 與 443。
- Compose 檔使用固定網段 `172.30.78.0/24`，讓伺服器認得 Caddy。和你的網路重複時，把裡面所有的 `172.30.78` 一起改。
- **更新**：先執行 `docker pull ghcr.io/owenliu0924/keyup:latest`，再執行 `docker rm -f keyup` 和第一個指令；使用 Compose 則執行 `docker compose pull && docker compose up -d`。資料會留在 volume 裡。
- **自行建置**：在專案根目錄執行 `docker build -f packaging/docker/Dockerfile -t keyup .`，需要約 10 GB 暫存空間。

使用 NVIDIA 顯示卡時，主機要先安裝驅動程式與 [NVIDIA Container Toolkit](https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html)，並在 `docker run` 加上 `--gpus all`。使用 Compose 則另外下載同一個資料夾的 `docker-compose.cuda.yml`，兩個檔案一起用：`docker compose -f docker-compose.yml -f docker-compose.cuda.yml up -d`。

已在 x86-64 電腦上只用處理器測試：第一次設定、從頭到尾做好一首歌，以及更換容器後資料仍然保留。容器內使用顯示卡、NAS 和 ARM 主機還沒有實際測試。

## 音樂伺服器

已經用音樂伺服器管理歌曲的話，可以讓 KeyUp 搜尋並匯入裡面的歌。到設定 →「匯入」→「音樂伺服器」，按「新增伺服器」。

| 伺服器 | 網址範例 | 登入方式 |
|---|---|---|
| Jellyfin | `http://192.168.1.20:8096` | 使用者名稱與密碼，或 API 金鑰 |
| Navidrome 與其他支援 Subsonic API 的伺服器 | `http://192.168.1.20:4533` | 使用者名稱與密碼 |
| Plex | 用代碼登入時會自動找到，否則填 `http://192.168.1.20:32400` | 在 plex.tv/link 輸入代碼，或填 token |

- 執行 KeyUp 的電腦要連得到這個網址。在 Docker 裡，`localhost` 指的是容器本身，請改填另一台電腦的網址或容器名稱。
- 連接後，在「點歌」與「匯入」頁搜尋時會一起列出伺服器上的歌曲、專輯和播放清單。專輯和播放清單會先讓你選歌，再開始匯入。
- KeyUp 會複製原始檔案，再照一般歌曲處理，不會更動伺服器上的內容。
- 只有擁有者能新增或移除伺服器。可以點網路歌曲的人都能搜尋。
- 密碼不會儲存。KeyUp 只在資料夾的 `music-servers.json` 保存存取權杖（Jellyfin、Plex）或加鹽雜湊（Subsonic）。拿到這個檔案的人就能使用該帳號，建議另外建立只能聆聽和下載的帳號。
- 憑證必須有效。使用自簽憑證時請改填 http 網址，而且只在自己的網路裡使用，因為 http 沒有加密。
- Jellyfin 帳號沒有下載權限時也能使用，KeyUp 會改從串流網址讀取原始檔案。

## 邀請外面的朋友

開一個線上房間，按「邀請朋友」。有三種方式，按鈕旁的「使用說明」（`/help/hosting`）有圖文步驟。

| 方式 | 適合 | 做法 |
|---|---|---|
| 邀請連結 | 偶爾一起唱 | 按一下就好。KeyUp 會啟動 Cloudflare 臨時通道並顯示 https 網址。電腦上沒有 `cloudflared` 時，會先問過你再下載。不用帳號，也不用設定路由器 |
| 自己的網址 | 常常一起唱 | 把通道或反向代理指向 KeyUp，例如 Cloudflare 具名通道，服務填 `http://localhost:7800`。到設定 →「網路與手機」→「公開網址」填入網址，按「檢查」。之後的邀請都用這個網址 |
| 同一個 Wi-Fi | 朋友就在旁邊 | 開啟「區域網路連線」，讓朋友掃描 QR 碼 |

- 邀請連結每次都不同。最後一個線上房間關閉、你按下關閉，或 KeyUp 結束時，連結就失效。Cloudflare 把這種連結定位為測試用途，不保證隨時可用，同時最多 200 個請求。常常唱的話請用自己的網址。
- 經過這兩種網址的內容都會通過 Cloudflare，它的服務條款可能限制大量傳送音訊。
- 從連結進來的人一律當成外部的人，要有房號或帳號。
- 播放時，主機要為每位朋友上傳約 4 Mbps，一首 4 分鐘的歌約 110 MB。上傳 40 Mbps 大約夠 8 位朋友。
- 說話與歌聲直接在裝置之間傳送，有些網路會擋住，歌曲、歌詞與分數不受影響。KeyUp 沒有內建 TURN 伺服器，可以在設定 →「網路與手機」填自己的。
- 朋友連不上時，加入頁的「檢查連線」會說明原因。

## HTTPS 與手機麥克風

瀏覽器只在 https 網址或本機開放麥克風。只用手機點歌與遙控不需要 https。匯出影片和麥克風的規定相同：要用執行 KeyUp 的電腦，或 https 網址。

開唱前就能設定：打開舞台，在準備畫面按「用手機當麥克風」，手機掃描 QR 碼後按「開啟麥克風」。每支手機算一位歌手。手機連不到時，畫面會帶你到「網路與手機」設定。

| 方法 | 適合 | 做法 |
|---|---|---|
| 內建自簽憑證 | 只在家裡使用 | 「客廳」、「派對」與「伺服器」預設開啟，「自己唱」要到設定 →「網路與手機」→「HTTPS 模式」開啟。網址是 `https://<IP>:7843`。每支手機要安裝一次憑證，畫面上有步驟 |
| Tailscale | 不想安裝憑證，或要在外面連回家 | 主機與手機都加入 Tailscale，在設定選擇 Tailscale。憑證由 Tailscale 提供 |
| Caddy | 有自己的網域 | 見下方 |

```sh
KARAOKE_DOMAIN=karaoke.example.com caddy run --config packaging/caddy/Caddyfile
```

同時在設定填寫公開網址 `https://karaoke.example.com`，伺服器才會接受這個網域。Docker：`KARAOKE_DOMAIN=karaoke.example.com KARAOKE_ALLOW_HOST=karaoke.example.com docker compose -f packaging/docker/docker-compose.yml --profile https up -d`。

反向代理在另一台電腦或另一個容器時，加上 `--trusted-proxy <代理的位址>`。沒有設定時，經過它的人一律當成外部的人，家裡的裝置也一樣。

**對網際網路開放前**

- 擁有者的 PIN 至少 6 位。其他裝置連得到這台時，較短的 PIN 無法儲存。其他帳號也建議設定 PIN。
- 建議使用會轉送訪客位址的方式，例如 Cloudflare Tunnel 或 Caddy，伺服器才能分辨每一個人。
- 用純 TCP 通道（例如 frp、ngrok tcp）時，所有人看起來都來自同一個位址，只能共用一份次數限制。有人不斷猜房號時，新的訪客會暫時無法加入；加入過的裝置與已登入的成員不受影響。通道要在同一台電腦上執行，並且一定要加上 `--untrusted-loopback`，否則外部連線會被當成主機本人。加上之後，從本機瀏覽器開啟也需要登入。通道在另一台電腦或容器時，改用 `--shared-address <通道的位址>`，否則外部連線會被當成家裡的裝置。
- 訪客從外面加入需要房號。從外面建立帳號也要房號，而且必須設定 PIN。房號外流時，在房間頁或設定按「換新房號」，已經在裡面的人不受影響。新帳號預設要擁有者核准，可以在設定 →「使用者」關閉「新帳號需要核准」。
- PIN 連續輸入錯誤會鎖定，時間逐次加長。登入過的裝置不受別人輸入錯誤的影響；主機上也可以執行 `karaoke-server --reset-owner-pin` 清除擁有者的 PIN。
- 歌曲的公開傳輸可能需要授權。

## 多台電腦分工

一台電腦就能做完所有事。有其他電腦時，可以分開三項工作，之後隨時能改：

| 工作 | 需要什麼 |
| --- | --- |
| 演唱：播放、麥克風、評分 | 接上螢幕、喇叭與麥克風的那台 |
| 存放歌曲 | 硬碟空間大、常常開著的電腦 |
| 處理新歌 | 有 NVIDIA 顯示卡的電腦 |

每台都安裝這個程式，再到設定 →「多台分工」選擇這台的歌曲放在哪裡、新歌由誰處理。存放和處理可以是同一台，也可以不同台。處理新歌的電腦最多可以連接 8 台，每首歌交給有空的那台。歌曲庫也能把新歌轉交給其他電腦處理。

- **存放歌曲的電腦**：開啟「開放其他電腦使用」和「當作歌曲庫」，產生配對碼。
- **處理新歌的電腦**：開啟「開放其他電腦使用」和「處理新歌」，產生配對碼。
- **演唱的電腦**：在「歌曲存放在另一台」和「新歌由其他電腦處理」輸入網址和配對碼。兩者是同一台時，第二次不需要配對碼。要增加處理的電腦，按「再連接一台」。

演唱的電腦會列出歌曲庫的所有歌。選「全部下載」時會先在背景抓完，連不上歌曲庫也能唱；選「點歌時才下載」則節省空間，第一次點的歌要等下載完成。這時可以用「這台最多保留」限制下載的歌佔多少空間：超過時，先移除最久沒唱的檔案，歌曲仍在清單上，再點就會重新下載。第一次連接歌曲庫時預設為 20 GB。

下面以兩台為例，說明家裡的電腦負責處理、筆電帶到現場時怎麼設定。

### 例：家裡的電腦處理，筆電帶去唱

聚會現場的筆電沒有好的顯示卡，家裡有一台有顯示卡的電腦。兩台都安裝這個程式。現場的電腦自己負責點歌、播放、麥克風和評分，只有匯入新歌時才把工作交給家裡的電腦，所以網路慢也不影響唱歌。

**1. 讓兩台連得到**

建議使用 [Tailscale](https://tailscale.com/download)：兩台都安裝並登入同一個帳號，不需要設定路由器，傳輸全程加密。家裡電腦的 Tailscale 位址（`100.` 開頭）在 Tailscale 選單可以看到。只在同一個 Wi-Fi 使用時不需要這一步。

不要把埠號直接開放到網際網路。程式只接受 https 網址，或 Tailscale、區域網路的位址。

**2. 家裡的電腦**

1. 設定 →「網路與手機」→ 開啟「區域網路連線」。Windows 詢問時選「允許」。
2. 設定 →「模型」→ 選擇等級與演唱語言，下載需要的模型。
3. 設定 →「多台分工」→ 開啟「開放其他電腦使用」和「處理新歌」，產生 6 位數配對碼。配對碼 10 分鐘內有效，輸入錯誤 5 次會作廢。
4. 在同一頁勾選要讓現場電腦下載的歌單。
5. 出門前保持開機並接上電源。Windows 設定 → 系統 → 電源 → 把睡眠改為「永不」，回家後可以改回來。

**3. 現場的電腦**

1. 首次設定選「和其他電腦分工」，或到設定 →「多台分工」→「新歌由其他電腦處理」，輸入家裡電腦的網址（例如 `100.101.102.103:7800`）和配對碼。
2. 出門前在同一頁選歌單，下載到這台。下載中斷後可以繼續，已有的歌會略過。這些歌之後不需要網路。

現場匯入新歌時，影片在家裡下載和處理，完成後把歌曲傳回來。家裡的電腦連不上時，工作會等到恢復連線後繼續，有連接其他處理的電腦時，45 秒後會換一台做；也可以改用簡易模式，或在這台處理（較慢）。替房間點的歌不會一直等：45 秒後仍然沒有電腦能處理，就由現場的電腦自己做。

不再使用時，在家裡電腦的「多台分工」移除現場的電腦。

**只開瀏覽器也可以**：現場的電腦不安裝，直接用瀏覽器開啟家裡伺服器的 https 網址。這樣影片和伴奏全程都從網路傳送，斷線就會停。長時間聚會請用上面的方法。

## 接擴大機或包廂

歌聲由擴大機直接送到喇叭，電腦只提供音樂與畫面。初始設定與設定 →「音訊」都有「麥克風怎麼接」，選一項就會一次設定監聽、效果、消除伴奏、防嘯叫與評分。

| 接法 | 接線 | 選項 | 評分 |
|---|---|---|---|
| 每支麥克風一個聲道 | 麥克風 → 混音器或多聲道錄音介面 → USB → 電腦；電腦音訊輸出 → 擴大機 | 每支麥克風各有一路訊號到電腦 | 每人各自評分 |
| 擴大機的輸出 | 擴大機 REC OUT 或 AUX OUT → 電腦線路輸入；電腦音訊輸出或 HDMI → 擴大機 | 所有麥克風混成一路訊號到電腦 | 一人獨唱可以。兩人以上得到同一個分數 |
| 沒有訊號到電腦 | 電腦只接 HDMI 或 AUX 到擴大機；手機或電腦的麥克風放在現場 | 擴大機沒有訊號到電腦 | 較不準，全部的人同一個分數 |
| 不評分 | 電腦只接 HDMI 或 AUX 到擴大機 | 不收音，只播放 | 無，也不會要求麥克風權限 |

- **回音與效果**：預設由擴大機加，KeyUp 不播放麥克風的聲音。只有每支麥克風各有一路訊號時，可以改由 KeyUp 加殘響與回音，這時要把擴大機的回音關小。從 REC OUT 收音時不要改用 KeyUp 的效果，聲音會繞回來。
- **音量**：主音量調好後就不用再動，音樂與歌聲的比例在擴大機上調整。KeyUp 的輸出不會隨麥克風改變。Windows 與電視的音量也請固定。
- **升降 Key**：請在 KeyUp 調整，不要用擴大機的變調，否則無法消除伴奏，評分也會不準。
- **延遲**：換過接法後，在設定 →「音訊」按「開始校正」。歌詞與評分會照量到的時間對齊。不收音時改用「聲音延遲」手動調整。畫面比聲音慢時調整「畫面延遲」，只有影片不準時調整「影片時間差」。
- **麥克風收現場聲音時**：關閉導唱，手機離喇叭 1 公尺以上。手機要能連到主機的 HTTPS 網址，見[HTTPS 與手機麥克風](#https-與手機麥克風)。包廂沒有共用網路時，用電腦的麥克風或手機的行動熱點。
- **兩人唱不同的旋律時**，共用一路收音的分數會明顯偏低。想各自評分，請讓每支麥克風各有一路訊號。

## 專用主機

**Windows，已安裝桌面版**：按 `Ctrl+,` 開啟桌面程式選項，開啟「登入 Windows 時啟動」與「啟動後開啟舞台」。兩項預設都關閉。

**Windows，伺服器在另一台**：

```powershell
./kiosk.ps1 -Install -Url http://192.168.1.10:7800/stage
```

登入後用 Edge 全螢幕開啟，不需要系統管理員權限，按 Alt+F4 可以離開。要完全鎖住電腦，使用 Windows 專業版的「展台」（設定 → 帳戶 → 其他使用者），選擇 Microsoft Edge 並填入同一個網址。

**Linux**：安裝伺服器版後

```sh
sudo apt install cage chromium
sudo ./kiosk.sh --install
sudo reboot
```

開機後直接顯示舞台，沒有桌面環境。要顯示另一台主機，在 `/etc/karaoke.env` 加上 `KARAOKE_KIOSK_URL=http://192.168.1.10:7800/stage`。Ubuntu 的 Chromium 是 snap 套件，在 cage 下可能無法啟動，建議使用 Debian。

## 手機

用瀏覽器開啟就能使用。要像 App 一樣使用：

- **iPhone**：Safari → 分享 → 加入主畫面。
- **Android**：Chrome → 選單 → 加到主畫面。使用 https 網址時會安裝成 App，並出現在「分享」清單，可以從 YouTube 直接分享網址來點歌。

目前沒有 Android 或 iOS 安裝檔。原因與之後的做法見 [apps/desktop/README.md](../apps/desktop/README.md#phone-app)。

## 自行建置

需要 [Rust](https://rustup.rs) 1.92 以上、[Node.js](https://nodejs.org) 22.12 以上、pnpm 11 以上。空間建議預留 15 GB；同時編譯除錯版與測試時要 25 GB 以上。

| 系統 | 另外需要 |
|---|---|
| Windows | [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) 的「使用 C++ 的桌面開發」 |
| macOS | `xcode-select --install` |
| Debian、Ubuntu | `sudo apt install build-essential pkg-config libasound2-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev patchelf file` |
| Arch Linux | `sudo pacman -S --needed base-devel git rust nodejs pnpm clang alsa-lib webkit2gtk-4.1 gtk3 libayatana-appindicator librsvg gst-libav gst-plugins-bad gst-plugins-good`。要重新建置 WebAssembly 時，另外需要 `rust-wasm` |

```powershell
./scripts/build.ps1                    # Windows
./scripts/build.ps1 -Skip desktop      # 只要伺服器
./scripts/build.ps1 -Jobs 3            # 限制同時編譯的數量
```

```sh
scripts/build.sh                       # macOS、Linux
scripts/build.sh --skip wasm,server --no-bundle   # 只編譯桌面程式，在 target/release/karaoke
```

成品與 `SHA256SUMS.txt` 在 `dist/`。建置網頁前會執行 `scripts/licenses.mjs`，把第三方授權清單寫到 `web/public/licenses.txt`，內容包含套件、模型與工具的授權；遇到 GPL 等不允許的授權會停止。執行中的程式可以在 `/licenses.txt` 看到這份清單。
NSIS 由 Tauri 自動下載到 `%LOCALAPPDATA%\tauri`。Windows 版附帶的 VC++ 執行階段取自這台電腦上 Visual Studio 的 `VC\Redist` 資料夾，建置時會檢查 Microsoft 的簽章並列出版本與 SHA-256。

`.github/workflows/build.yml` 可以在 GitHub 上建置三個平台，推送 `v*` 標籤或手動執行時啟動。

## 數位簽章

目前的檔案**沒有簽章**。影響：

- Windows SmartScreen 會警告，部分防毒軟體可能誤判。沒有免費的解決方法。
- 無法只靠檔案本身確認來源。請用 `SHA256SUMS.txt` 核對：`Get-FileHash <檔案>`。

取得憑證後：

- **Windows**：在 `tauri.conf.json` 的 `bundle.windows` 設定 `certificateThumbprint` 和 `timestampUrl`，或用 `signCommand` 接雲端簽章服務。
- **macOS**：需要 Apple Developer Program。設定環境變數 `APPLE_SIGNING_IDENTITY`、`APPLE_ID`、`APPLE_PASSWORD`、`APPLE_TEAM_ID`，Tauri 會自動簽章與公證。
