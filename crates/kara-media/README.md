# kara-media

找歌、下載、解碼。工具（yt-dlp、ffmpeg 等）一律當獨立程序執行，不連結。

## 用法
```rust
let tools = Tools::new(data.join("tools"), ToolsOptions::default())?;
let cache = MediaCache::open(data.join("cache"))?;
let sources = Sources::new(tools.clone(), cache, SourceConfig::from(&settings.import))?;

let found = sources.search("歌名", None, 20).await;              // hits 與各平台的 errors
let m = sources.for_url(url)?.fetch(url, &FetchOptions::default(), &|p| {}).await?;
let local = sources.local().fetch(path, &opts, &|p| {}).await?;  // 本機檔要明確呼叫

let ff = tools.ffmpeg().await?;
let v = remux_video(&ff, video, &out_mp4, 1080, &progress, &cancel).await?;
decode_to_flac(&ff, &m.audio, &out_flac, Some(v.zero_s), &progress, &cancel).await?;  // 沒有影片時傳 None
```
先處理影片再解音訊：`zero_s` 讓兩者的 0 秒對齊。

### 一次加入多首：`resolve(text)`
```rust
let r = sources.resolve(text, &ResolveOptions::default(), &|e| match e {
    ResolveEvent::Started { links } => {}          // 找到幾個連結
    ResolveEvent::Hit { link, hit } => {}          // 讀到一首就送一首
    ResolveEvent::LinkDone { link, report } => {}  // 該連結的名稱、數量、錯誤
}).await?;                                         // r.hits 已去重，依貼上順序
```
- 從任意文字找連結：逗號、換行、全形標點、中文緊貼、連結相連、分享文案、單獨的 BV 號都可以；b23.tv、youtu.be 會展開。
- 會展開：YouTube 播放清單、Bilibili 合集、系列、公開收藏夾、多 P 影片。每個清單讀前 200 筆，一次最多 100 個連結、1000 首；超過時 `truncated = true`。
- 失效、私人、直播項目略過並計入 `unavailable`；它們也占 200 筆的名額。
- **指向單一影片的連結只加那一支**。它若來自清單或合集，`report.part_of` 會附上清單；介面可問「加入整個清單？」，再把 `part_of.url` 交給 `resolve`。
- Bilibili App 分享的連結一律帶 `p=1`，因此視為整支影片；`p=2` 以後才當成單獨一 P。
- YouTube Mix 不展開：影片連結帶 Mix 時只加影片，純 Mix 連結回 `UnsupportedFormat`。
- 單一連結的錯誤寫在該連結的 `report.error`，不影響其他連結。

| 模組 | 內容 |
|---|---|
| `tools` | 定位、安裝、固定版本、更新、還原、檢查。每版一個資料夾，`manifest.json` 指向目前版本；下載一律核對 SHA-256，試跑成功才切換 |
| `sources` | `MediaSource`：YouTube、Bilibili、其他網站、本機（標籤、封面、同名歌詞檔） |
| `decode` | 48 kHz FLAC、faststart MP4、EBU R128、波形；`background_video` 把任何影片（iPhone 的 `.mov`、HEVC、HDR）轉成無聲、短邊最多 1080 的 H.264 MP4 |
| `picture` | 封面 JPEG、主色（無彩色圖片回 `None`） |
| `title` | 從影片標題猜歌名、歌手與版本，附信心值 |
| `cache` | `<data>/cache/media/<平台>/<id>`，同一支影片只下載一次 |

錯誤都是 `MediaError { code: ErrorCode, message }`，可轉 `ApiError`。取消用 `CancellationToken`，或直接丟棄 future；兩者都會結束整個程序樹。

## 安全
- 網址放在 `--` 之後、不經 shell，忽略使用者自己的 yt-dlp 設定與外掛；cookies 檔用副本。
- 一般網址拒絕內網位址。yt-dlp 經由本機代理（`guard.rs`）連線，轉址與後續請求也逐一檢查。
  使用者設定了 `http://` 代理時串接在後面，名稱由該代理解析，所以無法檢查它解析出的位址；其他種類的代理不能抓一般網址。
- ffmpeg 只能開本機檔案，並限制容器格式（播放清單檔會被拒絕）。沒有標示長度的檔案最多解碼 30 分鐘又 1 秒，超過就拒絕。
  時間戳記的空隙由 ffmpeg 在記憶體裡補成靜音，所以先丟掉上限以外的部分、轉成 48 kHz 立體聲，再補空隙。
- 圖片與影片最大 8K（3600 萬像素），聲音最多 3 MHz、64 聲道。ffmpeg 與 ffprobe 另有記憶體上限（轉換影片 5 GB，其他 1.5 GB），由 Windows 的 job object 或 Linux 的 `RLIMIT_DATA` 執行；macOS 沒有這一層。

## 測試
```
cargo test -p kara-media                                   # 需要 PATH 上有 ffmpeg
KARAOKE_DATA=… cargo test -p kara-media --test media -- --ignored --nocapture live_youtube
```
`examples/fake-ytdlp.rs` 是測試用的假 yt-dlp。`live_resolve` 另需 `KARA_LIVE_TEXT`（只讀資訊）。`live_full_import` 另需 `KARA_LIVE_URL`，只用 CC 或公有領域影片。

## 已知限制
- 搜尋、讀取連結與解碼都不會安裝工具。缺少時回 `ToolsMissing`，`items` 列出線上匯入需要的全部項目；匯入工作取得同意後才安裝。
  系統裡過舊的 yt-dlp 也算缺少。本程式安裝的版本照常自動更新。
- ffmpeg 自動安裝：Windows、Linux 用 BtbN 的 LGPL 版；macOS 沒有找到 LGPL 的官方建置，用 martin-riedl.de 的版本（獨立程序執行）。
- Deno 沒有 musl 版，Alpine 要自備 Node 22 以上。
- 影片檔內嵌的字幕軌、YouTube 字幕尚未支援。
- `resolve` 不支援頻道／UP 主首頁、番劇整季（`ss`）、音訊收藏；合集裡的多 P 影片只算第 1 P。
- YouTube 清單邊讀邊送時不提供總數，`total` 為 `None`。
- YouTube 可能要求「確認你不是機器人」，會回 `SourceNeedsLogin`；本套件不繞過，由使用者自行提供 cookies。
- Bilibili 對偽裝成 Chrome 的請求回 412，因此以 `karaoke/0.1` 連線。
- 標題規則無法分辨沒有分隔符的「歌手 歌名」，會回低信心值並附兩種順序。
