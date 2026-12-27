//! Microphone effects. Scoring always uses the raw voice without effects.
model! {
    #[derive(Default)]
    pub enum ReverbKind {
        #[default]
        Plate,
        Room,
        Hall,
        Spring,
    }
}
model! {
    #[derive(Default)]
    pub enum HarmonyKind {
        #[default]
        Off,
        Double,
        Upper,
        Lower,
        Both,
    }
}
model! {
    #[derive(Default)]
    pub enum FxPreset {
        Off,
        #[default]
        Karaoke,
        Natural,
        Ballad,
        Rock,
        Concert,
        Studio,
        Vintage,
        Tune,
        Robot,
        Custom,
    }
}
model! {
    #[serde(default)]
    pub struct VoiceFx {
        /// For display in the UI only; it is Custom once any value has been changed by hand.
        pub preset: FxPreset,
        /// 0–1。
        pub reverb: f32,
        pub reverb_kind: ReverbKind,
        /// Echo volume, 0-1.
        pub echo: f32,
        /// Echo interval, 40-800 ms.
        pub echo_ms: f32,
        /// Amount of echo repetition, 0-0.85.
        pub echo_feedback: f32,
        /// Set the echo interval from the song's tempo, ignoring echo_ms.
        pub echo_sync: bool,
        /// Equalizer, -12..12 dB.
        pub bass_db: f32,
        pub mid_db: f32,
        pub treble_db: f32,
        /// Volume leveling (compression), 0-1.
        pub compressor: f32,
        /// De-essing, 0-1.
        pub deesser: f32,
        /// Pitch correction, 0-1; follows the song's notes or scale.
        pub tune: f32,
        /// Harmony, generated from the key of the song.
        pub harmony: HarmonyKind,
        pub harmony_level: f32,
        /// Voice changer: pitch in semitones, -12..12.
        pub voice_shift: f32,
        /// Voice changer: formant (male/female), -6..6 semitones.
        pub voice_formant: f32,
    }
}
impl Default for VoiceFx {
    fn default() -> Self {
        FxPreset::Karaoke.fx()
    }
}
impl FxPreset {
    pub const ALL: [FxPreset; 10] = [
        Self::Off,
        Self::Karaoke,
        Self::Natural,
        Self::Ballad,
        Self::Rock,
        Self::Concert,
        Self::Studio,
        Self::Vintage,
        Self::Tune,
        Self::Robot,
    ];
    /// The built-in combinations. Custom is the same as Karaoke.
    pub fn fx(self) -> VoiceFx {
        let b = VoiceFx {
            preset: self,
            reverb: 0.0,
            reverb_kind: ReverbKind::Plate,
            echo: 0.0,
            echo_ms: 260.0,
            echo_feedback: 0.3,
            echo_sync: false,
            bass_db: 0.0,
            mid_db: 0.0,
            treble_db: 0.0,
            compressor: 0.35,
            deesser: 0.2,
            tune: 0.0,
            harmony: HarmonyKind::Off,
            harmony_level: 0.4,
            voice_shift: 0.0,
            voice_formant: 0.0,
        };
        match self {
            Self::Off => VoiceFx { compressor: 0.0, deesser: 0.0, ..b },
            Self::Karaoke | Self::Custom => VoiceFx {
                reverb: 0.22,
                echo: 0.24,
                echo_ms: 230.0,
                echo_feedback: 0.34,
                bass_db: -1.0,
                treble_db: 1.5,
                compressor: 0.5,
                ..b
            },
            Self::Natural => VoiceFx { reverb: 0.14, reverb_kind: ReverbKind::Room, ..b },
            Self::Ballad => VoiceFx {
                reverb: 0.4,
                reverb_kind: ReverbKind::Hall,
                echo: 0.1,
                echo_sync: true,
                treble_db: 1.0,
                ..b
            },
            Self::Rock => VoiceFx {
                reverb: 0.12,
                echo: 0.14,
                echo_ms: 110.0,
                echo_feedback: 0.12,
                mid_db: 2.5,
                bass_db: -2.0,
                compressor: 0.7,
                ..b
            },
            Self::Concert => VoiceFx {
                reverb: 0.5,
                reverb_kind: ReverbKind::Hall,
                echo: 0.18,
                echo_ms: 340.0,
                compressor: 0.5,
                ..b
            },
            Self::Studio => VoiceFx {
                reverb: 0.12,
                treble_db: 2.5,
                bass_db: -2.0,
                compressor: 0.6,
                deesser: 0.4,
                harmony: HarmonyKind::Double,
                harmony_level: 0.2,
                ..b
            },
            Self::Vintage => VoiceFx {
                reverb: 0.3,
                reverb_kind: ReverbKind::Spring,
                echo: 0.3,
                echo_ms: 140.0,
                echo_feedback: 0.4,
                treble_db: -3.0,
                ..b
            },
            Self::Tune => VoiceFx {
                tune: 0.9,
                reverb: 0.2,
                echo: 0.12,
                echo_sync: true,
                compressor: 0.6,
                ..b
            },
            Self::Robot => VoiceFx {
                tune: 1.0,
                harmony: HarmonyKind::Double,
                harmony_level: 0.6,
                voice_formant: -2.0,
                reverb: 0.15,
                ..b
            },
        }
    }
}
impl VoiceFx {
    /// Limits outside values to the allowed ranges; NaN becomes 0.
    pub fn clamped(mut self) -> Self {
        let c = |v: &mut f32, lo: f32, hi: f32| {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { 0f32.clamp(lo, hi) }
        };
        for v in [
            &mut self.reverb,
            &mut self.echo,
            &mut self.compressor,
            &mut self.deesser,
            &mut self.tune,
            &mut self.harmony_level,
        ] {
            c(v, 0.0, 1.0);
        }
        for v in [&mut self.bass_db, &mut self.mid_db, &mut self.treble_db, &mut self.voice_shift] {
            c(v, -12.0, 12.0);
        }
        c(&mut self.echo_ms, 40.0, 800.0);
        c(&mut self.echo_feedback, 0.0, 0.85);
        c(&mut self.voice_formant, -6.0, 6.0);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_are_in_range() {
        for p in FxPreset::ALL {
            assert_eq!(p.fx().clamped(), p.fx(), "{p:?}");
        }
    }
    #[test]
    fn bad_values_are_limited() {
        let f = VoiceFx {
            echo_feedback: 9.0,
            reverb: f32::NAN,
            echo_ms: f32::NAN,
            voice_shift: -99.0,
            ..Default::default()
        }
        .clamped();
        assert_eq!((f.echo_feedback, f.reverb, f.echo_ms, f.voice_shift), (0.85, 0.0, 40.0, -12.0));
    }
    #[test]
    fn missing_fields_use_defaults() {
        assert_eq!(serde_json::from_str::<VoiceFx>("{}").unwrap(), VoiceFx::default());
    }
}
