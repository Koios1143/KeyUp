//! Decoding and encoding through an ffmpeg process.

use crate::{MlError, Result, TaskCtx, hardware::quiet};
use kara_core::held;
use std::{ffi::OsString, path::Path, process::Stdio};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
};
use tokio_util::sync::CancellationToken;

/// Containers that hold songs. Playlists and the like could make ffmpeg open other files or
/// addresses. The same list as `kara_media::decode::FORMATS`; a test in kara-pipeline compares
/// them.
pub const FORMATS: &str = "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,mp3,flac,wav,w64,ogg,aac,ac3,eac3,avi,asf,mpegts,mpeg,mpegvideo,flv,aiff,ape,wv,tta,tak,caf,dsf,amr,opus,h264,hevc,ivf";
/// Longer recordings are refused, whatever length the file states. The same as
/// `kara_media::decode::MAX_LENGTH_MS`.
pub const MAX_SECONDS: u32 = 30 * 60;

async fn spawn(cmd: &mut Command, cancel: &CancellationToken) -> Result<Child> {
    held::retry(cancel, held::SCAN, |_| {}, || std::future::ready(cmd.spawn())).await.map_err(|e| {
        match e {
            held::Stuck::Io(e) => MlError::Worker(format!("cannot start ffmpeg: {e}")),
            e => e.into(),
        }
    })
}
async fn finish(mut child: Child, what: &str) -> Result<()> {
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut err).await;
    }
    if child.wait().await?.success() {
        return Ok(());
    }
    let err = err.trim().to_string();
    Err(if err.to_lowercase().contains("no space left") {
        MlError::DiskFull(err)
    } else {
        MlError::InvalidInput(format!("ffmpeg {what}: {err}"))
    })
}

/// Interleaved f32 samples. Refuses more than [`MAX_SECONDS`].
pub async fn decode(
    ffmpeg: &Path,
    input: &Path,
    rate: u32,
    channels: u16,
    ctx: &TaskCtx,
) -> Result<Vec<f32>> {
    if !input.is_file() {
        return Err(MlError::InvalidInput(format!("{} does not exist", input.display())));
    }
    let mut cmd = Command::new(ffmpeg);
    let mut file = OsString::from("file:");
    file.push(std::path::absolute(input)?);
    quiet(&mut cmd)
        .args([
            "-v",
            "error",
            "-nostdin",
            "-protocol_whitelist",
            "file,pipe",
            "-format_whitelist",
            FORMATS,
            "-i",
        ])
        .arg(file)
        .args([
            "-map",
            "0:a:0",
            "-t",
            &(MAX_SECONDS + 1).to_string(),
            "-f",
            "f32le",
            "-ac",
            &channels.to_string(),
            "-ar",
            &rate.to_string(),
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn(&mut cmd, &ctx.cancel).await?;
    let mut out = child.stdout.take().ok_or_else(|| MlError::Internal("no stdout".into()))?;
    let mut bytes = Vec::new();
    tokio::select! { _ = ctx.cancel.cancelled() => return Err(MlError::Cancelled), r = out.read_to_end(&mut bytes) => { r?; } }
    drop(out);
    finish(child, "decode").await?;
    // Encoders round up to whole frames, so half a second more is still the same song.
    if bytes.len() as u64 / 4
        > (u64::from(MAX_SECONDS) * 2 + 1) * u64::from(rate) / 2 * u64::from(channels)
    {
        return Err(MlError::InvalidInput("longer than 30 minutes".into()));
    }
    Ok(bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

/// Number of 48 kHz frames, which every stem has to match.
pub async fn frames_48k(ffmpeg: &Path, input: &Path, ctx: &TaskCtx) -> Result<u64> {
    Ok(decode(ffmpeg, input, 48_000, 1, ctx).await?.len() as u64)
}

/// Writes stereo 48 kHz 24-bit FLAC with exactly `frames` frames. The file appears only when
/// complete.
pub async fn encode_flac(
    ffmpeg: &Path,
    interleaved: &[f32],
    rate: u32,
    frames: u64,
    out: &Path,
) -> Result<()> {
    let tmp = out.with_extension("part.flac");
    let mut cmd = Command::new(ffmpeg);
    quiet(&mut cmd)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "f32le",
            "-ac",
            "2",
            "-ar",
            &rate.to_string(),
            "-i",
            "-",
            "-af",
            &format!("aresample=48000,apad=whole_len={frames},atrim=end_sample={frames}"),
            "-c:a",
            "flac",
            "-sample_fmt",
            "s32",
            "-bits_per_raw_sample",
            "24",
        ])
        .arg(&tmp)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = spawn(&mut cmd, &Default::default()).await?;
    let mut stdin = child.stdin.take().ok_or_else(|| MlError::Internal("no stdin".into()))?;
    let mut buf = Vec::with_capacity(1 << 18);
    for chunk in interleaved.chunks(1 << 16) {
        buf.clear();
        for s in chunk {
            buf.extend_from_slice(&s.to_le_bytes())
        }
        // A broken pipe means ffmpeg failed; its own message in `finish` says why.
        if stdin.write_all(&buf).await.is_err() {
            break;
        }
    }
    let _ = stdin.shutdown().await;
    drop(stdin);
    if let Err(e) = finish(child, "encode").await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    tokio::fs::rename(&tmp, out).await?;
    Ok(())
}

/// Moves stretches (ms, in order, not overlapping) from `from` to `to`, with short fades. Together
/// they sound as before.
pub async fn shift(
    ffmpeg: &Path,
    to: &Path,
    from: &Path,
    spans: &[(u32, u32)],
    out: [&Path; 2],
    ctx: &TaskCtx,
) -> Result<()> {
    const FADE: f64 = 0.03;
    // 1 inside the stretches and 0 outside. Stepping every 64 samples is too fine to hear.
    let gain = spans
        .iter()
        .map(|(a, b)| {
            format!(
                "clip((t-{:.3})/{FADE}\\,0\\,1)*clip(({:.3}-t)/{FADE}\\,0\\,1)",
                f64::from(*a) / 1000.0,
                f64::from(*b) / 1000.0
            )
        })
        .collect::<Vec<_>>()
        .join("+");
    let graph = format!(
        "[1:a]aformat=sample_fmts=fltp,asetnsamples=n=64:p=0,asplit[x][y];[x]volume=volume={gain}:eval=frame:precision=float[m];[y]volume=volume=1-({gain}):eval=frame:precision=float[b];[0:a]aformat=sample_fmts=fltp,asetnsamples=n=64:p=0[a];[a][m]amix=inputs=2:normalize=0:duration=first[l]"
    );
    let tmp = out.map(|o| o.with_extension("part.flac"));
    let mut cmd = Command::new(ffmpeg);
    quiet(&mut cmd)
        .args(["-v", "error", "-y", "-i"])
        .arg(to)
        .arg("-i")
        .arg(from)
        .args(["-filter_complex", &graph]);
    for (pad, f) in ["[l]", "[b]"].iter().zip(&tmp) {
        cmd.args(["-map", pad, "-c:a", "flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24"])
            .arg(f);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let child = spawn(&mut cmd, &ctx.cancel).await?;
    let done = tokio::select! { r = finish(child, "encode") => r, _ = ctx.cancel.cancelled() => Err(MlError::Cancelled) };
    if let Err(e) = done {
        for f in &tmp {
            let _ = tokio::fs::remove_file(f).await;
        }
        return Err(e);
    }
    for (f, o) in tmp.iter().zip(out) {
        tokio::fs::rename(f, o).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn moves_a_stretch_to_the_other_track() {
        let ff = Path::new("ffmpeg");
        if !std::process::Command::new(ff)
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            eprintln!("skipped: ffmpeg is not available");
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let ctx = TaskCtx::new(Default::default(), |_| {});
        let tone = |hz: f32| {
            (0..48_000 * 3)
                .flat_map(|i| [(i as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() * 0.25; 2])
                .collect::<Vec<f32>>()
        };
        let p = |n: &str| d.path().join(n);
        for (n, hz) in [("a.flac", 220.0), ("b.flac", 330.0)] {
            encode_flac(ff, &tone(hz), 48_000, 144_000, &p(n)).await.unwrap();
        }
        shift(
            ff,
            &p("a.flac"),
            &p("b.flac"),
            &[(500, 1000), (2000, 2500)],
            [&p("c.flac"), &p("d.flac")],
            &ctx,
        )
        .await
        .unwrap();
        let read = async |n: &str| decode(ff, &p(n), 48_000, 1, &ctx).await.unwrap();
        let (a, b, c, e) = (
            read("a.flac").await,
            read("b.flac").await,
            read("c.flac").await,
            read("d.flac").await,
        );
        assert_eq!((c.len(), e.len()), (144_000, 144_000));
        // Nothing is lost or added, and each stretch is only in one of them.
        assert!((0..a.len()).all(|i| (a[i] + b[i] - c[i] - e[i]).abs() < 1e-3));
        let peak = |x: &[f32], s: f32, t: f32| {
            x[(s * 48e3) as usize..(t * 48e3) as usize].iter().fold(0f32, |m, v| m.max(v.abs()))
        };
        assert!(
            peak(&e, 0.55, 0.95) < 1e-4 && peak(&e, 2.05, 2.45) < 1e-4 && peak(&e, 1.1, 1.9) > 0.2
        );
        assert!(
            (0..a.len())
                .filter(|i| !(20_000..52_000).contains(i) && !(92_000..124_000).contains(i))
                .all(|i| (a[i] - c[i]).abs() < 1e-4)
        );
    }

    /// Needs ffmpeg on PATH, like the tests of kara-media.
    #[tokio::test]
    async fn only_songs_of_a_sensible_length() {
        let d = tempfile::tempdir().unwrap();
        let (ff, ctx) = (Path::new("ffmpeg"), TaskCtx::detached());
        let make = async |args: &[&str], to: &Path| {
            assert!(
                quiet(&mut Command::new(ff))
                    .args(["-v", "error", "-y"])
                    .args(args)
                    .arg(to)
                    .status()
                    .await
                    .unwrap()
                    .success()
            )
        };
        let ok = d.path().join("ok.flac");
        make(&["-f", "lavfi", "-i", "sine=440:d=2"], &ok).await;
        assert_eq!(decode(ff, &ok, 16_000, 2, &ctx).await.unwrap().len(), 64_000);
        // Nothing in this file says how long it is.
        let long = d.path().join("long.mkv");
        make(
            &[
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=8000:cl=mono:d=3600",
                "-c:a",
                "libopus",
                "-b:a",
                "6k",
                "-f",
                "matroska",
                "-live",
                "1",
            ],
            &long,
        )
        .await;
        assert!(
            matches!(decode(ff, &long, 8000, 1, &ctx).await, Err(MlError::InvalidInput(e)) if e.contains("30 minutes"))
        );
        // A playlist that points somewhere else.
        let list = d.path().join("list.flac");
        std::fs::write(
            &list,
            format!(
                "#EXTM3U\n#EXT-X-TARGETDURATION:10\n#EXTINF:10,\n{}\n#EXT-X-ENDLIST\n",
                ok.display()
            ),
        )
        .unwrap();
        assert!(matches!(decode(ff, &list, 8000, 1, &ctx).await, Err(MlError::InvalidInput(_))));
        std::fs::write(
            &list,
            format!(
                "ffconcat version 1.0\nfile '{}'\n",
                ok.display().to_string().replace('\\', "/")
            ),
        )
        .unwrap();
        assert!(matches!(decode(ff, &list, 8000, 1, &ctx).await, Err(MlError::InvalidInput(_))));
    }
}
