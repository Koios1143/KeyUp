//! Badge definitions. Each one computes a 0-1 progress from the history, is awarded at 1 and is
//! never taken back.
use crate::{
    error::ApiResult,
    performances::{History, history, local_day, streaks, vocal_range},
    util::now_ms,
};
use kara_core::*;
use rusqlite::{Connection, params};
use std::collections::{HashMap, HashSet};

struct Summary {
    songs: f32,
    unique: f32,
    hours: f32,
    best: f32,
    streak: f32,
    day_max: f32,
    repeat: f32,
    improve: f32,
    langs: f32,
    duets: f32,
    imports: f32,
    octaves: f32,
    h: Vec<History>,
}
impl Summary {
    /// The highest value of a single song; unscored ones are not counted.
    fn top(&self, f: impl Fn(&History) -> f32) -> f32 {
        self.h.iter().map(f).fold(0.0, f32::max)
    }
    fn part(&self, f: fn(&ScoreBreakdown) -> f32) -> f32 {
        self.top(|x| x.facts.breakdown.as_ref().map_or(0.0, f))
    }
}
struct Def {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    progress: fn(&Summary) -> f32,
}
macro_rules! defs { ($($id:literal $name:literal $desc:literal $f:expr;)*) => { &[$(Def { id: $id, name: $name, description: $desc, progress: $f }),*] } }

const DEFS: &[Def] = defs! {
    "first_song" "First song" "Finish your first song" |s| s.songs;
    "songs_10" "10 songs" "Sing 10 songs" |s| s.songs / 10.0;
    "songs_50" "50 songs" "Sing 50 songs" |s| s.songs / 50.0;
    "songs_200" "200 songs" "Sing 200 songs" |s| s.songs / 200.0;
    "songs_1000" "1000 songs" "Sing 1000 songs" |s| s.songs / 1000.0;
    "unique_25" "25 different songs" "Sing 25 different songs" |s| s.unique / 25.0;
    "unique_100" "100 different songs" "Sing 100 different songs" |s| s.unique / 100.0;
    "hours_10" "10 hours" "Sing for 10 hours" |s| s.hours / 10.0;
    "hours_50" "50 hours" "Sing for 50 hours" |s| s.hours / 50.0;
    "score_90" "90 points" "Score 90 in any song" |s| s.best / 90.0;
    "score_95" "95 points" "Score 95 in any song" |s| s.best / 95.0;
    "score_98" "Top rank" "Get SSS+ in any song" |s| s.best / 98.0;
    "pitch_95" "Pitch 95" "Reach 95 in pitch" |s| s.part(|b| b.pitch) / 95.0;
    "stability_95" "Stability 95" "Reach 95 in stability" |s| s.part(|b| b.stability) / 95.0;
    "expression_90" "Expression 90" "Reach 90 in expression" |s| s.part(|b| b.expression) / 90.0;
    "rhythm_95" "Rhythm 95" "Reach 95 in rhythm" |s| s.part(|b| b.rhythm) / 95.0;
    "all_85" "85 in everything" "Reach 85 in all six scoring areas of one song" |s| s.part(|b| [b.pitch, b.stability, b.expression, b.rhythm, b.long_tone, b.technique].into_iter().fold(100.0, f32::min)) / 85.0;
    "no_miss" "No misses" "Finish a song without a MISS" |s| s.top(|x| if x.facts.all_good { 1.0 } else { 0.0 });
    "combo_50" "50 in a row" "Sing 50 lines in a row without a MISS" |s| s.top(|x| x.facts.combo as f32) / 50.0;
    "vibrato_20" "20 vibratos" "Sing 20 vibratos in one song" |s| s.top(|x| x.facts.vibrato as f32) / 20.0;
    "hard_85" "85 on Hard" "Score 85 on Hard" |s| s.top(|x| if x.facts.hard { x.total.unwrap_or(0.0) as f32 } else { 0.0 }) / 85.0;
    "level_8" "Difficult song" "Score 80 in a song of difficulty 8 or more" |s| s.top(|x| if x.facts.song_difficulty >= 8.0 { x.total.unwrap_or(0.0) as f32 } else { 0.0 }) / 80.0;
    "languages_3" "Three languages" "Sing in three languages" |s| s.langs / 3.0;
    "languages_5" "Five languages" "Sing in five languages" |s| s.langs / 5.0;
    "range_24" "Two octaves" "Cover a range of two octaves" |s| s.octaves / 2.0;
    "duet_1" "First duet" "Sing a song with somebody else" |s| s.duets;
    "duet_20" "20 duets" "Sing 20 songs with others" |s| s.duets / 20.0;
    "streak_7" "7 days in a row" "Sing 7 days in a row" |s| s.streak / 7.0;
    "streak_30" "30 days in a row" "Sing 30 days in a row" |s| s.streak / 30.0;
    "day_20" "20 songs in a day" "Sing 20 songs in one day" |s| s.day_max / 20.0;
    "repeat_10" "Practice" "Sing the same song 10 times" |s| s.repeat / 10.0;
    "improve_10" "10 points better" "Beat your first score of a song by 10 points" |s| s.improve / 10.0;
    "import_10" "10 imports" "Add 10 songs to the library" |s| s.imports / 10.0;
};

fn summary(c: &Connection, id: &str) -> ApiResult<Summary> {
    let h = history(c, id)?;
    let mut days: HashMap<_, u32> = HashMap::new();
    let mut songs: HashMap<&str, (u32, Option<f64>, f64)> = HashMap::new();
    let mut langs = HashSet::new();
    for x in &h {
        *days.entry(local_day(x.at)).or_default() += 1;
        if !matches!(x.facts.lang, Lang::Unknown | Lang::Other) {
            langs.insert(x.facts.lang);
        }
        let e = songs.entry(&x.song).or_default();
        e.0 += 1;
        if let Some(t) = x.total {
            let first = *e.1.get_or_insert(t);
            e.2 = e.2.max(t - first);
        }
    }
    let imports: u32 = c.query_row(
        "SELECT COUNT(*) FROM songs WHERE added_by=?1 AND temporary=0 AND confirmed=1",
        [id],
        |r| r.get(0),
    )?;
    Ok(Summary {
        songs: h.len() as f32,
        unique: songs.len() as f32,
        hours: (h.iter().map(|x| x.sung_ms).sum::<f64>() / 3_600_000.0) as f32,
        best: h.iter().filter_map(|x| x.total).fold(0.0, f64::max) as f32,
        streak: streaks(&days.keys().copied().collect(), local_day(now_ms())).1 as f32,
        day_max: days.values().copied().max().unwrap_or(0) as f32,
        repeat: songs.values().map(|x| x.0).max().unwrap_or(0) as f32,
        improve: songs.values().map(|x| x.2).fold(0.0, f64::max) as f32,
        langs: langs.len() as f32,
        duets: h.iter().filter(|x| x.facts.partners > 0).count() as f32,
        imports: imports as f32,
        octaves: vocal_range(c, id)?.map_or(0.0, |r| (r.high - r.low) / 12.0),
        h,
    })
}
fn earned(c: &Connection, id: &str) -> ApiResult<HashMap<String, f64>> {
    let mut s = c.prepare_cached("SELECT badge_id,earned_at FROM badges WHERE profile_id=?1")?;
    Ok(s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
}
/// Checks and awards new badges, returning those newly earned this time.
pub fn award(c: &Connection, id: &str) -> ApiResult<Vec<Id>> {
    let have = earned(c, id)?;
    if have.len() == DEFS.len() {
        return Ok(vec![]);
    }
    let s = summary(c, id)?;
    let mut new = vec![];
    for d in DEFS.iter().filter(|d| !have.contains_key(d.id) && (d.progress)(&s) >= 1.0) {
        c.execute(
            "INSERT OR IGNORE INTO badges(profile_id,badge_id,earned_at) VALUES(?1,?2,?3)",
            params![id, d.id, now_ms()],
        )?;
        new.push(d.id.to_string());
    }
    Ok(new)
}
pub fn list(c: &Connection, id: &str) -> ApiResult<Vec<Badge>> {
    let have = earned(c, id)?;
    let s = summary(c, id)?;
    Ok(DEFS
        .iter()
        .map(|d| {
            let at = have.get(d.id).copied();
            Badge {
                id: d.id.into(),
                name: d.name.into(),
                description: d.description.into(),
                earned_at: at,
                progress: if at.is_some() { 1.0 } else { (d.progress)(&s).clamp(0.0, 0.999) },
            }
        })
        .collect())
}
pub fn known(badge: &str) -> bool {
    DEFS.iter().any(|d| d.id == badge)
}
pub fn has(c: &Connection, profile: &str, badge: &str) -> ApiResult<bool> {
    Ok(earned(c, profile)?.contains_key(badge))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids_are_unique() {
        assert_eq!(DEFS.iter().map(|d| d.id).collect::<HashSet<_>>().len(), DEFS.len());
        assert!(DEFS.len() >= 25);
    }
}
