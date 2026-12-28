//! Skins: import, edit, select, file headers and permissions.
mod common;
use common::*;
use kara_core::*;
use reqwest::{
    Method,
    multipart::{Form, Part},
};
use serde_json::{Value, json};
use std::io::{Cursor, Write};

const CSS: &str =
    "@keyframes glow{from{opacity:.5}}\n[data-skin='song-row']{background:url(images/bar.webp)}\n";
fn png() -> Vec<u8> {
    let mut o = Cursor::new(vec![]);
    image::RgbaImage::from_pixel(8, 4, image::Rgba([200, 30, 30, 120]))
        .write_to(&mut o, image::ImageFormat::Png)
        .unwrap();
    o.into_inner()
}
fn pack(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for (n, b) in files {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap().into_inner()
}
fn flower(css: &str) -> Vec<u8> {
    pack(&[("skin.json", json!({"format": 1, "name": "花の幻", "author": "Mika", "version": "2", "theme": {"radius_px": 4, "pitch": {"note": "#ffd1e0"}}}).to_string().into_bytes()), ("ranks/s.png", png()), ("images/bar.png", png()), ("fonts/lyrics.woff2", b"wOF2xxxx".to_vec()), ("style.css", css.as_bytes().to_vec())])
}
async fn send_file(
    s: &Server,
    m: Method,
    path: &str,
    token: Option<&str>,
    b: Vec<u8>,
) -> (u16, Value) {
    let mut r = s
        .req(m, path)
        .header(LAN.0, LAN.1)
        .multipart(Form::new().part("file", Part::bytes(b).file_name("x")));
    if let Some(t) = token {
        r = r.bearer_auth(t);
    }
    let (st, v) = send(r).await;
    (st.as_u16(), v)
}
async fn raw(s: &Server, path: &str, token: Option<&str>) -> reqwest::Response {
    let mut r = s.req(Method::GET, path).header(LAN.0, LAN.1);
    if let Some(t) = token {
        r = r.bearer_auth(t);
    }
    r.send().await.unwrap()
}

#[tokio::test]
async fn import_read_export_and_delete() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (g, _) = s.guest("G").await;
    let mut w = s.ws_as(json!({"kind": "remote", "token": g}), None, &[LAN]).await;
    let (st, v) = send_file(&s, Method::POST, "/skins", Some(&o), flower(CSS)).await;
    assert_eq!(st, 201, "{v}");
    assert_eq!(
        (&v["name"], &v["author"], &v["css"], v["files"].as_array().unwrap().len()),
        (&json!("花の幻"), &json!("Mika"), &json!(true), 3)
    );
    w.until("notice", |m| m["type"] == "skins_changed").await;
    let (id, rev) = (v["id"].as_str().unwrap().to_string(), v["rev"].as_str().unwrap().to_string());
    // Guests can see the list and files; people not signed in cannot
    let (st, l) = s.get("/skins", Some(&g)).await;
    assert_eq!(
        (st.as_u16(), &l["active"], &l["items"][0]["id"]),
        (200, &json!({"id": null, "off": []}), &json!(id))
    );
    for p in [
        "/skins".to_string(),
        format!("/skins/{id}/at/{rev}/ranks/s.png"),
        format!("/skins/{id}/at/{rev}/style.css"),
        format!("/skins/{id}/export"),
    ] {
        assert_eq!(raw(&s, &p, None).await.status(), 401, "{p}");
    }
    // The extension does not matter; the format follows the header
    let r = raw(&s, &format!("/skins/{id}/at/{rev}/images/bar.webp"), Some(&g)).await;
    let h = |r: &reqwest::Response, k: &str| {
        r.headers().get(k).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default()
    };
    assert_eq!(
        (
            r.status().as_u16(),
            h(&r, "content-type"),
            h(&r, "x-content-type-options"),
            h(&r, "content-security-policy"),
            h(&r, "cross-origin-resource-policy")
        ),
        (
            200,
            "image/png".into(),
            "nosniff".into(),
            "default-src 'none'; sandbox".into(),
            "same-origin".into()
        )
    );
    assert!(h(&r, "cache-control").contains("immutable"));
    let r = raw(&s, &format!("/skins/{id}/at/{rev}/style.css"), Some(&g)).await;
    assert_eq!(
        (h(&r, "content-type"), h(&r, "content-security-policy")),
        ("text/css; charset=utf-8".into(), "default-src 'none'; sandbox".into())
    );
    let css = r.text().await.unwrap();
    assert!(
        css.starts_with("@keyframes glow")
            && css.contains("@scope (:root) to (dialog, [popover], [data-safe]) {")
            && css.contains("url(images/bar.webp)"),
        "{css}"
    );
    for p in [
        "skin.json",
        "../skin.json",
        "..%2f..%2f..%2fsettings.json",
        "ranks/s/../../skin.json",
        "ranks/ss.png",
        "images/%2e%2e/skin.json",
    ] {
        assert!(
            matches!(
                raw(&s, &format!("/skins/{id}/at/{rev}/{p}"), Some(&o)).await.status().as_u16(),
                400 | 404
            ),
            "{p}"
        );
    }
    // An export can be imported again
    let r = raw(&s, &format!("/skins/{id}/export"), Some(&g)).await;
    assert!(h(&r, "content-disposition").contains("filename*=UTF-8''%E8%8A%B1"));
    let (st, copy) =
        send_file(&s, Method::POST, "/skins", Some(&o), r.bytes().await.unwrap().to_vec()).await;
    assert_eq!(
        (st, &copy["name"], &copy["theme"], copy["files"].as_array().unwrap().len(), &copy["css"]),
        (201, &v["name"], &v["theme"], 3, &json!(true))
    );
    assert_ne!(copy["id"], v["id"]);
    // Still there after a restart; unfinished temporary folders are removed
    let dir = s.pause().await;
    std::fs::create_dir_all(dir.join("skins/.half/ranks")).unwrap();
    let s = start(Opts { dir: Some(dir.clone()), ..Default::default() }).await;
    assert_eq!(s.app().skin_list().items.len(), 2);
    assert!(!dir.join("skins/.half").exists());
    assert_eq!(s.call(Method::DELETE, &format!("/skins/{id}"), Some(&o), Value::Null).await.0, 204);
    assert_eq!(s.call(Method::DELETE, &format!("/skins/{id}"), Some(&o), Value::Null).await.0, 404);
    assert_eq!((s.app().skin_list().items.len(), dir.join("skins").join(&id).exists()), (1, false));
    s.stop().await;
}

#[tokio::test]
async fn only_the_owner_changes_skins() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (m, _) = s.account("M", Role::Member).await;
    let (st, v) = s.call(Method::POST, "/skins/new", Some(&o), json!({"name": " 我的 ", "theme": {"colors": ["#ffffff", "#9ccaff", "#ffc9d6", "#ffd99c", "#ffffff"]}})).await;
    assert_eq!((st.as_u16(), &v["name"], &v["bytes"]), (201, &json!("我的"), &json!(0.0)));
    let at = format!("/skins/{}", v["id"].as_str().unwrap());
    for t in [Some(&m[..]), None] {
        let no = if t.is_some() { 403 } else { 401 };
        assert_eq!(send_file(&s, Method::POST, "/skins", t, flower(CSS)).await.0, no);
        assert_eq!(
            send_file(&s, Method::PUT, &format!("{at}/files/ranks/s"), t, png()).await.0,
            no
        );
        for (m, p, b) in [
            (Method::POST, "/skins/new".into(), json!({"name": "x"})),
            (Method::PATCH, at.clone(), json!({"name": "x"})),
            (Method::DELETE, at.clone(), Value::Null),
            (Method::DELETE, format!("{at}/files/ranks/s"), Value::Null),
            (Method::GET, format!("{at}/css"), Value::Null),
        ] {
            let mut r = s.req(m, &p).header(LAN.0, LAN.1);
            if let Some(t) = t {
                r = r.bearer_auth(t);
            }
            if !b.is_null() {
                r = r.json(&b);
            }
            assert_eq!(send(r).await.0, no, "{p}");
        }
    }
    // Editing files: a new rev every time
    let (st, a) =
        send_file(&s, Method::PUT, &format!("{at}/files/ranks/S.webp"), Some(&o), png()).await;
    assert_eq!(
        (st, &a["files"][0]["path"], a["rev"] == v["rev"]),
        (200, &json!("ranks/s.png"), false),
        "{a}"
    );
    assert_eq!(
        send_file(&s, Method::PUT, &format!("{at}/files/ranks/s"), Some(&o), b"GIF89a".to_vec())
            .await
            .1["code"],
        "unsupported_format"
    );
    assert_eq!(
        send_file(&s, Method::PUT, &format!("{at}/files/scripts/s"), Some(&o), png()).await.0,
        400
    );
    assert_eq!(
        send_file(
            &s,
            Method::PUT,
            &format!("{at}/files/sounds/select"),
            Some(&o),
            b"noise".to_vec()
        )
        .await
        .1["code"],
        "skin_sound"
    );
    let edit = |b: Value| s.call(Method::PATCH, &at, Some(&o), b);
    let (st, e) =
        edit(json!({"css": "a{color:red}\nb{background:url(https://evil.example/x)}"})).await;
    assert_eq!(
        (st.as_u16(), &e["code"], &e["css"][0]["line"], &e["css"][0]["rule"]),
        (400, &json!("skin_css"), &json!(2), &json!("url")),
        "{e}"
    );
    assert_eq!(edit(json!({"css": CSS})).await.1["css"][0]["rule"], "missing");
    let ok = "[data-skin=nav]{background:url(ranks/s.png)}";
    assert_eq!(
        edit(json!({"css": ok, "name": "新", "version": "3", "author": "O"})).await.1["css"],
        true
    );
    assert_eq!(s.get(&format!("{at}/css"), Some(&o)).await.1["css"], ok);
    assert_eq!(edit(json!({"theme": {"lyrics": {"sung": "red"}}})).await.0, 400);
    assert_eq!(
        edit(json!({"theme": {"lyrics": {"sung": "#ff0000"}}})).await.1["theme"]["colors"],
        Value::Null
    );
    assert_eq!(edit(json!({"name": "  "})).await.0, 400);
    let (_, d) =
        s.call(Method::DELETE, &format!("{at}/files/ranks/s"), Some(&o), Value::Null).await;
    assert_eq!(
        (
            d["files"].as_array().unwrap().len(),
            s.call(Method::DELETE, &format!("{at}/files/ranks/s"), Some(&o), Value::Null)
                .await
                .0
                .as_u16()
        ),
        (0, 404)
    );
    assert_eq!(edit(json!({"css": ""})).await.1["css"], false);
    s.stop().await;
}

#[tokio::test]
async fn bad_files_leave_nothing_behind() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    for (b, code) in [
        (flower("@import 'https://evil.example';"), "skin_css"),
        (b"PK not a zip at all, sorry".to_vec(), "skin_invalid"),
        (pack(&[("skin.json", br#"{"format":9,"name":"x"}"#.to_vec())]), "skin_newer"),
        (
            pack(&[
                ("skin.json", br#"{"format":1,"name":"x"}"#.to_vec()),
                ("app.js", b"x".to_vec()),
            ]),
            "skin_invalid",
        ),
    ] {
        let (st, v) = send_file(&s, Method::POST, "/skins", Some(&o), b).await;
        assert_eq!((st, &v["code"]), (400, &json!(code)), "{v}");
        if code == "skin_css" {
            assert_eq!(
                (&v["file"], &v["css"][0]["rule"]),
                (&json!("style.css"), &json!("at_rule"))
            );
        }
    }
    assert_eq!(std::fs::read_dir(s.dir.join("skins")).into_iter().flatten().count(), 0);
    assert_eq!(s.app().skin_list().items.len(), 0);
    s.stop().await;
}

#[tokio::test]
async fn choosing_a_skin_never_touches_the_own_look() {
    let s = start(Opts::default()).await;
    let (o, _) = s.owner().await;
    let (m, _) = s.account("M", Role::Member).await;
    let id = send_file(&s, Method::POST, "/skins", Some(&o), flower(CSS)).await.1["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut w = s.ws_as(json!({"kind": "stage", "token": o}), None, &[LAN]).await;
    // Only the owner can change the host's skin
    let host = |t: &str, b: Value| {
        let t = t.to_string();
        let s = &s;
        async move { s.call(Method::PATCH, "/settings", Some(&t), json!({"skin": b})).await }
    };
    assert_eq!(host(&m, json!({"id": id})).await.0, 403);
    assert_eq!(host(&o, json!({"id": "../x"})).await.0, 400);
    let before = s.get("/me", Some(&m)).await.1["ui"].clone();
    assert_eq!(before["skin"], Value::Null);
    assert_eq!(host(&o, json!({"id": id, "off": ["sounds", "css"]})).await.0, 200);
    w.until("host skin", |m| m["type"] == "skins_changed").await;
    assert_eq!(
        s.get("/skins", Some(&m)).await.1["active"],
        json!({"id": id, "off": ["sounds", "css"]})
    );
    assert_eq!(s.get("/me", Some(&m)).await.1["ui"], before);
    // Your own account can pick another, with other settings unchanged
    let mine = |b: Value| s.call(Method::PATCH, "/me", Some(&m), json!({"ui": {"skin": b}}));
    assert_eq!(
        mine(json!({"id": null, "off": []})).await.1["ui"]["skin"],
        json!({"id": null, "off": []})
    );
    assert_eq!(
        mine(json!({"id": id, "off": ["ranks"]})).await.1["ui"]["skin"],
        json!({"id": id, "off": ["ranks"]})
    );
    let after = mine(Value::Null).await.1["ui"].clone();
    assert_eq!(after, before);
    // Deleting a skin in use: the host returns to the built-in appearance
    assert_eq!(s.call(Method::DELETE, &format!("/skins/{id}"), Some(&o), Value::Null).await.0, 204);
    assert_eq!(s.app().settings().skin, SkinChoice::default());
    // Old settings files lack this field
    let dir = s.pause().await;
    let f = dir.join("settings.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("skin").unwrap();
    std::fs::write(&f, v.to_string()).unwrap();
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    assert_eq!(s.app().settings().skin, SkinChoice::default());
    s.stop().await;
}
