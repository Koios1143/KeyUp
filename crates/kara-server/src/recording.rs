//! 誰可以被錄音。主機開啟錄音，而且本人也開啟「保存錄音」時才錄；共用麥克風時每個人都要同意。
//! 沒有登入的人沒有這個開關，所以不錄。
use crate::{error::ApiResult, services::RecordPlan, state::App};
use kara_core::*;
use rusqlite::OptionalExtension;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub struct Consent { /** 要錄的麥克風，`None` 是全部 */ pub mics: Option<Vec<Id>>, /** 錄音掛在誰的成績上 */ pub people: HashSet<Id> }
impl Consent {
    /// `agreed` 是同意的人。沒有人能錄時是 `None`。
    pub fn of(singers: &[SingerSlot], agreed: &HashSet<Id>, is_local: bool) -> Option<Self> {
        let id = |s: &SingerSlot| s.profile.as_ref().map(|p| p.id.clone()).filter(|i| agreed.contains(i));
        let people = |f: &dyn Fn(&SingerSlot) -> bool| singers.iter().filter(|s| f(s)).filter_map(id).collect::<HashSet<_>>();
        let some = |c: Self| (!c.people.is_empty()).then_some(c);
        // 線上房間每個人用自己的裝置收音。
        if !is_local { return some(Self { mics: None, people: people(&|_| true) }); }
        // 沒有指定麥克風的人可能和別人共用一支。
        if singers.iter().any(|s| s.mic_id.is_none() && id(s).is_none()) { return None; }
        if singers.iter().all(|s| s.mic_id.is_none()) { return some(Self { mics: None, people: people(&|_| true) }); }
        let refused: HashSet<&Id> = singers.iter().filter(|s| id(s).is_none()).filter_map(|s| s.mic_id.as_ref()).collect();
        let mics: HashSet<&Id> = singers.iter().filter_map(|s| s.mic_id.as_ref()).filter(|m| !refused.contains(m)).collect();
        let people = people(&|s| s.mic_id.as_ref().is_some_and(|m| mics.contains(m)));
        let mut mics: Vec<Id> = mics.into_iter().cloned().collect();
        mics.sort();
        some(Self { mics: Some(mics), people })
    }
}

/// 音訊引擎寫好的錄音檔。
pub struct Take { /** 錄音資料夾內的檔名 */ pub file: String, pub people: HashSet<Id> }

/// 這首歌目前的錄音。
#[derive(Default)]
pub struct Recording { now: Option<Consent>, /** 聲音可能在檔案裡的人 */ voices: HashSet<Id> }
impl Recording {
    /// 開始，或在歌手改變後更新。`start`：還沒有開始唱，可以從頭錄。
    pub async fn update(&mut self, app: &App, item: &QueueItem, start: bool) {
        let new = app.consent(&item.singers, true).await.filter(|_| start || self.now.is_some());
        let dir = app.cfg.data_dir.join("recordings");
        app.services.audio.set_recording(new.as_ref().map(|c| RecordPlan { dir, name: item.id.clone(), mics: c.mics.clone() }));
        match &new { Some(c) if start => self.voices = c.people.clone(), Some(c) => self.voices.extend(c.people.iter().cloned()), None => self.voices.clear() }
        self.now = new;
    }
    /// 唱完了。中途有人關閉「保存錄音」時整份不留。
    pub async fn finish(&mut self, app: &App, file: Option<std::path::PathBuf>) -> Option<Take> {
        let (now, voices) = (self.now.take(), std::mem::take(&mut self.voices));
        let file = file?;
        let (n, name) = (voices.len(), file.file_name().map(|n| n.to_string_lossy().into_owned()));
        if let (Some(c), Some(name)) = (now, name) && app.agreed(voices).await.len() == n { return Some(Take { file: name, people: c.people }); }
        let _ = tokio::fs::remove_file(file).await;
        None
    }
}

impl App {
    /// 這些人裡面，誰可以被錄音。讀不到設定時視為不同意。
    pub async fn agreed(&self, ids: impl IntoIterator<Item = Id>) -> HashSet<Id> {
        let ids: HashSet<Id> = ids.into_iter().collect();
        if ids.is_empty() || !self.settings().features.recording { return HashSet::new(); }
        let r: ApiResult<_> = self.db.read(move |c| {
            let mut s = c.prepare_cached("SELECT COALESCE(json_extract(singer,'$.save_recordings'),0) FROM profiles WHERE id=?1")?;
            let mut out = HashSet::new();
            for i in ids { if s.query_row([&i], |r| r.get::<_, bool>(0)).optional()?.unwrap_or(false) { out.insert(i); } }
            Ok(out)
        }).await;
        r.unwrap_or_else(|e| { tracing::error!("recording preferences: {e}"); HashSet::new() })
    }
    pub async fn consent(&self, singers: &[SingerSlot], is_local: bool) -> Option<Consent> {
        let agreed = self.agreed(singers.iter().filter_map(|s| s.profile.as_ref().map(|p| p.id.clone()))).await;
        Consent::of(singers, &agreed, is_local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn slot(who: Option<&str>, mic: Option<&str>) -> SingerSlot {
        let p = who.map(|w| Profile { id: w.into(), name: w.into(), role: Role::Member, avatar: None, banner: None, bio: String::new(), title: None, card: crate::profiles::default_card(w), has_pin: false, pending: false, queue_limit: None, level: 1, created_at: 0.0, last_seen_at: None });
        SingerSlot { part: Part::A, profile: p, mic_id: mic.map(Into::into), member_id: None }
    }
    type Who<'a> = (Option<&'a str>, Option<&'a str>);
    fn of(v: &[Who], agreed: &[&str]) -> Option<(Option<Vec<String>>, Vec<String>)> {
        let singers: Vec<_> = v.iter().map(|(w, m)| slot(*w, *m)).collect();
        Consent::of(&singers, &agreed.iter().map(|s| s.to_string()).collect(), true).map(|c| { let mut p: Vec<_> = c.people.into_iter().collect(); p.sort(); (c.mics, p) })
    }
    #[test]
    fn everyone_on_a_microphone_must_agree() {
        let (a, b) = ((Some("a"), Some("m1")), (Some("b"), Some("m2")));
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(of(&[a, b], &["a", "b"]), Some((Some(v(&["m1", "m2"])), v(&["a", "b"]))));
        assert_eq!(of(&[a, b], &["a"]), Some((Some(v(&["m1"])), v(&["a"]))));
        assert_eq!(of(&[a, b], &[]), None);
        // 共用一支
        assert_eq!(of(&[a, (Some("b"), Some("m1"))], &["a"]), None);
        assert_eq!(of(&[a, (Some("b"), Some("m1"))], &["a", "b"]), Some((Some(v(&["m1"])), v(&["a", "b"]))));
        // 沒有登入的人
        assert_eq!(of(&[a, (None, Some("m1"))], &["a"]), None);
        assert_eq!(of(&[a, (None, Some("m2"))], &["a"]), Some((Some(v(&["m1"])), v(&["a"]))));
        assert_eq!(of(&[(None, None)], &["a"]), None);
        // 沒有指定麥克風：聲音可能進任何一支
        assert_eq!(of(&[a, (Some("b"), None)], &["a"]), None);
        assert_eq!(of(&[(Some("a"), None), (Some("b"), None)], &["a", "b"]), Some((None, v(&["a", "b"]))));
        assert_eq!(of(&[], &["a"]), None);
    }
    #[test]
    fn online_singers_have_their_own_device() {
        let singers = [slot(Some("a"), None), slot(Some("b"), None), slot(None, None)];
        assert_eq!(Consent::of(&singers, &["a".to_string()].into(), false).unwrap().people, HashSet::from(["a".to_string()]));
    }
}
