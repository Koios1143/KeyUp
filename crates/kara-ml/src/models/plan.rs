//! Which models a tier needs for the chosen singing languages. Shown to the user before anything is
//! downloaded.

use super::{EngineKind, Manifest, ModelSpec, lang_task};
use kara_core::{Lang, ModelSettings, ModelTier};
use std::collections::BTreeMap;

/// One model of a plan. `languages` is empty if every song needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    pub id: String,
    pub tasks: Vec<String>,
    pub languages: Vec<Lang>,
}

impl Manifest {
    /// Every model once, in the order of use. `s.tier` must already be resolved; `Auto` counts as
    /// `Max`.
    pub fn plan(&self, s: &ModelSettings) -> Vec<Planned> {
        let mut out: Vec<Planned> = vec![];
        let mut add = |m: &ModelSpec, task: &str, lang: Option<Lang>| {
            // Not available for this platform.
            if m.files.is_empty() {
                return;
            }
            let p = match out.iter().position(|p| p.id == m.id) {
                Some(i) => &mut out[i],
                None => {
                    out.push(Planned { id: m.id.clone(), tasks: vec![], languages: vec![] });
                    out.last_mut().expect("just added")
                }
            };
            if !p.tasks.iter().any(|t| t == task) {
                p.tasks.push(task.into())
            }
            if let Some(l) = lang
                && !p.languages.contains(&l)
            {
                p.languages.push(l)
            }
        };
        let of = |task: &str| self.resolve(task, s.tier, &s.overrides);
        // Small enough for the CPU, so every tier has it.
        let titles = |add: &mut dyn FnMut(&ModelSpec, &str, Option<Lang>)| {
            if s.read_titles {
                for t in ["titles", "titles.runtime"] {
                    if let Some(m) = of(t) {
                        add(m, t, None)
                    }
                }
            }
        };
        match s.tier {
            ModelTier::Off => return out,
            // The same files serve all languages.
            ModelTier::Light
                if self
                    .models
                    .iter()
                    .any(|m| m.engine() == EngineKind::Native && !m.files.is_empty()) =>
            {
                let separator = self.native_separator(&s.overrides).map(|m| &m.id);
                for m in self.models.iter().filter(|m| {
                    m.engine() == EngineKind::Native
                        && (Some(&m.id) == separator
                            || !m.tasks.iter().any(|t| {
                                t == "separation" || (t == "separation.karaoke" && !s.split_backing)
                            }))
                }) {
                    for t in &m.tasks {
                        add(m, t, None)
                    }
                }
                titles(&mut add);
                return out;
            }
            _ => {}
        }
        for t in ["separation", "separation.karaoke"] {
            if (t == "separation" || s.split_backing)
                && let Some(m) = of(t)
            {
                add(m, t, None)
            }
        }
        for &l in &s.languages {
            let t = lang_task("asr", l);
            if let Some(m) = of(&t) {
                add(m, &t, Some(l))
            }
        }
        if let Some(m) = self.lid_model(s) {
            add(m, "lid", None)
        }
        for &l in &s.languages {
            let t = lang_task("align", l);
            for id in self.aligners(&t, s.tier, &s.overrides) {
                if let Some(m) = self.get(&id) {
                    add(m, &t, Some(l))
                }
            }
        }
        for t in ["vad", "f0", "notes", "beats"] {
            if let Some(m) = of(t) {
                add(m, t, None)
            }
        }
        titles(&mut add);
        out
    }
    /// The tier's own model for every task of `plan`, without the user's overrides.
    pub fn defaults_for(&self, plan: &[Planned], s: &ModelSettings) -> BTreeMap<String, String> {
        let own = ModelSettings { overrides: BTreeMap::new(), ..s.clone() };
        let pick = |t: &str| {
            if t == "lid" {
                self.lid_model(&own)
            } else {
                self.resolve(t, own.tier, &own.overrides)
            }
        };
        plan.iter()
            .flat_map(|p| &p.tasks)
            .filter_map(|t| Some((t.clone(), pick(t)?.id.clone())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kara_core::{AppSettings, Scenario};
    fn settings(tier: ModelTier, languages: &[Lang]) -> ModelSettings {
        ModelSettings {
            tier,
            languages: languages.to_vec(),
            ..AppSettings::for_scenario(Scenario::Personal, String::new()).models
        }
    }
    fn ids(tier: ModelTier, l: &[Lang]) -> Vec<String> {
        Manifest::embedded().plan(&settings(tier, l)).into_iter().map(|p| p.id).collect()
    }

    #[test]
    fn only_the_chosen_languages() {
        let usual = ids(ModelTier::Max, &[Lang::Zh, Lang::Ja, Lang::Ko, Lang::En]);
        assert!(
            [
                "bs-roformer-leap-xe",
                "qwen3-asr-1.7b",
                "cohere-transcribe-2",
                "wav2vec2-ja",
                "rmvpe"
            ]
            .iter()
            .all(|m| usual.iter().any(|u| u == m)),
            "{usual:?}"
        );
        assert!(
            !usual.iter().any(|m| m.starts_with("firered-asr") || m == "firered-lid"),
            "{usual:?}"
        );
        assert!(ids(ModelTier::Max, &[Lang::Zh, Lang::Nan]).contains(&"firered-asr2-aed".into()));
        assert!(
            !ids(ModelTier::Max, &[Lang::En]).contains(&"firered-lid".into()),
            "one language needs no detection"
        );
        let zh = ids(ModelTier::Max, &[Lang::Zh]);
        assert!(!zh.iter().any(|m| m == "wav2vec2-ja" || m == "cohere-transcribe-2"), "{zh:?}");
        assert!(zh.iter().all(|m| usual.contains(m)), "adding languages only adds models");
        let m = Manifest::embedded();
        for duet in ["bs-roformer-duet-sucial", "melband-roformer-duet"] {
            assert!(
                !usual.iter().any(|i| i == duet) && m.get(duet).unwrap().is_extra(),
                "an offer, not a need"
            )
        }
        assert!(usual.iter().all(|i| !m.get(i).unwrap().is_extra()));
    }
    #[test]
    fn cantonese_needs_language_detection_but_not_the_other_recogniser() {
        let yue = ids(ModelTier::Max, &[Lang::Zh, Lang::Yue]);
        assert!(
            yue.contains(&"firered-lid".into()) && !yue.contains(&"firered-asr2-aed".into()),
            "{yue:?}"
        );
    }
    #[test]
    fn shared_models_are_listed_once_with_their_languages() {
        let p = Manifest::embedded().plan(&settings(ModelTier::Max, &[Lang::Zh, Lang::Ja]));
        let q: Vec<_> = p.iter().filter(|p| p.id == "qwen3-asr-1.7b").collect();
        assert_eq!((q.len(), &q[0].languages), (1, &vec![Lang::Zh, Lang::Ja]));
        assert!(q[0].tasks.contains(&"asr.zh".into()) && q[0].tasks.contains(&"asr.ja".into()));
        assert!(p.iter().find(|p| p.id == "rmvpe").unwrap().languages.is_empty());
        let d =
            Manifest::embedded().defaults_for(&p, &settings(ModelTier::Max, &[Lang::Zh, Lang::Ja]));
        assert_eq!(
            (d["align.ja"].as_str(), d["lid"].as_str(), d.get("asr.en")),
            ("mms-fa", "qwen3-asr-1.7b", None)
        );
    }
    #[test]
    fn switches_and_other_tiers() {
        assert!(ids(ModelTier::Off, &[Lang::Zh]).is_empty());
        let light = ids(ModelTier::Light, &[Lang::Zh]);
        assert!(
            light.contains(&"htdemucs-ft-vocals-onnx".into())
                && !light.contains(&"melband-roformer-kim-onnx".into()),
            "one model separates: {light:?}"
        );
        let kim = ModelSettings {
            overrides: [("separation".to_string(), "melband-roformer-kim-onnx".to_string())].into(),
            ..settings(ModelTier::Light, &[Lang::Zh])
        };
        let kim: Vec<_> = Manifest::embedded()
            .plan(&kim)
            .into_iter()
            .map(|p| p.id)
            .filter(|i| i.contains("former") || i.contains("demucs"))
            .collect();
        assert_eq!(kim, ["melband-roformer-kim-onnx", "bs-roformer-karaoke-anvuew-cpu"]);
        assert!(light.contains(&"bs-roformer-karaoke-anvuew-cpu".into()));
        let whole = Manifest::embedded().plan(&ModelSettings {
            split_backing: false,
            ..settings(ModelTier::Light, &[Lang::Zh])
        });
        assert!(whole.iter().all(|p| p.id != "bs-roformer-karaoke-anvuew-cpu"));
        assert!(
            light.contains(&"swift-f0-onnx".into())
                && !light.iter().any(|m| m.starts_with("qwen3-")),
            "{light:?}"
        );
        // Titles are read by the same small model everywhere; it runs on the CPU as well.
        assert!(["titles", "titles.runtime"].iter().all(|t| {
            Manifest::embedded()
                .plan(&settings(ModelTier::Light, &[Lang::Zh]))
                .iter()
                .any(|p| p.tasks.iter().any(|x| x == t))
        }));
        assert!(
            !Manifest::embedded()
                .plan(&ModelSettings {
                    read_titles: false,
                    ..settings(ModelTier::Light, &[Lang::Zh])
                })
                .iter()
                .any(|p| p.tasks.iter().any(|t| t.starts_with("titles")))
        );
        let s = ModelSettings {
            split_backing: false,
            read_titles: false,
            ..settings(ModelTier::Standard, &[Lang::Zh])
        };
        let p = Manifest::embedded().plan(&s);
        assert!(
            !p.iter().any(|p| p
                .tasks
                .iter()
                .any(|t| t == "separation.karaoke" || t.starts_with("titles")))
        );
        assert!(
            Manifest::embedded()
                .plan(&ModelSettings {
                    overrides: [("asr.zh".to_string(), "whisper-large-v3".to_string())].into(),
                    ..s
                })
                .iter()
                .any(|p| p.id == "whisper-large-v3")
        );
    }
}
