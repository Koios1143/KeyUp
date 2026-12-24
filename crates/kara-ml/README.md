# kara-ml

模型的下載、選擇與執行。上層只看到 `MlEngine`。

## 介面

- `detect_hardware(dir)`、`recommend_tier`：CPU、RAM、GPU（nvidia-smi，沒有就視為無 GPU）、磁碟空間與建議等級。
- `ModelStore`：讀 `workers/ml/models.json`（建置時內嵌；`<models>/models.json` 可覆寫）與 `assets/native_models.json`。
  下載可續傳、驗 SHA-256、支援 Hugging Face 鏡像、可取消、可刪除。
- `Router`：依 `ModelTier` 為每個工作選引擎，失敗時改用下一個。需在 Tokio runtime 內建立。
  - `WorkerEngine`：以 uv 安裝 Python 環境到 `<data>/worker-env`（CPU 版 PyTorch 依 `workers/ml/torch-cpu.txt` 核對雜湊），用 JSON-lines 與 worker 溝通；
    當掉會重啟（間隔遞增），閒置會結束以釋放顯示記憶體。
  - `NativeEngine`（feature `native`）：不需要 Python。分離、音高、音符、對齊；辨識品質標為 `Basic`，不分和聲。
    四分鐘的歌最多用約 2.4 GB 記憶體，閒置一分鐘後放掉模型。`native/graph.rs` 在載入時把分離模型的注意力拆成十份依序算，
    結果相同；`native/models.rs` 的 `load` 說明其餘設定為什麼不能用 ONNX Runtime 的預設值（會用到 17 GB）。
- 執行工作時不下載任何東西。`needs(工作)` 回傳缺少的必要項目、只會改善結果的項目，以及已安裝的模型能否代替；
  缺少必要項目時工作回 `ModelMissing`。`permit(ids)` 記下使用者同意的項目（`<models>/permitted.json`），`install(ids)` 下載。
- `TaskCtx::installed_only`：缺少慣用模型時，改用任何做得到的已安裝模型。
- 下載辨識模型時一併下載對時模型；`Max` 等級再加上 `second_opinions`，對時取多個模型的中位數。
- `ModelSettings.split_backing = false`：不下載也不使用主唱／和聲模型，`lead` 等於完整人聲。
- 資料夾在 FAT／exFAT 磁碟時，uv 的 Python 改裝在使用者資料夾，因為那些格式不支援連結。
- `TitleReader`（`MlEngine::read_title`）：用 Qwen3.5-2B 從影片標題、上傳者、檔名、標籤、說明讀出歌名、歌手與搜尋字詞。
  - 由 llama.cpp 的 `llama-server` 執行，只聽 `127.0.0.1` 的隨機埠，每次啟動產生新的金鑰。閒置 90 秒或程式結束時關閉。
  - GPU 有空就用 GPU，沒有歌在等就立即釋放；忙碌時改用 CPU，不排隊。
  - `expect()` 先載入模型並送一次固定的提示。別的工作要用 GPU 時（`GpuGate::wanted`）立刻讓出，改在 CPU 待命，最久 10 分鐘。
  - 載入與準備最多 90 秒，之後每題最多 15 秒；逾時就中斷連線，伺服器隨之停止這一題。
  - CPU 上最多用一半的實體核心，Windows 上以低於標準的優先權執行，把運算留給播放。
  - 輸入都有長度上限。輸入文字裡找不到的名稱一律丟掉；輸出只用來搜尋與建議名稱。
  - 沒安裝（1.3 GB）、失敗或關閉（`ModelSettings.read_titles`）時由呼叫端改用規則。
- 語言偵測（`Manifest::lid_model`）：選了粵語和其他語言，或所選的多種語言都沒有會判斷語言的辨識模型時，
  需要 FireRedLID（`High`）；否則用 Qwen3-ASR（`Basic`）。只選一種語言時不需要。
  FireRedLID 已安裝時一律優先。
- `if_installed`（models.json）：粵語在 FireRedASR2 已安裝時用它，否則用 Qwen3-ASR，不為粵語下載。
- 分不出主唱與和聲時（`no_lead`，獨唱也常見）`lead` 等於完整人聲，不代表合唱。
- ffmpeg 與 worker 解碼只開本機檔案，格式與長度上限和 kara-media 相同。
- `GpuGate`：GPU 工作排隊，等到有足夠的顯示記憶體；不會關閉別的程式。
- `TaskCtx`：進度、等待 GPU、準備步驟與取消。

環境變數：`KARAOKE_WORKER_DIR`（改用這份 worker 原始碼）、`KARAOKE_WORKER_PYTHON`（改用這個 Python，不安裝）、
`KARAOKE_ORT_DYLIB`（指定 ONNX Runtime）、`UV_CACHE_DIR`。

## 測試

    cargo test -p kara-ml
    # 真的模型，會下載到 KARAOKE_MODELS（約 2 GB）
    cargo test -p kara-ml --test native_models -- --ignored --nocapture

## 已知限制

- 顯示記憶體只看 NVIDIA；其他 GPU 會走 CPU。
- `llama-server` 只在 Windows x64 執行過；Linux、macOS、Windows ARM 的檔案只核對過雜湊與內容清單。
- ONNX Runtime 在同一個程序只能載入一次，更新後要重啟。
- 原生辨識（Omnilingual CTC 1B v2）對舊錄音、合唱常常認不出字；沒有收錄的字依前後字內插時間。
- 不用 v1：對歌聲大多只輸出空白，全精度版也一樣。
