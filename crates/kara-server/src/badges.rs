//! 徽章定義。每一項由歷史紀錄算出 0–1 的進度，到 1 就授予且不會收回。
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
    /// 單首歌的最高值，沒有評分的不計。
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
    "first_song" "首次演唱" "完成第一首歌" |s| s.songs;
    "songs_10" "累計 10 首" "累計演唱 10 首歌" |s| s.songs / 10.0;
    "songs_50" "累計 50 首" "累計演唱 50 首歌" |s| s.songs / 50.0;
    "songs_200" "累計 200 首" "累計演唱 200 首歌" |s| s.songs / 200.0;
    "songs_1000" "累計 1000 首" "累計演唱 1000 首歌" |s| s.songs / 1000.0;
    "unique_25" "曲目 25" "演唱過 25 首不同的歌" |s| s.unique / 25.0;
    "unique_100" "曲目 100" "演唱過 100 首不同的歌" |s| s.unique / 100.0;
    "hours_10" "演唱 10 小時" "累計演唱時間達 10 小時" |s| s.hours / 10.0;
    "hours_50" "演唱 50 小時" "累計演唱時間達 50 小時" |s| s.hours / 50.0;
    "score_90" "90 分" "任一首歌得分達 90" |s| s.best / 90.0;
    "score_95" "95 分" "任一首歌得分達 95" |s| s.best / 95.0;
    "score_98" "最高評級" "任一首歌取得 SSS+ 評級" |s| s.best / 98.0;
    "pitch_95" "音準 95" "單曲音準達 95" |s| s.part(|b| b.pitch) / 95.0;
    "stability_95" "穩定度 95" "單曲穩定度達 95" |s| s.part(|b| b.stability) / 95.0;
    "expression_90" "抑揚 90" "單曲抑揚達 90" |s| s.part(|b| b.expression) / 90.0;
    "rhythm_95" "節奏 95" "單曲節奏達 95" |s| s.part(|b| b.rhythm) / 95.0;
    "all_85" "六項 85" "同一首歌的六個評分項目都達 85" |s| s.part(|b| [b.pitch, b.stability, b.expression, b.rhythm, b.long_tone, b.technique].into_iter().fold(100.0, f32::min)) / 85.0;
    "no_miss" "全句完成" "完整唱完一首歌且沒有任何 MISS" |s| s.top(|x| if x.facts.all_good { 1.0 } else { 0.0 });
    "combo_50" "連續 50 句" "單曲連續 50 句沒有 MISS" |s| s.top(|x| x.facts.combo as f32) / 50.0;
    "vibrato_20" "抖音 20 次" "單曲偵測到 20 次抖音" |s| s.top(|x| x.facts.vibrato as f32) / 20.0;
    "hard_85" "困難評分 85" "以困難評分標準取得 85 分" |s| s.top(|x| if x.facts.hard { x.total.unwrap_or(0.0) as f32 } else { 0.0 }) / 85.0;
    "level_8" "高難度歌曲" "在難度 8 以上的歌取得 80 分" |s| s.top(|x| if x.facts.song_difficulty >= 8.0 { x.total.unwrap_or(0.0) as f32 } else { 0.0 }) / 80.0;
    "languages_3" "三種語言" "演唱過三種語言的歌" |s| s.langs / 3.0;
    "languages_5" "五種語言" "演唱過五種語言的歌" |s| s.langs / 5.0;
    "range_24" "兩個八度" "演唱音域達兩個八度" |s| s.octaves / 2.0;
    "duet_1" "首次合唱" "與其他人合唱一首歌" |s| s.duets;
    "duet_20" "合唱 20 首" "累計與其他人合唱 20 首歌" |s| s.duets / 20.0;
    "streak_7" "連續 7 天" "連續 7 天都有演唱" |s| s.streak / 7.0;
    "streak_30" "連續 30 天" "連續 30 天都有演唱" |s| s.streak / 30.0;
    "day_20" "單日 20 首" "同一天演唱 20 首歌" |s| s.day_max / 20.0;
    "repeat_10" "反覆練習" "同一首歌演唱 10 次" |s| s.repeat / 10.0;
    "improve_10" "進步 10 分" "同一首歌的得分比第一次高 10 分" |s| s.improve / 10.0;
    "import_10" "匯入 10 首" "匯入 10 首歌到曲庫" |s| s.imports / 10.0;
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
/// 檢查並授予新徽章，回傳這次新得到的。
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
