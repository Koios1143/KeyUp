//! `workers/ml/models.json` (Python worker) plus `assets/native_models.json` (native engine).

use super::tier_rank;
use crate::{MlError, Result, embedded};
use kara_core::{Lang, ModelSettings, ModelTier};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineKind {
    #[default]
    Worker,
    Native,
    /** A language model and the program that runs it. */
    Llama,
}

/// What to do with a downloaded archive.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Extract {
    #[default]
    No,
    /// Archive member → file name.
    Members(BTreeMap<String, String>),
    /// `"zip"`: everything, without a single top-level folder.
    All(String),
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct FileSpec {
    pub url: String,
    /// Relative to the model folder.
    pub path: String,
    #[serde(default)]
    pub bytes: Option<u64>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub extract: Extract,
    /// Files that must exist after unpacking.
    #[serde(default)]
    pub provides: Vec<String>,
}
impl FileSpec {
    /// Files that remain after installation.
    pub fn outputs(&self) -> Vec<&str> {
        match &self.extract {
            Extract::No => vec![&self.path],
            Extract::Members(m) => m.values().map(String::as_str).collect(),
            Extract::All(_) => self.provides.iter().map(String::as_str).collect(),
        }
    }
    pub fn installed(&self, dir: &Path) -> bool {
        match self.extract {
            Extract::No => std::fs::metadata(dir.join(&self.path))
                .is_ok_and(|m| m.is_file() && self.bytes.is_none_or(|b| b == m.len())),
            _ => {
                let o = self.outputs();
                !o.is_empty() && o.iter().all(|f| dir.join(f).is_file())
            }
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ModelSpec {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tasks: Vec<String>,
    #[serde(default)]
    pub tier: ModelTier,
    /// Models of one family can be loaded together; the worker keeps one family at a time.
    #[serde(default)]
    pub family: String,
    /// Free VRAM needed. 0 runs on the CPU.
    #[serde(default)]
    pub vram_mb: u32,
    /// Measured with the smallest batches, for models that run with less than `vram_mb`. 0 if they
    /// do not.
    #[serde(default)]
    pub vram_min_mb: u32,
    #[serde(default)]
    pub ram_mb: u32,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub commercial_use: bool,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub files: Vec<FileSpec>,
    /// Alternative to `files`: `<os>-<arch>` → files.
    #[serde(default)]
    pub(crate) platforms: BTreeMap<String, Vec<FileSpec>>,
    #[serde(default)]
    pub(crate) engine: Option<EngineKind>,
}
impl ModelSpec {
    pub fn dir(&self, root: &Path) -> PathBuf {
        root.join(&self.id)
    }
    pub fn bytes(&self) -> u64 {
        self.files.iter().filter_map(|f| f.bytes).sum()
    }
    /// Free VRAM it can start with.
    pub fn vram_to_start(&self) -> u32 {
        if self.vram_min_mb > 0 { self.vram_min_mb.min(self.vram_mb) } else { self.vram_mb }
    }
    /// Tells the language and does nothing else.
    pub fn only_lid(&self) -> bool {
        self.tasks.iter().all(|t| t == "lid")
    }
    /// Only of use for a few songs, so nobody is told that it is missing or not needed.
    pub fn is_extra(&self) -> bool {
        !self.tasks.is_empty()
            && self
                .tasks
                .iter()
                .all(|t| matches!(t.as_str(), "separation.voices" | "separation.duet"))
    }
    pub fn engine(&self) -> EngineKind {
        self.engine.unwrap_or_default()
    }
    /// Everything from the file is untrusted once users can edit it: ids and paths must stay inside
    /// the store.
    fn validate(&self) -> Result<()> {
        let bad = |w: &str| {
            Err(MlError::InvalidInput(format!("models.json: {} has an invalid {w}", self.id)))
        };
        if self.id.is_empty()
            || self.id.starts_with('.')
            || !self.id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        {
            return bad("id");
        }
        for f in self.files.iter().chain(self.platforms.values().flatten()) {
            if !safe(&f.path) || !f.outputs().iter().all(|o| safe(o)) {
                return bad("path");
            }
            if !f.url.starts_with("https://") && !f.url.starts_with("http://") {
                return bad("url");
            }
        }
        Ok(())
    }
}
pub(super) fn safe(p: &str) -> bool {
    !p.is_empty()
        && !p.contains('\\')
        && !p.contains(':')
        && Path::new(p).components().all(|c| matches!(c, std::path::Component::Normal(_)))
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub models: Vec<ModelSpec>,
    /// Tier → task → model id. `null` means there is none.
    #[serde(default)]
    pub defaults: BTreeMap<String, BTreeMap<String, Option<String>>>,
    /// Task → further models that make tier `Max` better. The worker uses them once they are
    /// installed.
    #[serde(default)]
    pub second_opinions: BTreeMap<String, Vec<String>>,
    /// Task → models that are better than the default of tier `Max`, but not worth a download of
    /// their own.
    #[serde(default)]
    pub if_installed: BTreeMap<String, Vec<String>>,
}

impl Manifest {
    pub fn parse(json: &str, default_engine: EngineKind) -> Result<Self> {
        let mut m: Self = serde_json::from_str(json)
            .map_err(|e| MlError::InvalidInput(format!("models.json: {e}")))?;
        let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        for s in &mut m.models {
            s.validate()?;
            s.engine.get_or_insert(default_engine);
            if let Some(f) = s.platforms.remove(&platform) {
                s.files = f
            }
        }
        Ok(m)
    }
    /// Compiled-in manifests. An unreadable one is logged and treated as empty.
    pub fn embedded() -> Self {
        let get = |json, kind| {
            Self::parse(json, kind).unwrap_or_else(|e| {
                tracing::error!(error = %e, "embedded manifest is invalid");
                Self::default()
            })
        };
        let mut m = get(embedded::MODELS_JSON, EngineKind::Worker);
        m.merge(get(include_str!("../../assets/native_models.json"), EngineKind::Native));
        m
    }
    /// Entries in `other` win.
    pub fn merge(&mut self, other: Self) {
        for s in other.models {
            match self.models.iter_mut().find(|m| m.id == s.id) {
                Some(m) => *m = s,
                None => self.models.push(s),
            }
        }
        for (tier, tasks) in other.defaults {
            self.defaults.entry(tier).or_default().extend(tasks)
        }
        self.second_opinions.extend(other.second_opinions);
        self.if_installed.extend(other.if_installed);
    }
    pub fn get(&self, id: &str) -> Option<&ModelSpec> {
        self.models.iter().find(|m| m.id == id)
    }

    /// The model for a task such as `asr.zh`: user override, then the tier's default, then the best
    /// listed model.
    pub fn resolve(
        &self,
        task: &str,
        tier: ModelTier,
        overrides: &BTreeMap<String, String>,
    ) -> Option<&ModelSpec> {
        let family = task.split('.').next().unwrap_or(task);
        // "separation.karaoke" is a different job from "separation"; only per-language tasks fall
        // back to their family.
        let keys = if ["asr", "align"].contains(&family) && task != family {
            vec![task, family]
        } else {
            vec![task]
        };
        // Native models are chosen by the native engine itself.
        let usable = |m: &ModelSpec| m.engine() != EngineKind::Native;
        let worker = |id: &String| self.get(id).filter(|m| usable(m));
        for k in &keys {
            match overrides.get(*k) {
                Some(id) if !id.is_empty() => match worker(id) {
                    Some(m) => return Some(m),
                    None => tracing::warn!(task, model = %id, "override names an unknown model"),
                },
                _ => {}
            }
        }
        if let Some(d) = self.defaults.get(tier_key(tier)) {
            for k in &keys {
                match d.get(*k) {
                    Some(Some(id)) => {
                        if let Some(m) = worker(id) {
                            return Some(m);
                        }
                    }
                    Some(None) => return None,
                    None => {}
                }
            }
        }
        let rank = tier_rank(if tier == ModelTier::Auto { ModelTier::Max } else { tier });
        let mut fits: Vec<_> = self
            .models
            .iter()
            .filter(|m| usable(m) && keys.iter().any(|k| m.tasks.iter().any(|t| t == k)))
            .collect();
        // Stable: among equals the first listed wins. Too-heavy models come last instead of never.
        fits.sort_by_key(|m| {
            let r = tier_rank(m.tier);
            if r <= rank { rank - r } else { 10 + r }
        });
        fits.first().copied()
    }
}

impl Manifest {
    /// What the native engine separates with: the model that the settings name, or the first one,
    /// which is the fastest. An override may name a model of the worker, which is not for this
    /// engine.
    pub fn native_separator(&self, overrides: &BTreeMap<String, String>) -> Option<&ModelSpec> {
        let all = || {
            self.models.iter().filter(|m| {
                m.engine() == EngineKind::Native
                    && !m.files.is_empty()
                    && m.tasks.iter().any(|t| t == "separation")
            })
        };
        overrides
            .get("separation")
            .and_then(|id| all().find(|m| &m.id == id))
            .or_else(|| all().next())
    }
    /// Models that align lyrics in the language of `task` (`align.ja`): the one for the tier, then
    /// second opinions for `Max`. Recognition needs them too, for the times of the words.
    pub fn aligners(
        &self,
        task: &str,
        tier: ModelTier,
        overrides: &BTreeMap<String, String>,
    ) -> Vec<String> {
        let mut v: Vec<String> =
            self.resolve(task, tier, overrides).map(|m| m.id.clone()).into_iter().collect();
        if matches!(tier, ModelTier::Max | ModelTier::Auto) {
            for id in self
                .second_opinions
                .get(task)
                .or_else(|| self.second_opinions.get("align.other"))
                .into_iter()
                .flatten()
            {
                if !v.contains(id) && self.get(id).is_some_and(|m| m.engine() == EngineKind::Worker)
                {
                    v.push(id.clone())
                }
            }
        }
        v
    }
    /// The model that tells the language of a song. One made for nothing else is large, so it is
    /// only wanted for telling Cantonese from Mandarin, or if no recogniser for the chosen
    /// languages can tell the language as well. `None` for a single language whose recogniser
    /// cannot: the choice says enough.
    /// `s.tier` must not be `Auto`.
    pub fn lid_model(&self, s: &ModelSettings) -> Option<&ModelSpec> {
        let own = self.resolve("lid", s.tier, &s.overrides)?;
        let chosen = s.overrides.get("lid").is_some_and(|id| *id == own.id);
        if !own.only_lid() || chosen || (s.languages.contains(&Lang::Yue) && s.languages.len() > 1)
        {
            return Some(own);
        }
        s.languages
            .iter()
            .filter_map(|l| self.resolve(&lang_task("asr", *l), s.tier, &s.overrides))
            .find(|m| m.tasks.iter().any(|t| t == "lid"))
            .or((s.languages.len() != 1).then_some(own))
    }
    /// The model for `task` (`asr` or `align`) in one language, installed or not.
    pub fn for_lang(
        &self,
        task: &str,
        lang: Lang,
        s: &ModelSettings,
        ready: &dyn Fn(&str) -> bool,
    ) -> Option<&ModelSpec> {
        let key = lang_task(task, lang);
        let own = self.resolve(&key, s.tier, &s.overrides)?;
        if [key.as_str(), task].iter().any(|k| s.overrides.get(*k).is_some_and(|id| *id == own.id))
        {
            return Some(own);
        }
        if matches!(s.tier, ModelTier::Max | ModelTier::Auto)
            && let Some(m) = self
                .if_installed
                .get(&key)
                .into_iter()
                .flatten()
                .filter(|id| ready(id))
                .find_map(|id| self.get(id))
        {
            return Some(m);
        }
        Some(own)
    }
    /// An installed model that can do `task` in place of a missing one: the one for all other
    /// languages first, then any in the order of the manifest.
    pub fn substitute(
        &self,
        task: &str,
        s: &ModelSettings,
        ready: &dyn Fn(&str) -> bool,
    ) -> Option<&ModelSpec> {
        let can = |m: &&ModelSpec| {
            m.engine() == EngineKind::Worker && m.tasks.iter().any(|t| t == task) && ready(&m.id)
        };
        let other = task
            .split_once('.')
            .and_then(|(t, _)| self.resolve(&format!("{t}.other"), s.tier, &s.overrides));
        other.filter(can).or_else(|| self.models.iter().find(can))
    }
    /// What has to be installed along with a model, for the languages it is meant for. Empty unless
    /// it recognises speech or reads titles.
    pub fn companions(&self, id: &str) -> Vec<String> {
        let Some(m) = self.get(id).filter(|m| m.engine() != EngineKind::Native) else {
            return vec![];
        };
        if m.tasks.iter().any(|t| t == "titles") {
            return self
                .resolve("titles.runtime", m.tier, &BTreeMap::new())
                .map(|r| r.id.clone())
                .into_iter()
                .collect();
        }
        let langs: Vec<&str> = m.tasks.iter().filter_map(|t| t.strip_prefix("asr.")).collect();
        let main = |l: &&str| {
            self.defaults
                .get(tier_key(m.tier))
                .and_then(|d| d.get(&format!("asr.{l}")))
                .is_some_and(|x| x.as_deref() == Some(id))
        };
        let chosen: Vec<&str> = langs.iter().copied().filter(|l| main(l)).collect();
        let mut out = vec![];
        for l in if chosen.is_empty() { langs } else { chosen } {
            for a in self.aligners(&format!("align.{l}"), m.tier, &BTreeMap::new()) {
                if a != id && !out.contains(&a) {
                    out.push(a)
                }
            }
        }
        out
    }
}
fn tier_key(t: ModelTier) -> &'static str {
    match t {
        ModelTier::Max | ModelTier::Auto => "max",
        ModelTier::Standard => "standard",
        ModelTier::Light | ModelTier::Off => "light",
    }
}

/// `asr.zh`, `align.ja`. Unknown languages use `<task>.other`.
pub fn lang_task(task: &str, lang: Lang) -> String {
    let l = match lang {
        Lang::Zh => "zh",
        Lang::Yue => "yue",
        Lang::Nan => "nan",
        Lang::Ja => "ja",
        Lang::En => "en",
        Lang::Ko => "ko",
        Lang::Unknown | Lang::Other => "other",
    };
    format!("{task}.{l}")
}

#[cfg(test)]
mod tests {
    use super::*;
    const JSON: &str = r#"{ "version": 1, "about": ["x"],
      "defaults": { "max": { "asr.zh": "big", "separation": "s", "separation.karaoke": null }, "standard": { "asr.zh": "small" } },
      "models": [
        { "id": "big", "tasks": ["asr.zh"], "tier": "max", "family": "a", "vram_mb": 5000, "files": [{ "path": "x/a.bin", "url": "https://h/a", "bytes": 3 }] },
        { "id": "small", "tasks": ["asr.zh", "asr.other"], "tier": "light", "files": [{ "path": "a.zip", "url": "https://h/a", "bytes": 3, "extract": "zip", "provides": ["m.onnx"] }] },
        { "id": "s", "tasks": ["separation"], "tier": "max" }, { "id": "k", "tasks": ["separation.karaoke"], "tier": "max" } ] }"#;

    #[test]
    fn resolves_in_order() {
        let m = Manifest::parse(JSON, EngineKind::Worker).unwrap();
        let none = BTreeMap::new();
        let id = |task: &str, t, o: &BTreeMap<String, String>| {
            m.resolve(task, t, o).map(|m| m.id.clone())
        };
        assert_eq!(id("asr.zh", ModelTier::Max, &none).as_deref(), Some("big"));
        assert_eq!(id("asr.zh", ModelTier::Standard, &none).as_deref(), Some("small"));
        assert_eq!(
            id("asr.zh", ModelTier::Max, &BTreeMap::from([("asr.zh".into(), "small".into())]))
                .as_deref(),
            Some("small")
        );
        assert_eq!(
            id("asr.zh", ModelTier::Max, &BTreeMap::from([("asr".into(), "typo".into())]))
                .as_deref(),
            Some("big")
        );
        assert_eq!(
            id("asr.other", ModelTier::Max, &none).as_deref(),
            Some("small"),
            "falls back to any model that lists the task"
        );
        assert_eq!(
            id("separation.karaoke", ModelTier::Max, &none),
            None,
            "null in defaults is respected"
        );
        assert_eq!(m.get("small").unwrap().files[0].outputs(), ["m.onnx"]);
    }
    #[test]
    fn models_follow_the_chosen_languages() {
        let m = Manifest::embedded();
        let mut s =
            kara_core::AppSettings::for_scenario(kara_core::Scenario::Personal, String::new())
                .models;
        s.tier = ModelTier::Max;
        let lid = |s: &ModelSettings| m.lid_model(s).map(|m| m.id.clone()).unwrap();
        let asr = |s: &ModelSettings, l, have: &[&str]| {
            m.for_lang("asr", l, s, &|id| have.contains(&id)).map(|m| m.id.clone()).unwrap()
        };
        assert_eq!(lid(&s), "qwen3-asr-1.7b");
        assert_eq!(
            lid(&ModelSettings { languages: vec![Lang::Zh, Lang::Yue], ..s.clone() }),
            "firered-lid"
        );
        assert_eq!(
            lid(&ModelSettings { languages: vec![Lang::En, Lang::Nan], ..s.clone() }),
            "firered-lid",
            "neither recogniser can tell"
        );
        assert_eq!(
            lid(&ModelSettings { languages: vec![Lang::Yue], ..s.clone() }),
            "qwen3-asr-1.7b",
            "nothing to tell apart"
        );
        assert_eq!(
            m.lid_model(&ModelSettings { languages: vec![Lang::En], ..s.clone() }).map(|m| &m.id),
            None,
            "3.5 GB to confirm the only choice"
        );
        assert_eq!(
            lid(&ModelSettings {
                languages: vec![Lang::Yue],
                tier: ModelTier::Standard,
                ..s.clone()
            }),
            "qwen3-asr-0.6b"
        );
        assert_eq!(asr(&s, Lang::Zh, &[]), "qwen3-asr-1.7b");
        assert_eq!(asr(&s, Lang::Nan, &[]), "firered-asr2-aed");
        let instead = |task: &str, have: &[&str]| {
            m.substitute(task, &s, &|id| have.contains(&id)).map(|m| m.id.clone())
        };
        assert_eq!(
            instead("asr.nan", &["cohere-transcribe-2", "qwen3-asr-1.7b", "whisper-large-v3"])
                .as_deref(),
            Some("qwen3-asr-1.7b")
        );
        assert_eq!(
            instead("asr.nan", &["cohere-transcribe-2", "whisper-large-v3"]).as_deref(),
            Some("whisper-large-v3")
        );
        assert_eq!(
            instead("separation", &["mel-roformer-kim"]).as_deref(),
            Some("mel-roformer-kim")
        );
        assert_eq!(
            (instead("asr.nan", &["cohere-transcribe-2"]), instead("f0", &[])),
            (None, None)
        );
        let chosen = ModelSettings { languages: vec![Lang::Nan, Lang::Yue], ..s.clone() };
        // Cantonese takes the better one only if it is there, and only as a default.
        assert_eq!(asr(&chosen, Lang::Yue, &[]), "qwen3-asr-1.7b");
        assert_eq!(
            asr(&chosen, Lang::Yue, &["firered-asr2-aed", "qwen3-asr-1.7b"]),
            "firered-asr2-aed"
        );
        let own = ModelSettings {
            overrides: BTreeMap::from([("asr.yue".into(), "qwen3-asr-1.7b".into())]),
            ..chosen
        };
        assert_eq!(asr(&own, Lang::Yue, &["firered-asr2-aed"]), "qwen3-asr-1.7b");
        // A second opinion is never the first one again, also when the user swaps them.
        for l in ["zh", "yue", "nan", "ja", "en", "ko", "other"] {
            let task = format!("align.{l}");
            let all = m.aligners(&task, ModelTier::Max, &BTreeMap::new());
            for first in &all {
                let v = m.aligners(
                    &task,
                    ModelTier::Max,
                    &BTreeMap::from([(task.clone(), first.clone())]),
                );
                assert!(
                    v[0] == *first
                        && v.iter().collect::<std::collections::BTreeSet<_>>().len() == v.len(),
                    "{task}: {v:?}"
                );
            }
        }
    }
    #[test]
    fn rejects_paths_that_leave_the_store() {
        for (id, path) in [
            ("../x", "a"),
            ("a/b", "a"),
            ("ok", "../a"),
            ("ok", "C:/a"),
            ("ok", "/a"),
            ("ok", "a\\\\..\\\\b"),
        ] {
            let j = format!(
                r#"{{ "models": [{{ "id": "{id}", "files": [{{ "path": "{path}", "url": "https://h/a" }}] }}] }}"#
            );
            assert!(Manifest::parse(&j, EngineKind::Worker).is_err(), "{id} {path}");
        }
    }
    #[test]
    fn embedded_manifests_are_valid() {
        Manifest::parse(embedded::MODELS_JSON, EngineKind::Worker).unwrap();
        let n =
            Manifest::parse(include_str!("../../assets/native_models.json"), EngineKind::Native)
                .unwrap();
        assert!(n.models.iter().all(|m| {
            m.files
                .iter()
                .chain(m.platforms.values().flatten())
                .all(|f| f.sha256.as_ref().is_some_and(|s| s.len() == 64) && f.bytes.is_some())
        }));
        let all = Manifest::embedded();
        assert_eq!(
            all.aligners("align.ja", ModelTier::Max, &BTreeMap::new()),
            ["mms-fa", "w2v-bert-lyrics", "wav2vec2-ja"]
        );
        assert_eq!(all.aligners("align.ja", ModelTier::Standard, &BTreeMap::new()), ["mms-fa"]);
        let c = all.companions("firered-asr2-aed");
        assert!(
            c.contains(&"mms-fa".into())
                && c.contains(&"w2v-bert-lyrics".into())
                && !c.contains(&"hubert-en".into()),
            "{c:?}"
        );
        assert!(
            all.companions("qwen3-asr-1.7b").contains(&"wav2vec2-ja".into())
                && all.companions("rmvpe").is_empty()
        );
        assert!(all.second_opinions.values().flatten().all(|id| all.get(id).is_some()));
        assert_eq!(all.companions("qwen3.5-2b"), ["llama-server"]);
        for t in [ModelTier::Standard, ModelTier::Max] {
            assert_eq!(
                all.resolve("titles", t, &BTreeMap::new()).map(|m| m.id.as_str()),
                Some("qwen3.5-2b")
            )
        }
        assert!(
            n.get("llama-server").is_some_and(|m| m.platforms.is_empty() || m.platforms.len() >= 4)
        );
        assert!(n.get("onnxruntime").is_some_and(|m| m.tasks == ["runtime"]));
    }
}
