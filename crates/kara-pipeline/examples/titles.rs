//! How often title and artist are read correctly out of real video titles: rules alone, and with
//! the title model.
//!
//!     cargo run -p kara-pipeline --example titles -- [--cpu] [--rules] [--search <folder>] [set.json]
//!
//! The model comes from KARAOKE_MODELS and must be installed. Groups in `titles.json`: `a` and `b`
//! were looked at while the prompt was written, `c` was added after that, `d` after the prompt was
//! final and the rules were last changed. With `--search <folder>` the names are looked up at the
//! lyrics sources, as an import does before it listens to anything: how often is the right song
//! found, how often is it first, and how often is the first of the three suggestions right. Results
//! are kept in the folder, searches are 6 s apart, and the first rate limit ends the run. Then: for
//! how many titles would the import store a wrong artist, whatever the length of the recording? QQ
//! Music is not asked: it refuses after a handful of searches.
//! In `artists`, `null` means that naming nobody is right too; an empty list means that the text
//! names nobody.

use anyhow::ensure;
use futures_util::{StreamExt, stream};
use kara_core::{
    AppSettings, ErrorCode, Lang, Line, LyricCandidate, LyricOrigin, ModelTier, Scenario,
};
use kara_lyrics::text::fold;
use kara_ml::{
    GateConfig, GpuGate, ModelStore, TaskCtx, TitleAnswer, TitleQuestion, TitleReader,
    titles::LlamaRuntime,
};
use kara_pipeline::{
    PipelineError, Result,
    adapters::Lyrics,
    naming::{self, Reading, Suggestion},
    ports::*,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(serde::Deserialize)]
struct Case {
    g: String,
    title: String,
    uploader: String,
    titles: Vec<String>,
    artists: Vec<Option<String>>,
}

fn letters(s: &str) -> String {
    fold(s).chars().filter(|c| c.is_alphanumeric()).collect()
}
/// One accepted name, or several of them side by side, such as the original and its translation.
fn made_of<'a>(said: &str, accepted: impl Iterator<Item = &'a String>) -> bool {
    let mut rest = letters(said);
    let mut names: Vec<String> = accepted.map(|n| letters(n)).collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    !rest.is_empty() && {
        for n in names {
            rest = rest.replacen(&n, "", 1)
        }
        rest.is_empty()
    }
}
fn right(c: &Case, title: &str, artist: Option<&str>) -> (bool, bool) {
    let none = c.artists.is_empty() || c.artists.contains(&None);
    (
        made_of(title, c.titles.iter()),
        match artist.filter(|a| !a.is_empty()) {
            Some(a) => made_of(a, c.artists.iter().flatten()),
            None => none,
        },
    )
}
fn table(name: &str, set: &[Case], said: &[(String, Option<String>)]) {
    let mut groups: Vec<&str> = set.iter().map(|c| c.g.as_str()).collect();
    groups.dedup();
    for g in groups.into_iter().chain(["all"]) {
        let r: Vec<_> = set
            .iter()
            .zip(said)
            .filter(|(c, _)| g == "all" || c.g == g)
            .map(|(c, (t, a))| right(c, t, a.as_deref()))
            .collect();
        println!(
            "{name:6} {g:4} title {:2}  artist {:2}  both {:2} of {}",
            r.iter().filter(|r| r.0).count(),
            r.iter().filter(|r| r.1).count(),
            r.iter().filter(|r| r.0 && r.1).count(),
            r.len()
        );
    }
}
fn misses(set: &[Case], said: &[(String, Option<String>)]) {
    for (c, (t, a)) in set.iter().zip(said) {
        let r = right(c, t, a.as_deref());
        if r != (true, true) {
            println!("  {} {} -> {t} | {}", c.g, c.title, a.as_deref().unwrap_or("-"))
        }
    }
}

/// The real sources, asked slowly and only once for the same thing.
struct Slow {
    real: Lyrics,
    dir: PathBuf,
    last: tokio::sync::Mutex<Option<Instant>>,
    asked: Mutex<u32>,
    failed: Mutex<Vec<(LyricOrigin, ErrorCode)>>,
}
#[async_trait::async_trait]
impl LyricsPort for Slow {
    async fn search_each(&self, q: &LyricQuery, cancel: &CancellationToken) -> Result<Found> {
        let key = format!("{q:?}")
            .replace(", exact: false", "")
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
            });
        let file = self.dir.join(format!("{key:016x}.json"));
        if let Ok(b) = std::fs::read(&file) {
            let (promising, candidates) = serde_json::from_slice(&b)?;
            return Ok(Found { promising, candidates, ..Default::default() });
        }
        let mut last = self.last.lock().await;
        if let Some(t) = *last {
            tokio::time::sleep(Duration::from_secs(6).saturating_sub(t.elapsed())).await
        }
        *self.asked.lock().unwrap() += 1;
        let r = self.real.search(q, cancel).await;
        *last = Some(Instant::now());
        let mut f = r?;
        if f.errors.iter().any(|e| e.1 == ErrorCode::RateLimited) {
            return Err(PipelineError::new(ErrorCode::RateLimited, format!("{:?}", f.errors)));
        }
        for c in &mut f.candidates {
            c.preview.clear()
        }
        if f.errors.is_empty() {
            std::fs::write(&file, serde_json::to_vec(&(f.promising, &f.candidates))?)?
        } else {
            self.failed.lock().unwrap().extend(&f.errors)
        }
        Ok(f)
    }
    fn same_artist(&self, a: &str, b: &str) -> bool {
        self.real.same_artist(a, b)
    }
    fn title_fit(&self, a: &str, b: &str) -> f32 {
        self.real.title_fit(a, b)
    }
    async fn fetch(&self, _: &LyricCandidate, _: &CancellationToken) -> Result<Sheet> {
        unreachable!("no lyrics are fetched")
    }
    async fn identify(
        &self,
        _: &[kara_ml::HeardSegment],
        _: Lang,
        _: u32,
        _: &[String],
        _: &CancellationToken,
    ) -> Result<Vec<Named>> {
        unreachable!()
    }
    fn parse(&self, _: &str, _: LyricOrigin) -> Result<Sheet> {
        unreachable!()
    }
    fn verify(
        &self,
        _: &Sheet,
        _: &[kara_ml::HeardSegment],
        _: Lang,
        _: u32,
        _: &CancellationToken,
    ) -> Result<Verified> {
        unreachable!()
    }
    fn lines(&self, _: &Sheet, _: Lang) -> Result<Vec<Line>> {
        unreachable!()
    }
    fn heard_lines(&self, _: &[kara_ml::HeardSegment], _: Lang) -> Result<Vec<Line>> {
        unreachable!()
    }
    fn retext(&self, _: &mut Line, _: &str, _: Lang) {
        unreachable!()
    }
    fn detect_lang(&self, _: &str) -> Lang {
        unreachable!()
    }
}

async fn search(
    set: &[Case],
    said: &[Option<TitleAnswer>],
    rules: &[(String, Option<String>)],
    dir: PathBuf,
) -> anyhow::Result<()> {
    std::fs::create_dir_all(&dir)?;
    let port = Slow {
        real: Lyrics::new(dir.clone()),
        dir,
        last: Default::default(),
        asked: Default::default(),
        failed: Default::default(),
    };
    let providers = ["lrclib", "amll", "netease", "kugou"].map(String::from).to_vec();
    let mut rows: Vec<(&str, [bool; 6])> = vec![];
    type End = (bool, bool, bool, bool, bool, bool);
    let mut ends: Vec<End> = vec![];
    let mut kept = vec![];
    for ((c, a), r) in set.iter().zip(said).zip(rules) {
        let about = TitleQuestion {
            title: c.title.clone(),
            uploader: Some(c.uploader.clone()),
            ..Default::default()
        };
        let read = a.as_ref().and_then(|a| naming::reading(a, &about)).unwrap_or_else(|| Reading {
            title: r.0.clone(),
            artist: r.1.clone().unwrap_or_default(),
            aliases: vec![],
        });
        let q = LyricQuery {
            title: read.title.clone(),
            artist: read.artist.clone(),
            album: None,
            duration_ms: 0,
            lang: Lang::Unknown,
            aliases: read.aliases.clone(),
            providers: providers.clone(),
            only: vec![],
            exact: false,
        };
        let found = match naming::look_up(&port, &q, Some(&about), &CancellationToken::new()).await
        {
            Ok(f) => f,
            Err(e) if e.code == ErrorCode::RateLimited => {
                println!("stopped after {} titles: {e}", rows.len());
                break;
            }
            Err(e) => {
                println!("  {} {}: {e}", c.g, c.title);
                Found::default()
            }
        };
        let singers: Vec<&String> = c.artists.iter().flatten().collect();
        // Without a name in the text there is no telling whose version it is.
        let by = |a: &str| singers.is_empty() || singers.iter().any(|s| port.same_artist(s, a));
        let song =
            |t: &str, a: &str| c.titles.iter().any(|x| port.title_fit(x, t) >= 0.95) && by(a);
        let s = naming::suggest(&port, Some(&about), &read, &found.candidates);
        let named = |s: &Suggestion| (made_of(&s.title, c.titles.iter()), by(&s.artist));
        let first = s.first().map_or((false, false), named);
        let row = [
            found.candidates.iter().any(|x| song(&x.title, &x.artist)),
            found.candidates.first().is_some_and(|x| song(&x.title, &x.artist)),
            first.0,
            first.1,
            first.0 && first.1,
            s.iter().any(|s| named(s) == (true, true)),
        ];
        if !row[4] || !row[1] {
            println!(
                "  {} {} -> {}",
                c.g,
                c.title,
                s.iter()
                    .map(|s| format!("{} | {}", s.title, s.artist))
                    .collect::<Vec<_>>()
                    .join("  ;  ")
            )
        }
        rows.push((&c.g, row));
        kept.push(serde_json::json!({ "title": c.title, "uploader": c.uploader, "read": [read.title, read.artist], "artists": singers, "found": found.candidates.iter().map(|x| (x.origin, &x.title, &x.artist, x.duration_ms)).collect::<Vec<_>>() }));
        // The recording is as long as any of the entries: is there one for which a wrong artist
        // would be stored?
        let mut stored: Vec<(u32, String, String)> = vec![];
        for d in found.candidates.iter().filter_map(|x| x.duration_ms) {
            if let Some((t, a, _)) = naming::confirmed(&port, &about, &read, &found.candidates, d)
                && !stored.iter().any(|s| s.2 == a)
            {
                stored.push((d, t, a))
            }
        }
        let wrong: Vec<_> = stored.iter().filter(|s| singers.is_empty() || !by(&s.2)).collect();
        if !wrong.is_empty() {
            println!("  WRONG ARTIST {} {} -> {wrong:?}", c.g, c.title)
        }
        // As long as the song that was meant.
        let own =
            found.candidates.iter().find(|x| song(&x.title, &x.artist)).and_then(|x| x.duration_ms);
        let empty = own.is_none_or(|d| {
            naming::confirmed(&port, &about, &read, &found.candidates, d).is_none()
        });
        if stored.is_empty() {
            println!("  no artist: {} {} -> {} | {}", c.g, c.title, read.title, read.artist)
        }
        ends.push((
            !read.artist.is_empty(),
            !read.artist.is_empty() && !by(&read.artist),
            !wrong.is_empty(),
            empty,
            stored.is_empty(),
            singers.is_empty(),
        ));
    }
    // For the test in the crate: names and lengths, no lyrics.
    std::fs::write(port.dir.join("recorded.json"), serde_json::to_vec(&kept)?)?;
    println!(
        "{} searches sent, failed sources: {:?}",
        port.asked.lock().unwrap(),
        port.failed.lock().unwrap()
    );
    println!(
        "{} titles name nobody, there any artist counts",
        set.iter().filter(|c| c.artists.iter().flatten().count() == 0).count()
    );
    println!("group  of  found  first | first suggestion: title artist both | in three");
    for g in ["a", "b", "c", "d", "all"] {
        let r: Vec<_> = rows.iter().filter(|r| g == "all" || r.0 == g).collect();
        let n = |i: usize| r.iter().filter(|r| r.1[i]).count();
        println!(
            "{g:5} {:3}  {:5}  {:5} | {:24} {:6} {:4} | {:8}",
            r.len(),
            n(0),
            n(1),
            n(2),
            n(3),
            n(4),
            n(5)
        );
    }
    let n = |f: fn(&End) -> bool| ends.iter().filter(|e| f(e)).count();
    println!(
        "artist, before anything listens: read {}, of these wrong {} | a wrong one stored at any length {} | left empty at the length of the first right entry {}, at any length {}, name nobody {}",
        n(|e| e.0),
        n(|e| e.1),
        n(|e| e.2),
        n(|e| e.3),
        n(|e| e.4),
        n(|e| e.5)
    );
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("warn,kara_ml=info")
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |s: &str| args.iter().any(|a| a == s);
    let set: Vec<Case> = serde_json::from_str(&match args
        .iter()
        .enumerate()
        .find(|(i, a)| !a.starts_with("--") && (*i == 0 || args[i - 1] != "--search"))
        .map(|a| a.1)
    {
        Some(p) => std::fs::read_to_string(p)?,
        None => include_str!("titles.json").into(),
    })?;
    let rules: Vec<(String, Option<String>)> = set
        .iter()
        .map(|c| {
            let g = kara_media::parse_title(&c.title, Some(&c.uploader));
            (g.title, g.artist)
        })
        .collect();
    table("rules", &set, &rules);
    if has("--rules") {
        misses(&set, &rules);
        return Ok(());
    }

    let folder =
        args.iter().position(|a| a == "--search").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    // Answers of an earlier run with the same titles.
    let kept = folder.as_ref().map(|d| d.join("answers.json"));
    if let (Some(d), Some(k)) = (&folder, &kept)
        && let Ok(b) = std::fs::read(k)
    {
        let said: Vec<Option<TitleAnswer>> = serde_json::from_slice(&b)?;
        ensure!(said.len() == set.len(), "{} belongs to other titles", k.display());
        return search(&set, &said, &rules, d.clone()).await;
    }
    let store = ModelStore::open(std::env::var_os("KARAOKE_MODELS").unwrap_or("models".into()))?;
    for id in ["qwen3.5-2b", "llama-server"] {
        ensure!(store.is_ready(id), "{id} is not installed")
    }
    let gate = GpuGate::new(GateConfig { start_mb: Some(1500), ..Default::default() });
    // Holding the GPU sends the model to the CPU.
    let held = if has("--cpu") { gate.try_acquire(0).await } else { None };
    ensure!(held.is_some() == has("--cpu"), "the GPU is in use");
    let reader = TitleReader::new(store, gate, Arc::new(LlamaRuntime));
    let mut s = AppSettings::for_scenario(Scenario::Personal, String::new()).models;
    s.tier = ModelTier::Max;
    reader.configure(&s);
    let ctx = TaskCtx::detached();
    let ask = |c: &Case| {
        let q = TitleQuestion {
            title: c.title.clone(),
            uploader: Some(c.uploader.clone()),
            ..Default::default()
        };
        let (reader, ctx) = (&reader, &ctx);
        async move {
            let t = Instant::now();
            (reader.read(&q, ctx).await, t.elapsed().as_secs_f32())
        }
    };
    let first = ask(&set[0]).await;
    println!("first answer, with loading: {:.1} s", first.1);
    let start = Instant::now();
    // Two at a time keep the model loaded between the answers.
    let got: Vec<_> = stream::iter(set.iter().map(ask)).buffered(2).collect().await;
    println!("{:.2} s per title", start.elapsed().as_secs_f32() / set.len() as f32);
    reader.shutdown().await;
    let failed = got.iter().filter_map(|g| g.0.as_ref().err()).collect::<Vec<_>>();
    if let Some(e) = failed.first() {
        println!("{} failed, first: {e}", failed.len())
    }
    if let (Some(d), Some(k)) = (folder, kept) {
        std::fs::create_dir_all(&d)?;
        let said: Vec<Option<TitleAnswer>> = got.into_iter().map(|g| g.0.ok()).collect();
        std::fs::write(k, serde_json::to_vec(&said)?)?;
        return search(&set, &said, &rules, d).await;
    }
    let said: Vec<_> = got
        .into_iter()
        .zip(&rules)
        .map(|((a, _), r)| match a {
            Ok(a) => (a.title.unwrap_or(r.0.clone()), a.artist),
            Err(_) => r.clone(),
        })
        .collect();
    table("model", &set, &said);
    misses(&set, &said);
    Ok(())
}
