//! Maps an endless "virtual" stream to song frames, with loop and chorus jumps spliced in.
//!
//! The stretcher and the direct path both read the virtual stream, so jumps are sample-exact and
//! crossfaded no matter what speed or key is in use.

use crate::source::SongAudio;
use std::collections::VecDeque;

const LOOP_FADE: i64 = 480; // 10 ms
const CHORUS_FADE: i64 = 9600; // 200 ms
pub const MIN_LOOP: i64 = 4800;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Segment {
    /// First virtual frame, and the song frame it plays.
    v: i64,
    s: i64,
    /// Length of the crossfade that ends at `v`.
    fade: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rule {
    pub loop_frames: Option<(i64, i64)>,
    /// Play only these regions.
    pub regions: Vec<(i64, i64)>,
}

pub struct Timeline {
    segs: VecDeque<Segment>,
    /// Decided but not yet read, so it can still change.
    next: Option<Segment>,
    rule: Rule,
    /// Virtual frame at which the last region ends.
    stop: Option<i64>,
    /// End of the furthest read.
    high: i64,
}

impl Timeline {
    pub fn new(start: i64, rule: Rule) -> Self {
        let mut t = Self { segs: VecDeque::from([Segment { v: 0, s: start, fade: 0 }]), next: None, rule, stop: None, high: 0 };
        t.plan();
        t
    }
    /// Where playback should actually begin when asked for `s`.
    pub fn entry(rule: &Rule, s: i64) -> i64 {
        if let Some((a, b)) = rule.loop_frames {
            return if (a..b).contains(&s) { s } else { a };
        }
        match rule.regions.iter().find(|r| s < r.1) {
            Some(r) => s.max(r.0),
            None => rule.regions.first().map_or(s, |r| r.0),
        }
    }
    fn plan(&mut self) {
        let last = *self.segs.back().expect("never empty");
        self.stop = None;
        self.next = None;
        let jump = |at: i64, to: i64, fade: i64| Segment { v: last.v + at - last.s, s: to, fade: fade.min((at - last.s) / 2).max(0) };
        if let Some((a, b)) = self.rule.loop_frames {
            if last.s < b {
                self.next = Some(jump(b, a, LOOP_FADE.min((b - a) / 4)));
            }
        } else if let Some(i) = self.rule.regions.iter().position(|r| last.s < r.1) {
            let end = self.rule.regions[i].1;
            match self.rule.regions.get(i + 1) {
                Some(r) => self.next = Some(jump(end, r.0, CHORUS_FADE)),
                None => self.stop = Some(last.v + end - last.s),
            }
        }
    }
    /// Commits every jump that a read up to `v_end` touches.
    fn extend(&mut self, v_end: i64) {
        while let Some(n) = self.next {
            if v_end <= n.v - n.fade {
                break;
            }
            self.segs.push_back(n);
            self.plan();
        }
    }
    /// Switches rules without interrupting playback. False if a jump after `head_v` is already
    /// baked into audio that was read ahead; the caller must then restart.
    pub fn set_rule(&mut self, rule: Rule, head_v: f64) -> bool {
        if rule == self.rule {
            return true;
        }
        let here = self.song_frame(head_v) as i64;
        if self.segs.back().is_some_and(|s| (s.v - s.fade) as f64 > head_v) || Self::entry(&rule, here) != here {
            return false;
        }
        let old = std::mem::replace(&mut self.rule, rule);
        self.plan();
        // The new jump must still lie ahead of everything that was read.
        if self.next.is_some_and(|n| (n.v - n.fade) < self.high) {
            self.rule = old;
            self.plan();
            return false;
        }
        true
    }
    /// Song frame (fractional) heard at virtual position `v`.
    pub fn song_frame(&self, v: f64) -> f64 {
        let s = self.segs.iter().rev().find(|s| s.v as f64 <= v).unwrap_or(&self.segs[0]);
        s.s as f64 + (v - s.v as f64)
    }
    /// Virtual position after which there is only silence.
    pub fn end(&self, song: &SongAudio) -> Option<i64> {
        if self.next.is_some() {
            return None;
        }
        let last = self.segs.back()?;
        let end = song.frames();
        let natural = if end == i64::MAX { None } else { Some(last.v + end - last.s) };
        match (self.stop, natural) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
    /// Fills `out` (six interleaved channels) from virtual frame `v0`. False if not decoded yet.
    pub fn read(&mut self, song: &SongAudio, v0: i64, out: &mut [f32]) -> bool {
        out.fill(0.0);
        let v1 = v0 + (out.len() / 6) as i64;
        self.extend(v1);
        self.high = self.high.max(v1);
        let stop = self.stop.unwrap_or(i64::MAX);
        for (i, seg) in self.segs.iter().enumerate() {
            // A segment sounds from the start of its fade-in to the end of the next one's.
            let next = self.segs.get(i + 1);
            let from = if i == 0 { i64::MIN } else { seg.v - seg.fade };
            let to = next.map_or(stop, |n| n.v);
            let (a, b) = (from.max(v0), to.min(v1));
            if a >= b {
                continue;
            }
            let start = seg.s + (a - seg.v);
            if !song.ready(start + (b - a)) {
                return false;
            }
            let env = |k: usize| {
                let v = a + k as i64;
                let up = if i > 0 && v < seg.v { ramp(v - (seg.v - seg.fade), seg.fade) } else { 1.0 };
                let down = match next {
                    Some(n) if v >= n.v - n.fade => ramp(n.v - v, n.fade),
                    None if stop.saturating_sub(v) < LOOP_FADE => (stop - v) as f32 / LOOP_FADE as f32,
                    _ => 1.0,
                };
                up * down
            };
            song.mix_into(start, &mut out[(a - v0) as usize * 6..(b - v0) as usize * 6], env);
        }
        true
    }
    /// Drops segments that ended before `v`.
    pub fn prune(&mut self, v: i64) {
        while self.segs.len() > 1 && self.segs[1].v < v {
            self.segs.pop_front();
        }
    }
}

/// Equal-power fade: unrelated material keeps its loudness.
fn ramp(i: i64, n: i64) -> f32 {
    if n <= 0 { 1.0 } else { (std::f32::consts::FRAC_PI_2 * (i as f32 / n as f32).clamp(0.0, 1.0)).sin() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(n: usize) -> std::sync::Arc<SongAudio> {
        let s: Vec<f32> = (0..n).flat_map(|i| [(i % 30000) as f32 / 32768.0; 2]).collect();
        SongAudio::from_samples([Some(&s), None, None], &[])
    }
    fn at(t: &mut Timeline, s: &SongAudio, v: i64) -> i64 {
        let mut o = [0.0; 6];
        assert!(t.read(s, v, &mut o));
        (o[0] * 32768.0).round() as i64
    }
    #[test]
    fn loop_is_sample_exact() {
        let s = song(30000);
        let mut t = Timeline::new(1000, Rule { loop_frames: Some((5000, 15000)), regions: vec![] });
        assert_eq!(at(&mut t, &s, 0), 1000);
        assert_eq!(at(&mut t, &s, 13000), 14000);
        assert_eq!(at(&mut t, &s, 14000), 5000);
        assert_eq!(at(&mut t, &s, 24000), 5000);
        assert_eq!(at(&mut t, &s, 123_999 - 10_000 + 4000), 5000 + (117_999 - 14000) % 10000);
        assert_eq!(t.song_frame(24000.5), 5000.5);
        assert_eq!(t.end(&s), None);
    }
    #[test]
    fn regions_chain_and_stop() {
        let s = song(90000);
        let rule = Rule { loop_frames: None, regions: vec![(10000, 40000), (60000, 80000)] };
        assert_eq!(Timeline::entry(&rule, 0), 10000);
        assert_eq!(Timeline::entry(&rule, 50000), 60000);
        assert_eq!(Timeline::entry(&rule, 85000), 10000);
        let mut t = Timeline::new(10000, rule);
        assert_eq!(t.end(&s), None);
        assert_eq!(at(&mut t, &s, 30001), 60001 % 30000);
        assert_eq!(t.end(&s), Some(50000));
        assert_eq!(at(&mut t, &s, 50001), 0);
    }
    #[test]
    fn rule_changes_only_when_nothing_was_baked_in() {
        let s = song(90000);
        let mut t = Timeline::new(0, Rule::default());
        at(&mut t, &s, 10000);
        assert!(t.set_rule(Rule { loop_frames: Some((2000, 20000)), regions: vec![] }, 5000.0));
        assert!(!t.set_rule(Rule { loop_frames: Some((2000, 9000)), regions: vec![] }, 5000.0), "already read past the end");
        assert!(!t.set_rule(Rule { loop_frames: Some((30000, 40000)), regions: vec![] }, 5000.0), "head is outside");
        at(&mut t, &s, 20001);
        assert!(!t.set_rule(Rule::default(), 19000.0), "jump already read");
        assert!(t.set_rule(Rule::default(), 20500.0));
        assert_eq!(t.end(&s), Some(90000 + 18000));
    }
}
