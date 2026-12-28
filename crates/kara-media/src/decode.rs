//! ffmpeg/ffprobe as separate processes: decoding, remuxing, loudness and waveform.

use crate::error::{MediaError, Result, says_disk_full};
use crate::process::{Output, RunOptions, command, run, run_lines, run_with};
use crate::tools::Ffmpeg;
use kara_core::ErrorCode;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

pub const SAMPLE_RATE: u32 = 48_000;
pub const TARGET_LUFS: f32 = -16.0;
/// Gain never pushes the true peak above this.
pub const PEAK_LIMIT_DB: f32 = -1.0;

/// Containers we accept. Playlists (m3u8, concat, …) are left out because they can point at other
/// files.
pub const FORMATS: &str = "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,mp3,flac,wav,w64,ogg,aac,ac3,eac3,avi,asf,mpegts,mpeg,mpegvideo,flv,aiff,ape,wv,tta,tak,caf,dsf,amr,opus,h264,hevc,ivf";

pub type ProgressFn<'a> = &'a (dyn Fn(f32) + Send + Sync);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoStream {
    pub index: u32,
    pub codec: String,
    pub pix_fmt: String,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub start_s: f64,
    /// The file asks the player to turn the picture, as phones do.
    pub rotated: bool,
    /// Brightness beyond that of ordinary screens (HLG or PQ).
    pub hdr: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioStream {
    pub index: u32,
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u32,
    pub start_s: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FileProbe {
    pub format: String,
    pub duration_ms: Option<u32>,
    /// First real video stream; embedded cover art is reported in `cover_index`.
    pub video: Option<VideoStream>,
    pub audio: Option<AudioStream>,
    pub cover_index: Option<u32>,
    /// Container tags with lowercase keys.
    pub tags: std::collections::BTreeMap<String, String>,
}

/// `file:` keeps names such as `concat:x` or `http://…` from being read as something other than a
/// file.
fn file_arg(p: &Path) -> Result<OsString> {
    let abs = std::path::absolute(p)?;
    let mut s = OsString::from("file:");
    s.push(abs);
    Ok(s)
}

fn input(cmd: &mut Command, p: &Path) -> Result<()> {
    cmd.args(["-max_pixels", &MAX_PIXELS.to_string()]);
    cmd.args(["-protocol_whitelist", "file,pipe", "-format_whitelist", FORMATS, "-i"])
        .arg(file_arg(p)?);
    Ok(())
}

fn ffmpeg(f: &Ffmpeg, background: bool) -> Command {
    let mut c = command(&f.ffmpeg, background);
    c.args(["-hide_banner", "-nostdin", "-nostats", "-loglevel", "error"]);
    c
}

/// Songs longer than this are refused.
pub const MAX_LENGTH_MS: u32 = 30 * 60_000;
/// 8K. A small file can state any size, and every decoded picture needs memory for all of it.
pub const MAX_PIXELS: u64 = 36_000_000;
/// DSD512 has 2.8 MHz. Converting from higher rates takes ever larger tables.
const MAX_RATE: u32 = 3_000_000;
const MAX_CHANNELS: u32 = 64;
/// Second barrier behind the limits above. A song with a gap of 28 minutes needs 0.8 GB, everything
/// else far less.
const MEMORY: u64 = 1536 << 20;
/// Converting 8K to 4K needs 3.4 GB with the number of threads we allow.
const VIDEO_MEMORY: u64 = 5 << 30;
/// Each one that decodes holds pictures of its own.
const DECODE_THREADS: &str = "4";

/// Ends the output a second after the limit. A file may state a wrong length or none at all, and
/// hours of silence take next to no space. `skipped_s` is the time before the first picture when
/// timestamps are kept.
fn capped(c: &mut Command, skipped_s: f64) {
    c.args(["-t", &format!("{:.3}", f64::from(MAX_LENGTH_MS) / 1000.0 + 1.0 + skipped_s.max(0.0))]);
}

fn too_long() -> MediaError {
    MediaError::invalid("longer than 30 minutes")
}

fn too_large(v: &VideoStream) -> Result<()> {
    if u64::from(v.width) * u64::from(v.height) > MAX_PIXELS {
        Err(MediaError::unsupported("the picture is larger than 8K"))
    } else {
        Ok(())
    }
}

/// Maps an ffmpeg failure to a code. Text comes from ffmpeg's stderr.
fn check(out: Output, what: &str) -> Result<Output> {
    let text = out.stderr.to_ascii_lowercase();
    // Without enough memory for a gap, ffmpeg leaves it out and goes on. Everything after it would
    // be too early.
    if out.success && !text.contains("failed to compensate for timestamp") {
        return Ok(out);
    }
    let code = if says_disk_full(&text) {
        ErrorCode::DiskFull
    } else if [
        "invalid data found",
        "not in allowed list",
        "not on whitelist",
        "could not find codec",
        "matches no streams",
        "decoder not found",
        "unknown format",
        "moov atom not found",
        "no decoder",
        "error opening input",
        "decoding requested, but no decoder",
        "cannot allocate memory",
        "failed to compensate",
        "exceeds specified max pixel count",
    ]
    .iter()
    .any(|n| text.contains(n))
    {
        ErrorCode::UnsupportedFormat
    } else {
        ErrorCode::Internal
    };
    let tail =
        out.stderr.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("no details").to_owned();
    Err(MediaError::new(code, format!("{what}: {tail}")))
}

fn number(v: &serde_json::Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok()).filter(|n| n.is_finite())
}

fn ratio(v: &serde_json::Value) -> f32 {
    v.as_str()
        .and_then(|s| s.split_once('/'))
        .and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)))
        .filter(|(_, b)| *b > 0.0)
        .map_or(0.0, |(a, b)| a / b)
}

pub async fn probe(f: &Ffmpeg, path: &Path) -> Result<FileProbe> {
    if !path.is_file() {
        return Err(MediaError::new(ErrorCode::NotFound, "file does not exist"));
    }
    let mut c = command(&f.ffprobe, false);
    c.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-max_pixels",
        &MAX_PIXELS.to_string(),
        "-protocol_whitelist",
        "file,pipe",
        "-format_whitelist",
        FORMATS,
        "-of",
        "json",
        "-show_format",
        "-show_streams",
        "-i",
    ])
    .arg(file_arg(path)?);
    let out = check(
        run(
            c,
            RunOptions {
                timeout: Some(Duration::from_secs(60)),
                memory: Some(MEMORY),
                ..Default::default()
            },
        )
        .await?,
        "ffprobe",
    )
    .map_err(|mut e| {
        // Whatever ffprobe cannot open is not usable media for us.
        if e.code == ErrorCode::Internal {
            e.code = ErrorCode::UnsupportedFormat;
        }
        e
    })?;
    Ok(parse_probe(&serde_json::from_slice(&out.stdout)?))
}

fn parse_probe(v: &serde_json::Value) -> FileProbe {
    let mut p = FileProbe {
        format: v["format"]["format_name"].as_str().unwrap_or_default().to_owned(),
        ..Default::default()
    };
    let mut longest = number(&v["format"]["duration"]).unwrap_or(0.0);
    let mut add_tags = |t: &serde_json::Value| {
        for (k, v) in t.as_object().into_iter().flatten() {
            if let Some(s) = v.as_str() {
                p.tags.entry(k.to_ascii_lowercase()).or_insert_with(|| s.to_owned());
            }
        }
    };
    add_tags(&v["format"]["tags"]);
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    for s in v["streams"].as_array().into_iter().flatten() {
        let index = s["index"].as_u64().unwrap_or(0) as u32;
        let start_s = number(&s["start_time"]).unwrap_or(0.0);
        longest = longest.max(number(&s["duration"]).unwrap_or(0.0));
        match s["codec_type"].as_str() {
            Some("video") if s["disposition"]["attached_pic"].as_u64() == Some(1) => {
                p.cover_index.get_or_insert(index);
            }
            Some("video") if p.video.is_none() => {
                let avg = ratio(&s["avg_frame_rate"]);
                p.video = Some(VideoStream {
                    index,
                    codec: text(&s["codec_name"]),
                    pix_fmt: text(&s["pix_fmt"]),
                    width: s["width"].as_u64().unwrap_or(0) as u32,
                    height: s["height"].as_u64().unwrap_or(0) as u32,
                    fps: if avg > 0.0 { avg } else { ratio(&s["r_frame_rate"]) },
                    start_s,
                    rotated: s["side_data_list"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|d| number(&d["rotation"]).is_some_and(|r| r != 0.0)),
                    hdr: matches!(s["color_transfer"].as_str(), Some("smpte2084" | "arib-std-b67")),
                });
            }
            Some("audio") if p.audio.is_none() => {
                // Ogg keeps its tags on the stream.
                add_tags(&s["tags"]);
                p.audio = Some(AudioStream {
                    index,
                    codec: text(&s["codec_name"]),
                    sample_rate: number(&s["sample_rate"]).unwrap_or(0.0) as u32,
                    channels: s["channels"].as_u64().unwrap_or(0) as u32,
                    start_s,
                });
            }
            _ => {}
        }
    }
    p.duration_ms = (longest > 0.0).then(|| (longest * 1000.0).round().min(u32::MAX as f64) as u32);
    p
}

/// Runs ffmpeg writing to `dest`; the file is removed unless everything went well.
async fn write_file(
    mut c: Command,
    memory: u64,
    dest: &Path,
    duration_ms: Option<u32>,
    what: &str,
    progress: ProgressFn<'_>,
    cancel: &CancellationToken,
) -> Result<()> {
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p)?;
    }
    c.args(["-progress", "pipe:1", "-y"]).arg(file_arg(dest)?);
    let guard = RemoveOnDrop(Some(dest.to_owned()));
    let out = run_lines(
        c,
        RunOptions {
            cancel: Some(cancel),
            idle_timeout: Some(Duration::from_secs(180)),
            background: true,
            memory: Some(memory),
            ..Default::default()
        },
        |line| {
            if let (Some(us), Some(total)) = (
                line.strip_prefix("out_time_us=").and_then(|n| n.trim().parse::<f64>().ok()),
                duration_ms.filter(|d| *d > 0),
            ) {
                progress((us / 1000.0 / f64::from(total)).clamp(0.0, 1.0) as f32);
            }
        },
    )
    .await?;
    check(out, what)?;
    // ffmpeg can report success after writing nothing.
    if std::fs::metadata(dest).map_or(0, |m| m.len()) == 0 {
        return Err(MediaError::unsupported(format!("{what}: no output")));
    }
    guard.keep();
    progress(1.0);
    Ok(())
}

struct RemoveOnDrop(Option<PathBuf>);
impl RemoveOnDrop {
    fn keep(mut self) {
        self.0 = None;
    }
}
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodedAudio {
    pub path: PathBuf,
    pub duration_ms: u32,
}

/// Decodes the first audio stream to 48 kHz stereo FLAC. Refuses more than [`MAX_LENGTH_MS`].
///
/// `zero_s` is the source time that becomes sample 0: earlier audio is cut, and a late start is
/// filled with silence. Use [`VideoOutput::zero_s`] so that audio and video start together;
/// `None` starts at the first sample. Encoder priming is skipped by the decoder.
pub async fn decode_to_flac(
    f: &Ffmpeg,
    src: &Path,
    dest: &Path,
    zero_s: Option<f64>,
    progress: ProgressFn<'_>,
    cancel: &CancellationToken,
) -> Result<DecodedAudio> {
    let info = probe(f, src).await?;
    let audio = info.audio.as_ref().ok_or_else(|| MediaError::unsupported("no audio stream"))?;
    if audio.sample_rate > MAX_RATE || audio.channels > MAX_CHANNELS {
        return Err(MediaError::unsupported(format!(
            "{} Hz with {} channels",
            audio.sample_rate, audio.channels
        )));
    }
    write_file(
        decode_command(f, src, &info.format, audio, zero_s)?,
        MEMORY,
        dest,
        info.duration_ms,
        "decode",
        progress,
        cancel,
    )
    .await?;
    let duration_ms = flac_duration_ms(dest)?;
    if duration_ms == 0 {
        let _ = std::fs::remove_file(dest);
        return Err(MediaError::unsupported("audio stream is empty"));
    }
    if duration_ms > MAX_LENGTH_MS {
        let _ = std::fs::remove_file(dest);
        return Err(too_long());
    }
    Ok(DecodedAudio { path: dest.to_owned(), duration_ms })
}

fn decode_command(
    f: &Ffmpeg,
    src: &Path,
    format: &str,
    audio: &AudioStream,
    zero_s: Option<f64>,
) -> Result<Command> {
    let mut c = ffmpeg(f, true);
    // Keep source timestamps, otherwise ffmpeg shifts the file so that its earliest stream is at
    // zero.
    c.arg("-copyts");
    input(&mut c, src)?;
    let shift = match zero_s {
        // Plain audio files have no timeline of their own; an MP3 "starting" at 25 ms is encoder
        // delay.
        Some(z) => format!(
            "asetpts=PTS-({:.6})/TB",
            if plain_audio(format) { z + audio.start_s } else { z }
        ),
        None => "asetpts=PTS-STARTPTS".to_owned(),
    };
    // async=1 only fills gaps and trims overlaps; it never stretches the sound. It keeps the whole
    // filling in memory, so everything beyond the limit goes first, and the sound has its final,
    // smaller format by then.
    let end = f64::from(MAX_LENGTH_MS) / 1000.0 + 1.0;
    let filter = format!(
        "{shift},atrim=end={end},aresample={SAMPLE_RATE},aformat=sample_fmts=s16:channel_layouts=stereo,aresample={SAMPLE_RATE}:async=1:first_pts=0"
    );
    c.args([
        "-map",
        &format!("0:{}", audio.index),
        "-vn",
        "-sn",
        "-dn",
        "-map_metadata",
        "-1",
        "-af",
        &filter,
        "-ac",
        "2",
        "-c:a",
        "flac",
        "-compression_level",
        "5",
    ]);
    capped(&mut c, 0.0);
    c.args(["-f", "flac"]);
    Ok(c)
}

fn plain_audio(format: &str) -> bool {
    matches!(
        format,
        "mp3"
            | "aac"
            | "ogg"
            | "flac"
            | "wav"
            | "w64"
            | "aiff"
            | "ape"
            | "wv"
            | "tta"
            | "tak"
            | "dsf"
    )
}

/// AAC in MP4, ready to be copied into a video. The edit list says how much of the start belongs to
/// the encoder.
pub async fn encode_aac(
    f: &Ffmpeg,
    src: &Path,
    dest: &Path,
    cancel: &CancellationToken,
) -> Result<()> {
    let mut c = ffmpeg(f, false);
    input(&mut c, src)?;
    c.args([
        "-map",
        "0:a:0",
        "-vn",
        "-map_metadata",
        "-1",
        "-c:a",
        "aac",
        "-b:a",
        "256k",
        "-movflags",
        "+faststart",
        "-f",
        "mp4",
        "-y",
    ])
    .arg(file_arg(dest)?);
    check(
        run(
            c,
            RunOptions {
                cancel: Some(cancel),
                timeout: Some(Duration::from_secs(900)),
                memory: Some(MEMORY),
                ..Default::default()
            },
        )
        .await?,
        "encode the mix",
    )?;
    Ok(())
}

/// Reads the length from the FLAC header, which is exact.
fn flac_duration_ms(p: &Path) -> Result<u32> {
    use std::io::Read;
    let mut h = [0u8; 42];
    std::fs::File::open(p)?.read_exact(&mut h)?;
    let rate = u64::from(h[18]) << 12 | u64::from(h[19]) << 4 | u64::from(h[20]) >> 4;
    let samples =
        u64::from(h[21] & 0x0f) << 32 | u64::from(u32::from_be_bytes([h[22], h[23], h[24], h[25]]));
    if &h[..4] != b"fLaC" || rate == 0 {
        return Err(MediaError::internal("bad FLAC header"));
    }
    Ok((samples * 1000 / rate) as u32)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoOutput {
    pub path: PathBuf,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub transcoded: bool,
    /// Source time shown at 0 in the new file. Pass this to [`decode_to_flac`].
    pub zero_s: f64,
}

/// Codecs every current browser plays from an MP4 file.
pub fn browser_playable(v: &VideoStream) -> bool {
    let eight_bit = matches!(v.pix_fmt.as_str(), "yuv420p" | "yuvj420p" | "nv12");
    match v.codec.as_str() {
        "h264" => eight_bit,
        "vp9" | "av1" => eight_bit || v.pix_fmt == "yuv420p10le",
        _ => false,
    }
}

/// Copies the video stream into an MP4 that starts playing before it is fully loaded, without
/// sound. Converts to H.264 only when browsers cannot play the original. `max_height` applies to
/// conversions.
pub async fn remux_video(
    f: &Ffmpeg,
    src: &Path,
    dest: &Path,
    max_height: u32,
    progress: ProgressFn<'_>,
    cancel: &CancellationToken,
) -> Result<VideoOutput> {
    let info = probe(f, src).await?;
    let v = info.video.clone().ok_or_else(|| MediaError::unsupported("no video stream"))?;
    let copy = browser_playable(&v);
    make_mp4(f, src, dest, &info, &v, copy, max_height, progress, cancel).await
}

/// A looping background from any video that ffmpeg can read, e.g. HEVC in the `.mov` file of a
/// phone: H.264 in MP4, without sound, at most 1080 pixels on the shorter side. H.264 that already
/// fits is copied, which takes no time. Longer than [`MAX_LENGTH_MS`] is refused.
pub async fn background_video(
    f: &Ffmpeg,
    src: &Path,
    dest: &Path,
    progress: ProgressFn<'_>,
    cancel: &CancellationToken,
) -> Result<VideoOutput> {
    let info = probe(f, src).await?;
    let v = info.video.clone().ok_or_else(|| MediaError::unsupported("no video stream"))?;
    if info.duration_ms.is_some_and(|d| d > MAX_LENGTH_MS) {
        return Err(too_long());
    }
    let copy = v.codec == "h264"
        && browser_playable(&v)
        && !v.rotated
        && !v.hdr
        && v.width.min(v.height) <= BACKGROUND_HEIGHT;
    make_mp4(f, src, dest, &info, &v, copy, BACKGROUND_HEIGHT, progress, cancel).await
}
const BACKGROUND_HEIGHT: u32 = 1080;

#[allow(clippy::too_many_arguments)]
async fn make_mp4(
    f: &Ffmpeg,
    src: &Path,
    dest: &Path,
    info: &FileProbe,
    v: &VideoStream,
    copy: bool,
    max_height: u32,
    progress: ProgressFn<'_>,
    cancel: &CancellationToken,
) -> Result<VideoOutput> {
    too_large(v)?;
    let base = |c: &mut Command| -> Result<()> {
        c.args(["-threads", DECODE_THREADS]);
        input(c, src)?;
        c.args([
            "-map",
            &format!("0:{}", v.index),
            "-an",
            "-sn",
            "-dn",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
        ]);
        Ok(())
    };
    let tail = ["-movflags", "+faststart", "-f", "mp4"];
    if copy {
        let mut c = ffmpeg(f, true);
        c.arg("-copyts");
        base(&mut c)?;
        // The first picture goes to 0, whatever other streams the source has.
        c.args(["-c:v", "copy", "-output_ts_offset", &format!("{:.6}", -v.start_s)]);
        capped(&mut c, v.start_s);
        c.args(tail);
        match write_file(c, MEMORY, dest, info.duration_ms, "remux", progress, cancel).await {
            Ok(()) => return finish_video(f, dest, v, false).await,
            Err(e) if matches!(e.code, ErrorCode::Cancelled | ErrorCode::DiskFull) => {
                return Err(e);
            }
            Err(e) => tracing::warn!("copying the video stream failed, converting instead: {e}"),
        }
    }
    // Longer side counts for portrait videos, and H.264 needs even sizes.
    let scale = format!(
        "setpts=PTS-STARTPTS,scale=w='if(gt(iw,ih),-2,min(iw,{max_height}))':h='if(gt(iw,ih),min(ih,{max_height}),-2)',scale=trunc(iw/2)*2:trunc(ih/2)*2"
    );
    let plain = format!("{scale},format=yuv420p");
    let encoders = h264_encoders(f).await?;
    let mut ways: Vec<_> = encoders.iter().map(|e| (&plain, e)).collect();
    let sdr = format!("{scale},{SDR}");
    if v.hdr && has_filters(f, &["zscale", "tonemap"]).await? {
        // Files with incomplete colour information cannot be converted; then the plain way has to
        // do.
        ways.splice(0..0, encoders.iter().map(|e| (&sdr, e)));
    }
    let mut last = MediaError::unsupported("this ffmpeg has no H.264 encoder");
    for (filter, (encoder, args)) in ways {
        let mut c = ffmpeg(f, true);
        base(&mut c)?;
        c.args([
            "-vf",
            filter,
            "-fps_mode",
            "cfr",
            "-r",
            if v.fps > 31.0 { "60" } else { "30" },
            "-c:v",
            encoder,
        ])
        .args(*args)
        .args(["-g", "120"]);
        capped(&mut c, 0.0);
        c.args(tail);
        match write_file(c, VIDEO_MEMORY, dest, info.duration_ms, "convert", progress, cancel).await
        {
            Ok(()) => return finish_video(f, dest, v, true).await,
            Err(e) if matches!(e.code, ErrorCode::Cancelled | ErrorCode::DiskFull) => {
                return Err(e);
            }
            Err(e) => {
                tracing::debug!("{encoder}: {e}");
                last = e;
            }
        }
    }
    Err(last)
}

/// From HLG or PQ to the colours and brightness of ordinary screens. Without it the picture looks
/// grey.
const SDR: &str = "zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,tonemap=mobius:param=0.6:desat=0:peak=4.93,zscale=t=bt709:m=bt709:r=tv,format=yuv420p";

async fn has_filters(f: &Ffmpeg, names: &[&str]) -> Result<bool> {
    let mut c = ffmpeg(f, false);
    c.arg("-filters");
    let out = run(c, RunOptions { timeout: Some(Duration::from_secs(30)), ..Default::default() })
        .await?
        .check("ffmpeg -filters")?;
    let list = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok(names.iter().all(|n| list.split_whitespace().any(|w| w == *n)))
}

async fn finish_video(
    f: &Ffmpeg,
    dest: &Path,
    src: &VideoStream,
    transcoded: bool,
) -> Result<VideoOutput> {
    let out = probe(f, dest)
        .await?
        .video
        .ok_or_else(|| MediaError::internal("converted file has no video"))?;
    Ok(VideoOutput {
        path: dest.to_owned(),
        zero_s: src.start_s - out.start_s,
        codec: out.codec,
        width: out.width,
        height: out.height,
        fps: out.fps,
        transcoded,
    })
}

/// Encoders to try in order. LGPL builds have no libx264, so hardware and OpenH264 follow.
async fn h264_encoders(f: &Ffmpeg) -> Result<Vec<(&'static str, &'static [&'static str])>> {
    const ALL: [(&str, &[&str]); 7] = [
        ("libx264", &["-preset", "veryfast", "-crf", "21", "-threads", "12"]),
        ("h264_videotoolbox", &["-q:v", "60"]),
        ("h264_qsv", &["-global_quality", "23"]),
        ("h264_nvenc", &["-preset", "p4", "-cq", "23", "-b:v", "0"]),
        ("h264_amf", &["-rc", "cqp", "-qp_i", "22", "-qp_p", "24"]),
        ("libopenh264", &["-b:v", "6M", "-maxrate", "8M", "-threads", "12"]),
        ("h264_mf", &["-b:v", "6M"]),
    ];
    let mut c = ffmpeg(f, false);
    c.arg("-encoders");
    let out = run(c, RunOptions { timeout: Some(Duration::from_secs(30)), ..Default::default() })
        .await?
        .check("ffmpeg -encoders")?;
    let list = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok(ALL.into_iter().filter(|(n, _)| list.split_whitespace().any(|w| w == *n)).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Loudness {
    /// EBU R128 integrated loudness; −70 means silence.
    pub integrated_lufs: f32,
    pub range_lu: f32,
    pub true_peak_db: f32,
    /// Apply on playback to reach [`TARGET_LUFS`].
    pub gain_db: f32,
}

pub fn gain_for(integrated_lufs: f32, true_peak_db: f32) -> f32 {
    if integrated_lufs <= -69.0 || !integrated_lufs.is_finite() {
        return 0.0;
    }
    let wanted = TARGET_LUFS - integrated_lufs;
    let headroom = if true_peak_db.is_finite() { PEAK_LIMIT_DB - true_peak_db } else { wanted };
    // Turning down is always allowed; turning up stops at the peak limit.
    let gain = if wanted > 0.0 { wanted.min(headroom.max(0.0)) } else { wanted };
    (gain * 100.0).round() / 100.0
}

pub async fn loudness(f: &Ffmpeg, src: &Path, cancel: &CancellationToken) -> Result<Loudness> {
    let mut c = command(&f.ffmpeg, true);
    c.args(["-hide_banner", "-nostdin", "-nostats", "-loglevel", "info"]);
    input(&mut c, src)?;
    c.args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-af", "ebur128=peak=true:framelog=quiet"]);
    capped(&mut c, 0.0);
    c.args(["-f", "null", "-"]);
    let out = check(
        run(
            c,
            RunOptions {
                cancel: Some(cancel),
                timeout: Some(Duration::from_secs(900)),
                background: true,
                memory: Some(MEMORY),
                ..Default::default()
            },
        )
        .await?,
        "loudness",
    )?;
    parse_loudness(&out.stderr).ok_or_else(|| MediaError::internal("loudness summary missing"))
}

fn parse_loudness(stderr: &str) -> Option<Loudness> {
    let summary = &stderr[stderr.rfind("Summary:")?..];
    let value = |label: &str| {
        summary.lines().find_map(|l| {
            l.trim().strip_prefix(label)?.split_whitespace().next().map(|n| {
                if n.contains("inf") { f32::NEG_INFINITY } else { n.parse().unwrap_or(f32::NAN) }
            })
        })
    };
    let integrated = value("I:")?;
    let peak = value("Peak:")?;
    Some(Loudness {
        integrated_lufs: integrated.max(-70.0),
        range_lu: value("LRA:").filter(|v| v.is_finite()).unwrap_or(0.0),
        true_peak_db: peak.max(-120.0),
        gain_db: gain_for(integrated, peak),
    })
}

/// Peak per slice for drawing a waveform: 0 is silence, 255 the loudest point of the file.
pub async fn waveform(
    f: &Ffmpeg,
    src: &Path,
    points: usize,
    cancel: &CancellationToken,
) -> Result<Vec<u8>> {
    const RATE: usize = 8000;
    const FINE: usize = 80; // 10 ms
    if points == 0 {
        return Ok(Vec::new());
    }
    let mut c = ffmpeg(f, true);
    input(&mut c, src)?;
    c.args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-ac", "1", "-ar", &RATE.to_string()]);
    capped(&mut c, 0.0);
    c.args(["-f", "s16le", "pipe:1"]);
    let mut fine: Vec<u16> = Vec::new();
    let (mut peak, mut n) = (0u16, 0usize);
    let mut half: Option<u8> = None;
    let out = run_with(
        c,
        RunOptions {
            cancel: Some(cancel),
            idle_timeout: Some(Duration::from_secs(120)),
            background: true,
            memory: Some(MEMORY),
            ..Default::default()
        },
        |chunk: &[u8]| {
            for &b in chunk {
                let Some(low) = half.take() else {
                    half = Some(b);
                    continue;
                };
                peak = peak.max(i16::from_le_bytes([low, b]).unsigned_abs());
                n += 1;
                if n == FINE {
                    fine.push(peak);
                    (peak, n) = (0, 0);
                }
            }
            Ok(())
        },
    )
    .await?;
    check(out, "waveform")?;
    if n > 0 {
        fine.push(peak);
    }
    Ok(shrink_peaks(&fine, points))
}

fn shrink_peaks(fine: &[u16], points: usize) -> Vec<u8> {
    let top = f32::from(fine.iter().copied().max().unwrap_or(0).max(1));
    if fine.is_empty() {
        return vec![0; points];
    }
    (0..points)
        .map(|i| {
            let a = (i * fine.len() / points).min(fine.len() - 1);
            let b = ((i + 1) * fine.len() / points).clamp(a + 1, fine.len());
            let p = fine[a..b].iter().copied().max().unwrap_or(0);
            (f32::from(p) / top * 255.0).round() as u8
        })
        .collect()
}

/// Saves one picture from the file: embedded cover art, or a video frame at `at_s`.
pub async fn extract_picture(
    f: &Ffmpeg,
    src: &Path,
    stream: u32,
    at_s: Option<f64>,
    dest: &Path,
    cancel: &CancellationToken,
) -> Result<()> {
    let mut c = ffmpeg(f, false);
    if let Some(t) = at_s {
        c.args(["-ss", &format!("{t:.3}")]);
    }
    c.args(["-threads", "1"]);
    input(&mut c, src)?;
    c.args([
        "-map",
        &format!("0:{stream}"),
        "-frames:v",
        "1",
        "-update",
        "1",
        "-vf",
        "scale='min(1000,iw)':-2",
        "-c:v",
        "mjpeg",
        "-pix_fmt",
        "yuvj420p",
        "-q:v",
        "3",
        "-f",
        "image2",
    ]);
    write_file(c, MEMORY, dest, None, "picture", &|_| {}, cancel).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_reaches_target_without_clipping() {
        assert_eq!(gain_for(-20.0, -10.0), 4.0);
        assert_eq!(gain_for(-20.0, -3.0), 2.0);
        assert_eq!(gain_for(-8.0, 0.5), -8.0);
        assert_eq!(gain_for(-20.0, 0.3), 0.0);
        assert_eq!(gain_for(-70.0, f32::NEG_INFINITY), 0.0);
    }

    #[test]
    fn reads_loudness_summary() {
        let s = "noise\n[Parsed_ebur128_0 @ 0] Summary:\n\n  Integrated loudness:\n    I:         -23.0 LUFS\n    Threshold: -33.0 LUFS\n\n  Loudness range:\n    LRA:         5.1 LU\n\n  True peak:\n    Peak:       -9.5 dBFS\n";
        assert_eq!(
            parse_loudness(s),
            Some(Loudness {
                integrated_lufs: -23.0,
                range_lu: 5.1,
                true_peak_db: -9.5,
                gain_db: 7.0
            })
        );
        assert_eq!(
            parse_loudness("Summary:\n I: -70.0 LUFS\n LRA: 0.0 LU\n Peak: -inf dBFS")
                .map(|l| l.gain_db),
            Some(0.0)
        );
        assert_eq!(parse_loudness("nothing"), None);
    }

    #[test]
    fn waveform_always_has_the_requested_length() {
        assert_eq!(shrink_peaks(&[], 4), [0, 0, 0, 0]);
        assert_eq!(shrink_peaks(&[100, 50], 4), [255, 255, 128, 128]);
        assert_eq!(shrink_peaks(&[1, 2, 3, 4, 10, 6], 3), [51, 102, 255]);
        assert_eq!(shrink_peaks(&vec![7; 12345], 800).len(), 800);
    }

    /// A second of sound, then nothing for `gap_s`, then another second. Needs ffmpeg on PATH.
    async fn with_gap(dir: &Path, gap_s: u32) -> PathBuf {
        let out = dir.join(format!("{gap_s}.mkv"));
        let mut c = command("ffmpeg", false);
        c.args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=440:d=2:r=44100",
            "-af",
            &format!("asetpts='PTS+if(gte(T,1),{gap_s}/TB,0)'"),
            "-c:a",
            "flac",
        ])
        .arg(&out);
        run(c, RunOptions::default()).await.unwrap().check("test file").unwrap();
        out
    }

    #[tokio::test]
    async fn gaps_do_not_fill_the_memory() {
        let d = tempfile::tempdir().unwrap();
        let f = Ffmpeg { ffmpeg: "ffmpeg".into(), ffprobe: "ffprobe".into() };
        let never = CancellationToken::new();
        let out = d.path().join("out.flac");
        // The same command with far less memory than usual. Half the hour in the final format would
        // be 340 MB.
        let within = async |src: &Path, zero_s, mb: u64| {
            let p = probe(&f, src).await.unwrap();
            let c = decode_command(&f, src, &p.format, p.audio.as_ref().unwrap(), zero_s).unwrap();
            write_file(c, mb << 20, &out, None, "decode", &|_| {}, &never)
                .await
                .map(|()| flac_duration_ms(&out).unwrap())
        };
        let hour = with_gap(d.path(), 3600).await;
        assert!(
            within(&hour, None, 128).await.unwrap().abs_diff(1000) < 100,
            "the second before the gap"
        );
        // Sound that only starts after an hour.
        assert_eq!(within(&hour, Some(-3600.0), 128).await.unwrap(), 0);
        // The barrier works: a permitted gap needs more than this.
        let e = within(&with_gap(d.path(), 1700).await, None, 128).await;
        if cfg!(any(windows, target_os = "linux")) {
            assert_eq!(e.unwrap_err().code, ErrorCode::UnsupportedFormat);
        }
        // It is enough for what we accept.
        let all = decode_to_flac(&f, &d.path().join("1700.mkv"), &out, None, &|_| {}, &never)
            .await
            .unwrap();
        assert!(all.duration_ms.abs_diff(1_702_000) < 100, "{all:?}");
    }

    #[test]
    fn cover_art_is_not_a_video() {
        let v = serde_json::json!({"format": {"format_name": "mp3", "duration": "10.5", "tags": {"TITLE": "t"}}, "streams": [
            {"index": 0, "codec_type": "audio", "codec_name": "mp3", "sample_rate": "44100", "channels": 2, "start_time": "0.025"},
            {"index": 1, "codec_type": "video", "codec_name": "mjpeg", "disposition": {"attached_pic": 1}}]});
        let p = parse_probe(&v);
        assert!(p.video.is_none());
        assert_eq!(
            (p.cover_index, p.duration_ms, p.tags["title"].as_str()),
            (Some(1), Some(10_500), "t")
        );
    }
}
