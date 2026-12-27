//! Who gets recorded. The host must have recording on, the song's recording switch must be on, and
//! the singer must not have opted out; with a shared microphone, one person opting out means nobody
//! is recorded.
//! People who are not signed in have no score to attach a recording to, so they are not recorded.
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
    /** The microphones to record; `None` means all */
    pub mics: Option<Vec<Id>>,
    /** Whose scores the recording is attached to */
    pub people: HashSet<Id>,
}
impl Consent {
    /// `agreed` is those who consented. `None` when nobody can be recorded.
    pub fn of(singers: &[SingerSlot], agreed: &HashSet<Id>, is_local: bool) -> Option<Self> {
        let id = |s: &SingerSlot| {
            s.profile.as_ref().map(|p| p.id.clone()).filter(|i| agreed.contains(i))
        };
        let people = |f: &dyn Fn(&SingerSlot) -> bool| {
            singers.iter().filter(|s| f(s)).filter_map(id).collect::<HashSet<_>>()
        };
        let some = |c: Self| (!c.people.is_empty()).then_some(c);
        // In an online room, everyone captures audio on their own device.
        if !is_local {
            return some(Self { mics: None, people: people(&|_| true) });
        }
        // A person with no assigned microphone may be sharing one with someone else.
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

/// A finished recording file and who it belongs to.
pub struct Take {
    /** File name inside the recordings folder */
    pub file: String,
    pub people: HashSet<Id>,
    pub meta: VoiceMeta,
}
/// Less voiced time than this counts as not having sung.
const MIN_HEARD_MS: f64 = 1000.0;

/// The current recording of this song.
#[derive(Default)]
pub struct Recording {
    now: Option<Consent>,
    /** Whose voices each microphone's file may contain */
    voices: HashMap<Id, HashSet<Id>>,
}
impl Recording {
    /// Call when the singers, microphones or recording switch may have changed, without waiting for
    /// a song to restart: recordings are laid out by song time, so starting midway still lines up.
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
    /// Song change: the audio engine discards the previous recording.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    /// The song has ended. A file containing someone who no longer wants to be recorded is not
    /// kept.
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
        // With no assigned microphone there is no telling whose it is, so use the one with the most
        // audio.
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
    /// Among these people, who has "Save recordings" turned on in their singing settings.
    /// Unreadable counts as no.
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
    /// Among these people, who is not in the database. Unreadable counts as all of them, so nobody
    /// is recorded.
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
        // Sharing one
        assert_eq!(of(&[a, (Some("b"), Some("m1"))], &["a"]), None);
        assert_eq!(
            of(&[a, (Some("b"), Some("m1"))], &["a", "b"]),
            Some((Some(v(&["m1"])), v(&["a", "b"])))
        );
        // Someone not signed in
        assert_eq!(of(&[a, (None, Some("m1"))], &["a"]), None);
        assert_eq!(of(&[a, (None, Some("m2"))], &["a"]), Some((Some(v(&["m1"])), v(&["a"]))));
        assert_eq!(of(&[(None, None)], &["a"]), None);
        // No assigned microphone: the voice could go into any of them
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
