//! 誰會被錄音。主機要開啟錄音，這首歌的錄音開關要開著，而且本人沒有退出；共用麥克風時，有一個人退出就都不錄。
//! 沒有登入的人沒有成績可以放錄音，所以不錄。
use crate::{
    error::ApiResult,
    services::{NativeRecording, RecordPlan},
    state::App,
    util::new_id,
};
use kara_core::*;
use rusqlite::OptionalExtension;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub struct Consent {
    /** 要錄的麥克風，`None` 是全部 */
    pub mics: Option<Vec<Id>>,
    /** 錄音掛在誰的成績上 */
    pub people: HashSet<Id>,
}
impl Consent {
    /// `agreed` 是同意的人。沒有人能錄時是 `None`。
    pub fn of(singers: &[SingerSlot], agreed: &HashSet<Id>, is_local: bool) -> Option<Self> {
        let id = |s: &SingerSlot| {
            s.profile.as_ref().map(|p| p.id.clone()).filter(|i| agreed.contains(i))
        };
        let people = |f: &dyn Fn(&SingerSlot) -> bool| {
            singers.iter().filter(|s| f(s)).filter_map(id).collect::<HashSet<_>>()
        };
        let some = |c: Self| (!c.people.is_empty()).then_some(c);
        // 線上房間每個人用自己的裝置收音。
        if !is_local {
            return some(Self { mics: None, people: people(&|_| true) });
        }
        // 沒有指定麥克風的人可能和別人共用一支。
        if singers.iter().any(|s| s.mic_id.is_none() && id(s).is_none()) {
            return None;
        }
        if singers.iter().all(|s| s.mic_id.is_none()) {
            return some(Self { mics: None, people: people(&|_| true) });
        }
        let refused: HashSet<&Id> =
            singers.iter().filter(|s| id(s).is_none()).filter_map(|s| s.mic_id.as_ref()).collect();
        let mics: HashSet<&Id> = singers
            .iter()
            .filter_map(|s| s.mic_id.as_ref())
            .filter(|m| !refused.contains(m))
            .collect();
        let people = people(&|s| s.mic_id.as_ref().is_some_and(|m| mics.contains(m)));
        let mut mics: Vec<Id> = mics.into_iter().cloned().collect();
        mics.sort();
        some(Self { mics: Some(mics), people })
    }
}

/// 一份寫好的錄音檔，與它屬於誰。
pub struct Take {
    /** 錄音資料夾內的檔名 */
    pub file: String,
    pub people: HashSet<Id>,
    pub meta: VoiceMeta,
}
/// 有聲音的時間少於這個就當作沒有唱。
const MIN_HEARD_MS: f64 = 1000.0;

/// 這首歌目前的錄音。
#[derive(Default)]
pub struct Recording {
    now: Option<Consent>,
    /** 每支麥克風的檔案裡可能有誰的聲音 */
    voices: HashMap<Id, HashSet<Id>>,
}
impl Recording {
    /// 歌手、麥克風或錄音開關可能改變時呼叫，不必等一首歌重新開始：錄音依歌曲時間排好，中途開始也對得上。
    pub fn update(&mut self, app: &App, item: &QueueItem) {
        let new = app.consent(item, true);
        if new == self.now {
            return;
        }
        let dir = app.cfg.data_dir.join("recordings");
        app.services.audio.set_recording(new.as_ref().map(|c| RecordPlan {
            dir,
            name: new_id(),
            mics: c.mics.clone(),
        }));
        let on =
            |m: &Id| new.as_ref().is_some_and(|c| c.mics.as_ref().is_none_or(|l| l.contains(m)));
        self.voices.retain(|m, _| on(m));
        for s in &item.singers {
            if let (Some(m), Some(p)) = (s.mic_id.as_ref().filter(|m| on(m)), &s.profile) {
                self.voices.entry(m.clone()).or_default().insert(p.id.clone());
            }
        }
        self.now = new;
    }
    /// 換歌：先前的錄音由音訊引擎丟掉。
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    /// 唱完了。檔案裡有現在不想被錄的人時，那一份不留。
    pub async fn finish(
        &mut self,
        app: &App,
        item: Option<&QueueItem>,
        r: Option<NativeRecording>,
        mics: &[MicConfig],
    ) -> Vec<Take> {
        let (_, voices) = (self.now.take(), std::mem::take(&mut self.voices));
        let Some(r) = r else { return vec![] };
        let now = item.and_then(|i| app.consent(i, true));
        // 沒有指定麥克風時分不出是誰的，用聲音最多的那一份。
        let best = r.voices.iter().map(|v| v.heard_ms).fold(0.0, f64::max);
        let mut out = vec![];
        for v in r.voices {
            let people: HashSet<Id> = match (&now, item) {
                (Some(Consent { mics: None, people }), _) if v.heard_ms >= best => people.clone(),
                (Some(Consent { mics: Some(_), people }), Some(i)) => i
                    .singers
                    .iter()
                    .filter(|s| s.mic_id.as_ref() == Some(&v.mic_id))
                    .filter_map(|s| Some(s.profile.as_ref()?.id.clone()))
                    .filter(|p| people.contains(p))
                    .collect(),
                _ => HashSet::new(),
            };
            let refused = voices
                .get(&v.mic_id)
                .zip(item)
                .is_some_and(|(l, i)| l.iter().any(|p| i.unrecorded.contains(p)));
            match v.path.file_name() {
                Some(f) if !people.is_empty() && !refused && v.heard_ms >= MIN_HEARD_MS => out
                    .push(Take {
                        file: f.to_string_lossy().into_owned(),
                        people,
                        meta: VoiceMeta {
                            rate: r.rate,
                            keys: r.keys.clone(),
                            fx: mics.iter().find(|m| m.id == v.mic_id).map(|m| m.fx.clone()),
                        },
                    }),
                _ => {
                    let _ = tokio::fs::remove_file(v.path).await;
                }
            }
        }
        out
    }
}

impl App {
    /// 這些人裡面，誰在演唱設定開著「儲存錄音」。讀不到時視為沒有。
    pub async fn agreed(&self, ids: impl IntoIterator<Item = Id>) -> HashSet<Id> {
        let ids: HashSet<Id> = ids.into_iter().collect();
        if ids.is_empty() {
            return ids;
        }
        let r: ApiResult<_> = self.db.read(move |c| {
            let mut s = c.prepare_cached("SELECT COALESCE(json_extract(singer,'$.save_recordings'),0) FROM profiles WHERE id=?1")?;
            let mut out = HashSet::new();
            for i in ids { if s.query_row([&i], |r| r.get::<_, bool>(0)).optional()?.unwrap_or(false) { out.insert(i); } }
            Ok(out)
        }).await;
        r.unwrap_or_else(|e| {
            tracing::error!("recording preferences: {e}");
            HashSet::new()
        })
    }
    /// 這些人裡面，誰不在資料庫裡。讀不到時視為全部，所以都不錄。
    pub async fn unknown(&self, ids: impl IntoIterator<Item = Id>) -> HashSet<Id> {
        let ids: HashSet<Id> = ids.into_iter().collect();
        if ids.is_empty() {
            return ids;
        }
        let all = ids.clone();
        let r: ApiResult<_> = self
            .db
            .read(move |c| {
                let mut s = c.prepare_cached("SELECT 1 FROM profiles WHERE id=?1")?;
                let mut out = HashSet::new();
                for i in ids {
                    if !s.exists([&i])? {
                        out.insert(i);
                    }
                }
                Ok(out)
            })
            .await;
        r.unwrap_or_else(|e| {
            tracing::error!("recording accounts: {e}");
            all
        })
    }
    pub fn consent(&self, item: &QueueItem, is_local: bool) -> Option<Consent> {
        if !self.settings().features.recording {
            return None;
        }
        let people: HashSet<Id> =
            item.recorded().filter_map(|s| Some(s.profile.as_ref()?.id.clone())).collect();
        Consent::of(&item.singers, &people, is_local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn slot(who: Option<&str>, mic: Option<&str>) -> SingerSlot {
        let p = who.map(|w| Profile {
            id: w.into(),
            name: w.into(),
            role: Role::Member,
            avatar: None,
            banner: None,
            bio: String::new(),
            title: None,
            card: crate::profiles::default_card(w),
            has_pin: false,
            pending: false,
            queue_limit: None,
            level: 1,
            created_at: 0.0,
            last_seen_at: None,
        });
        SingerSlot { part: Part::A, profile: p, mic_id: mic.map(Into::into), member_id: None }
    }
    type Who<'a> = (Option<&'a str>, Option<&'a str>);
    fn of(v: &[Who], agreed: &[&str]) -> Option<(Option<Vec<String>>, Vec<String>)> {
        let singers: Vec<_> = v.iter().map(|(w, m)| slot(*w, *m)).collect();
        Consent::of(&singers, &agreed.iter().map(|s| s.to_string()).collect(), true).map(|c| {
            let mut p: Vec<_> = c.people.into_iter().collect();
            p.sort();
            (c.mics, p)
        })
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
        assert_eq!(
            of(&[a, (Some("b"), Some("m1"))], &["a", "b"]),
            Some((Some(v(&["m1"])), v(&["a", "b"])))
        );
        // 沒有登入的人
        assert_eq!(of(&[a, (None, Some("m1"))], &["a"]), None);
        assert_eq!(of(&[a, (None, Some("m2"))], &["a"]), Some((Some(v(&["m1"])), v(&["a"]))));
        assert_eq!(of(&[(None, None)], &["a"]), None);
        // 沒有指定麥克風：聲音可能進任何一支
        assert_eq!(of(&[a, (Some("b"), None)], &["a"]), None);
        assert_eq!(
            of(&[(Some("a"), None), (Some("b"), None)], &["a", "b"]),
            Some((None, v(&["a", "b"])))
        );
        assert_eq!(of(&[], &["a"]), None);
    }
    #[test]
    fn online_singers_have_their_own_device() {
        let singers = [slot(Some("a"), None), slot(Some("b"), None), slot(None, None)];
        assert_eq!(
            Consent::of(&singers, &["a".to_string()].into(), false).unwrap().people,
            HashSet::from(["a".to_string()])
        );
    }
}
