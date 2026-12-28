//! Demo mode: synthetic songs, fictional accounts and scores, and a simulated import flow. Enabled
//! only with `--demo`, with data in a separate `<data>/demo` that never touches the real library.
pub mod audio;
pub mod fakes;
pub mod songs;
pub mod synth;

use crate::{
    library, performances, profiles,
    state::AppState,
    util::{new_id, now_ms},
};
use kara_core::*;
use std::{collections::BTreeMap, path::Path};
use synth::Rng;

const DAY: f64 = 86_400_000.0;
pub fn song_id(i: usize) -> Id {
    format!("demo-{:02}", i + 1)
}

pub fn settings(library: String, setup: bool) -> AppSettings {
    let mut s = AppSettings::for_scenario(Scenario::Console, library);
    s.setup_done = !setup;
    s.features.online_rooms = true;
    s.features.recording = true;
    s.network.lan = false;
    s.network.https = HttpsMode::Off;
    s.audio.mics = [("mic-1", "麥克風 1"), ("mic-2", "麥克風 2")]
        .map(|(id, label)| MicConfig {
            id: id.into(),
            device_id: "demo-input".into(),
            channel: 0,
            label: label.into(),
            gain_db: 0.0,
            fx: kara_core::VoiceFx::default(),
            enabled: true,
            profile_id: None,
        })
        .to_vec();
    s
}

fn asset(path: String, mime: &str, bytes: u64) -> Asset {
    Asset { path, mime: mime.into(), bytes: bytes as f64, gain_db: 0.0 }
}
fn base_song(i: usize, s: &songs::DemoSong, c: &synth::Composed) -> Song {
    let midi: Vec<f32> = {
        let mut v: Vec<f32> = c.chart.notes.iter().map(|n| n.midi).collect();
        v.sort_by(f32::total_cmp);
        v
    };
    let q = |p: f32| midi[((midi.len() - 1) as f32 * p) as usize];
    let names = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
    Song {
        mode: Default::default(),
        temporary: false,
        duet: None,
        duet_model: None,
        confirmed: true,
        away: false,
        hide_lyrics: false,
        id: song_id(i),
        title: s.title.into(),
        title_reading: s.reading.map(Into::into),
        artist: s.artist.into(),
        artist_reading: None,
        album: Some("示範曲集".into()),
        year: Some(2026),
        lang: s.lang,
        duration_ms: c.duration_ms,
        bpm: Some(s.bpm as f32),
        musical_key: Some(format!(
            "{}{}",
            names[s.root.rem_euclid(12) as usize],
            if s.minor { "m" } else { "" }
        )),
        tags: vec!["示範".into()],
        source: SourceRef {
            platform: Platform::Local,
            url: None,
            external_id: None,
            uploader: Some("示範資料（程式合成）".into()),
        },
        stems: BTreeMap::new(),
        video: None,
        cover: None,
        color: Some(s.color.into()),
        preview_ms: c
            .sections
            .iter()
            .find(|x| x.kind == SectionKind::Chorus)
            .map_or(0, |x| x.start_ms),
        sections: c.sections.clone(),
        range: Some(VocalRange {
            low: midi[0],
            high: midi[midi.len() - 1],
            p10: q(0.1),
            p90: q(0.9),
        }),
        difficulty: Some(kara_dsp::estimate_difficulty(&c.chart)),
        difficulty_parts: kara_dsp::difficulty_parts(&c.chart),
        contour: kara_dsp::contour(&c.chart, c.duration_ms),
        parts: if c.chart.lines.iter().any(|l| l.part == Part::B) { 2 } else { 1 },
        readiness: Readiness {
            playable: false,
            stems: false,
            lyrics: true,
            timing: true,
            melody: true,
            video: false,
        },
        quality: ChartQuality {
            lyrics: 0.97,
            timing: 0.95,
            melody: 0.93,
            origin: LyricOrigin::User,
            needs_review: i == 1,
            conflicts: if i == 1 { 3 } else { 0 },
        },
        added_at: now_ms() - (songs::SONGS.len() - i) as f64 * 1.7 * DAY,
        added_by: None,
        play_count: 0,
        last_played_at: None,
    }
}
fn conflicts(ch: &Chart) -> Vec<LyricConflict> {
    [(1usize, "襯衫", "襯衫都"), (4, "煮麵", "煮飯"), (6, "說完", "講完")]
        .iter()
        .filter_map(|(l, a, b)| ch.lines.get(*l).map(|x| (x, a, b)))
        .enumerate()
        .map(|(i, (l, a, b))| LyricConflict {
            id: format!("c{}", i + 1),
            line_id: l.id.clone(),
            start_ms: l.start_ms,
            end_ms: l.end_ms,
            source_text: a.to_string(),
            heard_text: b.to_string(),
            use_heard: false,
            confidence: [0.62, 0.55, 0.71][i],
            resolved: false,
        })
        .collect()
}

/// Writes the text data of the songs and the accounts. Fast, so it runs synchronously at startup;
/// skipped if already present.
/// Connects a made-up music server, so the search has one to offer. Nothing answers at its
/// address; [`fakes::DemoSearch`] makes up what is on it.
pub fn seed_server(data: &Path) -> anyhow::Result<()> {
    use kara_media::sources::{StoredServer, servers::Credential};
    let mut book = crate::music_servers::load(data);
    if !book.servers.is_empty() {
        return Ok(());
    }
    book.put(StoredServer {
        id: "de300000de30".into(),
        kind: MusicServerKind::Jellyfin,
        name: "示範音樂伺服器".into(),
        url: "http://demo.invalid:8096".into(),
        username: Some("demo".into()),
        credential: Credential::Jellyfin {
            token: "none".into(),
            user: "none".into(),
            session: false,
        },
    });
    crate::music_servers::save(data, &book).map_err(|e| anyhow::anyhow!(e.0.message))
}
pub fn seed(db: &crate::db::Db, lib: &Path, setup: bool) -> anyhow::Result<()> {
    std::fs::create_dir_all(lib)?;
    let mut all = vec![];
    for (i, s) in songs::SONGS.iter().enumerate() {
        let dir = lib.join(song_id(i));
        let c = synth::compose(s, &song_id(i), 7919 + i as u64 * 131);
        if !dir.join("song.json").exists() {
            library::write_json(&dir.join("chart.json"), &c.chart)?;
            library::write_json(&dir.join("f0.json"), &synth::f0(&c))?;
            if i == 1 {
                library::write_json(&dir.join("conflicts.json"), &conflicts(&c.chart))?;
            }
            let mut song = base_song(i, s, &c);
            song.cover = Some(asset(
                "cover.jpg".into(),
                "image/jpeg",
                synth::cover(s, &dir.join("cover.jpg"), 31 + i as u64)?,
            ));
            library::write_json(&dir.join("song.json"), &song)?;
        }
        if let Some(s) = library::read_json::<Song>(&dir.join("song.json"))? {
            all.push((s, c.chart));
        }
    }
    db.write_sync(|c| {
        for (s, _) in &all {
            library::upsert(c, s)?;
        }
        if setup || profiles::owner_exists(c)? {
            return Ok(());
        }
        people(c, &all)
    })?;
    Ok(())
}
fn people(c: &rusqlite::Connection, all: &[(Song, Chart)]) -> crate::error::ApiResult<()> {
    // (name, role, PIN, performance count, average skill, color, range shift, bio)
    #[allow(clippy::type_complexity)]
    let list: [(&str, Role, Option<&str>, u32, f32, &str, f32, &str); 5] = [
        ("主人", Role::Owner, None, 34, 84.0, "#9ccaff", 0.0, "示範帳號：伺服器擁有者"),
        ("小夜", Role::Member, None, 62, 91.0, "#ffc9d6", 0.0, "示範帳號：常唱日文歌"),
        ("阿哲", Role::Member, None, 27, 76.0, "#b8e0c8", -12.0, "示範帳號：男聲，低八度"),
        ("Mina", Role::Member, None, 12, 87.0, "#d3c4ff", 0.0, "示範帳號"),
        ("鎖定測試", Role::Member, Some("1234"), 0, 0.0, "#ffd99c", 0.0, "示範帳號：PIN 為 1234"),
    ];
    let mut rng = Rng(20261223);
    let mut ids: Vec<Id> = vec![];
    for (name, role, pin, count, level, color, shift, bio) in list {
        let p = profiles::create(c, name, role, pin.map(profiles::hash_pin).transpose()?)?;
        ids.push(p.id.clone());
        let card = ProfileCard {
            color: color.into(),
            favorite_song: Some(all[rng.below(all.len() as u64) as usize].0.id.clone()),
            ..p.card
        };
        c.execute(
            "UPDATE profiles SET bio=?2,card=?3,created_at=?4 WHERE id=?1",
            rusqlite::params![p.id, bio, serde_json::to_string(&card)?, now_ms() - 100.0 * DAY],
        )?;
        for n in 0..count {
            let (song, chart) =
                &all[(rng.below(all.len() as u64) as usize + n as usize % 3) % all.len()];
            // Sings more often recently, with a streak over the last few days.
            let ago =
                if n + 6 > count { (count - n - 1) as f32 } else { rng.unit().powf(1.6) * 82.0 };
            let sung_at = now_ms() - ago as f64 * DAY - rng.unit() as f64 * 3_600_000.0 * 3.0;
            let skill = level + (82.0 - ago) * 0.04;
            let mut perf = crate::events::performance(
                song,
                Part::A,
                Some(score(chart, skill, shift, &mut rng)),
            );
            perf.profile_id = Some(p.id.clone());
            perf.sung_at = sung_at;
            if n % 7 == 3 && ids.len() > 1 {
                perf.partners = vec![ids[0].clone()];
            }
            performances::record(c, perf, song)?;
            c.execute("UPDATE songs SET play_count=play_count+1,last_played_at=MAX(COALESCE(last_played_at,0),?2) WHERE id=?1", rusqlite::params![song.id, sung_at])?;
        }
        let badge: Option<String> = rusqlite::OptionalExtension::optional(c.query_row("SELECT badge_id FROM badges WHERE profile_id=?1 AND badge_id IN ('score_95','score_90','songs_10') ORDER BY badge_id DESC LIMIT 1", [&p.id], |r| r.get(0)))?;
        if let Some(b) = badge {
            c.execute("UPDATE profiles SET title=?2,card=json_set(card,'$.badges',json_array(?2)) WHERE id=?1", [&p.id, &b])?;
        }
        for s in 0..3 {
            c.execute(
                "INSERT OR IGNORE INTO favorites(profile_id,song_id,created_at) VALUES(?1,?2,?3)",
                rusqlite::params![
                    p.id,
                    all[(rng.below(12) as usize + s) % all.len()].0.id,
                    now_ms() - s as f64 * DAY
                ],
            )?;
        }
    }
    Ok(())
}
/// Generates a plausible fictional score according to skill level.
pub fn score(ch: &Chart, skill: f32, shift: f32, rng: &mut Rng) -> ScoreResult {
    let g = |rng: &mut Rng, base: f32, sd: f32| (base + rng.normal() * sd).clamp(20.0, 99.6);
    let lines: Vec<LineScore> = ch
        .lines
        .iter()
        .map(|l| {
            let s = g(rng, skill + 1.0, 7.0);
            let cents = rng.normal() * (100.0 - s) * 1.2;
            let timing = rng.normal() * (100.0 - s) * 1.5;
            let tip = if s >= 90.0 {
                Tip::Accurate
            } else {
                match rng.below(6) {
                    0 if cents < 0.0 => Tip::Flat,
                    0 | 1 => Tip::Sharp,
                    2 => Tip::LateStart,
                    3 => Tip::DroppedTail,
                    4 => Tip::Unstable,
                    _ => Tip::SlowSlide,
                }
            };
            LineScore {
                line_id: l.id.clone(),
                score: s,
                judge: Judge::from_score(s),
                cents_offset: cents,
                timing_ms: timing,
                tip,
            }
        })
        .collect();
    let breakdown = ScoreBreakdown {
        pitch: g(rng, skill + 1.0, 4.0),
        stability: g(rng, skill - 2.0, 5.0),
        expression: g(rng, skill - 4.0, 6.0),
        rhythm: g(rng, skill + 2.0, 4.0),
        long_tone: g(rng, skill - 1.0, 5.0),
        technique: g(rng, skill - 12.0, 9.0),
    };
    let techniques: Vec<TechniqueHit> = ch
        .notes
        .iter()
        .filter(|n| n.end_ms - n.start_ms > 700 && rng.unit() * 100.0 < skill)
        .map(|n| TechniqueHit {
            kind: [Technique::Vibrato, Technique::Hold, Technique::Scoop]
                [(n.start_ms % 3) as usize],
            start_ms: n.start_ms,
            end_ms: n.end_ms,
        })
        .collect();
    let bonus = (techniques.len() as f32 * 0.25).min(5.0);
    let total = (breakdown.weighted() + bonus).min(100.0);
    let mut combo = (0u32, 0u32);
    for l in &lines {
        combo.0 = if l.judge == Judge::Miss { 0 } else { combo.0 + 1 };
        combo.1 = combo.1.max(combo.0);
    }
    let end = ch.notes.last().map_or(0, |n| n.end_ms) as usize / 20 + 1;
    let mut trace = vec![0u16; end];
    for n in &ch.notes {
        let off = rng.normal() * (100.0 - skill) * 1.3;
        for (i, x) in
            trace.iter_mut().enumerate().take(n.end_ms as usize / 20).skip(n.start_ms as usize / 20)
        {
            let t = (i * 20) as f32 / 1000.0;
            *x = ((n.midi + shift) * 100.0 + off + (t * 34.0).sin() * 18.0).max(0.0) as u16;
        }
    }
    ScoreResult {
        total,
        rank: Rank::from_total(total),
        bonus,
        breakdown,
        lines,
        techniques,
        max_combo: combo.1,
        coverage: 1.0,
        difficulty: Difficulty::Normal,
        trace_hop_ms: 20.0,
        trace,
    }
}

/// Synthesizes the audio tracks and background videos. The first start takes about a minute, and
/// each song can be sung as soon as it is done.
pub async fn render_media(app: AppState) {
    let ffmpeg = tokio::process::Command::new("ffmpeg")
        .arg("-version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success());
    let lib = app.library();
    for pass in 0..2 {
        for (i, s) in songs::SONGS.iter().enumerate() {
            if app.shutdown.is_cancelled() {
                return;
            }
            let dir = lib.join(song_id(i));
            let Ok(Some(mut song)) = library::read_json::<Song>(&dir.join("song.json")) else {
                continue;
            };
            if pass == 0 && !song.readiness.playable {
                let d = dir.clone();
                let made = tokio::task::spawn_blocking(move || {
                    let c = synth::compose(&songs::SONGS[i], &song_id(i), 7919 + i as u64 * 131);
                    synth::render(&c, &d)
                })
                .await;
                match made {
                    Ok(Ok(files)) => {
                        for (k, name, bytes) in files {
                            song.stems.insert(k.into(), asset(name, "audio/flac", bytes));
                        }
                        song.readiness.stems = true;
                        song.readiness.playable = true;
                    }
                    Ok(Err(e)) => {
                        tracing::error!("demo audio {}: {e:#}", song.id);
                        continue;
                    }
                    Err(e) => {
                        tracing::error!("demo audio: {e}");
                        continue;
                    }
                }
            } else if pass == 1 && ffmpeg && song.video.is_none() && i % 2 == 0 {
                match synth::video(s, &dir, song.duration_ms as f64 / 1000.0).await {
                    Ok(b) => {
                        song.video = Some(asset("video.mp4".into(), "video/mp4", b));
                        song.readiness.video = true;
                    }
                    Err(e) => {
                        tracing::warn!("demo video: {e:#}");
                        continue;
                    }
                }
            } else {
                continue;
            }
            if library::write_json(&dir.join("song.json"), &song).is_ok()
                && let Ok(Some(s)) = library::reindex(&app.db, &lib, &song.id).await
            {
                app.song_changed(&s);
            }
        }
        if pass == 0 {
            fill_queue(&app).await;
            // A song that cannot be identified, for viewing the fill-in-information screen.
            let r: ImportRequest = serde_json::from_value(serde_json::json!({"source": {"type": "url", "url": "https://www.youtube.com/watch?v=unknown"}})).unwrap_or_else(|e| unreachable!("{e}"));
            if let Err(e) = app.services.imports.submit(r, None).await {
                tracing::warn!("demo import: {e}");
            }
        }
    }
    tracing::info!("示範資料已就緒");
}
/// Puts a few songs into the queue. Only done when the queue is empty, and nothing starts
/// automatically.
async fn fill_queue(app: &AppState) {
    let room = app.rooms.local().clone();
    if app.settings().party.autoplay && !room.lock().room.queue.is_empty()
        || room.lock().room.current.is_some()
    {
        return;
    }
    let Ok(people) = app.db.read(profiles::list).await else { return };
    let mut items = vec![];
    for (n, i) in [2usize, 4, 9, 6].into_iter().enumerate() {
        let id = song_id(i);
        let Ok(song) = app.db.read(move |c| library::need(c, &id)).await else { continue };
        let who = people.get(n % people.len().max(1)).cloned();
        items.push(QueueItem {
            job_id: None,
            keep: false,
            scoring: true,
            id: new_id(),
            singers: vec![SingerSlot {
                part: Part::A,
                profile: who.clone(),
                mic_id: None,
                member_id: None,
            }],
            requested_by: who,
            song,
            key: 0,
            rate: 1.0,
            relay: None,
            record: false,
            unrecorded: vec![],
            reactions: true,
            added_at: now_ms(),
        });
    }
    let mut g = room.lock();
    if g.room.queue.is_empty() {
        g.room.queue = items;
        g.changed();
    }
}
