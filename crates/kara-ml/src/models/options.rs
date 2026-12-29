//! What this computer can run: the presets, and for every task the models to choose from, each with
//! the reason if it cannot. The settings page offers nothing else, and the server refuses it.

use super::{EngineKind, Manifest, ModelSpec};
use kara_core::{
    HardwareInfo, ModelBlock, ModelChoice, ModelOptions, ModelPreset, ModelSettings, ModelTier,
    PresetId,
};
use std::collections::BTreeMap;

/// Taken by the system and the display, also with nothing else open.
const SYSTEM_VRAM_MB: u32 = 700;
const SYSTEM_RAM_MB: u32 = 2_500;
/// Measured for a song of four minutes on an RTX 4070 SUPER and on eight cores of a Ryzen 7
/// 7800X3D.
const SECONDS: [(PresetId, bool, u32); 5] = [
    (PresetId::Fast, true, 0),
    (PresetId::Balanced, true, 0),
    (PresetId::Best, true, 0),
    (PresetId::Fast, false, 0),
    (PresetId::Balanced, false, 0),
];

/// Memory of the GPU that the worker can use.
fn gpu_mb(hw: &HardwareInfo) -> Option<u32> {
    hw.gpus.iter().filter(|g| g.cuda || g.mps).map(|g| g.vram_total_mb).max()
}

impl Manifest {
    /// Why `m` cannot run here, or `None`.
    pub fn block(&self, m: &ModelSpec, hw: &HardwareInfo) -> Option<ModelBlock> {
        if m.files.is_empty() {
            return Some(ModelBlock::Platform);
        }
        // The worker without a graphics card would take hours, which is what the native engine is
        // for.
        if m.engine() == EngineKind::Worker {
            let Some(have) = gpu_mb(hw) else { return Some(ModelBlock::NoGpu) };
            if m.vram_mb > 0 && m.vram_mb + SYSTEM_VRAM_MB > have {
                return Some(ModelBlock::Vram {
                    need_mb: m.vram_mb + SYSTEM_VRAM_MB,
                    have_mb: have,
                });
            }
        }
        (hw.ram_mb > 0 && m.ram_mb + SYSTEM_RAM_MB > hw.ram_mb)
            .then_some(ModelBlock::Ram { need_mb: m.ram_mb + SYSTEM_RAM_MB, have_mb: hw.ram_mb })
    }
    /// The settings that a preset stands for on this computer. All of them tell the lead from the
    /// backing vocals: without that, the pitch of every chorus would follow the choir. They differ
    /// in the models.
    fn preset(id: PresetId, gpu: bool) -> (ModelTier, Option<&'static str>, bool) {
        match (id, gpu) {
            (PresetId::Best, _) => (ModelTier::Max, None, true),
            (PresetId::Balanced, true) => (ModelTier::Standard, None, true),
            (PresetId::Fast, true) => (ModelTier::Standard, Some("htdemucs-ft-vocals"), true),
            (PresetId::Balanced, false) => {
                (ModelTier::Light, Some("melband-roformer-kim-onnx"), true)
            }
            (PresetId::Fast, false) => (ModelTier::Light, None, true),
        }
    }
    /// Settings with the preset in place of tier, overrides and the split of the voice.
    fn with_preset(id: PresetId, gpu: bool, s: &ModelSettings) -> ModelSettings {
        let (tier, separation, split_backing) = Self::preset(id, gpu);
        ModelSettings {
            tier,
            split_backing,
            overrides: separation
                .map(|m| ("separation".to_string(), m.to_string()))
                .into_iter()
                .collect(),
            ..s.clone()
        }
    }
    fn heaviest<'a>(
        &'a self,
        s: &ModelSettings,
        hw: &HardwareInfo,
    ) -> (Option<ModelBlock>, u32, Vec<&'a ModelSpec>) {
        let all: Vec<&ModelSpec> = self.plan(s).iter().filter_map(|p| self.get(&p.id)).collect();
        // The title model moves to the processor when the card is full.
        let must = || all.iter().filter(|m| m.engine() != EngineKind::Llama);
        let slow = (s.tier == ModelTier::Light && (1..4).contains(&hw.threads))
            .then_some(ModelBlock::Threads { need: 4, have: hw.threads });
        (
            must().find_map(|m| self.block(m, hw)).or(slow),
            must().map(|m| m.vram_mb).max().unwrap_or(0),
            all,
        )
    }
    /// The models that can do `task` with the engine of this tier.
    fn able<'a>(&'a self, task: &'a str, tier: ModelTier) -> impl Iterator<Item = &'a ModelSpec> {
        let kind = if tier == ModelTier::Light { EngineKind::Native } else { EngineKind::Worker };
        self.models.iter().filter(move |m| m.engine() == kind && m.tasks.iter().any(|t| t == task))
    }

    pub fn options(&self, s: &ModelSettings, hw: &HardwareInfo) -> ModelOptions {
        let s = ModelSettings {
            tier: if s.tier == ModelTier::Auto { hw.recommended_tier } else { s.tier },
            ..s.clone()
        };
        // A small or old card is no help.
        let gpu = gpu_mb(hw).is_some_and(|mb| mb >= 3_800);
        // On a Mac the fast preset is the one that leaves the GPU alone: the separation of the
        // other one is made for CUDA.
        let mac = gpu && !hw.gpus.iter().any(|g| g.cuda);
        let gpu_for = |id| gpu && !(mac && id == PresetId::Fast);
        let presets: Vec<ModelPreset> = [PresetId::Fast, PresetId::Balanced, PresetId::Best]
            .into_iter()
            .map(|id| {
                let gpu = gpu_for(id);
                let of = Self::with_preset(id, gpu, &s);
                let (blocked, vram_mb, all) = self.heaviest(&of, hw);
                ModelPreset {
                    id,
                    tier: of.tier,
                    overrides: of.overrides,
                    split_backing: of.split_backing,
                    bytes: all.iter().map(|m| m.bytes() as f64).sum(),
                    vram_mb,
                    seconds: SECONDS
                        .iter()
                        .find(|x| (x.0, x.1) == (id, gpu || id == PresetId::Best))
                        .map(|x| x.2)
                        .filter(|x| *x > 0 && !(mac && gpu)),
                    blocked,
                    recommended: false,
                }
            })
            .collect();
        // The best one that runs with room to spare, except that a processor should not be kept
        // busy for minutes unasked.
        let best = if gpu {
            presets.iter().rposition(|p| {
                p.blocked.is_none()
                    && (p.tier != ModelTier::Max || hw.recommended_tier == ModelTier::Max)
            })
        } else {
            presets.iter().position(|p| p.blocked.is_none())
        };
        let presets: Vec<_> = presets
            .into_iter()
            .enumerate()
            .map(|(i, p)| ModelPreset { recommended: Some(i) == best, ..p })
            .collect();
        let current = presets
            .iter()
            .find(|p| {
                p.tier == s.tier && p.overrides == s.overrides && p.split_backing == s.split_backing
            })
            .map(|p| p.id);
        let plan = self.plan(&s);
        let mut choices: BTreeMap<String, Vec<ModelChoice>> = BTreeMap::new();
        for task in plan.iter().flat_map(|p| &p.tasks) {
            let v: Vec<ModelChoice> = self
                .able(task, s.tier)
                .map(|m| ModelChoice {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    bytes: m.bytes() as f64,
                    vram_mb: m.vram_mb,
                    blocked: self.block(m, hw),
                })
                .collect();
            if v.len() > 1 {
                choices.insert(task.clone(), v);
            }
        }
        let (blocked, vram_mb, all) = self.heaviest(&s, hw);
        ModelOptions {
            presets,
            current,
            choices,
            bytes: all.iter().map(|m| m.bytes() as f64).sum(),
            vram_mb,
            blocked,
        }
    }

    /// Whether the balanced preset would start `models`, or what it has in their place, with less
    /// free memory.
    pub fn smaller(&self, models: &[&ModelSpec], s: &ModelSettings) -> bool {
        let of = Self::with_preset(PresetId::Balanced, true, s);
        if of.tier == s.tier && of.overrides == s.overrides {
            return false;
        }
        let now = models.iter().map(|m| m.vram_to_start()).max();
        let then = models
            .iter()
            .flat_map(|m| &m.tasks)
            .filter_map(|t| self.resolve(t, of.tier, &of.overrides))
            .map(|m| m.vram_to_start())
            .max();
        then.is_some() && then < now
    }

    /// Whether these settings can work here. The text is for the log and for clients that do not
    /// ask for the options.
    pub fn check(&self, s: &ModelSettings, hw: &HardwareInfo) -> Result<(), String> {
        let s = ModelSettings {
            tier: if s.tier == ModelTier::Auto { hw.recommended_tier } else { s.tier },
            ..s.clone()
        };
        if s.tier == ModelTier::Off {
            return Ok(());
        }
        for (task, id) in s.overrides.iter().filter(|o| !o.1.is_empty()) {
            // Tasks without a language stand for all of them, and other entries come from
            // `models.json` of the user.
            let family = task.split('.').next().unwrap_or(task);
            let m = self
                .get(id)
                .ok_or_else(|| format!("models.overrides.{task}: there is no model {id}"))?;
            if !m.tasks.iter().any(|t| t == task || t.starts_with(&format!("{family}."))) {
                return Err(format!("models.overrides.{task}: {id} cannot do this"));
            }
            if let Some(b) =
                self.block(m, hw).filter(|_| self.able(task, s.tier).any(|x| x.id == *id))
            {
                return Err(format!(
                    "models.overrides.{task}: {id} does not run on this computer: {b:?}"
                ));
            }
        }
        match self.heaviest(&s, hw).0 {
            Some(b) => Err(format!("models.tier: this does not run on this computer: {b:?}")),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kara_core::{AppSettings, GpuInfo, Lang, Scenario};

    fn pc(vram: Option<u32>, ram_mb: u32, threads: u32) -> HardwareInfo {
        let gpus: Vec<GpuInfo> = vram
            .into_iter()
            .map(|v| GpuInfo {
                name: "g".into(),
                vram_total_mb: v,
                vram_free_mb: v,
                cuda: true,
                mps: false,
            })
            .collect();
        with_gpus(gpus, ram_mb, threads)
    }
    /// `share` as in `apple_gpu`.
    fn mac(share: u32, ram_mb: u32) -> HardwareInfo {
        let (vram_total_mb, vram_free_mb) = (share, share);
        let g = GpuInfo {
            name: "Apple M2".into(),
            vram_total_mb,
            vram_free_mb,
            cuda: false,
            mps: true,
        };
        with_gpus(vec![g], ram_mb, 8)
    }
    fn with_gpus(gpus: Vec<GpuInfo>, ram_mb: u32, threads: u32) -> HardwareInfo {
        HardwareInfo {
            os: String::new(),
            cpu: String::new(),
            cores: threads / 2,
            threads,
            ram_mb,
            recommended_tier: crate::recommend_tier(&gpus, ram_mb, threads),
            gpus,
            disk_free_gb: 100.0,
        }
    }
    fn settings() -> ModelSettings {
        AppSettings::for_scenario(Scenario::Personal, String::new()).models
    }
    fn show(hw: &HardwareInfo) -> Vec<(PresetId, bool, bool)> {
        Manifest::embedded()
            .options(&settings(), hw)
            .presets
            .iter()
            .map(|p| (p.id, p.blocked.is_none(), p.recommended))
            .collect()
    }

    #[test]
    fn presets_follow_the_hardware() {
        use PresetId::*;
        assert_eq!(
            show(&pc(Some(12282), 32_000, 16)),
            [(Fast, true, false), (Balanced, true, false), (Best, true, true)]
        );
        // It fits, but only while nothing else uses the card.
        assert_eq!(
            show(&pc(Some(8192), 32_000, 16)),
            [(Fast, true, false), (Balanced, true, true), (Best, true, false)]
        );
        assert_eq!(
            show(&pc(Some(6144), 16_000, 8)),
            [(Fast, true, false), (Balanced, true, true), (Best, false, false)]
        );
        assert_eq!(
            show(&pc(None, 32_000, 16)),
            [(Fast, true, true), (Balanced, true, false), (Best, false, false)]
        );
        assert_eq!(
            show(&pc(Some(2048), 16_000, 8)),
            [(Fast, true, true), (Balanced, true, false), (Best, false, false)]
        );
        assert!(show(&pc(None, 3_000, 2)).iter().all(|p| !p.1 && !p.2));
    }
    #[test]
    fn presets_for_macs() {
        use PresetId::*;
        // Too little memory for the GPU: the same as any computer without one.
        assert_eq!(show(&mac(3_072, 8_192)), show(&pc(None, 8_192, 8)));
        assert!(show(&mac(3_072, 8_192)).iter().any(|p| p.2), "something runs");
        let tiers = |hw: &HardwareInfo| {
            Manifest::embedded()
                .options(&settings(), hw)
                .presets
                .into_iter()
                .map(|p| (p.tier, p.overrides.len()))
                .collect::<Vec<_>>()
        };
        assert_eq!(tiers(&mac(3_072, 8_192)), tiers(&pc(None, 8_192, 8)));
        // It fits, but it has to be chosen.
        assert_eq!(
            show(&mac(10_922, 16_384)),
            [(Fast, true, false), (Balanced, true, true), (Best, true, false)]
        );
        assert_eq!(
            show(&mac(16_384, 24_576)),
            [(Fast, true, false), (Balanced, true, false), (Best, true, true)]
        );
        // The first one keeps to the processor, which also is the way to turn the GPU off.
        assert_eq!(
            tiers(&mac(10_922, 16_384)),
            [(ModelTier::Light, 0), (ModelTier::Standard, 0), (ModelTier::Max, 0)]
        );
    }
    #[test]
    fn every_preset_that_is_offered_passes_the_check_in_any_language() {
        let m = Manifest::embedded();
        for hw in [
            pc(Some(24_000), 64_000, 24),
            pc(Some(12_282), 32_000, 16),
            pc(Some(8_192), 16_000, 8),
            pc(Some(6_144), 16_000, 8),
            pc(Some(4_096), 16_000, 8),
            pc(None, 32_000, 16),
            pc(None, 8_000, 4),
            pc(None, 4_000, 2),
            mac(3_072, 8_192),
            mac(10_922, 16_384),
            mac(16_384, 24_576),
        ] {
            for l in [
                vec![Lang::Zh, Lang::Ja, Lang::Ko, Lang::En],
                vec![Lang::Nan, Lang::Yue],
                vec![Lang::En],
            ] {
                let s = ModelSettings { languages: l, ..settings() };
                for p in m.options(&s, &hw).presets {
                    let of = ModelSettings {
                        tier: p.tier,
                        overrides: p.overrides.clone(),
                        split_backing: p.split_backing,
                        ..s.clone()
                    };
                    assert_eq!(
                        m.check(&of, &hw).is_ok(),
                        p.blocked.is_none(),
                        "{:?} {:?} {:?}",
                        hw.gpus,
                        p.id,
                        p.blocked
                    );
                    // Whatever the choices say can be combined with the rest.
                    if p.blocked.is_some() {
                        continue;
                    }
                    let o = m.options(&of, &hw);
                    assert_eq!(o.current, Some(p.id));
                    for (task, list) in o.choices {
                        for c in list {
                            let one = ModelSettings {
                                overrides: of
                                    .overrides
                                    .clone()
                                    .into_iter()
                                    .chain([(task.clone(), c.id.clone())])
                                    .collect(),
                                ..of.clone()
                            };
                            assert_eq!(
                                m.check(&one, &hw).is_ok(),
                                c.blocked.is_none(),
                                "{task} {} {:?}",
                                c.id,
                                c.blocked
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn smaller_models_are_only_offered_where_they_help() {
        let m = Manifest::embedded();
        let max = ModelSettings { tier: ModelTier::Max, ..settings() };
        let of = |s: &ModelSettings, tasks: &[&str]| {
            m.smaller(
                &tasks
                    .iter()
                    .map(|t| m.resolve(t, s.tier, &s.overrides).unwrap())
                    .collect::<Vec<_>>(),
                s,
            )
        };
        assert!(
            ["asr.ja", "asr.en", "asr.nan"].iter().all(|t| of(&max, &[t]))
                && of(&max, &["f0", "notes", "beats"])
        );
        // The separation of the balanced preset needs more, and the aligners are the same.
        assert!(
            !of(&max, &["separation", "separation.karaoke"])
                && !of(&max, &["align.ja"])
                && !of(&max, &["separation.voices"])
        );
        let own = ModelSettings {
            tier: ModelTier::Standard,
            overrides: [("asr.ja".to_string(), "whisper-large-v3".to_string())].into(),
            ..settings()
        };
        assert!(
            of(&own, &["asr.ja"])
                && !of(&ModelSettings { overrides: Default::default(), ..own }, &["asr.ja"])
        );
    }
    #[test]
    fn nonsense_is_refused() {
        let (m, hw) = (Manifest::embedded(), pc(Some(12_282), 32_000, 16));
        let with = |t: &str, id: &str| ModelSettings {
            tier: ModelTier::Max,
            overrides: [(t.to_string(), id.to_string())].into(),
            ..settings()
        };
        assert!(
            m.check(&with("separation", "rmvpe"), &hw).is_err()
                && m.check(&with("asr.ja", "nothing"), &hw).is_err()
        );
        assert!(
            m.check(&with("asr.ja", "whisper-large-v3"), &hw).is_ok()
                && m.check(&with("asr", "whisper-large-v3"), &hw).is_ok()
        );
        assert!(
            m.check(
                &ModelSettings { tier: ModelTier::Max, ..settings() },
                &pc(Some(4_096), 16_000, 8)
            )
            .is_err()
        );
        assert!(
            m.check(&ModelSettings { tier: ModelTier::Off, ..settings() }, &pc(None, 1_000, 1))
                .is_ok()
        );
    }
}
