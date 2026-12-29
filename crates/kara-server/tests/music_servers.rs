//! Connecting music servers and using them, over HTTP, with small fake servers.
mod common;
use axum::{
    Json, Router,
    extract::Query,
    http::{HeaderMap, StatusCode as Code},
    response::IntoResponse,
    routing::{get, post},
};
use common::*;
use kara_core::*;
use kara_media::{MediaCache, SourceConfig, Sources, Tools, ToolsOptions};
use kara_server::services::{MediaSearch, Resolved, SvcResult};
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
};

const PASSWORD: &str = "correct horse";
const TOKEN: &str = "token-0f8e";

async fn serve(r: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, r).await.unwrap() });
    url
}
fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(30, 20, image::Rgb([200, 30, 30]))
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}
async fn jellyfin() -> String {
    let known =
        |h: &HeaderMap| h.get("authorization").is_some_and(|v| v.to_str().unwrap().contains(TOKEN));
    serve(
        Router::new()
            .route(
                "/System/Info/Public",
                get(|| async {
                    Json(json!({"ProductName": "Jellyfin Server", "Id": "abc", "ServerName": "NAS"}))
                }),
            )
            .route(
                "/Users/AuthenticateByName",
                post(|Json(v): Json<Value>| async move {
                    if v["Username"] == "me" && v["Pw"] == PASSWORD {
                        Json(json!({"AccessToken": TOKEN, "User": {"Id": "u1"}})).into_response()
                    } else {
                        Code::UNAUTHORIZED.into_response()
                    }
                }),
            )
            .route(
                "/Items",
                get(move |h: HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
                    if !known(&h) {
                        return Code::UNAUTHORIZED.into_response();
                    }
                    let songs = q.get("includeItemTypes").is_some_and(|t| t == "Audio");
                    let items = if songs {
                        json!([{"Id": "s1", "Type": "Audio", "Name": "Song", "Artists": ["Band"], "RunTimeTicks": 1_800_000_000u64, "ImageTags": {"Primary": "x"}}])
                    } else {
                        json!([{"Id": "a1", "Type": "MusicAlbum", "Name": "Album"}])
                    };
                    Json(json!({"Items": items})).into_response()
                }),
            )
            .route("/Items/s1/Images/Primary", get(|| async { png() }))
            .route("/Items/s2/Images/Primary", get(|| async { "<script>alert(1)</script>" })),
    )
    .await
}

/// The search as in the real program, without the rest of the importer.
struct Real(Sources);
impl Real {
    fn new(dir: &std::path::Path) -> Arc<Self> {
        let tools = Tools::new(dir.join("tools"), ToolsOptions::default()).unwrap();
        let cache = MediaCache::open(dir.join("cache")).unwrap();
        let config = SourceConfig {
            servers_file: Some(dir.join(kara_pipeline::MUSIC_SERVERS)),
            ..Default::default()
        };
        Arc::new(Self(Sources::new(tools, cache, config).unwrap()))
    }
}
#[async_trait::async_trait]
impl MediaSearch for Real {
    async fn search(&self, _: &str, _: Option<Platform>, _: usize) -> SvcResult<Vec<SearchHit>> {
        Ok(vec![])
    }
    async fn resolve(&self, text: &str) -> SvcResult<Resolved> {
        let r = self.0.resolve(text, &Default::default(), &|_| {}).await?;
        Ok(Resolved {
            hits: r.hits,
            links: r.links,
            unavailable: r.unavailable,
            truncated: r.truncated,
        })
    }
    async fn search_server(&self, s: &str, q: &str, n: usize) -> SvcResult<Vec<SearchHit>> {
        Ok(self.0.servers().search(s, q, n).await?)
    }
    async fn cover(&self, s: &str, id: &str) -> SvcResult<Vec<u8>> {
        Ok(self.0.servers().cover(s, id).await?)
    }
}
async fn real(plex_tv: Option<String>) -> Server {
    let dir: PathBuf = temp();
    start(Opts {
        search: Some(Real::new(&dir)),
        dir: Some(dir),
        plex_tv,
        patch: json!({"party": {"can_import": "everyone", "can_once": "everyone"}}),
        ..Default::default()
    })
    .await
}

#[tokio::test]
async fn the_owner_connects_and_everybody_searches() {
    let (s, url) = (real(None).await, jellyfin().await);
    let ((owner, _), (member, _)) = (s.owner().await, s.account("Mina", Role::Member).await);
    let (guest, _) = s.guest("Guest").await;
    let want = json!({"kind": "jellyfin", "url": url, "username": "me", "password": PASSWORD});

    for (m, p) in [
        (Method::POST, "/import/servers"),
        (Method::DELETE, "/import/servers/0123456789ab"),
        (Method::POST, "/import/servers/0123456789ab/check"),
        (Method::POST, "/import/plex"),
        (Method::GET, "/import/plex/x"),
    ] {
        for t in [&member, &guest] {
            let body = if p == "/import/servers" { want.clone() } else { Value::Null };
            assert_eq!(s.call(m.clone(), p, Some(t), body).await.0, 403, "{m} {p}");
        }
    }
    let mut wrong = want.clone();
    wrong["password"] = json!("sesame");
    let (st, v) = s.post("/import/servers", Some(&owner), wrong).await;
    assert_eq!((st.as_u16(), v["code"].as_str()), (400, Some("music_server_login")), "{v}");
    let (st, made) = s.post("/import/servers", Some(&owner), want.clone()).await;
    assert_eq!((st.as_u16(), &made["name"]), (200, &json!("NAS")), "{made}");
    let id = made["id"].as_str().unwrap().to_owned();
    // The same server again is no second one.
    assert_eq!(s.post("/import/servers", Some(&owner), want).await.1["id"], id);

    let (_, list) = s.get("/import/servers", Some(&owner)).await;
    assert_eq!(
        list,
        json!([{"id": id, "kind": "jellyfin", "name": "NAS", "url": url, "username": "me"}])
    );
    let (_, list) = s.get("/import/servers", Some(&guest)).await;
    assert_eq!(
        list,
        json!([{"id": id, "kind": "jellyfin", "name": "NAS", "url": null, "username": null}])
    );

    // Not in the settings or the backup, and the password nowhere.
    let file = std::fs::read_to_string(s.dir.join("music-servers.json")).unwrap();
    assert!(file.contains(TOKEN) && !file.contains(PASSWORD));
    assert!(!s.get("/settings", Some(&owner)).await.1.to_string().contains(TOKEN));
    let backup = s.req(Method::GET, "/backup").bearer_auth(&owner).send().await.unwrap();
    assert_eq!(backup.status(), 200);
    let backup = backup.bytes().await.unwrap();
    assert!(!backup.windows(TOKEN.len()).any(|w| w == TOKEN.as_bytes()));

    let (st, hits) = s.get(&format!("/search?q=song&server={id}"), Some(&guest)).await;
    assert_eq!(st, 200, "{hits}");
    assert_eq!((&hits[0]["title"], &hits[0]["list"]), (&json!("Song"), &Value::Null));
    assert_eq!(hits[1]["list"]["kind"], "album");
    let shown = hits.to_string();
    assert!(!shown.contains(TOKEN) && !shown.contains("127.0.0.1"), "{shown}");
    let cover = hits[0]["thumbnail"].as_str().unwrap().strip_prefix("/api/v1").unwrap();
    let r = s.req(Method::GET, cover).bearer_auth(&guest).send().await.unwrap();
    assert_eq!(
        (r.status().as_u16(), &r.headers()["content-type"]),
        (200, &"image/jpeg".parse().unwrap())
    );
    let jpeg = r.bytes().await.unwrap();
    assert!(jpeg.starts_with(b"\xff\xd8\xff"));
    // Whatever else the server sends does not come through.
    let (st, v) = s.get(&cover.replace("s1", "s2"), Some(&guest)).await;
    assert!(st.is_client_error() && !v.to_string().contains("script"), "{v}");

    assert_eq!(
        s.post(&format!("/import/servers/{id}/check"), Some(&owner), Value::Null).await.0,
        204
    );

    // A guest may import a song from it, but not from a server nobody connected.
    s.template();
    let import = |u: String| json!({"source": {"type": "url", "url": u}, "temporary": true});
    let (st, j) = s.post("/imports", Some(&guest), import(format!("library://{id}/s1"))).await;
    assert_eq!(st, 202, "{j}");
    let (st, v) =
        s.post("/imports", Some(&guest), import("library://0123456789ab/s1".into())).await;
    assert_eq!((st.as_u16(), v["code"].as_str()), (404, Some("music_server_gone")));
    let (st, _) = s.post("/imports", Some(&guest), import(format!("library://{id}/../x"))).await;
    assert_eq!(st, 400);
    // Connecting a server does not open its address for links.
    let (st, _) =
        s.post("/imports", Some(&owner), import(format!("{url}/Items/s1/Download"))).await;
    assert_eq!(st, 400);

    let gone =
        s.call(Method::DELETE, &format!("/import/servers/{id}"), Some(&owner), Value::Null).await;
    assert_eq!(gone.0, 204);
    assert_eq!(s.get("/import/servers", Some(&owner)).await.1, json!([]));
    let (st, _) = s.get(&format!("/search?q=song&server={id}"), Some(&guest)).await;
    assert_eq!(st, 404);
    assert!(!std::fs::read_to_string(s.dir.join("music-servers.json")).unwrap().contains(TOKEN));
    s.stop().await;
}

#[tokio::test]
async fn plex_signs_in_with_a_code() {
    static ENTERED: AtomicBool = AtomicBool::new(false);
    let plex = serve(
        Router::new()
            .route("/identity", get(|| async { Json(json!({"MediaContainer": {"machineIdentifier": "m1"}})) }))
            .route(
                "/",
                get(|h: HeaderMap| async move {
                    if h.get("x-plex-token").is_some_and(|t| t == TOKEN) {
                        Json(json!({"MediaContainer": {"machineIdentifier": "m1", "friendlyName": "Plex"}})).into_response()
                    } else {
                        Code::UNAUTHORIZED.into_response()
                    }
                }),
            ),
    )
    .await;
    let site = serve(
        Router::new()
            .route("/api/v2/pins", post(|| async { Json(json!({"id": 7, "code": "WXYZ", "expiresIn": 900})) }))
            .route(
                "/api/v2/pins/7",
                get(|| async { Json(json!({"authToken": ENTERED.load(SeqCst).then_some("account-secret")})) }),
            )
            .route(
                "/api/v2/resources",
                get(move || async move {
                    Json(json!([{"name": "Living room", "clientIdentifier": "m1", "provides": "server", "owned": true,
                        "accessToken": TOKEN, "connections": [{"uri": plex, "local": true}]}]))
                }),
            ),
    )
    .await;
    let s = real(Some(site)).await;
    let (owner, _) = s.owner().await;
    let (st, pin) = s.post("/import/plex", Some(&owner), Value::Null).await;
    assert_eq!((st.as_u16(), &pin["code"]), (200, &json!("WXYZ")), "{pin}");
    let poll = format!("/import/plex/{}", pin["id"].as_str().unwrap());
    assert_eq!(s.get(&poll, Some(&owner)).await.1, json!({"machines": null}));
    let connect = json!({"kind": "plex", "pin": pin["id"], "machine": "m1"});
    assert_eq!(s.post("/import/servers", Some(&owner), connect.clone()).await.0, 400, "too early");
    ENTERED.store(true, SeqCst);
    let (_, v) = s.get(&poll, Some(&owner)).await;
    assert_eq!(v, json!({"machines": [{"id": "m1", "name": "Living room", "owned": true}]}));
    let (st, v) = s.post("/import/servers", Some(&owner), connect).await;
    assert_eq!(
        (st.as_u16(), &v["name"], &v["kind"]),
        (200, &json!("Living room"), &json!("plex")),
        "{v}"
    );
    assert!(!v.to_string().contains(TOKEN));
    assert_eq!(s.get(&poll, Some(&owner)).await.0, 404, "the sign-in is used up");
    let file = std::fs::read_to_string(s.dir.join("music-servers.json")).unwrap();
    assert!(!file.contains("account-secret"), "only the key to this one server is kept");
    s.stop().await;
}

#[tokio::test]
async fn the_demo_has_one_to_search() {
    let dir = temp();
    demo_book(&dir);
    let s = start(Opts { dir: Some(dir), ..Default::default() }).await;
    let (owner, _) = s.owner().await;
    let (_, list) = s.get("/import/servers", Some(&owner)).await;
    let id = list[0]["id"].as_str().unwrap();
    let (_, hits) = s.get(&format!("/search?q=x&server={id}"), Some(&owner)).await;
    let album = hits.as_array().unwrap().iter().find(|h| h["list"]["kind"] == "album").unwrap();
    let (st, songs) = s.post("/import/resolve", Some(&owner), json!({"text": album["url"]})).await;
    assert_eq!((st.as_u16(), songs.as_array().unwrap().len()), (200, 24), "{songs}");
    assert_eq!(songs[0]["platform"], "jellyfin");
    s.stop().await;
}
fn demo_book(dir: &std::path::Path) {
    kara_server::demo::seed_server(dir).unwrap();
}
