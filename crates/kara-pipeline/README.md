# kara-pipeline

匯入流程與歌曲庫。

## 介面

- `Stack::open(data_dir, models_dir, &settings)`：接好工具、媒體、模型、歌詞與流程，伺服器用這個就夠。
- `Pipeline`：`submit`、`reprocess`、`apply_lyrics`、`cancel`、`retry`、`retry_as`、`set_info`、`dismiss_info`、`answer_models`、
  `keep_song`、`remove_temporary`、`delete_song`、`save_chart`、`set_offset`、`resolve_conflict`、`subscribe`（`PipelineEvent`）、`shutdown`。
- `AppSettings.library_path` 決定歌曲庫位置，空白時用 `<data>/library`。
- `Library`：歌曲包讀寫、掃描、檢查、修復、匯入資料夾、容量統計。`song.json` 是唯一依據，每次修改前重讀。

流程：Fetch →（Separate ∥ Lyrics）→ Transcribe → Verify → Align → Melody → Package。

- Fetch 後可用原曲播放，Separate 後可唱並送出一次 `SongReady`，之後每個階段更新歌曲。
- 階段失敗不影響其他階段：工作仍是 `Done`，`error` 是第一個錯誤，`retry` 只重做失敗與依賴它的階段。
  下載失敗或磁碟已滿才會變成 `Failed`。
- 工作存在 `<data>/jobs/*.json`，重啟後從未完成的階段繼續。中間結果在歌曲包的 `work/`。
  同一階段執行中程式連續異常結束兩次，工作就標為失敗，要手動重試。正常關閉不算。
- 歌詞：與辨識結果比對後採用、修補或改用辨識結果；使用者提供或選定的歌詞不會被推翻。
  辨識品質只有 `Basic` 時，不會因為分數低就丟掉長度相符的歌詞，只標記需要檢查。
- 下載模型或 Python 環境時狀態是 `DownloadingModel`，該階段的 `progress` 是下載進度，不計入整體進度。
- `sections`、`preview_ms` 以音訊為準，不含 `Chart.offset_ms`；換歌詞時 `offset_ms` 保留。
- 副歌由旋律與和聲的重複、歌詞的重複、音量和音高一起判斷（`sections.rs`），重複的安靜開頭不算。
  證據不足時 `sections` 裡沒有 `chorus`，`preview_ms` 仍是最好的猜測，從一句的開頭之前開始。
  舊歌用 `reprocess(id, [Package])` 重算，不需要模型；`--example sections` 只列出新舊結果，不改檔案。
- `ImportJob.eta_ms` 由過去各階段耗時推算（`<data>/stage_times.json`），不含等待 GPU。

### 佇列

- 依送出順序執行，同時下載兩首；分離優先於其他模型階段。一首失敗不影響後面的歌。
- 沒有網路或被限流時自動重試，間隔從 10 秒增加到 1 小時，最多 8 次（歌詞 2 次、一次性點歌 3 次）。
  等待期間不佔位置；等下載時狀態是 `Queued`，`error` 是原因。`retry` 會立刻再試。
- `retry_as(id, 模式)` 可換成另一種模式，已完成的工作也可以。`playlists(id)` 是要加入的歌單，`SongReady` 也帶著它。

### 簡易模式與一次性點歌

- `ImportMode::Simple` 只有 Fetch → Lyrics → Package，不使用模型，也不排在完整匯入後面。
- 來源有時間且長度相差 2 秒內才採用其時間，否則只顯示文字。`reprocess` 任何模型階段會升級成完整歌曲。
- `temporary` 的歌不在 `Library::list()`，用 `temporary()` 列出。伺服器定期呼叫 `remove_temporary(佇列中的歌, 期限)`。

### 沒有名稱的檔案

- 名稱依序取自使用者、標籤、影片標題、檔名。`audio`、`track 01` 等檔名不拿去搜尋。
- 辨識後用幾個短句反查。整首核對通過才自動填入歌名；歌手只在沒有其他同長度版本時填入。
- 新歌進歌曲庫前要核對（`review.rs`，規則見 docs/CONTRACTS.md「Confirming imports」）。`ImportJob.review` 在歌詞選定後出現，聽過後更新；
  `Pipeline::confirm` 隨時可以回答，只重跑受影響的步驟，不重跑分離。確認過的名稱在 `source.json` 記為 `by_user`，任何步驟都不可改。
  問題存在工作資料夾的 `review.json`，手動搜尋的結果在 `found.json`；`Library::list` 不含未確認的歌，`Library::unconfirmed` 才有。
- 曲庫裡的歌事後修正歌詞（`fix.rs`）和確認共用 `Pipeline::weigh`。新歌詞在 `<曲庫>/.drafts/<id>` 的副本裡製作（不含媒體檔，代號 `<id>~fix`），
  全部成功、而且沒有人在唱這首歌時才換上（`Pipeline::watch_songs`）。換上前的內容在 `work/former`，只能復原一次。
  `work/edited.json` 記錄有沒有人手動改過歌詞；改過時要帶 `discard_edits` 才會換掉。製作期間有人改了歌詞，以那個人的為準，工作失敗。
- 檔名與標籤裡的下載網站、`Track 01`、`Unknown Artist` 之類不算歌曲資訊（`names.rs`）；歌名不明時確認畫面留白，並附上 `file_name`。
  替別台電腦處理時用 `submit_for_client`：這裡不詢問，內容由 `Pipeline::review` 取得。歌詞前幾行不可寫入記錄檔。
- 不確定時設定 `ImportJob.needs_info`，工作照常完成。`set_info(工作或歌曲, …)` 只重跑歌詞、核對、對時、封裝；
  歌曲還在處理時，同一個工作會在最後補做。

### 讀標題

- 網站或標籤沒有明確寫出歌名與歌手時，Fetch 之後（與分離同時）請 `read_title` 讀一次，只用它的歌名、歌手與字詞搜尋。找不到可用結果時，再搜尋清理過的原標題。
- 完整模式由錄音決定：採用的歌詞叫什麼，而且標題附近的文字也這樣寫，才寫入名稱；不確定就設定 `needs_info`。
- 簡易模式沒有錄音可核對，歌名、歌手與長度（2 秒內）都相符才直接採用，否則列出選項。
- 讀到的歌手只用來搜尋與建議，不寫進歌曲。歌詞來源同時寫出這個歌名與歌手，或使用者選了，才會存；否則歌手留空並列出選項。
  文字裡還有別人也唱這首歌時（例如作品名與歌手並列）也交給使用者選。錄音核對出的名稱排在建議的最前面。
- 沒有模型、關閉、逾時或失敗時改用規則，匯入不受影響；逾時或失敗會記在 `ImportJob.notes`（`TitleByRules`）。只有上傳者名稱可當歌手時不列為建議。
- 工作一加入就請引擎載入模型（`expect_title`），下載音檔的時間通常夠它準備好；讀完標題就放掉。

### 語言

依序看：使用者指定、歌名歌手長度都相符的歌詞、歌名的文字、偵測模型。前面的一致就不執行模型，不一致才執行。

- 只有漢字時分不出華語、粵語、台語，除非歌名、歌手、標籤有「粵語」「台語」之類的字。
- 語音辨識模型代替偵測模型時，結果標為不確定，而且不會推翻有假名或諺文的歌詞。
- 不在設定的演唱語言（`ModelSettings.languages`）內的結果，要有較高的信心值才採用。只選一種語言，又沒有其他線索時就用那一種，標為不確定。
- `Library::language(歌曲)` 回傳語言、由誰決定、是否確定，以及各依據的結果（存在 `work/evidence.json`）。
- `set_info` 帶入不同的語言時會重新辨識；之後都以使用者的選擇為準。

### 版本檢查

`save_chart_if`、`resolve_conflict_if`、`apply_lyrics_if` 帶入 `Library::chart_revision` 的版本，譜面已被改過就回 `conflict`。
套用歌詞的工作每次寫入前也會檢查，執行中的編輯不會被蓋掉。

影片標題沒有歌手時，從核對通過且長度相符的歌詞取得；來源說法不一就列成建議。

### 逐字時間

來源有人工逐字時間，且與對時模型整體一致時，採用來源時間加上量到的偏差；不一致的句子用模型的時間。
結果記在 `work/timing.json`，不會寫進 `Chart.offset_ms`。
採用的歌詞來源、`external_id`、長度與分數記在 `work/evidence.json`。文字同分時選長度最接近的。

### 缺少模型

不會自動下載。階段開始前先問引擎缺什麼（`MlEngine::needs`），缺少時：

- 狀態是 `WaitingForModels`，`ImportJob.needs_models` 列出這首歌之後會用到的全部項目與大小。不佔位置，其他歌照常進行；重啟後問題還在。
- `answer_models(工作, 答案, 是否套用到所有等待的工作)`：`Download` 只下載列出的項目；`UseInstalled` 改用已安裝的模型；
  `LyricsOnly` 不辨識，只用找到的歌詞。後兩者只對這首歌有效，`can_use_installed`、`can_skip` 表示能不能選。
- 在設定頁允許過的項目（`ModelStore::permit`）直接下載，不再詢問。從別處裝好時會自己繼續。
- 歌曲語言不在設定的演唱語言內，而且缺少該語言的模型時，`needs_models.lang` 是那個語言。先前的答案不算，會再問一次。
- 抓取網址需要的 yt-dlp、Deno、FFmpeg 也一樣，但只能選下載。

### .kara 歌曲檔（`archive`）

- `Pipeline::export` 回傳 `Export`：`save` 寫檔，`stream(起, 迄)` 供下載與續傳，不需要暫存檔。
- `inspect_archive` 只讀目錄；無法匯入的歌其 `problem` 是 `too_new` 或 `damaged`。
- `import_archive`、`import_archive_file` 先在歌曲庫的暫存資料夾檢查路徑、大小、SHA-256 與媒體內容，再一次搬入。
- 不含原始檔路徑、加入者、播放紀錄等私人資料。
- 上限：`song.json` 1 MB、譜面與音高各 8 MB、歌詞來源 4 MB、歌曲 30 分鐘。同時只讀一個檔案；查看時等超過 20 秒會回 `RateLimited`，等待不佔執行緒。
- 讀目錄之前先看檔案結尾的紀錄（含 64 位元版）：最多 32,001 個項目、目錄最多 8 MB。紀錄必須在檔案最後、沒有註解，而且目錄緊接在它前面。

## 測試

    cargo test -p kara-pipeline
    cargo run -p kara-pipeline --example import -- <檔案或網址> [--tier light] [--no-search] [--simple] [--export 歌.kara]

    # 80 個標題的歌名與歌手正確率；--rules 只跑規則，--cpu 不用 GPU
    cargo run -p kara-pipeline --example titles -- [--rules | --cpu]
    # `examples/recorded.json` 是 80 題的搜尋結果（只有名稱與長度），測試用它確認不會存下錯的歌手
    # 再實際搜尋歌詞來源，量找到、排第一與最後名稱的比例；結果存在資料夾，每 6 秒查一次，被限流就停止
    cargo run -p kara-pipeline --example titles -- --search <資料夾>

單元測試使用 `testing.rs` 的假媒體、歌詞與模型。

## 已知限制

- 一首歌同時只能有一個工作。
- `parallel_jobs` 改變後要重啟才生效。
- UltraStar 檔只取歌詞與時間，音符仍由模型產生。
- 超過 30 分鐘的內容會被拒絕。
