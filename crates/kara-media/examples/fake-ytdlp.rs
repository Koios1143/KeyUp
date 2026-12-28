//! Stand-in for yt-dlp used by the tests in `tests/media.rs`. The video id selects the behaviour.
//! Reads its settings from the folder it is started from and logs every call to `calls.log`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let home = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned))
        .unwrap_or_default();
    let has = |a: &str| args.iter().any(|x| x == a);
    let after = |a: &str| args.iter().position(|x| x == a).and_then(|i| args.get(i + 1)).cloned();

    if let Some(beat) = after("--heartbeat") {
        heartbeat(&beat);
    }
    if let Some(beat) = after("--spawn-heartbeat") {
        spawn_heartbeat(&PathBuf::from(beat));
        std::thread::sleep(Duration::from_secs(60));
        return;
    }
    if std::env::current_exe().is_ok_and(|p| p.file_stem().is_some_and(|s| s == "deno")) {
        println!("deno 2.9.10 (stable, release, test)\nv8 14.0\ntypescript 5.9");
        return;
    }
    if has("--verbose") {
        let v = std::fs::read_to_string(home.join("version.txt"))
            .unwrap_or_else(|_| "2026.12.12".into());
        if v.trim() == "broken" {
            std::process::exit(3);
        }
        eprintln!("[debug] yt-dlp version stable@{} from yt-dlp/yt-dlp [fake] (test)", v.trim());
        eprintln!("[debug] Optional libraries: yt_dlp_ejs-0.9.0");
        std::process::exit(2);
    }
    if let Ok(mut f) =
        std::fs::OpenOptions::new().append(true).create(true).open(home.join("calls.log"))
    {
        // In one piece: the audio and the video are fetched at the same time.
        let _ = f.write_all(format!("{}\n", args.join("\u{1f}")).as_bytes());
    }
    let variant = after("--extractor-args").unwrap_or_default();
    if let Some(info) = after("--load-info-json") {
        download(
            &home,
            &std::fs::read_to_string(info).unwrap_or_default(),
            &after("-f").unwrap_or_default(),
            &variant,
        );
        return;
    }
    let target = args
        .iter()
        .position(|a| a == "--")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_default();
    if let Some(q) = target.strip_prefix("ytsearch") {
        let q = q.split_once(':').map_or("", |q| q.1);
        println!(
            r#"{{"_type":"playlist","entries":[{{"id":"okokokokok1","title":{},"channel":"Fake","duration":100}}]}}"#,
            json_string(q)
        );
        return;
    }
    let id = target.rsplit(['=', '/']).next().unwrap_or_default().to_owned();
    let fail = |m: &str| {
        eprintln!("WARNING: something harmless, please sign in\nERROR: [youtube] {id}: {m}");
        println!("null");
        std::process::exit(1);
    };
    match id.as_str() {
        "loginlogin1" => {
            fail("Sign in to confirm you’re not a bot. Use --cookies for the authentication")
        }
        "geogeogeog1" => fail("The uploader has not made this video available in your country"),
        "ratelimite1" => fail("Unable to download API page: HTTP Error 429: Too Many Requests"),
        "outdatedou1" => {
            fail("Unable to extract player response; please report this issue on GitHub")
        }
        "fallbackfa1" if variant.is_empty() => fail("nsig extraction failed"),
        _ => {}
    }
    if has("--flat-playlist") {
        playlist(&home, &id);
        return;
    }
    let live = id == "livelivel1v";
    println!(
        r#"{{"id":"{id}","title":"Mara Quill - Paper Lanterns (Official Video)","uploader":"Mara Quill","duration":3.0,"is_live":{live},"webpage_url":{},"thumbnail":null,"formats":[
        {{"format_id":"251","ext":"webm","vcodec":"none","acodec":"opus","abr":128,"protocol":"https","filesize":1000}},
        {{"format_id":"137","ext":"mp4","vcodec":"avc1.640028","acodec":"none","width":1920,"height":1080,"fps":30,"protocol":"https","filesize":9000}}]}}"#,
        json_string(&target)
    );
}

/// The list id selects the behaviour, as with videos.
fn playlist(home: &Path, id: &str) {
    let count = if id == "PLlong" { 300 } else { 4 };
    let entry = |n: usize, id: &str, title: &str| {
        println!(
            r#"{{"_type":"url","id":"{id}","title":"{title}","channel":"Fake","duration":100,"playlist_title":"My list","playlist_count":1,"playlist_index":{n}}}"#
        );
        let _ = std::io::stdout().flush();
    };
    if id == "PLgone" {
        eprintln!("ERROR: [youtube:tab] {id}: YouTube said: The playlist does not exist.");
        std::process::exit(1);
    }
    let wanted = std::env::args()
        .skip_while(|a| a != "-I")
        .nth(1)
        .and_then(|i| i.strip_prefix("1:")?.parse().ok())
        .unwrap_or(count);
    for n in 1..=count.min(wanted) {
        match n {
            2 => entry(n, "privatepri1", "[Private video]"),
            3 => entry(n, "deleteddel1", "[Deleted video]"),
            _ => entry(n, &format!("song{n:07}"), &format!("Song {n}")),
        }
        if id == "PLslow" {
            spawn_heartbeat(&home.join("beat"));
            std::thread::sleep(Duration::from_secs(60));
        }
    }
}

fn json_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn download(home: &Path, info: &str, format: &str, variant: &str) {
    let (src, ext, size) =
        if format == "251" { ("audio.src", "webm", 1000) } else { ("video.src", "mp4", 9000) };
    if info.contains("slowslowsl1") {
        let _ = std::fs::write("media.webm.part", vec![0; 100]);
        println!("KARA|100|{size}|NA|50");
        spawn_heartbeat(&home.join("beat"));
        std::thread::sleep(Duration::from_secs(60));
    }
    if info.contains("novideonov1") && format == "137" {
        eprintln!("ERROR: unable to download video data: HTTP Error 403: Forbidden");
        std::process::exit(1);
    }
    if info.contains("firstfails1") && variant.is_empty() {
        eprintln!("ERROR: unable to download video data: HTTP Error 403: Forbidden");
        std::process::exit(1);
    }
    // Like Bilibili in December 2026: the page still reads, only a newer version gets the file.
    if info.contains("BV1oldrefuse")
        && std::fs::read_to_string(home.join("version.txt")).is_ok_and(|v| v.trim() == "2026.12.12")
    {
        eprintln!("ERROR: unable to download video data: HTTP Error 403: Forbidden");
        std::process::exit(1);
    }
    if info.contains("diskfulldi1") {
        let _ = std::fs::write("media.webm.part", vec![0; 100]);
        eprintln!("ERROR: unable to write data: [Errno 28] No space left on device");
        std::process::exit(1);
    }
    for i in 1..=4 {
        println!("KARA|{}|{size}|NA|1000.5", size * i / 4);
    }
    let data = std::fs::read(home.join(src)).unwrap_or_else(|_| vec![7; size]);
    std::fs::write(format!("media.{ext}"), data).expect("write");
}

fn spawn_heartbeat(file: &Path) {
    let me = std::env::current_exe().expect("exe");
    #[expect(
        clippy::zombie_processes,
        reason = "the test checks that the parent's death takes this one along"
    )]
    std::process::Command::new(me).arg("--heartbeat").arg(file).spawn().expect("spawn");
}

fn heartbeat(file: &str) -> ! {
    let mut n = 0u64;
    loop {
        n += 1;
        let _ = std::fs::write(file, n.to_string());
        std::thread::sleep(Duration::from_millis(30));
        if n > 2000 {
            std::process::exit(0);
        }
    }
}
