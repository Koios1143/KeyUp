//! Slideshow backgrounds and the third round of security fixes.
mod common;
use common::*;
use kara_core::*;
use kara_server::containers::samples;
use reqwest::{
    Method,
    multipart::{Form, Part},
};
use serde_json::{Value, json};

async fn put(s: &Server, token: Option<&str>, name: &str, b: Vec<u8>) -> (u16, Value) {
    let mut r = s
        .req(Method::POST, "/backgrounds")
        .header(LAN.0, LAN.1)
        .multipart(Form::new().part("file", Part::bytes(b).file_name(name.to_string())));
    if let Some(t) = token {
        r = r.bearer_auth(t);
    }
    let (st, v) = send(r).await;
    (st.as_u16(), v)
}
fn picture(w: u32, h: u32, f: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(vec![]);
    image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, _| {
        image::Rgb([if x < w / 2 { 250 } else { 5 }, 30, 30])
    }))
    .write_to(&mut out, f)
    .unwrap();
    out.into_inner()
}
/// Add EXIF: orientation 6 (rotate 90 degrees clockwise).
fn turned(jpeg: Vec<u8>) -> Vec<u8> {
    let tiff = [
        &b"Exif\0\0MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0"[..],
        b"SECRET-PLACE",
    ]
    .concat();
    [&jpeg[..2], &[0xFF, 0xE1], &(tiff.len() as u16 + 2).to_be_bytes(), &tiff, &jpeg[2..]].concat()
}
fn files(s: &Server) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(s.dir.join("backgrounds"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "list.json")
        .collect();
    v.sort();
    v
}

#[tokio::test]
async fn only_the_owner_changes_backgrounds() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (m, _) = s.account("M", Role::Member).await;
    let (g, _) = s.guest("G").await;
    let png = picture(64, 32, image::ImageFormat::Png);
    let (st, item) = put(&s, Some(&o), "C:\\照片\\海邊.png", png.clone()).await;
    assert_eq!(st, 201, "{item}");
    assert_eq!(
        (&item["name"], &item["kind"], &item["width"], &item["height"], &item["duration_ms"]),
        (&json!("海邊.png"), &json!("image"), &json!(64), &json!(32), &Value::Null)
    );
    let id = item["id"].as_str().unwrap().to_string();
    for t in [&m, &g] {
        assert_eq!(put(&s, Some(t), "a.png", png.clone()).await.0, 403);
        assert_eq!(
            s.call(Method::PATCH, "/backgrounds", Some(t), json!({"order": [id]})).await.0,
            403
        );
        assert_eq!(
            s.call(Method::DELETE, &format!("/backgrounds/{id}"), Some(t), Value::Null).await.0,
            403
        );
        let (st, v) = s.get("/backgrounds", Some(t)).await;
        assert_eq!(
            (st.as_u16(), &v["items"][0], &v["settings"]),
            (
                200,
                &item,
                &json!({"enabled": true, "when": "no_artwork", "seconds": 20, "shuffle": true})
            )
        );
    }
    assert_eq!(put(&s, None, "a.png", png).await.0, 401);
    // Not readable without signing in, same as song files
    for p in ["/backgrounds".to_string(), format!("/backgrounds/{id}/file")] {
        assert_eq!(send(s.req(Method::GET, &p).header(LAN.0, LAN.1)).await.0, 401, "{p}");
    }
    // Range reads
    let r = s
        .http
        .get(format!("http://localhost:{}{}", s.port, item["url"].as_str().unwrap()))
        .bearer_auth(&g)
        .header("range", "bytes=0-2")
        .send()
        .await
        .unwrap();
    let h = |k: &str| r.headers()[k].to_str().unwrap().to_string();
    assert_eq!(
        (r.status().as_u16(), h("content-type"), h("x-content-type-options"), h("content-range")),
        (
            206,
            "image/jpeg".into(),
            "nosniff".into(),
            format!("bytes 0-2/{}", item["bytes"].as_f64().unwrap())
        )
    );
    assert_eq!(r.bytes().await.unwrap()[..], [0xFF, 0xD8, 0xFF]);
    s.stop().await;
}

#[tokio::test]
async fn the_content_decides_the_format() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let mut gif = std::io::Cursor::new(vec![]);
    image::DynamicImage::new_rgba8(4, 4).write_to(&mut gif, image::ImageFormat::Gif).unwrap();
    let mp4 = samples::mp4(1920, 1080, 12_500, false);
    let bad: Vec<(&str, Vec<u8>)> = vec![
        ("a.png", gif.into_inner()),
        ("a.jpg", b"<svg xmlns='http://www.w3.org/2000/svg'><script/></svg>".to_vec()),
        ("a.mp4", b"MZ not a video".to_vec()),
        ("cut.mp4", mp4[..mp4.len() - 200].to_vec()),
        ("cut.png", picture(300, 300, image::ImageFormat::Png)[..60].to_vec()),
        ("a.heic", b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec()),
        ("list.mp4", b"#EXTM3U\n#EXTINF:1,\nfile:///etc/passwd\n".to_vec()),
    ];
    for (name, b) in bad {
        let (st, v) = put(&s, Some(&o), name, b).await;
        assert_eq!((st, &v["code"]), (400, &json!("unsupported_format")), "{name}: {v}");
    }
    // Formats that need conversion: explain why when FFmpeg is missing
    assert_eq!(
        put(&s, Some(&o), "a.mkv", samples::webm(b"matroska", 640, 360, None)).await.1["code"],
        "tools_missing"
    );
    // Within 8192 but too large when decoded
    assert_eq!(
        put(&s, Some(&o), "huge.png", picture(8192, 8192, image::ImageFormat::Png)).await.0,
        400
    );
    assert!(files(&s).is_empty(), "{:?}", files(&s));
    // A wrong extension does not matter
    let (st, v) = put(&s, Some(&o), "wrong.txt", mp4).await;
    assert_eq!(
        (st, &v["kind"], &v["width"], &v["duration_ms"]),
        (201, &json!("video"), &json!(1920), &json!(12_500.0)),
        "{v}"
    );
    let (st, v) = put(&s, Some(&o), "b.webm", samples::webm(b"webm", 1280, 720, None)).await;
    assert_eq!(
        (st, &v["kind"], &v["height"], &v["duration_ms"]),
        (201, &json!("video"), &json!(720), &Value::Null),
        "{v}"
    );
    // Shrink, rotate upright, strip EXIF
    let (st, v) =
        put(&s, Some(&o), "phone.jpg", turned(picture(4000, 1000, image::ImageFormat::Jpeg))).await;
    assert_eq!((st, &v["width"], &v["height"]), (201, &json!(960), &json!(3840)), "{v}");
    let kept =
        std::fs::read(s.dir.join("backgrounds").join(format!("{}.jpg", v["id"].as_str().unwrap())))
            .unwrap();
    assert!(
        !kept.windows(12).any(|w| w == b"SECRET-PLACE") && !kept.windows(4).any(|w| w == b"Exif")
    );
    assert_eq!(put(&s, Some(&o), "a.webp", picture(40, 40, image::ImageFormat::WebP)).await.0, 201);
    // Used temporary files are not left behind
    let mut left = 1;
    for _ in 0..40 {
        left = std::fs::read_dir(s.dir.join("uploads")).unwrap().count();
        if left == 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(left, 0);
    s.stop().await;
}

#[tokio::test]
async fn order_delete_and_notify() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (g, _) = s.guest("G").await;
    let mut w = s.ws_as(json!({"kind": "remote", "token": g}), None, &[LAN]).await;
    let mut ids = vec![];
    for i in 1..4 {
        ids.push(
            put(&s, Some(&o), &format!("{i}.png"), picture(8 * i, 8, image::ImageFormat::Png))
                .await
                .1["id"]
                .as_str()
                .unwrap()
                .to_string(),
        );
    }
    let list = |v: &Value| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(list(&s.get("/backgrounds", Some(&o)).await.1), ids);
    let seen = w
        .until("three files", |m| {
            m["type"] == "backgrounds_changed"
                && m["backgrounds"]["items"].as_array().unwrap().len() == 3
        })
        .await;
    assert_eq!(list(&seen["backgrounds"]), ids);
    let order =
        |l: Vec<&String>| s.call(Method::PATCH, "/backgrounds", Some(&o), json!({"order": l}));
    let (st, v) = order(vec![&ids[2], &ids[0], &ids[1]]).await;
    assert_eq!(
        (st.as_u16(), list(&v)),
        (200, vec![ids[2].clone(), ids[0].clone(), ids[1].clone()])
    );
    // One missing, duplicated or unknown: the list stays unchanged
    for l in [
        vec![&ids[0]],
        vec![&ids[0], &ids[0], &ids[1]],
        vec![&ids[0], &ids[1], &"nope".to_string()],
    ] {
        assert_eq!(order(l).await.0, 409);
    }
    assert_eq!(
        s.call(Method::DELETE, &format!("/backgrounds/{}", ids[0]), Some(&o), Value::Null).await.0,
        204
    );
    assert_eq!(
        s.call(Method::DELETE, &format!("/backgrounds/{}", ids[0]), Some(&o), Value::Null).await.0,
        404
    );
    w.until("two files", |m| {
        m["type"] == "backgrounds_changed"
            && m["backgrounds"]["items"].as_array().unwrap().len() == 2
    })
    .await;
    // Settings
    assert_eq!(
        s.call(Method::PATCH, "/settings", Some(&g), json!({"backgrounds": {"seconds": 30}}))
            .await
            .0,
        403
    );
    for n in [4, 121] {
        assert_eq!(
            s.call(Method::PATCH, "/settings", Some(&o), json!({"backgrounds": {"seconds": n}}))
                .await
                .0,
            400
        );
    }
    assert_eq!(
        s.call(
            Method::PATCH,
            "/settings",
            Some(&o),
            json!({"backgrounds": {"seconds": 30, "when": "no_video"}})
        )
        .await
        .0,
        200
    );
    let m = w
        .until("settings", |m| {
            m["type"] == "backgrounds_changed" && m["backgrounds"]["settings"]["seconds"] == 30
        })
        .await;
    assert_eq!(m["backgrounds"]["settings"]["when"], "no_video");
    for _ in 0..40 {
        if files(&s).len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(files(&s).len(), 2);
    // Restart: the order is kept, files not in the list are removed, and entries without a file are
    // not listed
    let dir = s.pause().await;
    std::fs::write(dir.join("backgrounds/left-over.mp4"), b"x").unwrap();
    std::fs::remove_file(dir.join(format!("backgrounds/{}.jpg", ids[1]))).unwrap();
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    assert_eq!(
        list(&json!({"items": serde_json::to_value(s.app().backgrounds().items).unwrap()})),
        [ids[2].clone()]
    );
    assert_eq!(files(&s), [format!("{}.jpg", ids[2])]);
    s.stop().await;
}

#[tokio::test]
async fn limits_and_old_settings() {
    fn little(_: &std::path::Path) -> Option<u64> {
        Some((1 << 30) + 1000)
    }
    let s = start(Opts { disk_free: Some(little), ..Default::default() }).await;
    let (o, _) = s.owner().await;
    let (st, v) = put(&s, Some(&o), "a.mp4", samples::mp4(640, 360, 1000, false)).await;
    assert_eq!((st, &v["code"]), (507, &json!("disk_full")));
    let dir = s.pause().await;
    // Old settings files lack this field
    let f = dir.join("settings.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("backgrounds").unwrap();
    std::fs::write(&f, v.to_string()).unwrap();
    // No more are accepted after 200
    let item = |i: usize| json!({"file": format!("{i}.jpg"), "id": format!("{i}"), "kind": "image", "name": "x", "url": "", "width": 1, "height": 1, "duration_ms": null, "bytes": 1});
    std::fs::create_dir_all(dir.join("backgrounds")).unwrap();
    for i in 0..200 {
        std::fs::write(dir.join(format!("backgrounds/{i}.jpg")), b"x").unwrap();
    }
    std::fs::write(
        dir.join("backgrounds/list.json"),
        json!((0..200).map(item).collect::<Vec<_>>()).to_string(),
    )
    .unwrap();
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    assert_eq!(s.app().settings().backgrounds, BackgroundSettings::default());
    let (st, v) = put(&s, Some(&o), "a.png", picture(8, 8, image::ImageFormat::Png)).await;
    assert_eq!((st, &v["code"]), (409, &json!("background_limit")));
    // Too large is known from the header's length: no need to wait for the upload to finish
    let r = s.req(Method::DELETE, "/backgrounds/0").bearer_auth(&o);
    assert_eq!(send(r).await.0, 204);
    let r = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut c = tokio::net::TcpStream::connect(("127.0.0.1", s.port)).await.unwrap();
        c.write_all(format!("POST /api/v1/backgrounds HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {o}\r\nContent-Type: multipart/form-data; boundary=x\r\nContent-Length: {}\r\n\r\n--x\r\n", 600u64 << 20).as_bytes()).await.unwrap();
        let mut b = vec![0; 2000];
        let n = c.read(&mut b).await.unwrap();
        String::from_utf8_lossy(&b[..n]).into_owned()
    }).await.unwrap();
    assert!(r.starts_with("HTTP/1.1 413"), "{r}");
    s.stop().await;
}

// ---- Security: play now cannot skip someone else's score ----
#[tokio::test]
async fn play_now_does_not_skip_a_result() {
    let s = start(Opts {
        patch: json!({"party": {"autoplay": false, "can_insert": "everyone"}}),
        ..Default::default()
    })
    .await;
    let (a, _) = s.guest("A").await;
    let mut w = s.ws_as(json!({"kind": "remote", "token": a}), None, &[LAN]).await;
    for i in 0..2 {
        w.send(Ws::enqueue(&format!("song-{i}"))).await;
    }
    let q =
        w.room("two songs", |r| r["queue"].as_array().unwrap().len() == 2).await["queue"].clone();
    let cell = s.app().rooms.local().clone();
    cell.lock().room.phase = RoomPhase::Result;
    w.send(json!({"type": "play_now", "item_id": q[1]["id"]})).await;
    assert_eq!(w.error().await, "forbidden");
    cell.lock().room.phase = RoomPhase::Idle;
    w.send(json!({"type": "play_now", "item_id": q[1]["id"]})).await;
    w.room("started", |r| r["current"]["id"] == q[1]["id"]).await;
    s.stop().await;
}
