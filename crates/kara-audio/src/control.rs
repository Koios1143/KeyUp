//! Turns API calls into commands. Shared by the real and the offline engine.

use crate::analysis::Msg;
use crate::deck::{Deck, Tune};
use crate::shared::{MONITOR_FULL, MONITOR_OFF, MONITOR_WET, Shared};
use crate::source::SongAudio;
use kara_core::{Chart, F0Track, MonitorMode, Transport, UnixMs};
use std::sync::atomic::Ordering::*;
use std::sync::{Arc, Weak};

pub(crate) enum DeckCmd {
    Load(Arc<SongAudio>, u32, f64),
    Unload,
    Seek(f64),
    Tune(Tune),
    Loop(Option<(f64, f64)>),
}
impl Deck {
    pub(crate) fn command(&mut self, c: DeckCmd) {
        match c {
            DeckCmd::Load(s, serial, ms) => self.load(s, serial, ms),
            DeckCmd::Unload => self.unload(),
            DeckCmd::Seek(ms) => self.seek(ms),
            DeckCmd::Tune(t) => self.set_tune(t),
            DeckCmd::Loop(l) => self.set_loop(l),
        }
    }
}

/// Differences below this are clock noise between server and engine, not a seek.
const SEEK_THRESHOLD_MS: f64 = 120.0;
/// How long after a seek the position is assumed rather than read back.
const PENDING_NS: u64 = 400_000_000;

pub(crate) struct Control {
    shared: Arc<Shared>,
    pub transport: Transport,
    serial: u32,
    /// Seek target and when it was requested.
    pending: Option<(f64, u64)>,
    /// The song on the deck, for the choice of the guide voice.
    song: Weak<SongAudio>,
}

pub(crate) struct Commands {
    pub deck: Vec<DeckCmd>,
    pub analysis: Vec<Msg>,
}

/// The server's idea of the position keeps running past the end of a loop.
fn wrap(ms: f64, l: Option<(f64, f64)>) -> f64 {
    match l {
        Some((a, b)) if b > a && ms >= b => a + (ms - a) % (b - a),
        _ => ms,
    }
}

impl Control {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self {
            shared,
            transport: Transport::default(),
            serial: 0,
            pending: None,
            song: Weak::new(),
        }
    }
    pub fn position(&self, now: u64) -> f64 {
        let read = self.shared.clock.at(now);
        match self.pending {
            Some((target, at)) if now.saturating_sub(at) < PENDING_NS => {
                let speed = if self.shared.playing.load(Relaxed) {
                    self.transport.rate as f64
                } else {
                    0.0
                };
                let guess = target + now.saturating_sub(at) as f64 / 1e6 * speed;
                // As soon as the callback has caught up, its own clock is the truth.
                read.filter(|r| (r - guess).abs() < 250.0).unwrap_or(target)
            }
            // Nothing has been rendered since the last seek: no output device.
            Some((target, _))
                if self
                    .shared
                    .head
                    .read()
                    .is_none_or(|h| h[0] != self.shared.generation.load(Acquire) as u64) =>
            {
                target
            }
            _ => read.unwrap_or(0.0),
        }
    }
    pub fn load(
        &mut self,
        song: Arc<SongAudio>,
        chart: &Chart,
        f0: Option<F0Track>,
        now: u64,
    ) -> Commands {
        self.serial += 1;
        self.shared.playing.store(false, Relaxed);
        // Speed, key and mix stay as they are until the next transport.
        self.transport = Transport {
            playing: false,
            position_ms: 0.0,
            at: 0.0,
            loop_ms: None,
            ..self.transport.clone()
        };
        self.pending = Some((0.0, now));
        song.set_guide(self.transport.guide_voice);
        self.song = Arc::downgrade(&song);
        Commands {
            deck: vec![DeckCmd::Loop(None), DeckCmd::Load(song, self.serial, 0.0)],
            analysis: vec![Msg::Load {
                serial: self.serial,
                chart: Arc::new(chart.clone()),
                f0: f0.map(Arc::new),
            }],
        }
    }
    /// Leaves playback alone.
    pub fn chart(&self, chart: &Chart, f0: Option<F0Track>) -> Commands {
        Commands {
            deck: vec![],
            analysis: vec![Msg::Chart {
                serial: self.serial,
                chart: Arc::new(chart.clone()),
                f0: f0.map(Arc::new),
            }],
        }
    }
    pub fn unload(&mut self) -> Commands {
        self.serial += 1;
        self.shared.playing.store(false, Relaxed);
        self.pending = None;
        Commands { deck: vec![DeckCmd::Unload], analysis: vec![Msg::Unload] }
    }
    pub fn set_playing(&mut self, on: bool, now: u64, unix: UnixMs) {
        let pos = self.position(now);
        self.shared.playing.store(on, Relaxed);
        (self.transport.playing, self.transport.position_ms, self.transport.at) = (on, pos, unix);
        if let Some(p) = &mut self.pending {
            // Time spent paused must not count as playback.
            *p = (pos, now);
        }
    }
    pub fn seek(&mut self, ms: f64, now: u64, unix: UnixMs) -> Commands {
        let ms = if ms.is_finite() { ms.max(0.0) } else { 0.0 };
        self.pending = Some((ms, now));
        (self.transport.position_ms, self.transport.at) = (ms, unix);
        Commands { deck: vec![DeckCmd::Seek(ms)], analysis: vec![] }
    }
    pub fn apply(&mut self, t: &Transport, now: u64, unix: UnixMs) -> Commands {
        let old = std::mem::replace(&mut self.transport, t.clone());
        let here = self.position(now);
        let mut deck = vec![];
        let mut analysis = vec![];
        if (t.rate, t.key) != (old.rate, old.key) {
            deck.push(DeckCmd::Tune(Tune::new(t.rate, t.key as f32)));
            self.shared.key.set((t.key as f32).clamp(-12.0, 12.0));
            analysis.push(Msg::Tune { key: t.key, rate: t.rate });
        }
        if let Some(song) = self.song.upgrade() {
            song.set_guide(t.guide_voice);
        }
        let s = &self.shared;
        let gain = |v: f32| if v.is_finite() { v.clamp(0.0, 2.0) } else { 0.0 };
        s.gain[0].set(gain(t.mix.instrumental));
        s.gain[1].set(gain(t.mix.lead));
        s.gain[2].set(gain(t.mix.backing));
        s.mic_gain.set(gain(t.mix.mic));
        // Lead at the same gain as the instrumental is the original balance.
        s.fill_level.set(gain(t.mix.instrumental));
        if t.loop_ms != old.loop_ms {
            deck.push(DeckCmd::Loop(t.loop_ms));
        }
        let (want, was) =
            (wrap(t.position_at(unix), t.loop_ms), wrap(old.position_at(unix), old.loop_ms));
        if (want - was).abs() > SEEK_THRESHOLD_MS && (want - here).abs() > SEEK_THRESHOLD_MS {
            self.pending = Some((want.max(0.0), now));
            deck.push(DeckCmd::Seek(want));
        }
        self.shared.playing.store(t.playing, Relaxed);
        Commands { deck, analysis }
    }
    pub fn set_monitor(&self, m: MonitorMode) {
        self.shared.monitor.store(
            match m {
                // Reverb is late by nature, so it can be added to a directly monitored voice.
                MonitorMode::Hardware => MONITOR_WET,
                MonitorMode::Software => MONITOR_FULL,
                MonitorMode::Off => MONITOR_OFF,
            },
            Relaxed,
        );
    }
}
