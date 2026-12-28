mod common;
use common::*;
use kara_core::Role;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use std::time::Duration;

#[tokio::test]
async fn setup_from_host_and_remote() {
    let s = start(Opts { setup: true, ..Default::default() }).await;
    let body = json!({"scenario": "personal", "owner": {"name": "Ann", "pin": "432100"}, "library_path": s.dir.join("library"), "tier": "standard"});
    assert_eq!(s.get("/info", None).await.1["setup_done"], false);
    // Other devices: neither a missing nor a wrong setup code works, and they cannot see the code
    // either
    let remote = |b: Value| s.req(Method::POST, "/setup").header(LAN.0, LAN.1).json(&b);
    assert_eq!(send(remote(body.clone())).await.0, 401);
    let mut wrong = body.clone();
    wrong["setup_code"] = json!("AAAAAAAA");
    assert_eq!(send(remote(wrong)).await.0, 403);
    assert!(send(s.req(Method::GET, "/setup").header(LAN.0, LAN.1)).await.1["code"].is_null());
    assert_eq!(send(s.req(Method::GET, "/hardware").header(LAN.0, LAN.1)).await.0, 401);
    let code = s.get("/setup", None).await.1["code"].as_str().unwrap().to_string();
    assert_eq!(
        send(s.req(Method::GET, "/hardware").header(LAN.0, LAN.1).header("x-setup-code", &code))
            .await
            .0,
        200
    );
    let mut right = body.clone();
    right["setup_code"] = json!(code.to_lowercase());
    let (st, v) = send(remote(right)).await;
    assert_eq!(
        (st, &v["settings"]["setup_done"], &v["settings"]["models"]["tier"]),
        (StatusCode::OK, &json!(true), &json!("standard")),
        "{v}"
    );
    let t = v["token"].as_str().unwrap();
    assert_eq!(s.get("/me", Some(t)).await.1["profile"]["role"], "owner");
    assert_eq!(s.post("/setup", None, body).await.0, 409);
    assert!(s.dir.join("settings.json").exists());
    s.stop().await;
}

#[tokio::test]
async fn permissions_by_role() {
    let s = start(Opts::default()).await;
    let (owner, _) = s.owner().await;
    let (member, _) = s.account("Mem", Role::Member).await;
    let (guest, _) = s.guest("Guest").await;
    // (method, path, body, guest, member, owner)
    let table = [
        (Method::GET, "/settings", Value::Null, 403, 403, 200),
        (Method::PATCH, "/settings", json!({"party": {"fair_queue": false}}), 403, 403, 200),
        (Method::GET, "/hardware", Value::Null, 403, 403, 200),
        (Method::GET, "/models", Value::Null, 403, 200, 200),
        (Method::GET, "/songs", Value::Null, 200, 200, 200),
        (Method::PATCH, "/songs/song-0", json!({"album": "x"}), 403, 200, 200),
        (Method::POST, "/songs/song-0/reprocess", json!({"stages": ["melody"]}), 403, 202, 202),
        (
            Method::POST,
            "/imports",
            json!({"source": {"type": "file", "path": std::env::current_exe().unwrap()}}),
            403,
            403,
            400,
        ),
        (Method::POST, "/rooms", json!({"name": "r", "mode": "turns"}), 403, 201, 201),
        (Method::DELETE, "/songs/song-1", Value::Null, 403, 403, 204),
        (Method::GET, "/me", Value::Null, 200, 200, 200),
    ];
    for (m, p, b, g, me, o) in table {
        for (who, t, want) in [("guest", &guest, g), ("member", &member, me), ("owner", &owner, o)]
        {
            let (st, v) = s.call(m.clone(), p, Some(t), b.clone()).await;
            assert_eq!(st.as_u16(), want, "{who} {m} {p}: {v}");
        }
    }
    // Not signed in and not on the host: sees nothing
    for p in [
        "/songs",
        "/songs/song-0/chart",
        "/imports",
        "/me",
        "/songs/song-0/files/instrumental.flac",
    ] {
        assert_eq!(send(s.req(Method::GET, p).header(LAN.0, LAN.1)).await.0, 401, "{p}");
    }
    assert_eq!(s.get("/me", Some(&"0".repeat(64))).await.0, 401);
    // Only the owner can import from other sites and files on the host
    let other = json!({"source": {"type": "url", "url": "https://vimeo.com/1"}});
    let file =
        json!({"source": {"type": "file", "path": s.dir.join("library/song-0/instrumental.flac")}});
    for b in [other, file] {
        for (t, want) in [(&guest, 403), (&member, 403), (&owner, 202)] {
            assert_eq!(s.post("/imports", Some(t), b.clone()).await.0.as_u16(), want, "{b}");
        }
    }
    // Guest imports can be turned off in settings
    let url = json!({"source": {"type": "url", "url": "https://www.youtube.com/watch?v=x"}});
    let once = json!({"source": url["source"], "temporary": true});
    assert_eq!(
        (
            s.post("/imports", Some(&guest), url.clone()).await.0.as_u16(),
            s.post("/imports", Some(&guest), once.clone()).await.0.as_u16()
        ),
        (403, 202),
        "guests add songs for one time only"
    );
    s.call(Method::PATCH, "/settings", Some(&owner), json!({"party": {"can_import": "everyone"}}))
        .await;
    assert_eq!(s.post("/imports", Some(&guest), url.clone()).await.0, 202);
    s.call(
        Method::PATCH,
        "/settings",
        Some(&owner),
        json!({"party": {"can_import": "members", "can_once": "members"}}),
    )
    .await;
    assert_eq!(s.post("/imports", Some(&guest), once).await.0, 403);
    assert_eq!(s.post("/imports", Some(&guest), url).await.0, 403);
    assert_eq!(
        s.post(
            "/imports",
            Some(&owner),
            json!({"source": {"type": "url", "url": "http://127.0.0.1/x"}})
        )
        .await
        .0,
        400
    );
    s.stop().await;
}

#[tokio::test]
async fn settings_patch_is_validated_and_applied_live() {
    let s = start(Opts::default()).await;
    let (t, _) = s.owner().await;
    let patch = |b: Value| s.call(Method::PATCH, "/settings", Some(&t), b);
    for bad in [
        json!({"party": {"fair": true}}),
        json!({"models": {"compute_host": {"url": "http://10.0.0.2", "name": "x", "token": "t"}}}),
        json!({"setup_done": false}),
        json!({"network": {"port": 0}}),
        json!({"audio": {"master": 9}}),
        json!({"library_path": "relative"}),
        json!([1]),
        json!({"ui": {"theme": {"colors": ["red"]}}}),
    ] {
        assert_eq!(patch(bad.clone()).await.0, 400, "{bad}");
    }
    // An owner without a PIN cannot open the local network
    assert_eq!(patch(json!({"network": {"lan": true}})).await.0, 400);
    let (st, v) = patch(
        json!({"features": {"guests": false}, "network": {"public_url": "https://sing.example"}}),
    )
    .await;
    assert_eq!((st, &v["features"]["guests"]), (StatusCode::OK, &json!(false)));
    assert_eq!(
        s.post("/auth/guest", None, json!({"name": "x"})).await.1["code"],
        "feature_disabled"
    );
    assert_eq!(
        patch(json!({"network": {"public_url": null}})).await.1["network"]["public_url"],
        Value::Null
    );
    let saved: Value =
        serde_json::from_slice(&std::fs::read(s.dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved["features"]["guests"], false);
    s.stop().await;
}

#[tokio::test]
async fn host_and_origin_checks() {
    let s = start(Opts::default()).await;
    let raw = |host: &str| {
        s.http
            .get(format!("http://127.0.0.1:{}/api/v1/info", s.port))
            .header("host", host.to_string())
    };
    for (h, want) in [
        ("evil.example", 403),
        ("localhost", 200),
        ("192.168.1.9:7800", 200),
        ("8.8.8.8", 403),
        ("karaoke.local", 200),
    ] {
        assert_eq!(send(raw(h)).await.0.as_u16(), want, "{h}");
    }
    let guest = |origin: &str| {
        s.req(Method::POST, "/auth/guest")
            .header("origin", origin.to_string())
            .json(&json!({"name": "x"}))
    };
    assert_eq!(send(guest("https://evil.example")).await.0, 403);
    assert_eq!(send(guest("null")).await.0, 403);
    assert_eq!(send(guest("http://localhost:1")).await.0, 403);
    assert_eq!(send(guest(&format!("http://localhost:{}", s.port))).await.0, 201);
    assert_eq!(
        send(
            s.req(Method::POST, "/auth/guest")
                .header("sec-fetch-site", "cross-site")
                .json(&json!({"name": "x"}))
        )
        .await
        .0,
        403
    );
    // No CORS headers are returned
    let r =
        s.req(Method::GET, "/info").header("origin", "https://evil.example").send().await.unwrap();
    assert!(r.headers().get("access-control-allow-origin").is_none());
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    // WebSocket is checked too
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut q = format!("ws://localhost:{}/api/v1/ws", s.port).into_client_request().unwrap();
    q.headers_mut().insert("origin", "https://evil.example".parse().unwrap());
    assert!(tokio_tungstenite::connect_async(q).await.is_err());
    s.stop().await;
}

#[tokio::test]
async fn login_pin_cookie_and_lockout() {
    let s = start(Opts::default()).await;
    let (st, v) = s.post("/profiles", None, json!({"name": "Pat", "pin": "1357"})).await;
    assert_eq!(st, 201, "{v}");
    let id = v["me"]["profile"]["id"].clone();
    assert_eq!(s.post("/profiles", None, json!({"name": "pat"})).await.0, 409);
    assert_eq!(s.post("/profiles", None, json!({"name": "Q", "pin": "1"})).await.0, 400);
    let login = |pin: Value| {
        s.req(Method::POST, "/auth/login")
            .header(LAN.0, LAN.1)
            .json(&json!({"profile_id": id, "pin": pin}))
    };
    let r = login(json!("1357")).send().await.unwrap();
    let cookie = r.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax"), "{cookie}");
    let pair = cookie.split(';').next().unwrap().to_string();
    assert_eq!(send(s.req(Method::GET, "/me").header("cookie", &pair)).await.0, 200);
    // The database has only the hash
    let token = pair.split('=').nth(1).unwrap().to_string();
    let n: u32 = s
        .app()
        .db
        .read(move |c| {
            Ok(c.query_row("SELECT COUNT(*) FROM sessions WHERE token_hash=?1", [token], |r| {
                r.get(0)
            })?)
        })
        .await
        .unwrap();
    assert_eq!(n, 0);
    assert_eq!(send(s.req(Method::POST, "/auth/logout").header("cookie", &pair)).await.0, 204);
    assert_eq!(send(s.req(Method::GET, "/me").header("cookie", &pair)).await.0, 401);
    for _ in 0..5 {
        assert_eq!(send(login(json!("0000"))).await.0, 401);
    }
    assert_eq!(send(login(json!("1357"))).await.0, 429);
    // An owner without a PIN cannot sign in from another device; a member without a PIN cannot sign
    // in from the internet
    let (_, owner) = s.owner().await;
    let (_, m) = s.account("NoPin", Role::Member).await;
    let try_ = |id: &str, h: (&'static str, &'static str)| {
        s.req(Method::POST, "/auth/login").header(h.0, h.1).json(&json!({"profile_id": id}))
    };
    assert_eq!(send(try_(&owner, LAN)).await.0, 403);
    assert_eq!(s.post("/auth/login", None, json!({"profile_id": owner})).await.0, 200);
    assert_eq!(
        (send(try_(&m, LAN)).await.0.as_u16(), send(try_(&m, WAN)).await.0.as_u16()),
        (200, 403)
    );
    s.stop().await;
}

#[tokio::test]
async fn file_ranges_etag_and_traversal() {
    let s = start(Opts::default()).await;
    let f = "/songs/song-0/files/instrumental.flac";
    let r = s.req(Method::GET, f).header("accept-encoding", "gzip").send().await.unwrap();
    assert_eq!(
        (
            r.status().as_u16(),
            r.headers()["content-length"].to_str().unwrap(),
            r.headers()["accept-ranges"].to_str().unwrap()
        ),
        (200, "200000", "bytes")
    );
    assert!(r.headers().get("content-encoding").is_none());
    let etag = r.headers()["etag"].to_str().unwrap().to_string();
    let r = s.req(Method::GET, f).header("range", "bytes=1000-1999").send().await.unwrap();
    assert_eq!(
        (r.status().as_u16(), r.headers()["content-range"].to_str().unwrap().to_string()),
        (206, "bytes 1000-1999/200000".into())
    );
    let b = r.bytes().await.unwrap();
    assert_eq!((b.len(), b[0], b[999]), (1000, (1000 % 251) as u8, (1999 % 251) as u8));
    let st = |r: reqwest::RequestBuilder| async { r.send().await.unwrap().status().as_u16() };
    assert_eq!(st(s.req(Method::GET, f).header("range", "bytes=-1")).await, 206);
    assert_eq!(st(s.req(Method::GET, f).header("range", "bytes=200000-")).await, 416);
    assert_eq!(st(s.req(Method::GET, f).header("if-none-match", &etag)).await, 304);
    assert_eq!(
        st(s.req(Method::GET, f).header("range", "bytes=0-1").header("if-range", "\"old\"")).await,
        200
    );
    assert_eq!(st(s.req(Method::HEAD, f)).await, 200);
    std::fs::write(s.dir.join("secret.flac"), "x").unwrap();
    for p in [
        "/songs/song-0/files/..%2F..%2F..%2Fsecret.flac",
        "/songs/..%2F..%2Flibrary/files/secret.flac",
        "/songs/song-0/files/..%5C..%5C..%5Csecret.flac",
        "/songs/song-0/files/song.json",
        "/songs/song-0/files/nope.flac",
        "/songs/%2E%2E/files/secret.flac",
    ] {
        assert_eq!(st(s.req(Method::GET, p)).await, 404, "{p}");
    }
    s.stop().await;
}

#[tokio::test]
async fn library_search_filters_and_paging() {
    let s = start(Opts::default()).await;
    let (t, _) = s.account("Lib", Role::Member).await;
    let ids = |v: &Value| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    // Traditional, Simplified, pinyin, initials, kana, romaji, artist, Japanese shinjitai
    for (q, want) in [
        ("末班車", "song-0"),
        ("末班车", "song-0"),
        ("mobanche", "song-0"),
        ("mbc", "song-0"),
        ("よるのかい", "song-2"),
        ("ヨルノ", "song-2"),
        ("yoruno", "song-2"),
        ("夜の", "song-2"),
        ("雨停 林以晴", "song-1"),
        ("青井", "song-2"),
    ] {
        let r = s.http.get(format!("{}/songs", s.base)).query(&[("q", q)]);
        assert_eq!(ids(&send(r).await.1), [want], "{q}");
    }
    assert!(ids(&s.get("/songs?q=%25", None).await.1).is_empty());
    let (_, p1) = s.get("/songs?sort=added&limit=2", None).await;
    assert_eq!((ids(&p1), &p1["total"]), (vec!["song-2".into(), "song-1".into()], &json!(3)));
    let (_, p2) = s
        .get(
            &format!("/songs?sort=added&limit=2&cursor={}", p1["next_cursor"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!((ids(&p2), &p2["next_cursor"]), (vec!["song-0".into()], &Value::Null));
    assert_eq!(ids(&s.get("/songs?lang=ja", None).await.1), ["song-2"]);
    assert_eq!(s.get("/songs?filter=favorites", None).await.0, 401);
    assert_eq!(s.call(Method::PUT, "/me/favorites/song-1", Some(&t), Value::Null).await.0, 204);
    assert_eq!(ids(&s.get("/songs?filter=favorites", Some(&t)).await.1), ["song-1"]);
    assert_eq!(s.get("/me", Some(&t)).await.1["favorites"], json!(["song-1"]));
    assert_eq!(s.get("/songs?sort=bogus", None).await.0, 400);
    // Editing: a changed title is searchable at once; the chart is checked
    s.call(Method::PATCH, "/songs/song-1", Some(&t), json!({"title": "新標題"})).await;
    assert_eq!(ids(&s.get("/songs?q=xinbiaoti", None).await.1), ["song-1"]);
    let (_, mut ch) = s.get("/songs/song-1/chart", None).await;
    ch["offset_ms"] = json!(120);
    assert_eq!(s.call(Method::PUT, "/songs/song-1/chart", Some(&t), ch.clone()).await.0, 200);
    assert_eq!(s.get("/songs/song-1/chart", None).await.1["offset_ms"], 120);
    ch["notes"][0]["line"] = json!(9999);
    assert_eq!(s.call(Method::PUT, "/songs/song-1/chart", Some(&t), ch).await.0, 400);
    assert_eq!(s.get("/songs/song-0/export?format=lrc", None).await.0, 200);
    s.stop().await;
}

#[tokio::test]
async fn images_are_reencoded_and_uploads_checked() {
    let s = start(Opts::default()).await;
    let (t, id) = s.account("Pic", Role::Member).await;
    // A JPEG with EXIF tags
    let mut jpg = vec![];
    image::codecs::jpeg::JpegEncoder::new(&mut jpg)
        .encode_image(&image::RgbImage::from_pixel(900, 300, image::Rgb([200, 40, 40])))
        .unwrap();
    let exif = b"Exif\0\0SECRET-GPS-POSITION";
    let mut tagged = jpg[..2].to_vec();
    tagged.extend([0xff, 0xe1]);
    tagged.extend(((exif.len() + 2) as u16).to_be_bytes());
    tagged.extend(exif);
    tagged.extend(&jpg[2..]);
    let put = |p: &str, b: Vec<u8>| s.req(Method::PUT, p).bearer_auth(&t).body(b);
    let (st, v) = send(put("/me/avatar", tagged.clone())).await;
    assert_eq!(st, 200, "{v}");
    assert!(v["avatar"].as_str().unwrap().starts_with(&format!("/api/v1/profiles/{id}/avatar?v=")));
    let b = s
        .req(Method::GET, &format!("/profiles/{id}/avatar"))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let img = image::load_from_memory(&b).unwrap();
    assert_eq!((img.width(), img.height()), (512, 512));
    assert!(!b.windows(6).any(|w| w == b"SECRET"));
    assert_eq!(send(put("/me/banner", tagged)).await.0, 200);
    assert_eq!(send(put("/me/avatar", b"<svg onload=alert(1)>".to_vec())).await.0, 400);

    let form = |name: &str, data: Vec<u8>| {
        let mut b = format!("--X\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        b.extend(data);
        b.extend(b"\r\n--X--\r\n");
        s.req(Method::POST, "/uploads")
            .bearer_auth(&t)
            .header("content-type", "multipart/form-data; boundary=X")
            .body(b)
    };
    assert_eq!(send(form("run.exe", vec![1])).await.0, 400);
    assert_eq!(send(form("a.mp3", vec![])).await.0, 400);
    let (st, up) = send(form("../../我的歌.mp3", vec![7; 100_000])).await;
    assert_eq!((st.as_u16(), &up["name"]), (201, &json!("我的歌.mp3")));
    assert_eq!(
        s.post("/imports", Some(&t), json!({"source": {"type": "upload", "upload_id": "../x"}}))
            .await
            .0,
        404
    );
    let (st, job) = s
        .post(
            "/imports",
            Some(&t),
            json!({"source": {"type": "upload", "upload_id": up["upload_id"]}}),
        )
        .await;
    assert_eq!((st.as_u16(), &job["title"]), (202, &json!("我的歌")));
    s.stop().await;
}

#[tokio::test]
async fn me_card_badges_and_private_scores() {
    let s = start(Opts::default()).await;
    let (t, id) = s.account("Card", Role::Member).await;
    let me = |b: Value| s.call(Method::PATCH, "/me", Some(&t), b);
    assert_eq!(me(json!({"profile": {"bio": "嗨", "card": {"color": "#112233"}}, "singer": {"public_scores": false}, "ui": {"theme": {"preset": "ice"}}})).await.0, 200);
    let v = s.get("/me", Some(&t)).await.1;
    assert_eq!(
        (&v["profile"]["card"]["color"], &v["ui"]["theme"]["preset"], &v["profile"]["bio"]),
        (&json!("#112233"), &json!("ice"), &json!("嗨"))
    );
    for bad in [
        json!({"profile": {"role": "owner"}}),
        json!({"profile": {"title": "score_98"}}),
        json!({"profile": {"card": {"color": "red"}}}),
        json!({"x": 1}),
        json!({"pin": "12"}),
    ] {
        assert_eq!(me(bad.clone()).await.0, 400, "{bad}");
    }
    let (other, _) = s.account("Other", Role::Member).await;
    assert_eq!(s.get(&format!("/profiles/{id}/stats"), Some(&other)).await.0, 403);
    assert_eq!(s.get(&format!("/profiles/{id}/stats"), Some(&t)).await.0, 200);
    let b = s.get(&format!("/profiles/{id}/badges"), Some(&t)).await.1;
    assert!(b.as_array().unwrap().len() >= 25);
    // Changing the PIN signs out other devices but keeps your own
    let (_, l) = s.post("/auth/login", None, json!({"profile_id": id})).await;
    assert_eq!(me(json!({"pin": "2468"})).await.1["profile"]["has_pin"], true);
    assert_eq!(s.get("/me", l["token"].as_str()).await.0, 401);
    s.stop().await;
}

#[tokio::test]
async fn openapi_matches_router() {
    let s = start(Opts::default()).await;
    for o in kara_server::api::openapi::OPS {
        let p = o
            .path
            .replace("{id}", "zz")
            .replace("{cid}", "zz")
            .replace("{name}", "zz")
            .replace("{song_id}", "zz")
            .replace("{code}", "zz");
        let r = s
            .req(o.method.to_uppercase().parse().unwrap(), &p)
            .header(LAN.0, LAN.1)
            .send()
            .await
            .unwrap();
        let st = r.status().as_u16();
        let body = r.text().await.unwrap();
        assert!(
            st != 405 && !body.contains("route not found"),
            "{} {} -> {st} {body}",
            o.method,
            o.path
        );
    }
    let (st, d) = s.get("/openapi.json", None).await;
    assert_eq!((st.as_u16(), &d["openapi"]), (200, &json!("3.1.0")));
    assert_eq!(s.get("/nope", None).await.1["code"], "not_found");
    let r = s.http.get(format!("http://localhost:{}/songs/abc", s.port)).send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert!(
        s.req(Method::GET, "/qr.svg?text=http://a")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
            .contains("<svg")
    );
    s.stop().await;
}

#[tokio::test]
async fn https_with_local_ca() {
    let s = start(Opts { https: true, ..Default::default() }).await;
    let port = s.handle.as_ref().unwrap().https_addr().expect("https listener").port();
    let ca = s.req(Method::GET, "/tls/ca.crt").send().await.unwrap().bytes().await.unwrap();
    assert!(!String::from_utf8_lossy(&ca).contains("PRIVATE"));
    let c = reqwest::Client::builder()
        .no_proxy()
        .tls_built_in_root_certs(false)
        .add_root_certificate(reqwest::Certificate::from_pem(&ca).unwrap())
        .build()
        .unwrap();
    for h in ["localhost", "127.0.0.1"] {
        assert_eq!(
            c.get(format!("https://{h}:{port}/api/v1/info")).send().await.unwrap().status(),
            200,
            "{h}"
        );
    }
    assert!(
        s.http.get(format!("https://localhost:{port}/api/v1/info")).send().await.is_err(),
        "untrusted without the CA"
    );
    let v = s.get("/tls", None).await.1;
    assert_eq!((&v["mode"], &v["active"]), (&json!("self_signed"), &json!(true)));
    s.stop().await;
}

/// Changing network settings closes and reopens. Even if another program takes the port, it must
/// recover by itself without a restart.
#[tokio::test]
async fn the_server_comes_back_on_the_same_port_after_a_network_change() {
    let s = start(Opts::default()).await;
    let owner = s.owner().await.0;
    assert_eq!(s.call(Method::PATCH, "/me", Some(&owner), json!({"pin": "432100"})).await.0, 200);
    let lan = !s.get("/settings", Some(&owner)).await.1["network"]["lan"].as_bool().unwrap();
    assert_eq!(
        s.call(Method::PATCH, "/settings", Some(&owner), json!({"network": {"lan": lan}})).await.0,
        200
    );
    let port = s.port;
    // Grab it as soon as the server releases it, and give it back after a while
    let thief = tokio::task::spawn_blocking(move || {
        let end = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < end {
            if let Ok(l) = std::net::TcpListener::bind(("0.0.0.0", port)) {
                return Some(l);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(3500)).await;
    assert!(thief.is_some());
    drop(thief);
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while s.req(Method::GET, "/info").send().await.is_err() {
        assert!(std::time::Instant::now() < end, "the server did not come back on port {port}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(s.app().net.address(false).unwrap().port(), port);
    s.stop().await;
}
