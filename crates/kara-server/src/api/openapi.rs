//! OpenAPI 3.1 文件。型別由 build.rs 從 kara-core 產生；路由列在下面這張表，
//! 測試會逐一確認每一條都真的存在。
use crate::{
    error::{ApiResult, AppError},
    security::Auth,
    state::AppState,
};
use axum::{Json, extract::State, response::Html};
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

const SCHEMAS: &str = include_str!(concat!(env!("OUT_DIR"), "/schemas.json"));

/// 權限：compute 為已配對電腦的憑證、any 免登入、read 已登入或本機、member、owner。
pub struct Op {
    pub method: &'static str,
    pub path: &'static str,
    access: &'static str,
    summary: &'static str,
    query: &'static [&'static str],
    body: &'static str,
    response: &'static str,
}
macro_rules! ops { ($($m:ident $p:literal $a:ident $s:literal [$($q:literal),*] $b:literal => $r:literal;)*) => { &[$(Op { method: stringify!($m), path: $p, access: stringify!($a), summary: $s, query: &[$($q),*], body: $b, response: $r }),*] } }

/// 型別寫法：`X` 為 JSON，`X[]` 為陣列，`Page<X>` 為分頁，`{a,b?}` 為簡單物件，`204` 為無內容，其餘含 `/` 的是 MIME。
pub const OPS: &[Op] = ops! {
    get "/info" any "伺服器資訊與可供手機開啟的網址" [] "" => "ServerInfo";
    get "/link" owner "給外面的朋友用的邀請連結現在的狀態" [] "" => "LinkStatus";
    post "/link" owner "建立邀請連結並立即返回；需要開著的線上房間。工具要下載時先回 needs_download，同意後帶 download 再呼叫一次" [] "{download?}" => "LinkStatus";
    delete "/link" owner "關閉邀請連結，從它進來的人會斷線。最後一個線上房間關閉時也會自動關閉" [] "" => "204";
    post "/link/check" owner "從這台電腦連自己的網址（network.public_url），確認連到的是這台" [] "" => "AddressCheck";
    get "/ping" any "量延遲，也用來確認網址連到的是哪一台。n 是 1–64 個英數字" ["n"] "" => "{proof}";
    get "/speed" any "量下載速度用的隨機資料，最多 4 MB" ["bytes"] "" => "application/octet-stream";
    get "/setup" any "首次設定狀態" [] "" => "{setup_done,allowed,code?,scenario,library_path?}";
    post "/setup" any "首次設定。本機可直接呼叫，其他裝置需附 setup_code" [] "{scenario,owner,library_path?,tier?,overrides?,split_backing?,languages?,setup_code?}" => "{token,settings}";
    get "/hardware" owner "硬體與建議的模型等級" [] "" => "HardwareInfo";
    get "/settings" owner "全部設定" [] "" => "AppSettings";
    patch "/settings" owner "JSON merge patch，立即生效" [] "AppSettings" => "AppSettings";
    get "/settings/scenes" owner "五種使用情境切換後各是什麼樣子" [] "" => "Scenes";
    post "/settings/scenes" owner "切換使用情境：scenario、adjust（順便改的 SceneSettings 欄位）、reset（用預設值）。離開的情境會記住目前的設定" [] "{scenario,adjust?,reset?}" => "AppSettings";
    get "/models" member "模型清單與下載進度" [] "" => "ModelInfo[]";
    post "/models/{id}/download" owner "在背景下載模型" [] "" => "ModelInfo";
    delete "/models/{id}" owner "刪除模型檔" [] "" => "204";
    delete "/models/{id}/download" owner "停止下載，已下載的部分保留" [] "" => "204";
    post "/models/plan" member "下載清單：指定等級與語言需要的模型、工具與 Python 環境，含已安裝的。沒給的欄位用目前的設定" [] "PlanRequest" => "DownloadPlan";
    post "/models/install" owner "在背景下載清單中的項目，只下載列出的 id" [] "{ids}" => "DownloadPlan";
    post "/models/python-env/repair" owner "刪除並重新安裝 Python 環境，進度在清單的 python-env。正在處理歌曲或安裝時回 conflict" [] "" => "DownloadPlan";
    get "/models/options" member "這台主機能選的處理方式與原因" [] "" => "ModelOptions";
    get "/models/tiers" member "各等級使用的模型與總大小" [] "" => "object";
    get "/tools" owner "獨立執行的工具與版本；check=true 時查詢新版" ["check"] "" => "object";
    post "/tools/{id}/update" owner "在背景更新工具" [] "" => "object";
    post "/tools/{id}/rollback" owner "換回上一個版本" [] "" => "object";
    post "/library/rescan" owner "重新讀取曲庫資料夾" [] "" => "{songs}";
    get "/import/cookies" owner "各網站登入用的 cookies 是否已匯入，不含內容" [] "" => "{platform,added_at,signed_in,expires_at}[]";
    put "/import/cookies/{platform}" owner "匯入 cookies.txt，只保留該網站的部分；platform 是 youtube 或 bilibili" [] "application/octet-stream" => "{platform,added_at,signed_in,expires_at}[]";
    delete "/import/cookies/{platform}" owner "移除已匯入的 cookies" [] "" => "{platform,added_at,signed_in,expires_at}[]";
    get "/storage" owner "各類檔案佔用的空間" [] "" => "{categories,total,library_free,data_free}";
    get "/backup" owner "下載帳號、圖片、成績、最愛、歌單與設定的備份。不含歌曲、錄音、PIN、憑證與密碼" [] "" => "application/octet-stream";
    get "/backup/copies" owner "留在這台電腦上的備份：每天一份與每次還原前的狀態" [] "" => "object";
    post "/backup/preview" owner "上傳備份並預覽內容與影響，不會改動任何資料。內容為檔案本體，編號一小時內有效" [] "application/octet-stream" => "{id,created_at,app_version,private,counts,accounts,you?,replace,merge,settings}";
    get "/backup/preview/{id}" owner "預覽留在這台電腦上的備份" [] "" => "{id,created_at,app_version,private,counts,accounts,you?,replace,merge,settings}";
    post "/backup/restore" owner "還原。mode 為 replace 或 merge；有 PIN 的擁有者必須附上" [] "{id,mode,settings?,machine_settings?,you?,pin?}" => "{effect,settings,undo}";
    post "/backup/undo" owner "回到最近一次還原之前的狀態" [] "{pin?}" => "{effect,settings,undo}";
    get "/tokens" member "自己的 API 憑證" [] "" => "object";
    post "/tokens" member "建立 API 憑證，scope 為 read 或 control；憑證只顯示這一次" [] "{name,scope,expires_days?}" => "{id,name,scope,created_at,last_used_at,expires_at,token}";
    delete "/tokens/{id}" member "撤銷 API 憑證" [] "" => "204";
    get "/audio/devices" owner "原生音訊裝置" [] "" => "AudioDevice[]";
    post "/audio/calibrate" owner "播放測試音並量測來回延遲；mic_id 指定已連上的麥克風或手機" [] "{input_device?,output_device?,channel?,mic_id?}" => "{round_trip_ms,confidence}";
    get "/tls" any "HTTPS 狀態與憑證安裝步驟" [] "" => "object";
    get "/tls/ca.crt" any "下載本機憑證機構的公開憑證" [] "" => "application/x-x509-ca-cert";
    get "/qr.svg" any "產生 QR Code" ["text"] "" => "image/svg+xml";
    get "/songs" read "曲庫。搜尋支援繁簡互通、拼音、首字母、假名、羅馬字、韓文初聲" ["q","lang","sort","filter","limit","cursor"] "" => "Page<Song>";
    get "/songs/{id}" read "單首歌" [] "" => "Song";
    patch "/songs/{id}" member "修改中繼資料" [] "Song" => "Song";
    delete "/songs/{id}" member "刪除歌曲（擁有者或匯入者）" [] "" => "204";
    get "/songs/{id}/chart" read "歌詞與音符" [] "" => "Chart";
    put "/songs/{id}/chart" member "編輯器存檔。If-Match 與目前版本不同時回 409 conflict" [] "Chart" => "Chart";
    get "/songs/{id}/beats" read "拍點與每小節第一拍，以原曲的時間計算，不加 offset_ms。較早匯入的歌沒有小節線" [] "" => "Beats";
    get "/songs/{id}/f0" read "原唱音高" [] "" => "F0Track";
    get "/songs/{id}/conflicts" read "歌詞衝突" [] "" => "LyricConflict[]";
    post "/songs/{id}/conflicts/{cid}" member "選擇採用來源或模型聽到的文字。If-Match 同歌詞存檔，回應的 ETag 是新版本" [] "{use_heard}" => "LyricConflict[]";
    get "/songs/{id}/review" read "成員，或點了這首一次性歌的訪客。歌目前的歌名、歌手與歌詞，格式同匯入確認。edited：歌詞有人手動修改過；can_undo：可以回到上一次修正之前；job_id：正在進行的修正" [] "" => "SongFix";
    post "/songs/{id}/lyrics/search" read "權限同 /songs/{id}/review。手動找歌詞，內容與回應同 /imports/{id}/search" [] "LyricSearch" => "LyricSearchResult";
    post "/songs/{id}/fix" read "權限同 /songs/{id}/review。修正歌名、歌手、語言或歌詞，內容同 /imports/{id}/confirm；hide_lyrics 為 true 時不顯示歌詞，now 為 true 時正在唱也馬上換（接力除外）。新的歌詞完成前仍使用原本的；有人正在唱時等唱完才換上，工作的 notes 會有 after_song。會失去手動修改時回 409，除非 discard_edits 為 true。不需要重新處理時 job 為 null，否則回 202" [] "ConfirmRequest" => "FixResult";
    post "/songs/{id}/fix/undo" read "權限同 /songs/{id}/review。回到上一次修正之前，包含當時的手動修改；修正還在進行時會先停止。正在唱、或之後又手動修改過時回 409，後者可用 discard_edits 略過" [] "{discard_edits?}" => "FixResult";
    post "/songs/{id}/report" read "回報歌詞不對，歌會列在「待檢查」" [] "" => "204";
    get "/songs/{id}/lyrics/candidates" member "其他歌詞版本" [] "" => "LyricCandidate[]";
    post "/songs/{id}/lyrics/apply" member "換歌詞並重新對時。If-Match 同歌詞存檔" [] "{origin?,external_id?,text?}" => "ImportJob";
    post "/songs/{id}/reprocess" member "重跑指定階段" [] "{stages}" => "ImportJob";
    get "/songs/{id}/files/{name}" read "音軌、影片、封面。支援 Range 與 ETag" ["v"] "" => "application/octet-stream";
    get "/songs/{id}/export" read "匯出歌詞" ["format"] "" => "text/plain";
    get "/songs/{id}/leaderboard" read "每人最佳成績；since 只算這個時間之後的" ["since"] "" => "Performance[]";
    get "/search" read "線上搜尋" ["q","platform","limit"] "" => "SearchHit[]";
    get "/imports" read "匯入工作" [] "" => "ImportJob[]";
    post "/imports" read "開始匯入" [] "ImportRequest" => "ImportJob";
    get "/imports/{id}" read "單一工作" [] "" => "ImportJob";
    delete "/imports/{id}" read "取消，或移除完成的工作。還沒核對的新歌會一起刪除；正在待唱清單或播放時回 conflict" [] "" => "204";
    post "/imports/{id}/confirm" read "核對匯入的歌名、歌手、語言與歌詞。沒有欄位代表全部正確，只重做受影響的步驟，可能回傳新的工作。lyrics 與 candidate 擇一；candidate 的 origin 為 model 時改用辨識的歌詞。限匯入的人與擁有者" [] "ConfirmRequest" => "ImportJob";
    post "/imports/{id}/search" read "手動找歌詞，只回傳結果。有 query 就原樣搜尋，否則用歌名加歌手。沒有回應的來源列在 failed；同一首歌新的搜尋會取消前一次。限匯入的人與擁有者" [] "LyricSearch" => "LyricSearchResult";
    post "/imports/confirm" read "一次核對多首，全部照畫面上的內容。每首分開回報結果" [] "{ids}" => "ConfirmResult[]";
    post "/imports/{id}/retry" read "重試。mode 為 simple 或 full 時改用該模式重做，已完成的也可以；local 為 true 時不交給運算主機。內容可省略" [] "{mode?,local?}" => "ImportJob";
    post "/uploads" read "上傳音檔或影片，欄位名 file" [] "multipart/form-data" => "{upload_id,name}";
    post "/imports/{id}/models" read "回答缺少模型時的處理方式：download（限擁有者）、use_installed 或 lyrics_only。all 套用到其他等待中的歌，不能與 download 並用" [] "{answer,all?}" => "ImportJob";
    post "/imports/{id}/info" read "補上歌曲資訊並重新找歌詞，或以 dismiss 維持現狀。也用來回答 asks_name" [] "{title?,artist?,lang?,lyrics?,dismiss?}" => "ImportJob";
    get "/audio/status" read "原生音訊目前的裝置與延遲；沒有執行時為 null" [] "" => "object";
    post "/imports/batch" read "一次匯入多首，可同時加入歌單。無法開始的以失敗的工作回傳" [] "{items,playlist_id?}" => "ImportJob[]";
    post "/import/resolve" read "展開文字裡的影片與播放清單連結。detail=true 改回 {hits,links,unavailable,truncated}" ["detail"] "{text}" => "SearchHit[]";
    post "/uploads/resumable" read "開始分段上傳" [] "{name,bytes}" => "{upload_id,name,bytes,offset,done,chunk}";
    get "/uploads/{id}" read "已收到多少" [] "" => "{upload_id,name,bytes,offset,done,chunk}";
    put "/uploads/{id}" read "送出一段，內容為檔案本體。offset 必須等於已收到的長度" ["offset"] "application/octet-stream" => "{upload_id,name,bytes,offset,done,chunk}";
    delete "/uploads/{id}" read "放棄上傳" [] "" => "204";
    post "/compute/pair" any "以配對碼換取憑證。只接受 https 或私人網段" [] "{code,name}" => "{token}";
    delete "/compute/pair" compute "中斷配對" [] "" => "204";
    get "/compute/status" compute "運算主機狀態" [] "" => "ComputeStatus";
    post "/compute/jobs" compute "送出工作。相同的 key 不會重複送出；via 是經過的主機" ["key","via"] "ImportRequest" => "ImportJob";
    delete "/compute/jobs" compute "取消以這個 key 送出的工作；沒收到編號時使用" ["key"] "" => "204";
    get "/compute/jobs/{id}" compute "單一工作" [] "" => "ImportJob";
    delete "/compute/jobs/{id}" compute "取消" [] "" => "204";
    get "/compute/jobs/{id}/events" compute "進度（SSE），每則為 ImportJob。連線後先送目前狀態，完成後關閉" [] "" => "text/event-stream";
    post "/compute/jobs/{id}/models" compute "回答缺少模型時的處理方式：use_installed 或 lyrics_only" [] "{answer}" => "ImportJob";
    post "/compute/jobs/{id}/confirm" compute "這台的使用者核對過的內容" [] "ConfirmRequest" => "ImportJob";
    post "/compute/jobs/{id}/search" compute "手動找歌詞" [] "LyricSearch" => "LyricSearchResult";
    post "/compute/jobs/{id}/info" compute "補上歌曲資訊" [] "{title?,artist?,lang?,lyrics?,dismiss?}" => "ImportJob";
    get "/compute/jobs/{id}/archive" compute "完成的 .kara，支援 Range" [] "" => "application/octet-stream";
    post "/compute/uploads" compute "開始分段上傳" [] "{name,bytes}" => "{upload_id,name,bytes,offset,done,chunk}";
    get "/compute/uploads/{id}" compute "已收到多少" [] "" => "{upload_id,name,bytes,offset,done,chunk}";
    put "/compute/uploads/{id}" compute "送出一段" ["offset"] "application/octet-stream" => "{upload_id,name,bytes,offset,done,chunk}";
    get "/compute/playlists" compute "開放下載的歌單" [] "" => "{id,name,count}[]";
    get "/compute/playlists/{id}/songs" compute "歌單內的歌，附 fingerprint" [] "" => "object";
    get "/compute/songs/{id}/archive" compute "開放歌單內的歌，支援 Range" [] "" => "application/octet-stream";
    get "/compute/songs" compute "整個曲庫。known 是上次的版本，沒有變化時 songs 為 null" ["known"] "" => "object";
    post "/compute/songs" compute "把上傳好的 .kara 存進曲庫。已有同一首時回傳原本的" [] "{upload_id}" => "{id,rev}";
    post "/compute/songs/{id}/confirm" compute "對方核對過這台替它處理的歌" [] "{title,artist}" => "{id,rev}";
    get "/compute/songs/{id}/cover" compute "封面" [] "" => "application/octet-stream";
    get "/compute/library" owner "這台與歌曲庫主機之間的狀態；沒有使用時為 null" [] "" => "ComputeLibrary";
    post "/compute/library/sync" owner "立即重試。older 為 true 時，這台原有的歌也送過去" [] "{older?}" => "ComputeLibrary";
    delete "/compute/library" owner "不再使用歌曲庫主機。已下載的歌留在這台" [] "" => "204";
    get "/compute/hosts" owner "已配對的處理主機、狀態，以及各自正在替這台處理幾首" [] "" => "ComputeHostState[]";
    get "/compute/host" owner "第一台處理主機的狀態；沒有時為 null" [] "" => "ComputeStatus";
    post "/compute/host" owner "連接另一台主機。for 是交給它的工作：process（最多 8 台）、library；已經配對過同一台時不需要 code" [] "{url,code?,for?,download?}" => "ComputeStatus";
    delete "/compute/host" owner "不再使用 url 那台處理主機，沒做完的歌換一台做；沒給 url 時全部中斷" ["url"] "" => "204";
    get "/compute/host/playlists" owner "各台處理主機開放的歌單與這台缺少的數量" [] "" => "ComputePlaylist[]";
    get "/compute/host/sync" owner "下載進度；從未下載過時為 null" [] "" => "ComputeSync";
    post "/compute/host/sync" owner "開始或接續下載歌單" [] "{playlist_ids}" => "ComputeSync";
    delete "/compute/host/sync" owner "停止下載，保留已完成的歌" [] "" => "204";
    get "/compute/share" owner "替別台電腦處理的設定" [] "" => "ComputeShare";
    patch "/compute/share" owner "修改分享設定" [] "{enabled?,process?,library?,keep?,playlists?}" => "ComputeShare";
    post "/compute/share/code" owner "產生新的配對碼" [] "" => "ComputeShare";
    delete "/compute/share/clients/{id}" owner "撤銷一台電腦" [] "" => "ComputeShare";
    post "/songs/export" member "準備 .kara 下載" [] "ExportOptions" => "{download_url,name,bytes,skipped,expires_at}";
    get "/exports/{id}" read "下載 .kara，支援 Range" [] "" => "application/octet-stream";
    get "/archives/{id}" read "上傳的 .kara 內容" [] "" => "ArchiveInfo";
    post "/archives/{id}/import" read "匯入 .kara。indexes 空白為全部" [] "{indexes?,on_duplicate,playlist_name?}" => "Song[]";
    get "/playlists" read "自己的與共享的歌單，不含內容" [] "" => "Playlist[]";
    post "/playlists" member "建立歌單" [] "{name,shared?,collaborative?}" => "Playlist";
    get "/playlists/{id}" read "歌單內容" [] "" => "Playlist";
    patch "/playlists/{id}" read "改名與分享設定（建立者）" [] "{name?,shared?,collaborative?}" => "Playlist";
    delete "/playlists/{id}" read "刪除歌單（建立者）" [] "" => "204";
    post "/playlists/{id}/items" read "加入歌曲" [] "{song_id,key?}" => "Playlist";
    patch "/playlists/{id}/items" read "重新排序，沒列到的接在後面" [] "{order}" => "Playlist";
    patch "/playlists/{id}/items/{item}" read "設定 Key，null 為自動" [] "{key?}" => "Playlist";
    delete "/playlists/{id}/items/{item}" read "移除" [] "" => "204";
    get "/profiles" any "選人畫面" [] "" => "Profile[]";
    post "/profiles" any "建立成員；帶著訪客憑證呼叫時就地轉為成員。開啟 features.approve_accounts 時要等擁有者核准" [] "{name,pin?,avatar?}" => "{token,me}";
    get "/profiles/{id}" read "個人資料" [] "" => "Profile";
    patch "/profiles/{id}" owner "管理成員" [] "{name?,role?,pin?,reset_pin?,approve?,queue_limit?}" => "Profile";
    delete "/profiles/{id}" read "刪除帳號（本人或擁有者）" [] "" => "204";
    get "/profiles/{id}/avatar" any "頭像" [] "" => "image/jpeg";
    get "/profiles/{id}/banner" any "橫幅" [] "" => "image/jpeg";
    get "/profiles/{id}/stats" read "統計" [] "" => "ProfileStats";
    get "/profiles/{id}/performances" read "演唱紀錄，不含音高軌跡" ["limit","cursor"] "" => "Page<Performance>";
    get "/profiles/{id}/badges" read "徽章與進度" [] "" => "Badge[]";
    post "/auth/login" any "登入" [] "{profile_id,pin?}" => "{token,me}";
    get "/guests" member "在主機上加入的訪客，最近唱過的在前。擁有者、主機上沒有登入的畫面，以及 party.can_control 允許的成員可用" [] "" => "Profile[]";
    post "/guests" member "替現場的人加入訪客，之後用 profile.id 指定為歌手。不發憑證，也不影響自己的登入。沒有 name 時取名「訪客 N」，最多 24 位" [] "{name?}" => "Profile";
    patch "/guests/{id}" member "替在主機上加入的訪客改名" [] "{name}" => "Profile";
    get "/auth/guest" any "訪客不填名稱時會得到的名稱，例如「訪客 1」。不在同一個網路時要附房號" ["room"] "" => "{name}";
    post "/auth/guest" any "以訪客身分登入。沒有 name 時依序取名。不在同一個網路時要附房號" [] "{name?,room?}" => "{token,me}";
    post "/auth/logout" any "登出" [] "" => "204";
    get "/me" read "自己的完整資料" [] "" => "Me";
    patch "/me" read "修改 profile、singer、ui、pin，或確認已看過登入失敗通知" [] "{profile?,singer?,ui?,pin?,failed_logins_seen?}" => "Me";
    put "/me/avatar" read "上傳頭像，內容為圖片本體" [] "image/*" => "Profile";
    delete "/me/avatar" read "移除頭像" [] "" => "Profile";
    put "/me/banner" read "上傳橫幅，內容為圖片本體" [] "image/*" => "Profile";
    delete "/me/banner" read "移除橫幅" [] "" => "Profile";
    put "/me/favorites/{song_id}" read "加入最愛" [] "" => "204";
    delete "/me/favorites/{song_id}" read "移除最愛" [] "" => "204";
    post "/performances" read "新增成績" [] "Performance" => "Performance";
    get "/performances/{id}" read "單筆成績，含音高軌跡" [] "" => "Performance";
    delete "/performances/{id}" read "刪除自己的成績與錄音；擁有者可以刪除任何人的" [] "" => "204";
    delete "/performances/{id}/recording" read "只刪除自己的錄音，成績留著。共用麥克風的人是同一個檔案，會一起刪除" [] "" => "204";
    get "/performances/{id}/recording" read "播放錄音" [] "" => "audio/*";
    put "/performances/{id}/recording" read "上傳錄音，內容為音檔本體。這首歌要開啟錄音，且本人沒有退出。meta（VoiceMeta）代表沒有伴奏的原聲" ["also","meta"] "audio/*" => "Performance";
    get "/performances/{id}/take" read "同一次演唱的所有人、每個人的聲音，以及沒有錄音的時間" [] "" => "Take";
    get "/performances/{id}/voice" read "這個人的歌聲，已加上效果，從歌曲開頭開始。fx 是 VoiceFx，省略時和演唱時相同" ["fx","mono"] "" => "audio/flac";
    get "/performances/{id}/stem/{stem}" read "演唱當時的 Key 與速度的 instrumental、backing 或 lead" [] "" => "audio/flac";
    get "/performances/{id}/delay" read "自動對齊：這份錄音和歌曲差多少，約一秒。看不出來時 delay_ms 是 null" [] "" => "TakeDelay";
    post "/performances/{id}/mix" read "混音，可以只要 start_ms 到 end_ms 這一段。放進影片用 m4a；完成後才回應，可能要十幾秒" [] "TakeMix" => "{download_url}";
    get "/performances/{id}/mixes/{file}" read "下載混音，支援 Range" [] "" => "audio/*";
    get "/rooms" member "所有房間" [] "" => "Room[]";
    post "/rooms" member "建立線上房間" [] "{name,mode?}" => "Room";
    get "/rooms/{code}" any "以房號查詢（需登入），local 為這台主機；外部訪客要用房號" [] "" => "Room";
    delete "/rooms/{code}" member "關閉房間（建立者或擁有者）" [] "" => "204";
    get "/backgrounds" read "輪播背景的設定與清單，依播放順序" [] "" => "Backgrounds";
    post "/backgrounds" owner "加入一個檔案（multipart 欄位 file）：JPEG、PNG、WebP、MP4、MOV、WebM、MKV，500 MB 以內，最多 200 個。影片轉成 MP4 後才回應，可能要好幾分鐘" [] "multipart/form-data" => "BackgroundItem";
    patch "/backgrounds" owner "改變順序；order 是全部檔案的 id" [] "{order}" => "Backgrounds";
    delete "/backgrounds/{id}" owner "刪除一個檔案" [] "" => "204";
    get "/backgrounds/{id}/file" read "圖片或影片。支援 Range" [] "" => "application/octet-stream";
    get "/skins" read "主機用的 skin 與全部的 skin" [] "" => "Skins";
    post "/skins" owner "匯入 .kuskin（multipart 欄位 file），100 MB 以內，最多 50 個" [] "multipart/form-data" => "Skin";
    post "/skins/new" owner "建立沒有檔案的 skin；theme 是 SkinTheme" [] "{name,author?,theme?}" => "Skin";
    patch "/skins/{id}" owner "修改名稱、作者、版本、theme（整份取代）或 style.css。css 是空字串時刪除" [] "{name?,author?,version?,theme?,css?}" => "Skin";
    delete "/skins/{id}" owner "刪除 skin。主機正在用的話改回內建的外觀" [] "" => "204";
    get "/skins/{id}/css" owner "作者寫的 style.css" [] "" => "{css}";
    get "/skins/{id}/export" read "下載 .kuskin" [] "" => "application/zip";
    put "/skins/{id}/files/{folder}/{name}" owner "加入或取代一個檔案（multipart 欄位 file），例如 ranks/s。圖片與音效會重新編碼" [] "multipart/form-data" => "Skin";
    delete "/skins/{id}/files/{folder}/{name}" owner "刪除一個檔案" [] "" => "Skin";
    get "/skins/{id}/at/{rev}/{path}" read "skin 的檔案。rev 是 Skin.rev，內容改變時會不同；style.css 是檢查並限制範圍後的版本" [] "" => "application/octet-stream";
    post "/rooms/{code}/code" member "換掉本機房間的房號；裡面的人不受影響" [] "" => "Room";
    post "/rooms/{code}/pause" any "不必加入就暫停主機的房間；規則和房間裡的暫停一樣" [] "" => "204";
    get "/rooms/{code}/recorded" any "目前的歌手中同意錄音的人" [] "" => "string[]";
    get "/rooms/{code}/chain" any "合唱接力時每人伴奏要延後多少" [] "" => "object[]";
    get "/openapi.json" any "這份文件" [] "" => "object";
    get "/docs" any "文件網頁" [] "" => "text/html";
};

fn schema(t: &str) -> Value {
    if let Some(x) = t.strip_prefix("Page<").and_then(|x| x.strip_suffix('>')) {
        return json!({ "type": "object", "required": ["items", "total"], "properties": { "items": { "type": "array", "items": schema(x) }, "next_cursor": { "type": ["string", "null"] }, "total": { "type": "integer" } } });
    }
    if let Some(x) = t.strip_suffix("[]") {
        return json!({ "type": "array", "items": schema(x) });
    }
    if let Some(x) = t.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
        let mut props = Map::new();
        for f in x.split(',') {
            let name = f.trim_end_matches('?');
            props.insert(name.into(), match name {
                "scenario" => schema("Scenario"), "tier" => schema("ModelTier"), "settings" => schema("AppSettings"), "me" => schema("Me"), "role" => schema("Role"), "mode" => schema("RoomMode"), "origin" => schema("LyricOrigin"), "singer" => schema("SingerPrefs"), "ui" => schema("UiPrefs"), "theme" => schema("SkinTheme"),
                "stages" => json!({ "type": "array", "items": schema("Stage") }), "owner" => schema("{name,pin?}"), "profile" => json!({ "type": "object" }),
                "items" => json!({ "type": "array", "items": schema("ImportRequest") }), "order" => json!({ "type": "array", "items": { "type": "string" } }), "indexes" => json!({ "type": "array", "items": { "type": "integer" } }), "on_duplicate" => schema("OnDuplicate"), "skipped" => json!({ "type": "array", "items": { "type": "object", "properties": { "song_id": { "type": "string" }, "error": schema("ApiError") } } }),
                "key" => json!({ "type": ["integer", "null"] }), "added_at" | "bytes" | "offset" | "chunk" | "expires_at" => json!({ "type": "number" }),
                "adjust" => json!({ "type": "object" }), "signed_in" | "reset" | "use_heard" | "reset_pin" | "approve" | "failed_logins_seen" | "setup_done" | "allowed" | "shared" | "collaborative" | "done" | "dismiss" | "local" => json!({ "type": "boolean" }), "round_trip_ms" | "confidence" => json!({ "type": "number" }), "channel" => json!({ "type": "integer" }),
                _ => json!({ "type": "string" }),
            });
        }
        return json!({ "type": "object", "properties": props, "required": x.split(',').filter(|f| !f.ends_with('?')).collect::<Vec<_>>() });
    }
    if t == "object" || t == "string" {
        json!({ "type": t })
    } else {
        json!({ "$ref": format!("#/components/schemas/{t}") })
    }
}
fn content(t: &str) -> Value {
    if t == "multipart/form-data" {
        return json!({ t: { "schema": { "type": "object", "properties": { "file": { "type": "string", "format": "binary" } }, "required": ["file"] } } });
    }
    if t.contains('/') {
        json!({ t: { "schema": { "type": "string", "format": "binary" } } })
    } else {
        json!({ "application/json": { "schema": schema(t) } })
    }
}
pub static DOCUMENT: LazyLock<Value> = LazyLock::new(|| {
    let mut paths = Map::new();
    for o in OPS {
        let mut params: Vec<Value> = o.path.split('{').skip(1).filter_map(|x| x.split('}').next()).map(|n| json!({ "name": n, "in": "path", "required": true, "schema": { "type": "string" } })).collect();
        params.extend(
            o.query
                .iter()
                .map(|n| json!({ "name": n, "in": "query", "schema": { "type": "string" } })),
        );
        let ok = if o.response == "204" {
            json!({ "204": { "description": "完成" } })
        } else {
            json!({ "200": { "description": "成功", "content": content(o.response) } })
        };
        let mut responses = ok;
        responses["default"] = json!({ "description": "錯誤", "content": content("ApiError") });
        let access = match o.access {
            "any" => "免登入",
            "read" => "需登入（含訪客）或在主機上",
            "member" => "成員以上",
            _ => "擁有者",
        };
        let mut op = json!({ "summary": o.summary, "description": format!("權限：{access}"), "tags": [o.path.split('/').nth(1).unwrap_or("")], "parameters": params, "responses": responses });
        if !o.body.is_empty() {
            op["requestBody"] = json!({ "required": true, "content": content(o.body) });
        }
        if o.access == "any" {
            op["security"] = json!([]);
        }
        paths.entry(o.path.to_string()).or_insert_with(|| json!({}))[o.method] = op;
    }
    json!({
        "openapi": "3.1.0",
        "info": { "title": kara_core::PRODUCT_NAME, "version": env!("CARGO_PKG_VERSION"), "description": "時間單位為毫秒，音高為 MIDI。即時同步走 WebSocket /api/v1/ws：第一則送 ClientMessage.hello，伺服器回 ServerMessage.welcome。" },
        "servers": [{ "url": "/api/v1" }],
        "security": [{ "bearer": [] }, { "cookie": [] }],
        "paths": paths,
        "components": {
            "securitySchemes": { "bearer": { "type": "http", "scheme": "bearer" }, "cookie": { "type": "apiKey", "in": "cookie", "name": crate::security::COOKIE } },
            "schemas": serde_json::from_str::<Value>(SCHEMAS).unwrap_or_else(|_| json!({})),
        }
    })
});

fn allowed(app: &AppState, auth: &Auth) -> ApiResult<()> {
    if auth.peer.local || auth.profile.is_some() || app.settings().features.public_api {
        Ok(())
    } else {
        Err(AppError::disabled("public_api"))
    }
}
pub async fn json(State(app): State<AppState>, auth: Auth) -> ApiResult<Json<&'static Value>> {
    allowed(&app, &auth)?;
    Ok(Json(&DOCUMENT))
}
pub async fn docs(State(app): State<AppState>, auth: Auth) -> ApiResult<Html<&'static str>> {
    allowed(&app, &auth)?;
    Ok(Html(include_str!("docs.html")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_reference_resolves() {
        let text = DOCUMENT.to_string();
        let known = DOCUMENT["components"]["schemas"].as_object().unwrap();
        for r in text.split("#/components/schemas/").skip(1) {
            let n = r.split('"').next().unwrap();
            assert!(known.contains_key(n), "missing schema {n}");
        }
        assert!(
            DOCUMENT["components"]["schemas"]["ClientMessage"]["oneOf"].as_array().unwrap().len()
                > 20
        );
        assert_eq!(
            DOCUMENT["components"]["schemas"]["Role"]["enum"],
            json!(["owner", "member", "guest"])
        );
    }
}
