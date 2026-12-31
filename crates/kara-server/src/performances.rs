//! Score records, experience points, statistics and leaderboards.
use crate::{
    badges,
    error::{ApiResult, AppError},
    library::Page,
    util::{clean_text, now_ms},
};
use chrono::{Datelike, Local, NaiveDate, TimeZone};
use kara_core::*;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::{HashMap, HashSet};

/// Below this ratio, a performance does not count toward play counts, leaderboards or personal
/// bests.
pub const MIN_COVERAGE: f64 = 0.3;

/// The summary that statistics and badges need, to avoid parsing the full score every time.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Facts {
    pub breakdown: Option<ScoreBreakdown>,
    pub lines: u32,
    pub all_good: bool,
    pub combo: u32,
    pub vibrato: u32,
    pub hard: bool,
    pub lang: Lang,
    pub song_difficulty: f32,
    pub partners: u32,
    pub artist: String,
}

/// The server does not trust derived fields sent by the client: clamp the ranges and recompute the
/// rank.
pub fn sanitize_score(s: &mut ScoreResult) -> ApiResult<()> {
    if s.lines.len() > 5000 || s.techniques.len() > 20_000 || s.trace.len() > 400_000 {
        return Err(AppError::invalid("score is too large"));
    }
    let c = |v: &mut f32, hi: f32| *v = if v.is_finite() { v.clamp(0.0, hi) } else { 0.0 };
    c(&mut s.total, 100.0);
    c(&mut s.bonus, 5.0);
    c(&mut s.coverage, 1.0);
    let b = &mut s.breakdown;
    for v in [
        &mut b.pitch,
        &mut b.stability,
        &mut b.expression,
        &mut b.rhythm,
        &mut b.long_tone,
        &mut b.technique,
    ] {
        c(v, 100.0);
    }
    for l in &mut s.lines {
        c(&mut l.score, 100.0);
        l.judge = Judge::from_score(l.score);
    }
    s.rank = Rank::from_total(s.total);
    s.max_combo = s.max_combo.min(s.lines.len() as u32);
    if !(1.0..=1000.0).contains(&s.trace_hop_ms) {
        s.trace_hop_ms = 20.0;
    }
    Ok(())
}

fn histogram(trace: &[u16]) -> Vec<u32> {
    let mut h = vec![0u32; 128];
    for &c in trace.iter().filter(|c| **c > 0) {
        h[((c as usize + 50) / 100).min(127)] += 1;
    }
    h
}
fn range_of(h: &[u32]) -> Option<VocalRange> {
    let total: u64 = h.iter().map(|x| *x as u64).sum();
    // Less than about 20 seconds of voiced data is not enough to estimate from.
    if total < 1000 {
        return None;
    }
    let q = |p: f64| {
        let want = (total as f64 * p).ceil().max(1.0) as u64;
        let mut n = 0;
        h.iter()
            .position(|x| {
                n += *x as u64;
                n >= want
            })
            .unwrap_or(127) as f32
    };
    Some(VocalRange { low: q(0.01), high: q(0.99), p10: q(0.10), p90: q(0.90) })
}
fn pack16(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
/// Compute the `pitch_hist` field from a packed trace.
pub fn pitch_counts(trace: &[u8]) -> Vec<u8> {
    histogram(&unpack16(trace)).iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn unpack16(b: &[u8]) -> Vec<u16> {
    b.chunks_exact(2).map(|x| u16::from_le_bytes([x[0], x[1]])).collect()
}

/// Returns (level, earned within this level, needed for this level). Each level needs 50 more than
/// the previous one.
pub fn level_of(xp: f64) -> (u32, f64, f64) {
    let (mut level, mut left) = (1u32, xp.max(0.0));
    loop {
        let need = 100.0 + 50.0 * (level - 1) as f64;
        if left < need || level >= 999 {
            return (level, left, need);
        }
        left -= need;
        level += 1;
    }
}
fn xp_for(p: &Performance, sung_ms: f64, first_time: bool) -> f64 {
    let coverage = p.score.as_ref().map_or(1.0, |s| s.coverage as f64);
    if coverage < MIN_COVERAGE {
        return 0.0;
    }
    let time = (sung_ms / 60_000.0).min(8.0) * 10.0;
    let score = p.score.as_ref().map_or(0.0, |s| s.total as f64 * 0.6);
    (time
        + score * coverage
        + if first_time { 20.0 } else { 0.0 }
        + if p.partners.is_empty() { 0.0 } else { 10.0 })
    .round()
}

pub struct Recorded {
    pub performance: Performance,
    pub badges: Vec<Id>,
}

/// Write a score. Resending the same id counts only once (a client resending after a dropped
/// connection is not scored twice).
pub fn record(c: &Connection, mut p: Performance, song: &Song) -> ApiResult<Recorded> {
    if !crate::util::is_id(&p.id) {
        return Err(AppError::invalid("bad performance id"));
    }
    if let Some(old) = get(c, &p.id)? {
        if old.profile_id != p.profile_id {
            return Err(AppError::conflict("performance id already used"));
        }
        return Ok(Recorded { performance: old, badges: vec![] });
    }
    if let Some(s) = &mut p.score {
        sanitize_score(s)?;
    }
    if song.temporary {
        return Err(AppError::conflict("one-time songs are not recorded"));
    }
    if song.mode == ImportMode::Simple {
        p.score = None;
    }
    p.song_id = song.id.clone();
    p.song_title = clean_text(&song.title, 300);
    p.song_artist = clean_text(&song.artist, 300);
    p.key = p.key.clamp(-12, 12);
    p.rate = if p.rate.is_finite() { p.rate.clamp(0.25, 2.0) } else { 1.0 };
    (p.recording, p.voice) = (None, None);
    p.partners.truncate(16);
    let coverage = p.score.as_ref().map_or(1.0, |s| s.coverage as f64);
    let total = p.score.as_ref().map(|s| s.total as f64);
    let sung_ms = song.duration_ms as f64 * coverage / p.rate as f64;
    let (mut before, mut first) = (None::<f64>, true);
    if let Some(id) = &p.profile_id {
        before = c.query_row("SELECT MAX(total) FROM performances WHERE profile_id=?1 AND song_id=?2 AND coverage>=?3", params![id, song.id, MIN_COVERAGE], |r| r.get(0))?;
        first = !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM performances WHERE profile_id=?1 AND song_id=?2)",
            params![id, song.id],
            |r| r.get::<_, bool>(0),
        )?;
    }
    p.personal_best = p.profile_id.is_some()
        && coverage >= MIN_COVERAGE
        && total.is_some_and(|t| before.is_none_or(|b| t > b));
    let facts = Facts {
        breakdown: p.score.as_ref().map(|s| s.breakdown.clone()),
        lines: p.score.as_ref().map_or(0, |s| s.lines.len() as u32),
        all_good: p.score.as_ref().is_some_and(|s| {
            s.lines.len() >= 8
                && s.coverage >= 0.9
                && s.lines.iter().all(|l| l.judge != Judge::Miss)
        }),
        combo: p.score.as_ref().map_or(0, |s| s.max_combo),
        vibrato: p.score.as_ref().map_or(0, |s| {
            s.techniques.iter().filter(|t| t.kind == Technique::Vibrato).count() as u32
        }),
        hard: p.score.as_ref().is_some_and(|s| s.difficulty == Difficulty::Hard),
        lang: song.lang,
        song_difficulty: song.difficulty.unwrap_or(0.0),
        partners: p.partners.len() as u32,
        artist: p.song_artist.clone(),
    };
    let trace = p.score.as_mut().map(|s| std::mem::take(&mut s.trace)).unwrap_or_default();
    let xp = if p.profile_id.is_some() { xp_for(&p, sung_ms, first) } else { 0.0 };
    c.execute("INSERT INTO performances(id,song_id,profile_id,json,total,coverage,sung_ms,xp,room_id,sung_at,facts,trace,pitch_hist,take) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
        params![p.id, p.song_id, p.profile_id, serde_json::to_string(&p)?, total, coverage, sung_ms, xp, p.room_id, p.sung_at, serde_json::to_string(&facts)?,
            (!trace.is_empty()).then(|| pack16(&trace)), (!trace.is_empty()).then(|| histogram(&trace).iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()), p.take])?;
    crate::library::mark_sung(c, &song.id, p.sung_at)?;
    if let Some(s) = &mut p.score {
        s.trace = trace;
    }
    let mut earned = vec![];
    if let Some(id) = &p.profile_id {
        let total_xp: f64 = c.query_row(
            "UPDATE profiles SET xp=xp+?2 WHERE id=?1 RETURNING xp",
            params![id, xp],
            |r| r.get(0),
        )?;
        c.execute("UPDATE profiles SET level=?2 WHERE id=?1", params![id, level_of(total_xp).0])?;
        crate::profiles::touch_local_guest(c, id)?;
        earned = badges::award(c, id)?;
    }
    Ok(Recorded { performance: p, badges: earned })
}

/// Attach a file in the recordings folder to a score.
pub fn set_recording(
    c: &Connection,
    id: &str,
    file: &str,
    meta: Option<&VoiceMeta>,
) -> ApiResult<()> {
    c.execute(
        "UPDATE performances SET recording=?2,voice=?3 WHERE id=?1",
        params![id, file, meta.map(serde_json::to_string).transpose()?],
    )?;
    Ok(())
}
/// All scores from the same performance, ordered by part, without pitch traces.
pub fn of_take(c: &Connection, take: &str) -> ApiResult<Vec<Performance>> {
    let mut s = c.prepare_cached(&format!("SELECT {COLS} FROM performances WHERE take=?1"))?;
    let mut v = s.query_map([take], row)?.collect::<Result<Vec<_>, _>>()?;
    v.sort_by_key(|p| p.part);
    Ok(v)
}
/// Remove a recording and return the file name to delete. People who shared a microphone share one
/// file: it contains this person's voice too, so it is removed for all of them; scores do not
/// change.
pub fn forget_recording(c: &Connection, id: &str) -> ApiResult<Option<String>> {
    let Some(f) = c
        .query_row("SELECT recording FROM performances WHERE id=?1", [id], |r| {
            r.get::<_, Option<String>>(0)
        })
        .optional()?
        .flatten()
    else {
        return Ok(None);
    };
    c.execute("UPDATE performances SET recording=NULL,voice=NULL WHERE recording=?1", [&f])?;
    Ok(Some(f))
}
pub fn recording_url(id: &str) -> String {
    format!("/api/v1/performances/{id}/recording")
}
const COLS: &str = "json,profile_id,recording,id,voice";
fn row(r: &Row) -> rusqlite::Result<Performance> {
    let mut p: Performance = serde_json::from_str(&r.get::<_, String>(0)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    p.profile_id = r.get(1)?;
    let id: String = r.get(3)?;
    p.recording = r.get::<_, Option<String>>(2)?.map(|_| recording_url(&id));
    p.voice = r.get::<_, Option<String>>(4)?.and_then(|v| serde_json::from_str(&v).ok());
    Ok(p)
}
/// Includes the full pitch trace.
pub fn get(c: &Connection, id: &str) -> ApiResult<Option<Performance>> {
    let Some(mut p) = c
        .query_row(&format!("SELECT {COLS} FROM performances WHERE id=?1"), [id], row)
        .optional()?
    else {
        return Ok(None);
    };
    if let Some(s) = &mut p.score
        && let Some(b) = c.query_row("SELECT trace FROM performances WHERE id=?1", [id], |r| {
            r.get::<_, Option<Vec<u8>>>(0)
        })?
    {
        s.trace = unpack16(&b);
    }
    Ok(Some(p))
}
/// The list omits pitch traces; fetch a single entry when one is needed.
pub fn of_profile(
    c: &Connection,
    id: &str,
    limit: u32,
    offset: u32,
) -> ApiResult<Page<Performance>> {
    let total =
        c.query_row("SELECT COUNT(*) FROM performances WHERE profile_id=?1", [id], |r| r.get(0))?;
    let mut s = c.prepare_cached(&format!("SELECT {COLS} FROM performances WHERE profile_id=?1 ORDER BY sung_at DESC LIMIT ?2 OFFSET ?3"))?;
    let items = s.query_map(params![id, limit, offset], row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(Page::new(items, offset, total))
}
/// Each person's best since `since`. Lists only members with public scores, plus the person asking.
pub fn leaderboard(
    c: &Connection,
    song: &str,
    me: Option<&str>,
    since: f64,
) -> ApiResult<Vec<Performance>> {
    let mut s = c.prepare_cached(&format!("SELECT {COLS} FROM (
        SELECT p.*, ROW_NUMBER() OVER (PARTITION BY p.profile_id ORDER BY p.total DESC, p.sung_at) AS n FROM performances p JOIN profiles f ON f.id=p.profile_id
        WHERE p.song_id=?1 AND p.sung_at>=?4 AND p.total IS NOT NULL AND p.coverage>=?2 AND (f.id=?3 OR (f.role!='guest' AND COALESCE(json_extract(f.singer,'$.public_scores'),1)))
    ) WHERE n=1 ORDER BY total DESC, sung_at LIMIT 100"))?;
    Ok(s.query_map(params![song, MIN_COVERAGE, me, since], row)?.collect::<Result<_, _>>()?)
}

pub struct History {
    pub song: Id,
    pub total: Option<f64>,
    pub sung_ms: f64,
    pub at: f64,
    pub facts: Facts,
}
/// Oldest first, only those sung past a certain ratio.
pub fn history(c: &Connection, id: &str) -> ApiResult<Vec<History>> {
    let mut s = c.prepare_cached("SELECT song_id,total,sung_ms,sung_at,facts FROM performances WHERE profile_id=?1 AND coverage>=?2 ORDER BY sung_at")?;
    Ok(s.query_map(params![id, MIN_COVERAGE], |r| {
        Ok(History {
            song: r.get(0)?,
            total: r.get(1)?,
            sung_ms: r.get(2)?,
            at: r.get(3)?,
            facts: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
        })
    })?
    .collect::<Result<_, _>>()?)
}
pub fn vocal_range(c: &Connection, id: &str) -> ApiResult<Option<VocalRange>> {
    let mut s = c.prepare_cached("SELECT pitch_hist FROM performances WHERE profile_id=?1 AND pitch_hist IS NOT NULL ORDER BY sung_at DESC LIMIT 50")?;
    let mut sum = vec![0u32; 128];
    for b in s.query_map([id], |r| r.get::<_, Vec<u8>>(0))? {
        for (i, x) in b?.chunks_exact(4).take(128).enumerate() {
            sum[i] = sum[i].saturating_add(u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
        }
    }
    Ok(range_of(&sum))
}
pub fn local_day(ms: f64) -> NaiveDate {
    Local.timestamp_millis_opt(ms as i64).single().map(|d| d.date_naive()).unwrap_or_default()
}
/// The streak of consecutive days up to today (or yesterday), and the longest ever.
pub fn streaks(days: &HashSet<NaiveDate>, today: NaiveDate) -> (u32, u32) {
    let run = |mut d: NaiveDate| {
        let mut n = 0;
        while days.contains(&d) {
            n += 1;
            match d.pred_opt() {
                Some(p) => d = p,
                None => break,
            }
        }
        n
    };
    let now = run(today).max(today.pred_opt().map_or(0, run));
    (now, days.iter().map(|d| run(*d)).max().unwrap_or(0))
}
pub fn stats(c: &Connection, id: &str) -> ApiResult<ProfileStats> {
    let xp: f64 = c
        .query_row("SELECT xp FROM profiles WHERE id=?1", [id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| AppError::not_found("profile"))?;
    let h = history(c, id)?;
    let scores: Vec<f64> = h.iter().filter_map(|x| x.total).collect();
    let recent: Vec<&ScoreBreakdown> =
        h.iter().rev().filter_map(|x| x.facts.breakdown.as_ref()).take(100).collect();
    let mean = |f: fn(&ScoreBreakdown) -> f32| {
        recent.iter().map(|b| f(b)).sum::<f32>() / recent.len() as f32
    };
    let mut artists: HashMap<&str, u32> = HashMap::new();
    for x in h.iter().filter(|x| !x.facts.artist.is_empty()) {
        *artists.entry(&x.facts.artist).or_default() += 1;
    }
    let mut top: Vec<NamedCount> =
        artists.into_iter().map(|(n, count)| NamedCount { name: n.into(), count }).collect();
    top.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    top.truncate(5);
    let today = local_day(now_ms());
    let monday = |d: NaiveDate| d - chrono::Days::new(d.weekday().num_days_from_monday() as u64);
    let mut weekly = vec![0u32; 12];
    for x in &h {
        let w = (monday(today) - monday(local_day(x.at))).num_weeks();
        if (0..12).contains(&w) {
            weekly[11 - w as usize] += 1;
        }
    }
    let (_, into, need) = level_of(xp);
    Ok(ProfileStats {
        songs_sung: h.len() as u32,
        unique_songs: h.iter().map(|x| &x.song).collect::<HashSet<_>>().len() as u32,
        sing_time_ms: h.iter().map(|x| x.sung_ms).sum(),
        average_score: (!scores.is_empty())
            .then(|| (scores.iter().sum::<f64>() / scores.len() as f64) as f32),
        best_score: scores.iter().copied().reduce(f64::max).map(|x| x as f32),
        xp: into,
        xp_next_level: need,
        streak_days: streaks(&h.iter().map(|x| local_day(x.at)).collect(), today).0,
        range: vocal_range(c, id)?,
        averages: (!recent.is_empty()).then(|| ScoreBreakdown {
            pitch: mean(|b| b.pitch),
            stability: mean(|b| b.stability),
            expression: mean(|b| b.expression),
            rhythm: mean(|b| b.rhythm),
            long_tone: mean(|b| b.long_tone),
            technique: mean(|b| b.technique),
        }),
        top_artists: top,
        weekly,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn levels_grow() {
        assert_eq!(level_of(0.0), (1, 0.0, 100.0));
        assert_eq!(level_of(100.0), (2, 0.0, 150.0));
        assert_eq!(level_of(260.0), (3, 10.0, 200.0));
    }
    #[test]
    fn streak_counts_yesterday() {
        let d = |n| NaiveDate::from_ymd_opt(2026, 3, n).unwrap();
        assert_eq!(streaks(&[d(1), d(2), d(3), d(10)].into(), d(4)), (3, 3));
        assert_eq!(streaks(&[d(1), d(2), d(3), d(10)].into(), d(10)), (1, 3));
        assert_eq!(streaks(&[d(1)].into(), d(10)), (0, 1));
    }
    #[test]
    fn range_needs_enough_data() {
        assert!(range_of(&histogram(&[6000; 100])).is_none());
        let mut t = vec![6000u16; 900];
        t.extend([7200u16; 900]);
        let r = range_of(&histogram(&t)).unwrap();
        assert_eq!((r.low, r.high), (60.0, 72.0));
    }
}
