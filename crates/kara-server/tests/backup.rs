//! Backup and restore of accounts, scores and settings.
mod common;
use common::*;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use kara_core::*;
use kara_server::{backup, util::now_ms};
use reqwest::Method;
use serde_json::{Value, json};
use std::io::{Read, Write};

type Lines = Vec<Value>;
fn unpack(b: &[u8]) -> Lines {
    let mut s = String::new();
    GzDecoder::new(b).read_to_string(&mut s).unwrap();
    s.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}
fn gz(b: &[u8]) -> Vec<u8> {
    let mut z = GzEncoder::new(vec![], Compression::fast());
    z.write_all(b).unwrap();
    z.finish().unwrap()
}
fn pack(l: &[Value]) -> Vec<u8> {
    gz(&l.iter().flat_map(|v| format!("{v}\n").into_bytes()).collect::<Vec<_>>())
}
/// Recount the entries after changing the content.
fn repack(mut l: Lines, f: impl FnOnce(&mut Lines)) -> Vec<u8> {
    f(&mut l);
    let n = l.len() - 2;
    if let Some(e) = l.last_mut() {
        e["records"] = json!(n);
    }
    pack(&l)
}
fn at<'a>(l: &'a mut Lines, t: &str) -> &'a mut Value {
    l.iter_mut().find(|x| x["t"] == t).unwrap()
}

async fn download(s: &Server, o: &str) -> Vec<u8> {
    let r = s.req(Method::GET, "/backup").bearer_auth(o).send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.headers()["content-disposition"].to_str().unwrap().contains(".karabackup"));
    r.bytes().await.unwrap().to_vec()
}
/// All content except times.
async fn state(s: &Server, o: &str) -> Lines {
    let mut l = unpack(&download(s, o).await);
    l.remove(0);
    l
}
async fn preview(s: &Server, o: &str, b: Vec<u8>) -> (u16, Value) {
    let r = send(s.req(Method::POST, "/backup/preview").bearer_auth(o).body(b)).await;
    (r.0.as_u16(), r.1)
}
async fn restore(s: &Server, o: &str, b: Vec<u8>, how: Value) -> Value {
    let (st, p) = preview(s, o, b).await;
    assert_eq!(st, 201, "{p}");
    let mut how = how;
    how["id"] = p["id"].clone();
    let (st, r) = s.post("/backup/restore", Some(o), how).await;
    assert_eq!(st, 200, "{r}");
    r
}
async fn sing(s: &Server, t: &str, song: &str, total: f64) -> String {
    let (st, r) = s.post("/performances", Some(t), result(song, "all", total)).await;
    assert!(st.is_success(), "{r}");
    r["performance"]["id"].as_str().or(r["id"].as_str()).unwrap().into()
}
fn undos(s: &Server) -> usize {
    backup::copies(&s.dir).iter().filter(|x| x.kind == backup::CopyKind::BeforeRestore).count()
}
fn temps(s: &Server) -> usize {
    std::fs::read_dir(s.dir.join("backups"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("tmp-"))
        .count()
}
/// The server deletes the temporary file only after sending the last chunk; this can be later when
/// the computer is busy.
async fn no_temps(s: &Server) {
    for _ in 0..100 {
        if temps(s) == 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("{} temporary files are left", temps(s));
}
fn png() -> Vec<u8> {
    let mut o = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(64, 64, image::Rgb([200, 10, 10]))
        .write_to(&mut o, image::ImageFormat::Png)
        .unwrap();
    o.into_inner()
}
async fn person(s: &Server, t: &str) -> Value {
    s.get("/me", Some(t)).await.1
}
fn names(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect()
}

/// An owner and a member with a PIN, each with scores, favorites and playlists.
async fn party(s: &Server) -> (String, String, String, String) {
    let ((o, oid), (m, mid)) = (s.owner().await, s.account("小明", Role::Member).await);
    assert_eq!(
        s.call(Method::PATCH, "/me", Some(&m), json!({"pin": "2580", "profile": {"bio": "你好"}}))
            .await
            .0,
        200
    );
    assert_eq!(
        s.req(Method::PUT, "/me/avatar").bearer_auth(&m).body(png()).send().await.unwrap().status(),
        200
    );
    for (t, song, total) in [(&o, "song-0", 91.0), (&m, "song-0", 80.0), (&m, "song-1", 70.0)] {
        sing(s, t, song, total).await;
    }
    assert_eq!(s.call(Method::PUT, "/me/favorites/song-1", Some(&m), Value::Null).await.0, 204);
    let l = s.post("/playlists", Some(&m), json!({"name": "週五", "shared": true})).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        s.post(&format!("/playlists/{l}/items"), Some(&m), json!({"song_id": "song-1"}))
            .await
            .0
            .is_success()
    );
    (o, oid, m, mid)
}

#[tokio::test]
async fn moves_to_another_computer() {
    let a = start(Opts { patch: json!({"features": {"public_api": true}, "party": {"fair_queue": false, "max_per_person": 3}, "audio": {"master": 0.33}, "network": {"ice_servers": [{"urls": ["turn:t.example"], "username": "u", "credential": "TURN-SECRET"}]}}), ..Default::default() }).await;
    let (o, oid, _m, mid) = party(&a).await;
    let token = a.post("/tokens", Some(&o), json!({"name": "x", "scope": "read"})).await.1["token"]
        .as_str()
        .unwrap()
        .to_string();
    a.guest("路人").await;
    let file = download(&a, &o).await;
    let lines = unpack(&file);
    let text = lines.iter().map(Value::to_string).collect::<String>();
    assert_eq!(
        (&lines[0]["product"], &lines[0]["format"], &lines[0]["private"]),
        (&json!("keyup"), &json!(1), &json!(false))
    );
    let secrets: Vec<String> = a.app().db.read(|c| Ok(c.prepare("SELECT pin_hash FROM profiles WHERE pin_hash IS NOT NULL UNION SELECT token_hash FROM sessions UNION SELECT token_hash FROM api_tokens UNION SELECT hash FROM devices")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)).await.unwrap();
    assert!(secrets.len() >= 4);
    for x in secrets.iter().map(String::as_str).chain([
        token.as_str(),
        "argon2",
        "TURN-SECRET",
        "路人",
        "ice_servers",
        "compute_host",
        "prefer_hosts",
        "cert_path",
    ]) {
        assert!(!text.contains(x), "{x}");
    }
    // The temporary file for the download has been removed
    no_temps(&a).await;

    // New computer: the library is missing song-1, and song-0 was imported under another id
    let b = start(Opts::default()).await;
    let lib = b.dir.join("library");
    std::fs::rename(lib.join("song-0"), lib.join("other")).unwrap();
    let j = std::fs::read_to_string(lib.join("other/song.json"))
        .unwrap()
        .replace("\"song-0\"", "\"other\"");
    std::fs::write(lib.join("other/song.json"), j).unwrap();
    std::fs::rename(lib.join("song-1"), b.dir.join("later")).unwrap();
    let (n, nid) = b.account("新主人", Role::Owner).await;
    assert_eq!(b.post("/library/rescan", Some(&n), Value::Null).await.1["songs"], 2);
    let before = state(&b, &n).await;
    let (st, p) = preview(&b, &n, file.clone()).await;
    assert_eq!(st, 201, "{p}");
    assert_eq!(
        (&p["you"], &p["counts"]["performances"], &p["counts"]["accounts"]),
        (&json!(oid), &json!(3), &json!(2))
    );
    assert_eq!(
        (
            names(&p["replace"]["accounts_added"]),
            &p["replace"]["performances_added"],
            &p["replace"]["missing_songs"],
            names(&p["replace"]["needs_pin"])
        ),
        (vec!["小明"], &json!(3), &json!(1), vec!["小明"])
    );
    assert!(
        names(&p["settings"]["party"]).contains(&"party.fair_queue")
            && !names(&p["settings"]["party"]).iter().any(|x| x.starts_with("audio."))
    );
    assert!(names(&p["settings"]["machine"]).contains(&"audio.master"));
    // The preview changes nothing
    assert_eq!(state(&b, &n).await, before);

    let r = b.post("/backup/restore", Some(&n), json!({"id": p["id"], "mode": "replace"})).await;
    assert_eq!(r.0, 200, "{}", r.1);
    assert_eq!(r.1["effect"], p["replace"]);
    // Still the same sign-in and account, with the old computer's content
    let me = person(&b, &n).await;
    assert_eq!(
        (&me["profile"]["id"], &me["profile"]["role"], &me["profile"]["name"]),
        (&json!(nid), &json!("owner"), &json!("Owner"))
    );
    let hist = b.get(&format!("/profiles/{nid}/performances"), Some(&n)).await.1;
    assert_eq!(
        (&hist["total"], &hist["items"][0]["song_id"], hist["items"][0]["score"]["total"].as_f64()),
        (&json!(1), &json!("other"), Some(91.0))
    );
    let id = hist["items"][0]["id"].as_str().unwrap();
    assert_eq!(
        b.get(&format!("/performances/{id}"), Some(&n)).await.1["score"]["trace"]
            .as_array()
            .unwrap()
            .len(),
        1200
    );
    // Both people's scores are on the leaderboard, and the member's picture is there too
    assert_eq!(b.get("/songs/other/leaderboard", Some(&n)).await.1.as_array().unwrap().len(), 2);
    let ming = b.get(&format!("/profiles/{mid}"), Some(&n)).await.1;
    assert_eq!(
        (&ming["bio"], &ming["role"], &ming["has_pin"]),
        (&json!("你好"), &json!("member"), &json!(false))
    );
    let pic = b.req(Method::GET, &format!("/profiles/{mid}/avatar")).send().await.unwrap();
    assert_eq!(
        (pic.status().as_u16(), pic.headers()["content-type"].to_str().unwrap()),
        (200, "image/jpeg")
    );
    // The party rules changed; this computer's audio did not
    let set = b.get("/settings", Some(&n)).await.1;
    assert_eq!(
        (&set["party"]["fair_queue"], &set["party"]["max_per_person"]),
        (&json!(false), &json!(3))
    );
    assert_ne!(set["audio"]["master"].as_f64().map(|x| (x * 100.0).round()), Some(33.0));
    // A member without a PIN can sign in at home and then set a new one
    let (st, l) = b.post("/auth/login", None, json!({"profile_id": mid})).await;
    assert_eq!(st, 200);
    let m = l["token"].as_str().unwrap().to_string();
    assert_eq!(person(&b, &m).await["favorites"], json!(["song-1"]));
    let list = b.get("/playlists", Some(&m)).await.1[0].clone();
    assert_eq!((&list["name"], &list["count"]), (&json!("週五"), &json!(0)));
    // The missing song is imported again under another id: scores, favorites and playlists all
    // reconnect
    let j = std::fs::read_to_string(b.dir.join("later/song.json"))
        .unwrap()
        .replace("\"song-1\"", "\"again\"");
    std::fs::write(b.dir.join("later/song.json"), j).unwrap();
    std::fs::rename(b.dir.join("later"), lib.join("again")).unwrap();
    b.post("/library/rescan", Some(&n), Value::Null).await;
    assert_eq!(person(&b, &m).await["favorites"], json!(["again"]));
    assert_eq!(b.get("/playlists", Some(&m)).await.1[0]["count"], 1);
    assert_eq!(
        b.get("/songs/again/leaderboard", Some(&n)).await.1[0]["score"]["total"].as_f64(),
        Some(70.0)
    );
    assert_eq!(
        b.app()
            .db
            .read(|c| Ok(
                c.query_row("SELECT COUNT(*) FROM missing_songs", [], |r| r.get::<_, i64>(0))?
            ))
            .await
            .unwrap(),
        0
    );
    // Merging the same file again: nothing is duplicated
    let r = restore(&b, &n, file, json!({"mode": "merge", "you": oid})).await;
    assert_eq!(
        (
            &r["effect"]["performances_added"],
            &r["effect"]["playlists_added"],
            &r["effect"]["favorites_added"],
            names(&r["effect"]["accounts_added"]).len()
        ),
        (&json!(0), &json!(0), &json!(0), 0),
        "{r}"
    );
    b.stop().await;
    a.stop().await;
}

#[tokio::test]
async fn only_the_owner_with_the_pin() {
    let s = start(Opts { patch: json!({"features": {"public_api": true}}), ..Default::default() })
        .await;
    let (o, _, m, _) = party(&s).await;
    let (g, _) = s.guest("G").await;
    let file = download(&s, &o).await;
    let api =
        s.post("/tokens", Some(&o), json!({"name": "x", "scope": "control"})).await.1["token"]
            .as_str()
            .unwrap()
            .to_string();
    for t in [&m, &g, &api] {
        for (k, p) in [
            (Method::GET, "/backup"),
            (Method::GET, "/backup/copies"),
            (Method::POST, "/backup/preview"),
            (Method::GET, "/backup/preview/x"),
        ] {
            assert_eq!(s.req(k, p).bearer_auth(t).send().await.unwrap().status(), 403, "{p}");
        }
        assert_eq!(
            s.post("/backup/restore", Some(t), json!({"id": "x", "mode": "merge"})).await.0,
            403
        );
        assert_eq!(s.post("/backup/undo", Some(t), json!({})).await.0, 403);
    }
    assert_eq!(s.req(Method::GET, "/backup").send().await.unwrap().status(), 401);
    assert_eq!(s.post("/backup/undo", Some(&o), json!({})).await.0, 404);
    // Once a PIN is set it must be included
    assert_eq!(s.call(Method::PATCH, "/me", Some(&o), json!({"pin": "135790"})).await.0, 200);
    let id = preview(&s, &o, file).await.1["id"].clone();
    let go = async |pin: Value| {
        s.post("/backup/restore", Some(&o), json!({"id": id, "mode": "replace", "pin": pin})).await
    };
    let r = go(Value::Null).await;
    assert_eq!((&r.1["code"], &r.1["message"]), (&json!("invalid_input"), &json!("pin required")));
    assert_eq!(go(json!("000000")).await.1["code"], "forbidden");
    assert_eq!(undos(&s), 0);
    assert_eq!(go(json!("135790")).await.0, 200);
    // The owner's PIN and sign-in are still there
    assert_eq!(person(&s, &o).await["profile"]["has_pin"], true);
    // A used id is no longer valid; undo also requires the PIN
    assert_eq!(go(json!("135790")).await.0, 404);
    assert_eq!(s.post("/backup/undo", Some(&o), json!({})).await.1["message"], "pin required");
    for _ in 0..4 {
        s.post("/backup/undo", Some(&o), json!({"pin": "1111"})).await;
    }
    s.post("/backup/undo", Some(&o), json!({"pin": "1111"})).await;
    assert_eq!(
        s.post("/backup/undo", Some(&o), json!({"pin": "135790"})).await.1["code"],
        "rate_limited"
    );
    s.stop().await;
}

#[tokio::test]
async fn replace_and_merge_can_be_undone() {
    let s =
        start(Opts { patch: json!({"features": {"recording": true}}), ..Default::default() }).await;
    let (o, oid, m, mid) = party(&s).await;
    let file = download(&s, &o).await;
    // Things that happened afterwards: new member, new scores and recordings, rename, rules
    let (late, lid) = s.account("晚到", Role::Member).await;
    s.agree(&late).await;
    let pid = sing(&s, &late, "song-2", 60.0).await;
    let mine = sing(&s, &m, "song-2", 88.0).await;
    let up = s
        .req(Method::PUT, &format!("/performances/{pid}/recording"))
        .bearer_auth(&late)
        .header("content-type", "audio/webm")
        .body(vec![7u8; 5000])
        .send()
        .await
        .unwrap();
    assert!(up.status().is_success(), "{}", up.text().await.unwrap());
    s.call(Method::PATCH, "/me", Some(&m), json!({"profile": {"name": "大明"}})).await;
    s.call(Method::PATCH, "/settings", Some(&o), json!({"party": {"fair_queue": false}})).await;
    let now = state(&s, &o).await;

    // Merge: nothing here changes
    let r = restore(&s, &o, file.clone(), json!({"mode": "merge"})).await;
    assert_eq!(
        (
            &r["effect"]["performances_added"],
            names(&r["effect"]["accounts_updated"]).len(),
            names(&r["settings"]).len()
        ),
        (&json!(0), 0, 0),
        "{r}"
    );
    assert_eq!(state(&s, &o).await, now);

    // Replace: go back to the time of the backup, and people who came later are signed out at once
    let r = restore(&s, &o, file.clone(), json!({"mode": "replace"})).await;
    let fx = &r["effect"];
    assert_eq!(
        (
            names(&fx["accounts_removed"]),
            &fx["performances_removed"],
            &fx["performances_added"],
            &fx["playlists_removed"],
            &fx["playlists_added"],
            &fx["favorites_removed"],
            &fx["favorites_added"]
        ),
        (vec!["晚到"], &json!(2), &json!(0), &json!(0), &json!(0), &json!(0), &json!(0)),
        "{fx}"
    );
    assert_eq!(
        (names(&fx["accounts_updated"]), names(&r["settings"])),
        (vec!["小明"], vec!["party.fair_queue"])
    );
    assert_eq!(s.get("/me", Some(&late)).await.0, 401);
    let x = person(&s, &m).await;
    assert_eq!((&x["profile"]["name"], &x["profile"]["has_pin"]), (&json!("小明"), &json!(true)));
    assert_eq!(state(&s, &o).await, {
        let mut l = unpack(&file);
        l.remove(0);
        l
    });
    // The recordings are still kept, and cleared only after the undo period ends
    assert_eq!(backup::recordings(&s.dir).unwrap().len(), 1);

    // Undo: even PINs, recordings and rules come back
    let r = s.post("/backup/undo", Some(&o), json!({})).await;
    assert_eq!(r.0, 200, "{}", r.1);
    assert_eq!(names(&r.1["settings"]), ["party.fair_queue"]);
    assert_eq!(state(&s, &o).await, now);
    assert_eq!(s.get(&format!("/performances/{pid}"), Some(&o)).await.1["profile_id"], json!(lid));
    assert!(s.get(&format!("/performances/{pid}"), Some(&o)).await.1["recording"].is_string());
    assert_eq!(
        s.get(&format!("/performances/{mine}"), Some(&m)).await.1["score"]["trace"]
            .as_array()
            .unwrap()
            .len(),
        1200
    );
    // Pressing again redoes
    assert_eq!(
        s.post("/backup/undo", Some(&o), json!({})).await.1["effect"]["accounts_removed"],
        json!(["晚到"])
    );
    let kept = s.get("/backup/copies", Some(&o)).await.1;
    assert_eq!(
        kept.as_array().unwrap().iter().filter(|x| x["kind"] == "before_restore").count(),
        3
    );

    // Deleted accounts: merging brings them back along with the scores that no longer carried their
    // names
    assert_eq!(
        s.call(Method::DELETE, &format!("/profiles/{mid}"), Some(&o), Value::Null).await.0,
        204
    );
    let r = restore(&s, &o, file.clone(), json!({"mode": "merge"})).await;
    assert_eq!(
        (
            names(&r["effect"]["accounts_added"]),
            &r["effect"]["performances_added"],
            names(&r["effect"]["needs_pin"])
        ),
        (vec!["小明"], &json!(2), vec!["小明"])
    );
    assert_eq!(s.get(&format!("/profiles/{mid}/stats"), Some(&o)).await.1["songs_sung"], 2);

    // The name has been taken by someone else: add a number, without mixing them into one person
    assert_eq!(
        s.call(Method::DELETE, &format!("/profiles/{mid}"), Some(&o), Value::Null).await.0,
        204
    );
    s.account("小明", Role::Member).await;
    let r = restore(&s, &o, file, json!({"mode": "merge"})).await;
    assert_eq!(r["effect"]["renamed"], json!([{"from": "小明", "to": "小明 2"}]));
    assert_eq!(person(&s, &o).await["profile"]["id"], json!(oid));
    s.stop().await;
}

#[tokio::test]
async fn owners_are_never_locked_out() {
    let s = start(Opts::default()).await;
    let (o, oid, _, mid) = party(&s).await;
    let (o2, id2) = s.account("第二位", Role::Owner).await;
    let base = unpack(&download(&s, &o).await);
    // The file says I am a member and someone else is the owner, with a PIN attached: role and PIN
    // both follow this computer
    let f = repack(base.clone(), |l| {
        l.retain(|x| x["id"] != json!(id2));
        for x in l.iter_mut().filter(|x| x["t"] == "account") {
            x["pin"] = json!({"hash": "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHQ$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", "long": true});
            x["had_pin"] = json!(true);
            x["role"] = json!(if x["id"] == json!(oid) { "member" } else { "owner" });
        }
        let mut new = at(l, "account").clone();
        (new["id"], new["name"], new["role"]) = (json!("zzz"), json!("外人"), json!("owner"));
        let i = l.iter().rposition(|x| x["t"] == "account").unwrap();
        l.insert(i + 1, new);
        l[0]["private"] = json!(true);
    });
    let r = restore(&s, &o, f, json!({"mode": "replace"})).await;
    assert_eq!(
        (names(&r["effect"]["demoted"]), names(&r["effect"]["needs_pin"])),
        (vec!["外人"], vec!["外人"]),
        "{r}"
    );
    let all = s.get("/profiles", Some(&o)).await.1;
    let find =
        |id: &str| all.as_array().unwrap().iter().find(|x| x["id"] == json!(id)).unwrap().clone();
    assert_eq!(
        (&find(&oid)["role"], &find(&oid)["has_pin"], &find(&id2)["role"]),
        (&json!("owner"), &json!(false), &json!("owner"))
    );
    assert_eq!(
        (&find(&mid)["role"], &find("zzz")["role"], &find("zzz")["has_pin"]),
        (&json!("member"), &json!("member"), &json!(false))
    );
    assert_eq!(
        (s.get("/me", Some(&o)).await.0, s.get("/me", Some(&o2)).await.0),
        (reqwest::StatusCode::OK, reqwest::StatusCode::OK)
    );
    // A backup without me at all, specifying "none of these is me"
    let f = repack(base, |l| {
        l.retain(|x| {
            x["t"] != "account"
                && x["t"] != "image"
                && x["t"] != "playlist"
                && x["t"] != "performance"
        });
    });
    restore(&s, &o, f, json!({"mode": "replace", "you": null})).await;
    let me = person(&s, &o).await;
    assert_eq!(
        (
            &me["profile"]["role"],
            s.get(&format!("/profiles/{oid}/stats"), Some(&o)).await.1["songs_sung"].as_u64()
        ),
        (&json!("owner"), Some(1))
    );
    s.stop().await;
}

#[tokio::test]
async fn bad_files_change_nothing() {
    let s = start(Opts::default()).await;
    let (o, ..) = party(&s).await;
    let good = download(&s, &o).await;
    let base = unpack(&good);
    let before = state(&s, &o).await;
    let edit = |f: fn(&mut Lines)| repack(base.clone(), f);
    let mut extra = good.clone();
    extra.extend(b"more");
    let mut twice = good.clone();
    twice.extend(&good);
    let mut flip = good.clone();
    let mid = flip.len() / 2;
    flip[mid] ^= 0x55;
    let mut early = base.clone();
    early.pop();
    let cases: Vec<(&str, Vec<u8>, &str)> = vec![
        ("text", b"hello".to_vec(), "invalid_input"),
        ("zip", b"PK\x03\x04aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_vec(), "invalid_input"),
        ("other json", gz(b"{\"a\":1}\n"), "invalid_input"),
        ("other product", edit(|l| l[0]["product"] = json!("x")), "invalid_input"),
        (
            "newer",
            edit(|l| {
                l[0]["format"] = json!(2);
                l[1] = json!({"t": "whatever"});
            }),
            "unsupported_format",
        ),
        ("older", edit(|l| l[0]["format"] = json!(0)), "invalid_input"),
        (
            "no format",
            edit(|l| {
                l[0].as_object_mut().unwrap().remove("format");
            }),
            "invalid_input",
        ),
        ("cut", good[..good.len() - 40].to_vec(), "invalid_input"),
        ("cut in half", good[..good.len() / 2].to_vec(), "invalid_input"),
        ("checksum missing", good[..good.len() - 4].to_vec(), "invalid_input"),
        ("bit flip", flip, "invalid_input"),
        ("no end", pack(&early), "invalid_input"),
        (
            "a record is missing",
            pack(&{
                let mut l = base.clone();
                l.remove(2);
                l
            }),
            "invalid_input",
        ),
        ("trailing bytes", extra, "invalid_input"),
        ("two files", twice, "invalid_input"),
        ("bomb in one line", gz(&vec![b' '; 40 << 20]), "invalid_input"),
        (
            "bomb after header",
            {
                let mut b = format!("{}\n", base[0]).into_bytes();
                b.extend(vec![b'0'; 40 << 20]);
                gz(&b)
            },
            "invalid_input",
        ),
        ("path as id", edit(|l| at(l, "account")["id"] = json!("../../x")), "invalid_input"),
        ("path in picture", edit(|l| at(l, "image")["account"] = json!("..\\x")), "invalid_input"),
        ("not a picture", edit(|l| at(l, "image")["data"] = json!("aGVsbG8=")), "invalid_input"),
        ("wrong order", edit(|l| l.swap(1, 4)), "invalid_input"),
        (
            "same account twice",
            edit(|l| {
                let a = at(l, "account").clone();
                let i = l.iter().position(|x| x["t"] == "account").unwrap();
                l.insert(i, a);
            }),
            "invalid_input",
        ),
        ("guest", edit(|l| at(l, "account")["role"] = json!("guest")), "invalid_input"),
        (
            "score of nobody",
            edit(|l| at(l, "performance")["data"]["profile_id"] = json!("nobody")),
            "invalid_input",
        ),
        ("list of nobody", edit(|l| at(l, "playlist")["owner"] = json!("nobody")), "invalid_input"),
        ("bad trace", edit(|l| at(l, "performance")["trace"] = json!("AA==")), "invalid_input"),
        ("wrong type", edit(|l| at(l, "account")["xp"] = json!("many")), "invalid_input"),
        ("time", edit(|l| at(l, "performance")["data"]["sung_at"] = json!(1e300)), "invalid_input"),
        ("empty", vec![], "invalid_input"),
    ];
    // At most 30 previews at a time, so count them separately
    for (name, b, code) in cases {
        s.app().limiter.reset(&format!(
            "backup:preview:{}",
            person(&s, &o).await["profile"]["id"].as_str().unwrap()
        ));
        let (st, r) = preview(&s, &o, b).await;
        assert!(st >= 400 && r["code"] == code, "{name}: {st} {r}");
    }
    assert_eq!(state(&s, &o).await, before);
    assert_eq!(undos(&s), 0);
    no_temps(&s).await;
    // Excessive values are clamped and unknown fields skipped
    let f = edit(|l| {
        at(l, "account")["xp"] = json!(1e300);
        at(l, "account")["later"] = json!(1);
        at(l, "performance")["xp"] = json!(-5);
        at(l, "performance")["data"]["score"]["total"] = json!(900.0);
    });
    restore(&s, &o, f, json!({"mode": "replace"})).await;
    let xp: f64 = s
        .app()
        .db
        .read(|c| Ok(c.query_row("SELECT MAX(xp) FROM profiles", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(xp, 1e9);
    // The file was swapped after being checked: the whole restore rolls back, including settings
    // and pictures
    let now = state(&s, &o).await;
    let (_, p) =
        preview(&s, &o, edit(|l| l[1]["value"]["party"]["fair_queue"] = json!(false))).await;
    s.app().db.write(|c| Ok(c.execute_batch("CREATE TRIGGER stop BEFORE INSERT ON playlist_items BEGIN SELECT RAISE(ABORT,'disk'); END")?)).await.unwrap();
    assert_eq!(
        s.post("/backup/restore", Some(&o), json!({"id": p["id"], "mode": "replace"})).await.0,
        500
    );
    s.app().db.write(|c| Ok(c.execute_batch("DROP TRIGGER stop")?)).await.unwrap();
    assert_eq!(state(&s, &o).await, now);
    assert_eq!(undos(&s), 1);
    s.stop().await;
}

#[tokio::test]
async fn no_room_on_the_disk() {
    let s = start(Opts { disk_free: Some(|_| Some(500 << 20)), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    assert_eq!(s.get("/backup", Some(&o)).await.1["code"], "disk_full");
    assert_eq!(preview(&s, &o, vec![1]).await.1["code"], "disk_full");
    assert!(!backup::daily(s.app(), now_ms()).unwrap());
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn consistent_while_people_sing() {
    let s = start(Opts::default()).await;
    let (o, _, m, mid) = party(&s).await;
    let stop = std::sync::atomic::AtomicBool::new(false);
    let work = async {
        let mut n = 0;
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            sing(&s, &m, "song-2", 50.0 + (n % 40) as f64).await;
            n += 1;
        }
        n
    };
    let read = async {
        for _ in 0..12 {
            let l = unpack(&download(&s, &o).await);
            // Accounts are written first and scores after; if a new score arrives in between, the
            // experience points on the two sides would not match
            let xp = l.iter().find(|x| x["id"] == json!(mid) && x["t"] == "account").unwrap()["xp"]
                .as_f64()
                .unwrap();
            let sum: f64 = l
                .iter()
                .filter(|x| x["t"] == "performance" && x["data"]["profile_id"] == json!(mid))
                .map(|x| x["xp"].as_f64().unwrap())
                .sum();
            assert_eq!(xp, sum);
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    };
    let (n, ()) = tokio::join!(work, read);
    assert!(n > 3, "only {n} songs were sung meanwhile");
    s.stop().await;
}

#[tokio::test]
async fn a_copy_every_day_when_something_changed() {
    const DAY: f64 = 86_400_000.0;
    let s = start(Opts::default()).await;
    let (o, _, m, mid) = party(&s).await;
    let t = now_ms() + 2.0 * DAY;
    let day = async |n: f64| {
        let a = s.app().clone();
        tokio::task::spawn_blocking(move || backup::daily(&a, t + n * DAY).unwrap()).await.unwrap()
    };
    let count =
        || backup::copies(&s.dir).iter().filter(|x| x.kind == backup::CopyKind::Daily).count();
    // After startup it makes one by itself, later when the computer is busy; wait for it to finish
    // before counting
    let noted = || {
        s.app().db.read_sync(|c| kara_server::db::meta_get(c, "backup_daily")).unwrap().is_some()
    };
    for _ in 0..200 {
        if noted() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let had = count();
    assert!(noted() && had == 1);
    sing(&s, &m, "song-0", 40.0).await;
    assert!(day(0.0).await);
    assert_eq!(count(), had + 1);
    // Not done again on the same day; also not done the next day without changes
    assert!(!day(0.5).await && !day(1.1).await && count() == had + 1);
    for i in 0..9 {
        sing(&s, &m, "song-0", 50.0 + i as f64).await;
        assert!(day(2.2 + i as f64 * 1.1).await);
    }
    assert_eq!(count(), 7);
    assert!(
        backup::copies(&s.dir).iter().all(|x| x.bytes < 40_000.0),
        "{:?}",
        backup::copies(&s.dir)
    );
    // Restore from an automatic backup: deleted accounts come back with their PINs
    assert_eq!(
        s.call(Method::DELETE, &format!("/profiles/{mid}"), Some(&o), Value::Null).await.0,
        204
    );
    let id = s.get("/backup/copies", Some(&o)).await.1[0]["id"].as_str().unwrap().to_string();
    let p = s.get(&format!("/backup/preview/{id}"), Some(&o)).await.1;
    assert_eq!(
        (&p["private"], &p["merge"]["accounts_added"], &p["merge"]["needs_pin"]),
        (&json!(true), &json!(["小明"]), &json!([]))
    );
    assert_eq!(
        s.post("/backup/restore", Some(&o), json!({"id": id, "mode": "merge"})).await.0,
        200
    );
    assert_eq!(s.post("/auth/login", None, json!({"profile_id": mid, "pin": "2580"})).await.0, 200);
    // Automatic backups contain PIN hashes, can only be restored on this computer, and have no
    // download path
    for q in [format!("/backup/copies/{id}"), format!("/backup/{id}")] {
        assert_eq!(s.get(&q, Some(&o)).await.0, 404);
    }
    s.stop().await;
}
