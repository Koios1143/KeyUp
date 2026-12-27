//! Runs the title rules on a JSON list of `{title, uploader}`:
//! `cargo run -p kara-media --example titles -- set.json`.
fn main() {
    let path = std::env::args().nth(1).expect("path of the JSON list");
    let set: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("readable file"))
            .expect("valid JSON");
    for v in &set {
        let g = kara_media::parse_title(
            v["title"].as_str().unwrap_or_default(),
            v["uploader"].as_str(),
        );
        let alternatives: Vec<_> = g.alternatives.iter().map(|a| format!("{a:?}")).collect();
        println!(
            "{}",
            serde_json::json!({ "title": g.title, "artist": g.artist, "confidence": g.confidence, "alternatives": alternatives })
        );
    }
}
