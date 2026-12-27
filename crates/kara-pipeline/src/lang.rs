//! Which language a song is sung in. A wrong answer sends the whole song to the wrong recogniser,
//! so signals that are written down come first and the detection model, which is large, only
//! settles what they leave open.

use kara_core::Lang::{self, En, Ja, Ko, Nan, Unknown, Yue, Zh};
use kara_lyrics::text::{Class, class};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LangBy {
    User,
    /// Lyrics that were found by name.
    Lyrics,
    Title,
    /// A model that listened to the recording.
    Model,
    /// The speech recogniser, which was not told a language.
    Recognizer,
    /// Nothing says it, but it is the only language in the settings.
    Settings,
    /// Nothing new; the song had this language already.
    Before,
}

/// The decision, with what each signal said.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SongLanguage {
    pub lang: Lang,
    pub by: LangBy,
    /// False if the user should be asked.
    pub certain: bool,
    #[serde(default)]
    pub lyrics: Option<Lang>,
    #[serde(default)]
    pub title: Option<Lang>,
    #[serde(default)]
    pub model: Option<Lang>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Signals {
    pub user: Option<Lang>,
    /// Language of the lyrics, and whether title, artist and length say that they belong to this
    /// recording.
    pub lyrics: Option<(Lang, bool)>,
    /// From the script of the title, see [`script`].
    pub title: Option<Lang>,
    /// Which Chinese language title, artist or tags mention, see [`chinese_hint`].
    pub hint: Option<Lang>,
}

fn chinese(l: Lang) -> bool {
    matches!(l, Zh | Yue | Nan)
}
/// Kana and hangul are proof; no other script is.
fn proof(l: Lang) -> bool {
    matches!(l, Ja | Ko)
}

impl Signals {
    fn is(&self, lang: Lang, by: LangBy, certain: bool) -> SongLanguage {
        SongLanguage {
            lang,
            by,
            certain,
            lyrics: self.lyrics.map(|l| l.0),
            title: self.title,
            model: None,
        }
    }

    /// The answer if no model is needed for it.
    pub fn decide(&self) -> Option<SongLanguage> {
        if let Some(l) = self.user {
            return Some(self.is(l, LangBy::User, true));
        }
        match (self.lyrics, self.title) {
            (Some((l, true)), t) if proof(l) || l == En => {
                t.is_none_or(|t| t == l).then(|| self.is(l, LangBy::Lyrics, true))
            }
            // The same characters are sung in Mandarin, Cantonese and Hokkien.
            (Some((l, true)), None) if chinese(l) => {
                self.hint.filter(|h| l == Zh || l == *h).map(|h| self.is(h, LangBy::Lyrics, true))
            }
            (Some((l, _)), Some(t)) if l != t && l != Unknown => None,
            (_, Some(t)) => Some(self.is(t, LangBy::Title, true)),
            _ => None,
        }
    }

    /// A decision by the title alone, after the detection model has listened as well.
    pub fn confirm(&self, title: SongLanguage, (heard, sure): (Lang, f32)) -> SongLanguage {
        let same = heard == title.lang;
        let model = (heard != Unknown && sure >= 0.6).then_some(heard);
        if same || model.is_none() {
            return SongLanguage { model, ..title };
        }
        // What is sung counts more than what is written, but someone should look at it.
        let heard_it = sure >= 0.85;
        SongLanguage {
            lang: if heard_it { heard } else { title.lang },
            by: if heard_it { LangBy::Model } else { LangBy::Title },
            certain: false,
            model,
            ..title
        }
    }

    /// The answer when the model was needed. `heard` is its result; `reliable` is false if a speech
    /// recogniser had to stand in for the detection model. A language that is not among the
    /// `chosen` ones takes more to believe.
    pub fn settle(
        &self,
        heard: Option<(Lang, f32)>,
        reliable: bool,
        chosen: &[Lang],
    ) -> Option<SongLanguage> {
        let usual = |l| chosen.is_empty() || chosen.contains(&l);
        // The Chinese languages are hard to tell apart, above all for a recogniser.
        let near = |l| {
            if chinese(l) && !usual(l) && !reliable {
                chosen.iter().copied().find(|c| chinese(*c)).unwrap_or(l)
            } else {
                l
            }
        };
        let heard = heard
            .map(|(l, c)| (near(l), c))
            .filter(|(l, c)| *l != Unknown && *c >= if usual(*l) { 0.6 } else { 0.85 })
            .map(|h| h.0);
        let mut d = self.weigh(heard, reliable).or_else(|| match chosen {
            [one] => Some(self.is(*one, LangBy::Settings, false)),
            _ => None,
        })?;
        d.model = heard;
        Some(d)
    }
    fn weigh(&self, heard: Option<Lang>, reliable: bool) -> Option<SongLanguage> {
        let lyrics = self.lyrics.filter(|l| l.0 != Unknown);
        // Kana or hangul in the title outweigh lyrics that may be another song's.
        let lyrics_first = lyrics
            .filter(|(l, strong)| *strong || !self.title.is_some_and(|t| proof(t) && t != *l));
        let text = lyrics_first
            .map(|(l, _)| (if chinese(l) { self.hint.unwrap_or(l) } else { l }, LangBy::Lyrics))
            .or(self.title.map(|t| (t, LangBy::Title)));
        let written = |certain| text.map(|(l, by)| self.is(l, by, certain));
        let Some(m) = heard else { return written(false) };
        let strong = lyrics.is_some_and(|l| l.1);
        if strong && lyrics.is_some_and(|l| chinese(l.0)) && self.title.is_none() {
            return if chinese(m) {
                Some(self.is(m, LangBy::Model, reliable))
            } else {
                written(false)
            };
        }
        if strong || self.title.is_some() {
            // The signals disagree: the model breaks the tie, but it does not add a third opinion.
            let backed = lyrics.is_some_and(|l| l.0 == m) || self.title == Some(m);
            return if reliable && backed {
                Some(self.is(m, LangBy::Model, true))
            } else {
                written(false)
            };
        }
        let against = lyrics.is_some_and(|l| proof(l.0) && l.0 != m);
        // Recognisers took Japanese and Korean songs for English in our tests.
        if against && !reliable {
            return written(false);
        }
        Some(self.is(m, LangBy::Model, reliable && !against))
    }
}

/// The language that the words themselves prove, if it is not the one the recogniser was told. It
/// writes kana for Japanese even when it expects Chinese.
pub(crate) fn heard_as(text: &str, told: Lang) -> Option<Lang> {
    let n = |k: Class| text.chars().filter(|c| class(*c) == k && *c != 'ー').count();
    let (kana, hangul, han, latin) =
        (n(Class::Kana), n(Class::Hangul), n(Class::Han), n(Class::Letter));
    // Letters of a word for each sign.
    let all = kana + hangul + han + latin / 4;
    let lang = if kana >= 24 && kana * 5 >= all {
        Ja
    } else if hangul >= 24 && hangul * 5 >= all {
        Ko
    } else if latin >= 120
        && (kana + hangul + han) * 10 <= latin / 4
        && (chinese(told) || proof(told))
    {
        En
    } else {
        return None;
    };
    // A Korean or Japanese song may have a verse in the other language.
    (lang != told
        && !(proof(told)
            && proof(lang)
            && if told == Ja { kana * 3 >= hangul } else { hangul * 3 >= kana }))
    .then_some(lang)
}

/// Japanese or Korean, if the text is written in their own script.
pub(crate) fn script(text: &str) -> Option<Lang> {
    let has = |k: Class| text.chars().any(|c| class(c) == k && !matches!(c, 'の' | 'ー'));
    match (has(Class::Kana), has(Class::Hangul)) {
        (true, false) => Some(Ja),
        (false, true) => Some(Ko),
        _ => None,
    }
}

/// Uploaders often note which Chinese language it is. `None` if nothing or more than one is
/// mentioned.
pub(crate) fn chinese_hint<'a>(texts: impl IntoIterator<Item = &'a str>) -> Option<Lang> {
    const WORDS: [(Lang, &[&str]); 3] = [
        (
            Yue,
            &[
                "粵語",
                "粤语",
                "粵拼",
                "粤拼",
                "廣東歌",
                "广东歌",
                "廣東話",
                "广东话",
                "cantonese",
                "cantopop",
            ],
        ),
        (Nan, &["台語", "臺語", "台语", "閩南", "闽南", "hokkien", "taiwanese hokkien"]),
        (Zh, &["國語", "国语", "華語", "华语", "普通話", "普通话", "mandarin", "mandopop"]),
    ];
    let all = texts.into_iter().map(str::to_lowercase).collect::<Vec<_>>().join("\n");
    let mut found = WORDS.iter().filter(|(_, w)| w.iter().any(|w| all.contains(w))).map(|w| w.0);
    found.next().filter(|_| found.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(lyrics: Option<(Lang, bool)>, title: Option<Lang>, hint: Option<Lang>) -> Signals {
        Signals { user: None, lyrics, title, hint }
    }
    fn short(d: Option<SongLanguage>) -> Option<(Lang, LangBy, bool)> {
        d.map(|d| (d.lang, d.by, d.certain))
    }

    #[test]
    fn agreeing_signals_need_no_model() {
        use LangBy::*;
        for (x, want) in [
            (
                Signals { user: Some(Ko), ..s(Some((Ja, true)), Some(Ja), None) },
                Some((Ko, User, true)),
            ),
            (s(Some((Ja, true)), None, None), Some((Ja, Lyrics, true))),
            (s(Some((Ja, true)), Some(Ja), None), Some((Ja, Lyrics, true))),
            (s(Some((En, true)), None, None), Some((En, Lyrics, true))),
            (s(None, Some(Ko), None), Some((Ko, Title, true))),
            (s(Some((Zh, true)), None, Some(Yue)), Some((Yue, Lyrics, true))),
            // Open: disagreement, characters alone, lyrics that may belong to another song,
            // nothing.
            (s(Some((Ja, true)), Some(Ko), None), None),
            (s(Some((Zh, true)), Some(Ja), Some(Zh)), None),
            (s(Some((Zh, true)), None, None), None),
            (s(Some((Yue, true)), None, Some(Nan)), None),
            (s(Some((Ja, false)), None, None), None),
            (s(Some((En, false)), Some(Ja), None), None),
            (s(None, None, Some(Yue)), None),
        ] {
            assert_eq!(short(x.decide()), want, "{x:?}")
        }
    }

    #[test]
    fn the_model_settles_the_rest() {
        use LangBy::*;
        let is = |x: Signals, m: Option<(Lang, f32)>, reliable| short(x.settle(m, reliable, &[]));
        let (ja, zh) = (s(Some((Ja, false)), None, None), s(Some((Zh, true)), None, None));
        assert_eq!(is(s(None, None, None), Some((En, 0.9)), true), Some((En, Model, true)));
        assert_eq!(is(s(None, None, None), Some((En, 0.5)), true), None);
        assert_eq!(is(zh, Some((Yue, 0.9)), true), Some((Yue, Model, true)));
        assert_eq!(is(zh, Some((En, 0.9)), true), Some((Zh, Lyrics, false)));
        let split = s(Some((Ja, true)), Some(Ko), None);
        assert_eq!(is(split, Some((Ko, 0.9)), true), Some((Ko, Model, true)));
        assert_eq!(is(split, Some((En, 0.9)), true), Some((Ja, Lyrics, false)));
        // Lyrics that may belong to something else do not beat the kana of the title.
        let doubt = s(Some((Zh, false)), Some(Ja), None);
        assert_eq!(
            (is(doubt, None, true), is(doubt, Some((Ja, 0.9)), true)),
            (Some((Ja, Title, false)), Some((Ja, Model, true)))
        );
        // A recogniser never beats kana or hangul, and is never sure.
        assert_eq!(is(ja, Some((En, 1.0)), false), Some((Ja, Lyrics, false)));
        assert_eq!(is(split, Some((Ko, 1.0)), false), Some((Ja, Lyrics, false)));
        assert_eq!(is(s(None, None, None), Some((En, 1.0)), false), Some((En, Model, false)));
        assert_eq!(is(zh, Some((Yue, 1.0)), false), Some((Yue, Model, false)));
        assert_eq!(is(ja, Some((En, 1.0)), true), Some((En, Model, false)));
        // Languages that nobody chose.
        let none = s(None, None, None);
        // The only choice is a good guess, but no more.
        let guess = |s: &Signals, m| s.settle(m, true, &[En]).map(|d| (d.lang, d.by, d.certain));
        assert_eq!(
            [guess(&none, None), guess(&none, Some((Ja, 0.7)))],
            [Some((En, LangBy::Settings, false)); 2]
        );
        assert_eq!(guess(&none, Some((Ja, 0.9))), Some((Ja, LangBy::Model, true)));
        assert_eq!(
            guess(&Signals { title: Some(Ko), ..none }, None),
            Some((Ko, LangBy::Title, false))
        );
        let of = |m, reliable, chosen: &[Lang]| {
            none.settle(Some(m), reliable, chosen).map(|d| (d.lang, d.certain))
        };
        assert_eq!(
            (of((Ko, 0.7), true, &[Zh, Ja]), of((Ko, 0.7), true, &[Ko])),
            (None, Some((Ko, true)))
        );
        assert_eq!(
            (of((Ko, 0.9), true, &[Zh, Ja]), of((Yue, 0.9), true, &[Zh])),
            (Some((Ko, true)), Some((Yue, true)))
        );
        assert_eq!(
            (of((Yue, 0.7), false, &[En, Zh]), of((Zh, 0.9), false, &[Yue])),
            (Some((Zh, false)), Some((Yue, false)))
        );
    }

    #[test]
    fn what_was_heard_corrects_the_language() {
        let (ja, zh, en, ko) = (
            "そらをみあげてあるいていく道の先".repeat(4),
            "天上的星星在說話".repeat(10),
            "walking down the road again ".repeat(8),
            "하늘을 보며 걸어가".repeat(5),
        );
        assert_eq!(
            [(&ja, Zh), (&ko, Zh), (&en, Zh), (&en, Ja), (&ja, En)].map(|(t, l)| heard_as(t, l)),
            [Some(Ja), Some(Ko), Some(En), Some(En), Some(Ja)]
        );
        assert_eq!(
            [(&ja, Ja), (&zh, Zh), (&zh, Yue), (&en, En), (&ko, Ko)].map(|(t, l)| heard_as(t, l)),
            [None; 5]
        );
        // A verse of rap, a few foreign words, almost nothing.
        assert_eq!(
            [
                (format!("{zh}{en}"), Zh),
                (format!("{ja}{en}"), Ja),
                (format!("{zh}{}", "のは".repeat(6)), Zh),
                ("yeah yeah".into(), Zh),
                (format!("{ja}{ko}"), Ko)
            ]
            .map(|(t, l)| heard_as(&t, l)),
            [None; 5]
        );
    }

    #[test]
    fn scripts_and_hints() {
        assert_eq!(
            ["ロキ", "あの夏", "모든 날", "愛の夢", "晴天", "Hello", "うた 노래"].map(script),
            [Some(Ja), Some(Ja), Some(Ko), None, None, None, None]
        );
        assert_eq!(chinese_hint(["富士山下", "粵語 拼音"]), Some(Yue));
        assert_eq!(chinese_hint(["家後", "台語"]), Some(Nan));
        assert_eq!((chinese_hint(["國語/粵語"]), chinese_hint(["x"])), (None, None));
    }
}
