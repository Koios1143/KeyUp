<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/logo-light.svg">
    <img src="docs/assets/logo-dark.svg" width="440" alt="KeyUp">
  </picture>
</p>

<h1 align="center">KeyUp Karaoke</h1>

<p align="center"><b>可以自己架設的卡拉OK系統。貼上 YouTube、Bilibili 網址或放入自己的音檔，就會自動去除人聲、尋找並核對歌詞、逐字對時、產生音高譜，唱的時候即時顯示音高並評分。</b></p>

<p align="center">
  <a href="https://github.com/owenliu0924/KeyUp/releases/latest"><img src="https://img.shields.io/github/v/release/owenliu0924/KeyUp?style=flat-square&label=Release&color=ff9ec0" alt="最新版本"></a>
  <img src="https://img.shields.io/badge/Core-Rust-CE422B.svg?style=flat-square&logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/Web-Svelte_5-FF3E00.svg?style=flat-square&logo=svelte&logoColor=white" alt="Svelte 5">
  <img src="https://img.shields.io/badge/Desktop-Tauri_2-24C8DB.svg?style=flat-square&logo=tauri&logoColor=white" alt="Tauri 2">
  <img src="https://img.shields.io/badge/GPU_worker-Python-3776AB.svg?style=flat-square&logo=python&logoColor=white" alt="Python">
  <img src="https://img.shields.io/badge/License-MIT_or_Apache--2.0-555555.svg?style=flat-square" alt="License">
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="#安裝windows">安裝</a> · <a href="#模型與授權">模型與授權</a>
</p>

<p align="center">
  <img src="docs/assets/songs.webp" width="100%" alt="選歌畫面：選中的歌鋪滿整個畫面，右側是歌曲清單、難度與最佳成績。">
</p>

- 介面有繁體中文、簡體中文、英文與日文，每個人可以各自選擇。
- 電腦、電視、手機都用同一套介面。手機掃描 QR 碼就能點歌與遙控，不需要安裝 App。
- 支援華語、粵語、台語、日文、英文、韓文。台語的自動辨識較弱，可能需要自己提供歌詞。
- 所有資料都在你的電腦上。只有搜尋歌曲、抓取歌詞、下載歌曲和模型，以及每天檢查一次新版本時會連線到外部。檢查新版本可以關閉。

<p align="center">
  <img src="docs/assets/showcase.webp" width="100%" alt="KeyUp 的舞台、選歌與手機畫面。舞台上是附假名與羅馬音的大字歌詞和音高線，背景是歌曲影片。">
</p>

## 目前的狀態

目前只在一台 Windows 電腦和一台 Arch Linux 筆電上實際唱過。以下**還沒有實際測試**，可能遇到問題：

- 真實場地的喇叭、擴大機與混音器
- 用手機當麥克風，以及 iPhone
- macOS 桌面版、真實 Mac 的 GPU，以及 Arch 以外的 Linux 桌面版
- 在 Docker 容器裡使用顯示卡，以及 NAS 和 ARM 主機
- 在全新的電腦上從頭安裝到能唱歌

音高、評分、消除漏音與防嘯叫是用錄音和模擬的房間測量的。

## 安裝（Windows）

到 [Releases](https://github.com/owenliu0924/KeyUp/releases/latest) 下載。另外也有 macOS（Apple 晶片）與 Linux 的檔案，但還沒有在實際的電腦上測試過。

1. 執行 `karaoke-<版本>-windows-x64-setup.exe`。不需要系統管理員權限。
   安裝檔還沒有數位簽章，Windows 可能顯示「Windows 已保護您的電腦」。確認檔案來源後，選「其他資訊」→「仍要執行」。
2. 開啟程式，選擇使用情境，建立擁有者帳號。
3. 選擇演唱語言與模型等級，確認清單後下載。
4. 選擇喇叭與麥克風，完成設定，匯入第一首歌。

逐步說明見 [docs/INSTALL.zh-TW.md](docs/INSTALL.zh-TW.md)。安裝檔只有程式本身，模型、FFmpeg、yt-dlp 和 Python 環境在需要時才下載，大小見[會下載什麼](docs/INSTALL.zh-TW.md#會下載什麼)。

不想安裝：解壓縮 `karaoke-<版本>-windows-x64-portable.zip`，執行 `karaoke.exe`。資料放在同一個資料夾的 `data`，可以整個搬走。

Docker 映像檔是 `ghcr.io/owenliu0924/keyup`。macOS、Linux、Docker、NAS 與自行建置的方法在 [docs/INSTALL.zh-TW.md](docs/INSTALL.zh-TW.md)。

## 五種使用情境

第一次啟動時選擇，之後隨時可以在設定 →「使用情境」切換。每個情境會記得你改過的設定。

| 情境 | 適合 | 預設 |
|---|---|---|
| 自己唱 | 在電腦前練唱 | 只有這台電腦能連線 |
| 客廳 | 接電視或喇叭 | 手機可以點歌；開喇叭唱時消除漏音、自動抑制嘯叫 |
| 派對 | 很多人輪流唱 | 和客廳相同，另外會自動接下一首 |
| 跟遠方朋友 | 每個人在自己家 | 用邀請連結加入線上房間，同時唱同一首 |
| 伺服器 | NAS、沒有螢幕的主機 | 其他裝置用瀏覽器連線；開放線上房間與 API |

接了第二個螢幕時，舞台會開在另一個螢幕，原本的視窗留著點歌。按 `Ctrl+,` 開啟桌面程式選項，可以更改使用的螢幕、全螢幕、登入時啟動、系統匣圖示，以及啟動後直接開啟舞台。後面三項預設關閉。

## 線上房間與 skin

- **線上房間**：朋友用瀏覽器開啟邀請連結，就能和你同時唱同一首。有等候室、即時排名和一起看的成績，也可以只旁觀。架設方式見[安裝說明](docs/INSTALL.zh-TW.md)。
- **skin**：可以換顏色、背景、評價圖片、字型、音效與 CSS。做法見 [docs/SKINS.md](docs/SKINS.md)（英文）。

## 接力、對唱、錄音與匯出影片

- **接力**：點歌時選兩個人以上，再選「接力」，2–8 人輪流唱同一首。可以每句換人、每段換人、隨機，或自己分配。每個人只計自己的句子，另外有全隊平均。
- **對唱**：加裝選用的模型後，男女對唱的歌會分開兩個人的聲音，各有自己的歌詞時間與音高，也能選擇原唱播誰。程式沒有判斷出來時，可以在歌曲頁標記為對唱。一個人唱對唱曲時，同時有兩句只計你唱的那一句。
- **錄音**：每首歌開始前可以決定要不要錄，也可以只退出自己的部分。接力預設會錄。擁有者要先在設定 →「使用情境」開啟錄音。唱完就刪除的歌不會錄。
- **聽錄音與匯出影片**：唱完在成績頁可以一起聽所有人的聲音，或把其中幾個人靜音。選「匯出影片」會得到橫式或直式的 MP4，有歌詞與歌手卡片，音高線與分數可以自己選，也能調整伴奏與每個人的音量和時間，或只下載聲音。影片在你的瀏覽器裡製作，不會上傳。公開分享前，請確認你有歌曲的權利。
- **手機反應**：別人演唱時，用手機把表情送到舞台。很多人按同一個會有大特效。主機可以關閉，演唱的人也能只關自己那首。

## 可以調整的功能

- **連接音樂伺服器**：到設定 →「匯入」連接 Jellyfin、Navidrome（或其他 Subsonic 相容伺服器）或 Plex，就能搜尋並匯入裡面的歌曲、專輯和播放清單。
- **搜尋網路上的歌**：在點歌頁搜尋時，YouTube 與 Bilibili 上的歌會列在曲庫的歌後面，也可以直接貼上連結或播放清單。按「點歌」就會排進待唱清單，準備好之前輪到時先唱後面的歌。關閉「唱完留在曲庫」的歌，唱完後會刪除；訪客點的歌也會刪除，除非在設定 →「派對規則」開啟「點過的歌留在曲庫」。
- **換歌詞**：歌詞不對時，在待唱清單或舞台按「選歌詞」，可以換成另一份、照歌聲聽寫、自己貼上，或不顯示歌詞。
- **點歌數量上限**：在設定 →「派對規則」設定待唱清單最多幾首（預設 20 首）、每個人最多幾首，以及一次最多加入幾首（預設 5 首）。擁有者不受限制。
- **歌曲長度上限**：在設定 →「派對規則」選擇 5–30 分鐘，擁有者不受限制。
- **自動回到舞台**：點歌後，或 30 秒沒有操作而且待唱清單有歌時，回到舞台。在設定 →「個人」開啟，只影響這台裝置。
- **多台分工**：演唱、存放歌曲、處理新歌可以放在同一台，也可以分給兩台、三台或更多。處理新歌最多可以連接 8 台，同時進行。初始設定時選擇，之後在設定 →「多台分工」更改。
- **輪播背景**：歌曲沒有影片也沒有封面時，舞台輪播你準備的圖片與影片。在設定 →「外觀」加入檔案，可以調整每張圖片的秒數與使用時機。沒有加入檔案時是單色背景。
- **防嘯叫**：在設定 →「音訊」或手機遙控選「自動、開、關」。自動是人聲從喇叭播出時開啟，用耳機時關閉。它能降低嘯叫，但不保證不發生；發生時請讓麥克風遠離喇叭，或調低音量。
- **換新房號**：房號被不認識的人知道時，在房間頁或設定 →「網路與手機」更換。已經在裡面的人不受影響。
- **演唱語言**：預設華語、日文、韓文、英文，可以加選台語與粵語。只下載選取語言需要的模型；匯入其他語言的歌時會先詢問。

## 需要的設備

| | 最低 | 建議 |
|---|---|---|
| 系統 | Windows 10 21H2、macOS 12、Ubuntu 22.04 | Windows 11 |
| 記憶體 | 8 GB | 16 GB |
| 顯示卡 | 不需要，但匯入較慢 | NVIDIA 8 GB 以上，或 16 GB 記憶體、macOS 14 以上的 Apple 晶片 Mac（新功能，還沒有在真實的 Mac 上試過） |
| 硬碟 | 30 GB | 60 GB 以上，SSD |

匯入和演唱可以分開：沒有好顯示卡的電腦一樣能播放與評分，匯入和存放歌曲都可以交給[其他電腦](docs/INSTALL.zh-TW.md#多台電腦分工)。選預設的四種語言時，有 NVIDIA 顯示卡時模型約為 8.2 GB（快速）、9.0 GB（均衡）或 16.9 GB（最佳），另外要下載約 2.3 GB 的 Python 環境；只用處理器時約為 2.2 GB。每種方式都會分開主唱與和聲，音高才不會跟到和聲。只用處理器時，分離大約要花歌曲長度三倍的時間（八核心處理器）。

手機要當麥克風時，瀏覽器規定必須使用 https 網址，設定方法見 [docs/INSTALL.zh-TW.md](docs/INSTALL.zh-TW.md#https-與手機麥克風)。只點歌和遙控不需要。

## 更新

桌面程式每天檢查一次新版本。有新版時會通知，到設定 →「關於」按「更新」才會下載並安裝，完成後自動重新開啟。正在匯入或演唱時不能更新。歌曲和設定都會保留。

免安裝版和 `.deb` 套件只會通知，請下載新版後自己取代。0.1.2 以前的版本沒有這個功能，要手動安裝一次新版。

各版本的變更見 [CHANGELOG.md](CHANGELOG.md)（英文）。

更新前建議先關閉程式，備份資料夾裡的 `karaoke.db`、`settings.json`、`library`，以及 `avatars`、`recordings`、`backgrounds`。

## 移除

到 Windows「設定 → 應用程式 → 已安裝的應用程式」移除。

- 歌曲、帳號、成績和錄音**不會**被刪除，留在 `%LOCALAPPDATA%\karaoke`。
- 移除時勾選「刪除應用程式資料」，會刪掉下載的模型、工具、Python 環境和記錄檔。下載暫存 `cache` 會留下，可能有數 GB，可以自行刪除。
- 要完全清除，再自行刪除 `%LOCALAPPDATA%\karaoke`，以及你另外指定的資料夾、曲庫和模型存放位置。

## 常見問題

**手機連不上**
1. 手機和電腦要在同一個 Wi-Fi，不能是訪客網路。
2. 設定 →「網路與手機」→ 開啟「區域網路連線」。
3. 還是連不上時，到 Windows 安全性 → 防火牆與網路保護 → 允許應用程式通過防火牆，勾選 `karaoke` 的「私人」。

**顯示「無法啟動」**：按「開啟記錄檔」，看 `desktop.log` 最後幾行。

**顯示「找不到資料夾」**：資料放在外接硬碟而硬碟沒接上。接上後按「重試」。

**網址的埠號不是 7800**：7800 被其他程式占用時會自動改用別的埠號。關閉那個程式後重新啟動，或在設定指定固定的埠號。

**匯入很慢或停在等待顯示卡**：其他程式正在使用顯示記憶體。關閉它們，或改用較低的模型等級。

**聲音延遲、分數偏低**：在設定 →「音訊」執行延遲校正。藍牙耳機的延遲太高，不適合用來唱歌。

**忘記擁有者的 PIN**：下載伺服器版，在同一台電腦執行 `karaoke-server --reset-owner-pin`（先關閉桌面程式）。

**程式突然關閉**：資料夾的 `logs` 裡有 `crash-*.log`，回報問題時請附上。記錄檔只留在你的電腦上，不會自動傳送。

## 模型與授權

程式碼採用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE)，可以任選一種。安裝檔只含一個 90 KB 的即時音高模型（SwiftF0），其他模型選擇後才從原作者的頁面下載，各有自己的授權。**預設組合供個人使用**，因為其中的 MMS 禁止商用。

| 工作 | 模型 | 用在 | 授權 | 可商用 |
|---|---|---|---|---|
| 人聲分離 | [HT-Demucs FT](https://github.com/facebookresearch/demucs) | 快速 | MIT | 是 |
| 人聲分離 | [Mel-Band RoFormer (Kim)](https://huggingface.co/KimberleyJSN/melbandroformer)，只用處理器時用 [ONNX 版](https://huggingface.co/chibifire/mel-band-roformer-onnx) | 均衡 | MIT | 是 |
| 人聲分離 | [BS-RoFormer Leap Xe](https://huggingface.co/pcunwa/BS-Roformer-Leap) | 最佳 | 作者未標示 | 未說明（註 1） |
| 主唱與和聲 | [BS-RoFormer Karaoke (anvuew)](https://huggingface.co/anvuew/karaoke_bs_roformer) | 全部 | GPL-3.0 | 是（註 2） |
| 男女對唱分開 | [BS-RoFormer Chorus Male-Female (Sucial)](https://huggingface.co/Sucial/Chorus_Male_Female_BS_Roformer) | 自行加裝（顯示卡） | CC-BY-NC-SA-4.0 | **禁止** |
| 同性對唱分開 | [MelBand RoFormer Duet](https://huggingface.co/DryPaintMan/MelBandRoformer-Duet) | 自行加裝（顯示卡） | 作者未標示 | 未說明（註 1） |
| 歌詞辨識與對時 | [Omnilingual CTC 1B v2](https://github.com/facebookresearch/omnilingual-asr) | 快速、均衡（處理器） | Apache-2.0 | 是 |
| 歌詞辨識 | [Qwen3-ASR](https://huggingface.co/Qwen/Qwen3-ASR-1.7B-hf)、[Cohere Transcribe 2](https://huggingface.co/CohereLabs/cohere-transcribe-2.0)（英文） | 全部（顯示卡） | Apache-2.0 | 是 |
| 歌詞辨識 | [FireRedASR2](https://huggingface.co/FireRedTeam/FireRedASR2-AED)（台語） | 最佳 | Apache-2.0 | 是 |
| 歌詞辨識 | [Whisper](https://huggingface.co/openai/whisper-large-v3) | 自行選用 | Apache-2.0 | 是 |
| 歌詞對時 | [MMS forced aligner](https://huggingface.co/MahmoudAshraf/mms-300m-1130-forced-aligner) | 全部（顯示卡） | CC-BY-NC-4.0 | **禁止** |
| 歌詞對時 | [w2v-BERT lyrics](https://huggingface.co/mrfakename/w2v-bert-2.0-music-lyrics-ctc) | 全部（顯示卡） | MIT | 是 |
| 歌詞對時 | [wav2vec2 日文](https://huggingface.co/jonatasgrosman/wav2vec2-large-xlsr-53-japanese)、[HuBERT](https://huggingface.co/facebook/hubert-large-ls960-ft)（英文） | 最佳 | Apache-2.0 | 是 |
| 音高與音符 | [SwiftF0](https://github.com/lars76/swift-f0) | 唱歌時的即時音高（內建）；匯入：快速、均衡（處理器） | MIT | 是（註 3） |
| 音高、音符、節拍 | [RMVPE](https://huggingface.co/lj1995/VoiceConversionWebUI)、[GAME](https://github.com/openvpi/GAME)、[Beat This!](https://github.com/CPJKU/beat_this) | 全部（顯示卡） | MIT | 是 |
| 語音偵測、語言 | [FireRedVAD](https://huggingface.co/FireRedTeam/FireRedVAD)、[FireRedLID](https://huggingface.co/FireRedTeam/FireRedLID)（最佳，加選粵語時） | 全部（顯示卡） | Apache-2.0 | 是 |
| 讀影片標題 | [Qwen3.5-2B](https://huggingface.co/unsloth/Qwen3.5-2B-GGUF)，以 [llama.cpp](https://github.com/ggml-org/llama.cpp)（MIT）執行 | 全部（顯示卡） | Apache-2.0 | 是 |

- 註 1：作者沒有寫授權，不代表可以自由使用。商用前請先取得作者同意，或改用其他人聲分離模型。
- 註 2：GPL-3.0 允許商業使用。把模型散布給別人時（例如預先裝在要販售的主機裡），要遵守 GPL-3.0 的條件。
- 註 3：作者允許商業使用，但說明部分訓練資料不允許，是否影響模型尚無定論。

**用在營業場所或公開服務時**，避開標示「禁止」與「未說明」的模型：

- 只用處理器：預設組合裡的模型都允許商用。不要另外安裝 MMS，因為模型失敗時會改用已安裝的其他模型。
- 有顯示卡，選快速或均衡：在設定 →「模型」→「進階」的「各項工作的模型」把每種語言的歌詞對時都改成 w2v-BERT lyrics。已經下載過 MMS 時要刪除，因為對時會使用所有已安裝的對時模型。
- 最佳：英文對時會加上 MMS，只改設定無法避開，請改用快速或均衡。
- 不要加裝對唱的模型。沒有替代品，對唱的歌會照一般的歌處理。

下載前的清單會列出每個模型的授權，請以清單為準。另外要自行取得歌曲、歌詞與公開演出的授權。YouTube 的服務條款不允許下載影片，部分歌詞來源也沒有公開的官方 API，請自行判斷是否使用。截圖中的歌名、歌詞、封面與影片畫面屬於各自的權利人，只用來展示程式。

yt-dlp（官方執行檔為 GPL-3.0）、FFmpeg（Windows、Linux 為 LGPL，macOS 為 GPL）、Deno（MIT）、uv（Apache-2.0 或 MIT）是獨立的程式，在使用時從各自的發布頁下載，不包含在安裝檔裡。第三方套件的完整清單與授權全文在 `web/public/licenses.txt`，執行中的程式可以在 `/licenses.txt` 看到。動態表情使用 Google 的 [Animated Noto Emoji](https://googlefonts.github.io/noto-emoji-animation/)（CC BY 4.0）。

## 開發

```powershell
./scripts/dev.ps1 -Demo     # 伺服器與網頁，使用合成的示範歌曲
./scripts/build.ps1         # 建置全部，成品在 dist/
```

架構與約定見 [docs/CONTRACTS.md](docs/CONTRACTS.md)（英文），製作 skin 見 [docs/SKINS.md](docs/SKINS.md)（英文）。桌面程式見 [apps/desktop/README.md](apps/desktop/README.md)。想要參與開發，請先看 [CONTRIBUTING.md](CONTRIBUTING.md)（英文）。

問題回報可以用中文寫。
