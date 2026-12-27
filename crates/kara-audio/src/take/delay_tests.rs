use super::*;
use crate::{flac::Flac, testing::temp_dir};
use kara_core::KeyMark;
use std::f64::consts::TAU;

const SECS: usize = 30;
fn rand(seed: u64) -> impl FnMut() -> f32 {
    let mut s = seed;
    move || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (s >> 40) as f32 / 8388608.0 - 1.0
    }
}
/// Hits and changing chords.
fn song() -> Vec<f32> {
    let (mut n, mut e, mut next, mut hz) = (rand(1), 0.0, 0, [200.0; 3]);
    (0..SECS * 48_000)
        .map(|i| {
            if i == next {
                (e, next) = (0.3, i + 6000 + (n().abs() * 20_000.0) as usize);
                hz = [0; 3].map(|_| 150.0 + n().abs() as f64 * 2000.0);
            }
            e *= 0.9999;
            e * (n() + hz.iter().map(|h| (TAU * h * i as f64 / SR).sin() as f32).sum::<f32>()) * 0.4
        })
        .collect()
}
fn melody() -> F0Track {
    let (mut n, mut cents) = (rand(5), vec![]);
    while cents.len() < SECS * 100 {
        cents.extend(vec![
            (5700.0 + (n().abs() * 14.0).floor() * 100.0) as u16;
            18 + (n().abs() * 50.0) as usize
        ]);
        cents.extend(vec![0; if n() > 0.6 { 40 } else { 0 }]);
    }
    F0Track { hop_ms: 10.0, rms_db: vec![-20; cents.len()], cents }
}
fn sing(m: &F0Track, late_ms: f64, up: f64) -> Vec<f32> {
    let (mut phase, mut level, mut hz) = (0.0f64, 0.0f32, 220.0);
    (0..SECS * 48_000)
        .map(|i| {
            let c = usize::try_from(((i as f64 / 48.0 - late_ms) / 10.0).floor() as i64)
                .ok()
                .and_then(|i| m.cents.get(i))
                .copied()
                .unwrap_or(0);
            if c > 0 {
                hz = 440.0 * 2f64.powf((c as f64 / 100.0 + up - 69.0) / 12.0);
            }
            level += (if c > 0 { 0.2 } else { 0.0 } - level) * 0.002;
            phase += hz / SR;
            (1..5).map(|k| ((TAU * phase * k as f64).sin() / k as f64) as f32).sum::<f32>() * level
        })
        .collect()
}
fn write(p: &Path, x: &[f32]) {
    let mut f = Flac::create(p, 1).unwrap();
    f.write(x.iter().map(|s| pcm(*s))).unwrap();
    f.finish().unwrap();
}
fn late(x: &[f32], ms: f64) -> Vec<f32> {
    let d = (ms * 48.0) as usize;
    [vec![0.0; d], x[..x.len() - d].to_vec()].concat()
}

#[test]
fn speakers_are_exact_and_singing_is_a_hint() {
    let d = temp_dir("delay");
    let (raw, music) = (d.join("raw.flac"), song());
    write(&d.join("instrumental.flac"), &music);
    let (paths, line) = (SongPaths::from_dir(&d), melody());
    let meta = |key: i8| VoiceMeta { rate: 1.0, keys: vec![KeyMark { at_ms: 0.0, key }], fx: None };
    let find = |voice: &[f32], room: Option<&[f32]>, key: i8| {
        write(
            &raw,
            &voice
                .iter()
                .enumerate()
                .map(|(i, v)| v + room.map_or(0.0, |r| r.get(i).unwrap_or(&0.0) * 0.02))
                .collect::<Vec<_>>(),
        );
        delay(&paths, &raw, Some(&line), &meta(key), &mut |_| true).unwrap()
    };
    let speaker = |ms| TakeDelay { delay_ms: Some(ms), sure: true, by: Some(DelayBy::Speaker) };
    let nothing = TakeDelay { delay_ms: None, sure: false, by: None };
    // The singer is 30 ms late, but the devices only 120.
    let heard = late(&music, 120.0);
    assert_eq!(find(&sing(&line, 150.0, 0.0), Some(&heard), 0), speaker(-120.0));
    // In another key.
    let keyed = d.join("keyed.flac");
    assert!(stem(&paths, Stem::Instrumental, &meta(3), &keyed, &mut |_| true).unwrap());
    let (mut dec, mut x) = (open(&keyed).unwrap(), vec![]);
    while dec.next(&mut x).unwrap() {}
    let heard = late(&x.into_iter().step_by(2).collect::<Vec<_>>(), 200.0);
    assert_eq!(find(&sing(&line, 200.0, 3.0), Some(&heard), 3), speaker(-200.0));
    // Headphones.
    let r = find(&sing(&line, 180.0, -9.0), None, 3);
    assert!(
        !r.sure && r.by == Some(DelayBy::Singing) && (r.delay_ms.unwrap() + 180.0).abs() < 15.0,
        "{r:?}"
    );
    assert_eq!(find(&sing(&line, 30.0, 0.0), None, 0), nothing, "just a habit");
    // Something else is playing in the room than what the singer heard.
    assert_eq!(find(&sing(&line, 0.0, 0.0), Some(&late(&music, 400.0)), 0), nothing);
    assert!(matches!(delay(&paths, &raw, None, &meta(0), &mut |_| false), Err(Error::Cancelled)));
    let _ = std::fs::remove_dir_all(d);
}
