//! Charts and audio synthesis for the demo songs. Melodies are generated from random numbers with a
//! fixed seed.
use super::songs::DemoSong;
use anyhow::{Context, anyhow};
use flacenc::{component::BitRepr, error::Verify};
use kara_core::*;
use pinyin::ToPinyin;
use std::{collections::BTreeMap, f32::consts::TAU, path::Path};

pub const RATE: u32 = 48_000;
pub struct Rng(pub u64);
impl Rng {
    pub fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.bits() % n
    }
    pub fn unit(&mut self) -> f32 {
        (self.bits() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// Approximately normal distribution with standard deviation 1.
    pub fn normal(&mut self) -> f32 {
        (0..6).map(|_| self.unit()).sum::<f32>() * 1.414 - 4.242
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}
fn hangul(c: char) -> Option<String> {
    let i = (c as u32).checked_sub(0xac00).filter(|i| *i < 11172)? as usize;
    const A: [&str; 19] = [
        "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t",
        "p", "h",
    ];
    const B: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo",
        "we", "wi", "yu", "eu", "ui", "i",
    ];
    const C: [&str; 28] = [
        "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "l", "l", "m", "p",
        "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
    ];
    Some(format!("{}{}{}", A[i / 588], B[i % 588 / 28], C[i % 28]))
}
/// Splits into the smallest coloring units and adds readings. Times are filled in later.
fn tokens(text: &str, lang: Lang) -> Vec<Token> {
    let mut out: Vec<(String, Option<String>)> = vec![];
    let mut it = text.chars().peekable();
    let mut fresh = true;
    while let Some(c) = it.next() {
        if c == '{' {
            let r: String = it.by_ref().take_while(|c| *c != '}').collect();
            if let Some(l) = out.last_mut() {
                l.1 = Some(r);
            }
            continue;
        }
        let small = matches!(
            c,
            'ゃ' | 'ゅ'
                | 'ょ'
                | 'っ'
                | 'ー'
                | 'ャ'
                | 'ュ'
                | 'ョ'
                | 'ッ'
                | 'ァ'
                | 'ィ'
                | 'ゥ'
                | 'ェ'
                | 'ォ'
        );
        let join = !is_word(c) || (lang == Lang::En && !fresh) || small;
        match out.last_mut() {
            Some(l) if join => l.0.push(c),
            _ => out.push((c.to_string(), None)),
        }
        // Combined readings such as `昨日{きのう}`: the kanji before the reading belong to the same unit
        if it.peek() == Some(&'{') && out.len() >= 2 {
            let n = out.len();
            let kanji = |s: &str| s.chars().all(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
            if out[n - 2].1.is_none() && kanji(&out[n - 2].0) && kanji(&out[n - 1].0) {
                let (t, _) = out.remove(n - 1);
                out[n - 2].0.push_str(&t);
            }
        }
        fresh = c.is_whitespace();
    }
    out.into_iter()
        .map(|(text, mut ruby)| {
            let first = text.chars().next();
            let roman = match lang {
                Lang::Ja => {
                    Some(wana_kana::ConvertJapanese::to_romaji(ruby.as_deref().unwrap_or(&text)))
                }
                Lang::Ko => first.and_then(hangul),
                Lang::Zh => {
                    ruby = first.and_then(|c| c.to_pinyin()).map(|p| p.with_tone().to_string());
                    None
                }
                _ => None,
            };
            Token { text, start_ms: 0, end_ms: 0, ruby, roman, confidence: 0.97 }
        })
        .collect()
}

pub struct Composed {
    pub chart: Chart,
    pub duration_ms: u32,
    pub sections: Vec<Section>,
    chords: Vec<[i32; 3]>,
    beat_ms: f64,
    root: i32,
}
pub fn compose(s: &DemoSong, id: &str, seed: u64) -> Composed {
    let mut rng = Rng(seed);
    let beat = 60_000.0 / s.bpm as f64;
    let scale: [i32; 7] = if s.minor { [0, 2, 3, 5, 7, 8, 10] } else { [0, 2, 4, 5, 7, 9, 11] };
    let degree = |d: i32| s.root + scale[d.rem_euclid(7) as usize] + 12 * d.div_euclid(7);
    let progression: [i32; 4] =
        [[0, 5, 3, 4], [0, 4, 5, 3], [5, 3, 0, 4], [0, 3, 5, 4]][rng.below(4) as usize];
    let (intro, gap) = (8.0, 8.0);
    let half = s.lines.len() / 2;
    let (mut lines, mut notes) = (vec![], vec![]);
    let mut at = intro;
    for (i, raw) in s.lines.iter().enumerate() {
        if i == half {
            at += gap;
        }
        let (part, raw) = if let Some(r) = raw.strip_prefix("B:") {
            (Part::B, r)
        } else if let Some(r) = raw.strip_prefix("=:") {
            (Part::All, r)
        } else {
            (Part::A, *raw)
        };
        let (text, translation) = raw.split_once('|').map_or((raw, None), |(a, b)| (a, Some(b)));
        let mut toks = tokens(text, s.lang);
        let n = toks.len().max(1);
        // The earlier characters are spread evenly within 5.5 beats, and the last one is stretched
        // to beat 7.
        let step = (5.5 / n as f64).min(1.0);
        let chorus = i >= half;
        let mut d = progression[i % 4] + if chorus { 4 } else { 2 };
        for (k, t) in toks.iter_mut().enumerate() {
            let from = at + step * k as f64;
            let to = if k + 1 == n {
                (from + step * 2.0).max(at + 7.0).min(at + 7.4)
            } else {
                from + step
            };
            let gap = if k + 1 == n { 0.0 } else { 0.04 };
            (t.start_ms, t.end_ms) = ((from * beat) as u32, ((to - gap) * beat) as u32);
            notes.push(Note {
                start_ms: t.start_ms,
                end_ms: t.end_ms,
                midi: degree(d) as f32,
                part,
                line: Some(i as u32),
                token: Some(k as u32),
                confidence: 0.9 + rng.unit() * 0.1,
            });
            d += [-2, -1, -1, 0, 0, 1, 1, 2][rng.below(8) as usize];
            d = d.clamp(-1, 9);
            if k + 2 == n {
                d = progression[i % 4].rem_euclid(5) + if chorus { 2 } else { 0 };
            }
        }
        lines.push(Line {
            id: format!("l{}", i + 1),
            start_ms: toks[0].start_ms,
            end_ms: toks[n - 1].end_ms,
            part,
            background: false,
            spoken: None,
            tokens: toks,
            translations: translation
                .map(|t| BTreeMap::from([("zh-Hant".to_string(), t.to_string())]))
                .unwrap_or_default(),
            origin: LyricOrigin::User,
            confidence: 0.95,
        });
        at += 8.0;
    }
    let total = at + 4.0;
    let ms = |b: f64| (b * beat) as u32;
    let mid = intro + half as f64 * 8.0;
    let sections = vec![
        Section { kind: SectionKind::Intro, start_ms: 0, end_ms: ms(intro) },
        Section { kind: SectionKind::Verse, start_ms: ms(intro), end_ms: ms(mid) },
        Section { kind: SectionKind::Solo, start_ms: ms(mid), end_ms: ms(mid + gap) },
        Section { kind: SectionKind::Chorus, start_ms: ms(mid + gap), end_ms: ms(at) },
        Section { kind: SectionKind::Outro, start_ms: ms(at), end_ms: ms(total) },
    ];
    let chords = (0..(total / 4.0).ceil() as usize)
        .map(|b| {
            let d = progression[(b / 2) % 4];
            [degree(d) - 12, degree(d + 2) - 12, degree(d + 4) - 12]
        })
        .collect();
    Composed {
        chart: Chart {
            version: PACKAGE_VERSION,
            song_id: id.into(),
            lines,
            notes,
            offset_ms: 0,
            beats_ms: (0..total as u32).map(|b| ms(b as f64)).collect(),
            downbeats_ms: (0..total as u32).step_by(4).map(|b| ms(b as f64)).collect(),
        },
        duration_ms: ms(total),
        sections,
        chords,
        beat_ms: beat,
        root: s.root,
    }
}
pub fn f0(c: &Composed) -> F0Track {
    let n = c.duration_ms as usize / 10;
    let (mut cents, mut rms) = (vec![0u16; n], vec![-60i8; n]);
    for note in &c.chart.notes {
        for i in (note.start_ms as usize / 10)..(note.end_ms as usize / 10).min(n) {
            let t = (i * 10) as f32 - note.start_ms as f32;
            let vib = if t > 350.0 { (t / 1000.0 * 5.5 * TAU).sin() * 25.0 } else { 0.0 };
            cents[i] = (note.midi * 100.0 + vib) as u16;
            rms[i] = -18;
        }
    }
    F0Track { hop_ms: 10.0, cents, rms_db: rms }
}

fn hz(midi: f32) -> f32 {
    440.0 * 2f32.powf((midi - 69.0) / 12.0)
}
/// Adds one note into the buffer. `harmonics` are the volumes of the overtones.
#[allow(clippy::too_many_arguments)]
fn tone(
    buf: &mut [f32],
    start_ms: f64,
    end_ms: f64,
    midi: f32,
    gain: f32,
    harmonics: &[f32],
    vibrato: bool,
    decay: f32,
) {
    let sr = RATE as f32;
    let (a, b) = (
        (start_ms * RATE as f64 / 1000.0) as usize,
        ((end_ms * RATE as f64 / 1000.0) as usize).min(buf.len()),
    );
    if a >= b {
        return;
    }
    let (f, len) = (hz(midi), (b - a) as f32 / sr);
    let table: Vec<f32> = (0..1024)
        .map(|i| {
            harmonics
                .iter()
                .enumerate()
                .map(|(h, g)| g * (TAU * (h + 1) as f32 * i as f32 / 1024.0).sin())
                .sum()
        })
        .collect();
    let mut phase = 0f32;
    for (i, x) in buf[a..b].iter_mut().enumerate() {
        let t = i as f32 / sr;
        let bend = if vibrato && t > 0.35 { 1.0 + 0.0144 * (TAU * 5.5 * t).sin() } else { 1.0 };
        phase = (phase + f * bend / sr).fract();
        let env = (t / 0.015).min(1.0)
            * ((len - t) / 0.03).clamp(0.0, 1.0)
            * if decay > 0.0 { (-t * decay).exp() } else { 1.0 };
        *x += gain * env * table[(phase * 1024.0) as usize & 1023];
    }
}
fn encode(path: &Path, left: &[f32], right: &[f32]) -> anyhow::Result<u64> {
    let q = |x: f32| (x.clamp(-0.98, 0.98) * 32767.0) as i32;
    let pcm: Vec<i32> = left.iter().zip(right).flat_map(|(l, r)| [q(*l), q(*r)]).collect();
    let flac = flac(&pcm, RATE)?;
    crate::util::write_atomic(path, &flac)?;
    Ok(flac.len() as u64)
}
/// 16-bit stereo, left and right interleaved.
pub(crate) fn flac(pcm: &[i32], rate: u32) -> anyhow::Result<Vec<u8>> {
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|(_, e)| anyhow!("flac config: {e}"))?;
    let src = flacenc::source::MemSource::from_samples(pcm, 2, 16, rate as usize);
    let stream = flacenc::encode_with_fixed_block_size(&config, src, config.block_size)
        .map_err(|e| anyhow!("flac encode: {e:?}"))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).map_err(|e| anyhow!("flac write: {e:?}"))?;
    Ok(sink.as_slice().to_vec())
}
/// Synthesizes four audio tracks. Returns (code, file name, bytes).
pub fn render(c: &Composed, dir: &Path) -> anyhow::Result<Vec<(&'static str, String, u64)>> {
    let n = (c.duration_ms as u64 * RATE as u64 / 1000) as usize;
    let (mut lead, mut back, mut left, mut right) =
        (vec![0f32; n], vec![0f32; n], vec![0f32; n], vec![0f32; n]);
    for note in &c.chart.notes {
        let (a, b) = (note.start_ms as f64, note.end_ms as f64);
        tone(&mut lead, a, b, note.midi, 0.22, &[1.0, 0.55, 0.32, 0.18, 0.08], true, 0.0);
        if note.line.is_some_and(|l| l as usize >= c.chart.lines.len() / 2) {
            tone(&mut back, a, b, note.midi - 5.0, 0.09, &[1.0, 0.3, 0.1], true, 0.0);
        }
    }
    for (bar, chord) in c.chords.iter().enumerate() {
        let t0 = bar as f64 * 4.0 * c.beat_ms;
        for beat in 0..8 {
            let t = t0 + beat as f64 * c.beat_ms / 2.0;
            let k = chord[[0, 1, 2, 1, 0, 2, 1, 2][beat]] as f32 + 12.0;
            tone(
                if beat % 2 == 0 { &mut left } else { &mut right },
                t,
                t + c.beat_ms * 1.4,
                k,
                0.09,
                &[1.0, 0.4, 0.15, 0.05],
                false,
                3.5,
            );
        }
        for m in chord {
            tone(&mut left, t0, t0 + 4.0 * c.beat_ms, *m as f32, 0.035, &[1.0, 0.2], false, 0.0);
            tone(
                &mut right,
                t0,
                t0 + 4.0 * c.beat_ms,
                *m as f32 + 0.05,
                0.035,
                &[1.0, 0.2],
                false,
                0.0,
            );
        }
        for b in [0.0, 1.5, 2.0] {
            for side in [&mut left, &mut right] {
                tone(
                    side,
                    t0 + b * c.beat_ms,
                    t0 + (b + 0.9) * c.beat_ms,
                    (chord[0] - 12) as f32,
                    0.13,
                    &[1.0, 0.3, 0.08],
                    false,
                    2.5,
                );
            }
        }
        for b in 0..4 {
            for side in [&mut left, &mut right] {
                tone(
                    side,
                    t0 + b as f64 * c.beat_ms,
                    t0 + b as f64 * c.beat_ms + 140.0,
                    if b % 2 == 0 { 33.0 } else { 76.0 },
                    if b % 2 == 0 { 0.28 } else { 0.04 },
                    &[1.0, 0.1],
                    false,
                    22.0,
                );
            }
        }
    }
    let _ = c.root;
    let mix = |inst: &[f32]| {
        inst.iter().zip(&lead).zip(&back).map(|((i, l), b)| i + l + b).collect::<Vec<f32>>()
    };
    let mut out = vec![];
    for (k, l, r) in [
        ("original", &mix(&left), &mix(&right)),
        ("instrumental", &left, &right),
        ("lead", &lead, &lead),
        ("backing", &back, &back),
    ] {
        let name = format!("{k}.flac");
        out.push((k, name.clone(), encode(&dir.join(name), l, r)?));
    }
    Ok(out)
}
/// Geometric cover art.
pub fn cover(s: &DemoSong, path: &Path, seed: u64) -> anyhow::Result<u64> {
    let rgb = |h: &str| -> [f32; 3] {
        [1, 3, 5]
            .map(|i| u8::from_str_radix(h.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128) as f32)
    };
    let (a, b) = (rgb(s.color), rgb(s.accent));
    let mut rng = Rng(seed);
    let shapes: Vec<(f32, f32, f32)> =
        (0..3).map(|_| (rng.unit(), rng.unit(), 0.12 + rng.unit() * 0.3)).collect();
    let img =
        image::RgbImage::from_fn(800, 800, |x, y| {
            let (u, v) = (x as f32 / 800.0, y as f32 / 800.0);
            let mut m = (v * 0.35).min(1.0);
            for (cx, cy, r) in &shapes {
                let d = ((u - cx).powi(2) + (v - cy).powi(2)).sqrt();
                m += ((r - d) / 0.004).clamp(0.0, 1.0) * 0.32 * (1.0 - v * 0.4);
            }
            image::Rgb([0, 1, 2].map(|i| {
                ((a[i] * (1.0 - m) + b[i] * m) * (1.0 - 0.25 * v)).clamp(0.0, 255.0) as u8
            }))
        });
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&img)?;
    crate::util::write_atomic(path, &out)?;
    Ok(out.len() as u64)
}
/// Generates a gradient background video when the system has ffmpeg.
pub async fn video(s: &DemoSong, dir: &Path, seconds: f64) -> anyhow::Result<u64> {
    let (tmp, out) = (dir.join("video.tmp.mp4"), dir.join("video.mp4"));
    let hex = |c: &str| c.replace('#', "0x");
    let src = format!(
        "gradients=s=1280x720:c0={}:c1={}:c2=0x101014:n=3:speed=0.012:d={seconds:.2}:r=24",
        hex(s.color),
        hex(s.accent)
    );
    let mut c = tokio::process::Command::new("ffmpeg");
    c.args([
        "-nostdin",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        &src,
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "28",
        "-pix_fmt",
        "yuv420p",
        "-threads",
        "2",
        "-movflags",
        "+faststart",
    ])
    .arg(&tmp)
    .stdin(std::process::Stdio::null())
    .kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_4000); // No window, low priority
    let r = tokio::time::timeout(std::time::Duration::from_secs(120), c.output())
        .await
        .context("ffmpeg timeout")??;
    anyhow::ensure!(r.status.success(), "ffmpeg: {}", String::from_utf8_lossy(&r.stderr));
    tokio::fs::rename(&tmp, &out).await?;
    Ok(tokio::fs::metadata(&out).await?.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn charts_are_valid() {
        for (i, s) in super::super::songs::SONGS.iter().enumerate() {
            let c = compose(s, "x", i as u64);
            for (n, w) in c.chart.lines.iter().zip(c.chart.lines.iter().skip(1)) {
                assert!(n.end_ms <= w.start_ms, "{}", s.title);
            }
            assert!(
                c.chart
                    .notes
                    .iter()
                    .all(|n| n.start_ms < n.end_ms && (40.0..85.0).contains(&n.midi)),
                "{}",
                s.title
            );
            assert!((35_000..90_000).contains(&c.duration_ms));
        }
    }
    #[test]
    fn readings() {
        let t = tokens("昨日{きのう}より遠{とお}く", Lang::Ja);
        assert_eq!(
            (t[0].text.as_str(), t[0].ruby.as_deref(), t[0].roman.as_deref()),
            ("昨日", Some("きのう"), Some("kinou"))
        );
        assert_eq!(tokens("a big day", Lang::En).len(), 3);
        assert_eq!(tokens("첫눈", Lang::Ko)[0].roman.as_deref(), Some("cheot"));
    }
}
