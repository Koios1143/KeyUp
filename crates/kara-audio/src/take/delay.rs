//! How far a recorded voice and the song are apart, see `kara_dsp::Leak` and `kara_dsp::sung_lag`.

use super::*;
use kara_core::{DelayBy, F0Track, TakeDelay};
use kara_dsp::{Leak, PitchDetector, sung_lag};

/// What [`Voice::delay_ms`] accepts.
const MOST_MS: f64 = 500.0;
/// Singers are early or late by themselves. Only from here on it is certain that the devices have a
/// part in it.
const HABIT_MS: f64 = 60.0;
/// When the voice is this far from the music that the same microphone picked up, one of the two is
/// something else.
const ODD_MS: f64 = 150.0;

/// Music in another key or at another speed takes much longer to make than to compare, so then this
/// much has to do, in frames.
const ENOUGH: i64 = 72 * SAMPLE_RATE as i64;
const PIECE: usize = BLOCK * 16;

/// Finds the `delay_ms` that puts a voice in its place. Takes one to two seconds for a song of 4
/// minutes.
pub fn delay(
    paths: &SongPaths,
    raw: &Path,
    melody: Option<&F0Track>,
    meta: &VoiceMeta,
    progress: &mut Progress,
) -> Result<TakeDelay> {
    let slots = paths.slots().ok_or(Error::NoStems)?;
    let file = pick(&slots, Stem::Instrumental).ok_or(Error::NoStems)?;
    let rate = speed(meta);
    let total = frames(raw)?.min((frames(&file.path)? as f64 / rate) as i64);
    let mono = |x: &[f32]| x.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5).collect::<Vec<_>>();
    let mut step = |at: i64| {
        if progress(at as f32 / total.max(1) as f32) { Ok(()) } else { Err(Error::Cancelled) }
    };
    let (mut a, mut b) = (vec![0.0f32; PIECE * 2], vec![0.0f32; PIECE * 2]);

    // Where the microphone was on, and what was sung.
    let (mut detector, mut pitch, mut on) =
        (PitchDetector::new(SAMPLE_RATE as f32), vec![], vec![]);
    let mut voice = Tape::open(raw)?;
    for at in (0..total).step_by(PIECE) {
        voice.read(at, &mut a)?;
        if a.iter().any(|s| *s != 0.0) {
            on.push(at);
        }
        detector.push(&mono(&a), &mut pitch);
        step(at / 4)?;
    }
    let keys = Keys::new(meta);
    let plain = keys.0.iter().all(|k| Tune { rate, key: k.1 }.plain());
    let (from, to) = if plain {
        (0, total)
    } else {
        on.get(on.len() / 5).map_or((0, 0), |s| (*s, total.min(s + ENOUGH)))
    };

    let mut leak = Leak::new();
    let (mut voice, mut song) =
        (Tape::open(raw)?, StemSource::new(file, Stem::Instrumental, meta)?);
    song.at = from;
    for at in (from..to).step_by(PIECE) {
        voice.read(at, &mut a)?;
        song.fill(&mut b)?;
        leak.push(&mono(&a), &mono(&b));
        step(total / 4 + (at - from) / 4 * 3)?;
    }
    let sung = melody.filter(|m| m.hop_ms > 0.0).and_then(|m| {
        let at = |ms: f64| {
            m.cents
                .get((ms * rate / m.hop_ms as f64).round() as usize)
                .filter(|c| **c > 0)
                .map(|c| *c as f32 / 100.0 + keys.at((ms * SR / 1000.0) as i64))
        };
        sung_lag(&pitch, at)
    });
    let leaked = leak.finish();
    tracing::debug!("delay: {leaked:?} {sung:?}");
    let sung = sung.filter(|s| s.is_clear()).map(|s| s.lag_ms);
    let found = match (leaked.filter(|l| l.is_clear()).map(|l| l.lag_ms), sung) {
        (Some(l), Some(s)) if (l - s).abs() > ODD_MS => None,
        (Some(l), _) => Some((l, DelayBy::Speaker)),
        (None, Some(s)) if s.abs() >= HABIT_MS => Some((s, DelayBy::Singing)),
        _ => None,
    };
    let found = found.filter(|f| f.0.abs() <= MOST_MS);
    Ok(TakeDelay {
        delay_ms: found.map(|f| -f.0.round() as f32 + 0.0),
        sure: found.is_some_and(|f| f.1 == DelayBy::Speaker),
        by: found.map(|f| f.1),
    })
}

#[cfg(test)]
#[path = "delay_tests.rs"]
mod tests;
