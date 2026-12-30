//! OpenAPI 3.1 document. Types are generated from kara-core by build.rs; routes are listed in the
//! table below, and tests confirm that each one really exists.
use crate::{
    error::{ApiResult, AppError},
    security::Auth,
    state::AppState,
};
use axum::{Json, extract::State, response::Html};
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

const SCHEMAS: &str = include_str!(concat!(env!("OUT_DIR"), "/schemas.json"));

/// Permission: compute is a paired computer's credential, any needs no sign-in, read is signed in
/// or local, member, owner.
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

/// Type notation: `X` is JSON, `X[]` an array, `Page<X>` a page, `{a,b?}` a simple object, `204` no
/// content, and anything else containing `/` is a MIME type.
pub const OPS: &[Op] = ops! {
    get "/info" any "Server information and URLs that phones can open" [] "" => "ServerInfo";
    get "/link" owner "Current state of the invite link for friends outside" [] "" => "LinkStatus";
    post "/link" owner "Create an invite link and return immediately; requires an open online room. When a tool must be downloaded it first returns needs_download; after consent, call again with download" [] "{download?}" => "LinkStatus";
    delete "/link" owner "Close the invite link; people who came in through it are disconnected. It also closes automatically when the last online room closes" [] "" => "204";
    post "/link/check" owner "Connect from this computer to its own URL (network.public_url) to confirm that it reaches this computer" [] "" => "AddressCheck";
    get "/ping" any "Measure latency, also used to confirm which computer a URL reaches. n is 1–64 letters or digits" ["n"] "" => "{proof}";
    get "/speed" any "Random data for measuring download speed, up to 4 MB" ["bytes"] "" => "application/octet-stream";
    get "/setup" any "First-time setup status" [] "" => "{setup_done,allowed,code?,scenario,library_path?}";
    post "/setup" any "First-time setup. Can be called directly from this computer; other devices must include setup_code" [] "{scenario,owner,library_path?,tier?,overrides?,split_backing?,languages?,setup_code?}" => "{token,settings}";
    get "/hardware" owner "Hardware and the recommended model tier" [] "" => "HardwareInfo";
    get "/settings" owner "All settings" [] "" => "AppSettings";
    patch "/settings" owner "JSON merge patch, takes effect immediately" [] "AppSettings" => "AppSettings";
    get "/settings/scenes" owner "What each of the five scenarios looks like after switching" [] "" => "Scenes";
    post "/settings/scenes" owner "Switch scenario: scenario, adjust (SceneSettings fields to change along the way), reset (use defaults). The scenario being left remembers the current settings" [] "{scenario,adjust?,reset?}" => "AppSettings";
    get "/models" member "Model list and download progress" [] "" => "ModelInfo[]";
    post "/models/{id}/download" owner "Download models in the background" [] "" => "ModelInfo";
    delete "/models/{id}" owner "Delete a model file" [] "" => "204";
    delete "/models/{id}/download" owner "Stop a download, keeping what was downloaded" [] "" => "204";
    post "/models/plan" member "Download list: models, tools and Python environment needed for the given tier and languages, including installed ones. Fields not given use the current settings" [] "PlanRequest" => "DownloadPlan";
    post "/models/install" owner "Download items in the list in the background, only the listed ids" [] "{ids}" => "DownloadPlan";
    post "/models/python-env/repair" owner "Delete and reinstall the Python environment; progress is under python-env in the list. Returns conflict while a song is being processed or during installation" [] "" => "DownloadPlan";
    get "/models/folder" owner "Folder of the models and the Python environment, free space, and the progress while they are being moved" [] "" => "{path,default_path,fixed,missing,free_bytes?,moving?,error?}";
    post "/models/folder/check" owner "What moving to a folder would do: the folder that will be used, bytes to move and whether they fit. null is the default folder" [] "{path?}" => "{path,bytes,free_bytes?,fits}";
    put "/models/folder" owner "Move the models and the Python environment to another folder in the background. Returns conflict while something is being downloaded" [] "{path?}" => "{path,default_path,fixed,missing,free_bytes?,moving?,error?}";
    delete "/models/folder" owner "Stop moving; everything stays in the old folder" [] "" => "204";
    get "/models/options" member "Processing methods this host can choose, with reasons" [] "" => "ModelOptions";
    get "/models/tiers" member "Models used by each tier and their total size" [] "" => "object";
    get "/tools" owner "Standalone tools and their versions; with check=true, look for new versions" ["check"] "" => "object";
    post "/tools/{id}/update" owner "Update a tool in the background" [] "" => "object";
    post "/tools/{id}/rollback" owner "Roll back to the previous version" [] "" => "object";
    post "/library/rescan" owner "Rescan the library folder" [] "" => "{songs}";
    get "/import/cookies" owner "Whether sign-in cookies have been imported for each site, without their contents" [] "" => "{platform,added_at,signed_in,expires_at}[]";
    put "/import/cookies/{platform}" owner "Import cookies.txt, keeping only the part for that site; platform is youtube or bilibili" [] "application/octet-stream" => "{platform,added_at,signed_in,expires_at}[]";
    delete "/import/cookies/{platform}" owner "Remove imported cookies" [] "" => "{platform,added_at,signed_in,expires_at}[]";
    get "/import/servers" read "Connected music servers. Only for people who can import; url and username only for the owner, sign-ins for nobody" [] "" => "MusicServer[]";
    post "/import/servers" owner "Connect a music server, or renew the sign-in of a connected one. Tries it first; a password is used once and not kept" [] "ConnectMusicServer" => "MusicServer";
    delete "/import/servers/{id}" owner "Disconnect a music server. Imported songs stay" [] "" => "204";
    post "/import/servers/{id}/check" owner "Whether the server answers and still accepts the sign-in" [] "" => "204";
    get "/import/servers/{id}/covers/{cover}" read "Cover from a music server, as in SearchHit.thumbnail" [] "" => "image/jpeg";
    post "/import/plex" owner "Start signing in to Plex; the user enters the code at https://plex.tv/link" [] "" => "PlexPin";
    get "/import/plex/{id}" owner "Whether the code has been entered; ask every two seconds. Then connect one of the machines with POST /import/servers" [] "" => "PlexSignIn";
    get "/storage" owner "Space used by each kind of file" [] "" => "{categories,total,library_free,data_free}";
    get "/backup" owner "Download a backup of accounts, images, scores, favorites, playlists and settings. Excludes songs, recordings, PINs, tokens and passwords" [] "" => "application/octet-stream";
    get "/backup/copies" owner "Backups kept on this computer: one per day and the state before each restore" [] "" => "object";
    post "/backup/preview" owner "Upload a backup and preview its contents and effects, without changing any data. The body is the file itself; the id is valid for one hour" [] "application/octet-stream" => "{id,created_at,app_version,private,counts,accounts,you?,replace,merge,settings}";
    get "/backup/preview/{id}" owner "Preview a backup kept on this computer" [] "" => "{id,created_at,app_version,private,counts,accounts,you?,replace,merge,settings}";
    post "/backup/restore" owner "Restore. mode is replace or merge; an owner with a PIN must include it" [] "{id,mode,settings?,machine_settings?,you?,pin?}" => "{effect,settings,undo}";
    post "/backup/undo" owner "Return to the state before the most recent restore" [] "{pin?}" => "{effect,settings,undo}";
    get "/tokens" member "Your own API tokens" [] "" => "object";
    post "/tokens" member "Create an API token with scope read or control; the token is shown only this once" [] "{name,scope,expires_days?}" => "{id,name,scope,created_at,last_used_at,expires_at,token}";
    delete "/tokens/{id}" member "Revoke an API token" [] "" => "204";
    get "/audio/devices" owner "Native audio devices" [] "" => "AudioDevice[]";
    post "/audio/calibrate" owner "Play a test tone and measure round-trip latency; mic_id selects a connected microphone or phone" [] "{input_device?,output_device?,channel?,mic_id?}" => "{round_trip_ms,confidence}";
    get "/tls" any "HTTPS status and certificate installation steps" [] "" => "object";
    get "/tls/ca.crt" any "Download the public certificate of the local certificate authority" [] "" => "application/x-x509-ca-cert";
    get "/qr.svg" any "Generate a QR code" ["text"] "" => "image/svg+xml";
    get "/songs" read "The library. Search matches across Traditional and Simplified Chinese, and supports pinyin, initials, kana, romaji and Korean initial consonants" ["q","lang","sort","filter","limit","cursor"] "" => "Page<Song>";
    get "/songs/{id}" read "One song" [] "" => "Song";
    patch "/songs/{id}" member "Edit metadata" [] "Song" => "Song";
    delete "/songs/{id}" member "Delete a song (the owner or the importer)" [] "" => "204";
    get "/songs/{id}/chart" read "Lyrics and notes" [] "" => "Chart";
    put "/songs/{id}/chart" member "Editor save. Returns 409 conflict when If-Match differs from the current version" [] "Chart" => "Chart";
    get "/songs/{id}/beats" read "Beats and the first beat of each bar, in original song time without offset_ms. Songs imported earlier have no bar lines" [] "" => "Beats";
    get "/songs/{id}/f0" read "The original singer's pitch" [] "" => "F0Track";
    get "/songs/{id}/conflicts" read "Lyric conflicts" [] "" => "LyricConflict[]";
    post "/songs/{id}/conflicts/{cid}" member "Choose the source text or what the model heard. If-Match works as for saving lyrics, and the ETag in the response is the new version" [] "{use_heard}" => "LyricConflict[]";
    get "/songs/{id}/review" read "Members, or the guest who requested this one-off song. The song's current title, artist and lyrics, in the same format as the import review. edited: the lyrics have been edited by hand; can_undo: it can return to the state before the last fix; job_id: the fix in progress" [] "" => "SongFix";
    post "/songs/{id}/lyrics/search" read "Same permission as /songs/{id}/review. Search for lyrics manually, with the same body and response as /imports/{id}/search" [] "LyricSearch" => "LyricSearchResult";
    post "/songs/{id}/fix" read "Same permission as /songs/{id}/review. Fix the title, artist, language or lyrics, with the same body as /imports/{id}/confirm; with hide_lyrics true no lyrics are shown, and with now true the change is made immediately even while being sung (except in a relay). The original lyrics stay in use until the new ones are done; if someone is singing, they are swapped in afterward and the job's notes contain after_song. Returns 409 when manual edits would be lost, unless discard_edits is true. job is null when no reprocessing is needed, otherwise returns 202" [] "ConfirmRequest" => "FixResult";
    post "/songs/{id}/fix/undo" read "Same permission as /songs/{id}/review. Return to the state before the last fix, including the manual edits at that time; a fix still in progress is stopped first. Returns 409 while the song is being sung or if it has been edited by hand since; the latter can be skipped with discard_edits" [] "{discard_edits?}" => "FixResult";
    post "/songs/{id}/report" read "Report wrong lyrics; the song is listed under Needs checking" [] "" => "204";
    get "/songs/{id}/lyrics/candidates" member "Other lyric versions" [] "" => "LyricCandidate[]";
    post "/songs/{id}/lyrics/apply" member "Replace the lyrics and realign. If-Match works as for saving lyrics" [] "{origin?,external_id?,text?}" => "ImportJob";
    post "/songs/{id}/reprocess" member "Rerun the specified stages" [] "{stages}" => "ImportJob";
    get "/songs/{id}/files/{name}" read "Audio tracks, video, cover. Supports Range and ETag" ["v"] "" => "application/octet-stream";
    get "/songs/{id}/export" read "Export lyrics" ["format"] "" => "text/plain";
    get "/songs/{id}/leaderboard" read "Each person's best score; since counts only those after that time" ["since"] "" => "Performance[]";
    get "/search" read "Online search. With server, the id of a music server, that one is searched instead; its hits may have a list" ["q","platform","server","limit"] "" => "SearchHit[]";
    get "/imports" read "Import jobs" [] "" => "ImportJob[]";
    post "/imports" read "Start an import" [] "ImportRequest" => "ImportJob";
    get "/imports/{id}" read "One job" [] "" => "ImportJob";
    delete "/imports/{id}" read "Cancel, or remove a finished job. A new song not yet reviewed is deleted with it; returns conflict while it is queued or playing" [] "" => "204";
    post "/imports/{id}/confirm" read "Review the title, artist, language and lyrics of an import. No fields means everything is correct; only affected steps are redone, and a new job may be returned. Give either lyrics or candidate; when the candidate's origin is model, the recognized lyrics are used instead. Limited to the importer and the owner" [] "ConfirmRequest" => "ImportJob";
    post "/imports/{id}/search" read "Search for lyrics manually, only returning results. With query it is searched as is, otherwise the title plus artist is used. Sources that did not respond are listed in failed; a new search for the same song cancels the previous one. Limited to the importer and the owner" [] "LyricSearch" => "LyricSearchResult";
    post "/imports/confirm" read "Review several at once, all as shown on screen. Each result is reported separately" [] "{ids}" => "ConfirmResult[]";
    post "/imports/{id}/retry" read "Retry. With mode simple or full, redo in that mode, which also works on finished ones; with local true, do not hand it to a compute host. The body may be omitted" [] "{mode?,local?}" => "ImportJob";
    post "/uploads" read "Upload an audio or video file in the field file" [] "multipart/form-data" => "{upload_id,name}";
    post "/imports/{id}/models" read "Answer how to handle missing models: download (owner only), use_installed or lyrics_only. all applies it to other waiting songs and cannot be combined with download" [] "{answer,all?}" => "ImportJob";
    post "/imports/{id}/info" read "Add song information and search for lyrics again, or keep things as they are with dismiss. Also used to answer asks_name" [] "{title?,artist?,lang?,lyrics?,dismiss?}" => "ImportJob";
    get "/audio/status" read "Current devices and latency of native audio; null when not running" [] "" => "object";
    post "/imports/batch" read "Import several songs at once, optionally adding them to a playlist. Those that cannot start are returned as failed jobs" [] "{items,playlist_id?}" => "ImportJob[]";
    post "/import/resolve" read "Expand video and playlist links in text. With detail=true the response is {hits,links,unavailable,truncated} instead" ["detail"] "{text}" => "SearchHit[]";
    post "/uploads/resumable" read "Start a chunked upload" [] "{name,bytes}" => "{upload_id,name,bytes,offset,done,chunk}";
    get "/uploads/{id}" read "How much has been received" [] "" => "{upload_id,name,bytes,offset,done,chunk}";
    put "/uploads/{id}" read "Send one chunk; the body is the file data itself. offset must equal the length already received" ["offset"] "application/octet-stream" => "{upload_id,name,bytes,offset,done,chunk}";
    delete "/uploads/{id}" read "Abandon an upload" [] "" => "204";
    post "/compute/pair" any "Exchange a pairing code for a token. Accepts only https or private network ranges" [] "{code,name}" => "{token}";
    delete "/compute/pair" compute "Unpair" [] "" => "204";
    get "/compute/status" compute "Compute host status" [] "" => "ComputeStatus";
    post "/compute/jobs" compute "Submit a job. The same key is not submitted twice; via lists the hosts passed through" ["key","via"] "ImportRequest" => "ImportJob";
    delete "/compute/jobs" compute "Cancel the job submitted with this key; used when no id was received" ["key"] "" => "204";
    get "/compute/jobs/{id}" compute "One job" [] "" => "ImportJob";
    delete "/compute/jobs/{id}" compute "Cancel" [] "" => "204";
    get "/compute/jobs/{id}/events" compute "Progress (SSE), each event an ImportJob. Sends the current state on connecting and closes when done" [] "" => "text/event-stream";
    post "/compute/jobs/{id}/models" compute "Answer how to handle missing models: use_installed or lyrics_only" [] "{answer}" => "ImportJob";
    post "/compute/jobs/{id}/confirm" compute "Content reviewed by the user of this computer" [] "ConfirmRequest" => "ImportJob";
    post "/compute/jobs/{id}/search" compute "Search for lyrics manually" [] "LyricSearch" => "LyricSearchResult";
    post "/compute/jobs/{id}/info" compute "Add song information" [] "{title?,artist?,lang?,lyrics?,dismiss?}" => "ImportJob";
    get "/compute/jobs/{id}/archive" compute "The finished .kara, supports Range" [] "" => "application/octet-stream";
    post "/compute/uploads" compute "Start a chunked upload" [] "{name,bytes}" => "{upload_id,name,bytes,offset,done,chunk}";
    get "/compute/uploads/{id}" compute "How much has been received" [] "" => "{upload_id,name,bytes,offset,done,chunk}";
    put "/compute/uploads/{id}" compute "Send one chunk" ["offset"] "application/octet-stream" => "{upload_id,name,bytes,offset,done,chunk}";
    get "/compute/playlists" compute "Playlists open for download" [] "" => "{id,name,count}[]";
    get "/compute/playlists/{id}/songs" compute "Songs in the playlist, with fingerprint" [] "" => "object";
    get "/compute/songs/{id}/archive" compute "Songs in open playlists, supports Range" [] "" => "application/octet-stream";
    get "/compute/songs" compute "The whole library. known is the previous revision; songs is null when nothing changed" ["known"] "" => "object";
    post "/compute/songs" compute "Save an uploaded .kara into the library. Returns the existing song when it is already there" [] "{upload_id}" => "{id,rev}";
    post "/compute/songs/{id}/confirm" compute "The other side reviewed a song this computer processes for it" [] "{title,artist}" => "{id,rev}";
    get "/compute/songs/{id}/cover" compute "Cover" [] "" => "application/octet-stream";
    get "/compute/library" owner "Status between this computer and the library host; null when not in use" [] "" => "ComputeLibrary";
    post "/compute/library/sync" owner "Retry now. With older true, songs this computer already had are sent too" [] "{older?}" => "ComputeLibrary";
    delete "/compute/library" owner "Stop using the library host. Downloaded songs stay on this computer" [] "" => "204";
    get "/compute/hosts" owner "Paired processing hosts, their status, and how many songs each is processing for this computer" [] "" => "ComputeHostState[]";
    get "/compute/host" owner "Status of the first processing host; null when there is none" [] "" => "ComputeStatus";
    post "/compute/host" owner "Connect another host. for is the work handed to it: process (up to 8) or library; no code is needed when the same host is already paired" [] "{url,code?,for?,download?}" => "ComputeStatus";
    delete "/compute/host" owner "Stop using the processing host at url, and have another do its unfinished songs; without url, disconnect all" ["url"] "" => "204";
    get "/compute/host/playlists" owner "Playlists each processing host has open, and how many songs this computer lacks" [] "" => "ComputePlaylist[]";
    get "/compute/host/sync" owner "Download progress; null if nothing was ever downloaded" [] "" => "ComputeSync";
    post "/compute/host/sync" owner "Start or resume downloading playlists" [] "{playlist_ids}" => "ComputeSync";
    delete "/compute/host/sync" owner "Stop downloading, keeping finished songs" [] "" => "204";
    get "/compute/share" owner "Settings for processing for other computers" [] "" => "ComputeShare";
    patch "/compute/share" owner "Change sharing settings" [] "{enabled?,process?,library?,keep?,playlists?}" => "ComputeShare";
    post "/compute/share/code" owner "Generate a new pairing code" [] "" => "ComputeShare";
    delete "/compute/share/clients/{id}" owner "Revoke a computer" [] "" => "ComputeShare";
    post "/songs/export" member "Prepare a .kara download" [] "ExportOptions" => "{download_url,name,bytes,skipped,expires_at}";
    get "/exports/{id}" read "Download a .kara, supports Range" [] "" => "application/octet-stream";
    get "/archives/{id}" read "Contents of the uploaded .kara" [] "" => "ArchiveInfo";
    post "/archives/{id}/import" read "Import a .kara. Empty indexes means all" [] "{indexes?,on_duplicate,playlist_name?}" => "Song[]";
    get "/playlists" read "Your own and shared playlists, without their contents" [] "" => "Playlist[]";
    post "/playlists" member "Create a playlist" [] "{name,shared?,collaborative?}" => "Playlist";
    get "/playlists/{id}" read "Playlist contents" [] "" => "Playlist";
    patch "/playlists/{id}" read "Rename and sharing settings (creator)" [] "{name?,shared?,collaborative?}" => "Playlist";
    delete "/playlists/{id}" read "Delete a playlist (creator)" [] "" => "204";
    post "/playlists/{id}/items" read "Add songs" [] "{song_id,key?}" => "Playlist";
    patch "/playlists/{id}/items" read "Reorder; unlisted items are appended after" [] "{order}" => "Playlist";
    patch "/playlists/{id}/items/{item}" read "Set the key; null is automatic" [] "{key?}" => "Playlist";
    delete "/playlists/{id}/items/{item}" read "Remove" [] "" => "204";
    get "/profiles" any "Profile picker screen" [] "" => "Profile[]";
    post "/profiles" any "Create a member; when called with a guest token, the guest is turned into a member in place. With features.approve_accounts enabled, the owner must approve first" [] "{name,pin?,avatar?}" => "{token,me}";
    get "/profiles/{id}" read "Profile" [] "" => "Profile";
    patch "/profiles/{id}" owner "Manage members" [] "{name?,role?,pin?,reset_pin?,approve?,queue_limit?}" => "Profile";
    delete "/profiles/{id}" read "Delete an account (the user or the owner)" [] "" => "204";
    get "/profiles/{id}/avatar" any "Avatar" [] "" => "image/jpeg";
    get "/profiles/{id}/banner" any "Banner" [] "" => "image/jpeg";
    get "/profiles/{id}/stats" read "Statistics" [] "" => "ProfileStats";
    get "/profiles/{id}/performances" read "Performance history, without pitch traces" ["limit","cursor"] "" => "Page<Performance>";
    get "/profiles/{id}/badges" read "Badges and progress" [] "" => "Badge[]";
    post "/auth/login" any "Sign in" [] "{profile_id,pin?}" => "{token,me}";
    get "/guests" member "Guests added on the host, most recent singers first. Available to the owner, screens on the host with nobody signed in, and members allowed by party.can_control" [] "" => "Profile[]";
    post "/guests" member "Add a guest for someone present, to be assigned as a singer by profile.id afterward. No token is issued and your own sign-in is unaffected. Without name it is named Guest N; at most 24" [] "{name?}" => "Profile";
    patch "/guests/{id}" member "Rename a guest added on the host" [] "{name}" => "Profile";
    get "/auth/guest" any "The name a guest gets when none is entered, such as Guest 1. When not on the same network, the room code is required" ["room"] "" => "{name}";
    post "/auth/guest" any "Sign in as a guest. Without name, names are assigned in order. When not on the same network, the room code is required" [] "{name?,room?}" => "{token,me}";
    post "/auth/logout" any "Sign out" [] "" => "204";
    get "/me" read "Your own full data" [] "" => "Me";
    patch "/me" read "Change profile, singer, ui or pin, or acknowledge the sign-in failure notice" [] "{profile?,singer?,ui?,pin?,failed_logins_seen?}" => "Me";
    put "/me/avatar" read "Upload an avatar; the body is the image itself" [] "image/*" => "Profile";
    delete "/me/avatar" read "Remove the avatar" [] "" => "Profile";
    put "/me/banner" read "Upload a banner; the body is the image itself" [] "image/*" => "Profile";
    delete "/me/banner" read "Remove the banner" [] "" => "Profile";
    put "/me/favorites/{song_id}" read "Add to favorites" [] "" => "204";
    delete "/me/favorites/{song_id}" read "Remove from favorites" [] "" => "204";
    post "/performances" read "Add a score" [] "Performance" => "Performance";
    get "/performances/{id}" read "One score, including the pitch trace" [] "" => "Performance";
    delete "/performances/{id}" read "Delete your own score and recording; the owner can delete anyone's" [] "" => "204";
    delete "/performances/{id}/recording" read "Delete only your own recording, keeping the score. People who shared a microphone share the same file, which is deleted for all" [] "" => "204";
    get "/performances/{id}/recording" read "Play a recording" [] "" => "audio/*";
    put "/performances/{id}/recording" read "Upload a recording; the body is the audio file itself. Recording must be enabled for the song and the user must not have opted out. meta (VoiceMeta) means a raw voice without backing track" ["also","meta"] "audio/*" => "Performance";
    get "/performances/{id}/take" read "Everyone in the same performance, each person's audio, and the times with no recording" [] "" => "Take";
    get "/performances/{id}/voice" read "This person's vocals with effects applied, starting from the beginning of the song. fx is VoiceFx; when omitted it is the same as during the performance" ["fx","mono"] "" => "audio/flac";
    get "/performances/{id}/stem/{stem}" read "instrumental, backing or lead at the key and speed of the performance" [] "" => "audio/flac";
    get "/performances/{id}/delay" read "Auto align: how far this recording is off from the song, takes about a second. delay_ms is null when it cannot be determined" [] "" => "TakeDelay";
    post "/performances/{id}/mix" read "Mix, optionally only the part from start_ms to end_ms. Use m4a to put it in a video; responds only when done, which may take more than ten seconds" [] "TakeMix" => "{download_url}";
    get "/performances/{id}/mixes/{file}" read "Download a mix, supports Range" [] "" => "audio/*";
    get "/rooms" member "All rooms" [] "" => "Room[]";
    post "/rooms" member "Create an online room" [] "{name,mode?}" => "Room";
    get "/rooms/{code}" any "Look up by room code (sign-in required), local being this host; outside guests need the room code" [] "" => "Room";
    delete "/rooms/{code}" member "Close a room (creator or owner)" [] "" => "204";
    get "/backgrounds" read "Settings and list of the slideshow backgrounds, in play order" [] "" => "Backgrounds";
    post "/backgrounds" owner "Add one file (multipart field file): JPEG, PNG, WebP, MP4, MOV, WebM or MKV, up to 500 MB, at most 200. Videos respond only after conversion to MP4, which may take several minutes" [] "multipart/form-data" => "BackgroundItem";
    patch "/backgrounds" owner "Change the order; order is the ids of all files" [] "{order}" => "Backgrounds";
    delete "/backgrounds/{id}" owner "Delete one file" [] "" => "204";
    get "/backgrounds/{id}/file" read "Image or video. Supports Range" [] "" => "application/octet-stream";
    get "/skins" read "The skin used by the host and all skins" [] "" => "Skins";
    post "/skins" owner "Import a .kuskin (multipart field file), up to 100 MB, at most 50" [] "multipart/form-data" => "Skin";
    post "/skins/new" owner "Create a skin with no files; theme is a SkinTheme" [] "{name,author?,theme?}" => "Skin";
    patch "/skins/{id}" owner "Change the name, author, version, theme (replaced as a whole) or style.css. An empty css string deletes it" [] "{name?,author?,version?,theme?,css?}" => "Skin";
    delete "/skins/{id}" owner "Delete a skin. If the host is using it, revert to the built-in look" [] "" => "204";
    get "/skins/{id}/css" owner "The style.css written by the author" [] "" => "{css}";
    get "/skins/{id}/export" read "Download a .kuskin" [] "" => "application/zip";
    put "/skins/{id}/files/{folder}/{name}" owner "Add or replace one file (multipart field file), such as ranks/s. Images and sounds are re-encoded" [] "multipart/form-data" => "Skin";
    delete "/skins/{id}/files/{folder}/{name}" owner "Delete one file" [] "" => "Skin";
    get "/skins/{id}/at/{rev}/{path}" read "A file of a skin. rev is Skin.rev, which differs when the content changes; style.css is the checked and scoped version" [] "" => "application/octet-stream";
    post "/rooms/{code}/code" member "Replace the local room's code; the people inside are unaffected" [] "" => "Room";
    post "/rooms/{code}/pause" any "Pause the host's room without joining; same rules as pausing inside the room" [] "" => "204";
    get "/rooms/{code}/recorded" any "Those among the current singers who agreed to recording" [] "" => "string[]";
    get "/rooms/{code}/chain" any "How much each person's backing track must be delayed in a chorus relay" [] "" => "object[]";
    get "/openapi.json" any "This document" [] "" => "object";
    get "/docs" any "Documentation page" [] "" => "text/html";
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
            json!({ "204": { "description": "Done" } })
        } else {
            json!({ "200": { "description": "Success", "content": content(o.response) } })
        };
        let mut responses = ok;
        responses["default"] = json!({ "description": "Error", "content": content("ApiError") });
        let access = match o.access {
            "any" => "No sign-in required",
            "read" => "Sign-in required (including guests) or on the host",
            "member" => "Members and above",
            _ => "Owner",
        };
        let mut op = json!({ "summary": o.summary, "description": format!("Permission: {access}"), "tags": [o.path.split('/').nth(1).unwrap_or("")], "parameters": params, "responses": responses });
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
        "info": { "title": kara_core::PRODUCT_NAME, "version": env!("CARGO_PKG_VERSION"), "description": "Times are in milliseconds and pitch is in MIDI. Real-time sync uses the WebSocket /api/v1/ws: send ClientMessage.hello first, and the server replies with ServerMessage.welcome." },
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
