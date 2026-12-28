//! Sound effects: decode, limit the length and save as FLAC. Re-encoding leaves no metadata such as
//! title or cover art.
use crate::error::{ApiResult, AppError};
use kara_core::ErrorCode;
use std::io::Cursor;
use symphonia::core::{
    codecs::audio::AudioDecoderOptions,
    errors::Error,
    formats::{TrackType, probe::Hint},
    io::MediaSourceStream,
};

/// Maximum length in seconds.
pub const MAX_S: f64 = 10.0;
/// One FLAC block: 4096 samples, two channels.
const BLOCK: usize = 4096 * 2;
fn bad(m: impl std::fmt::Display) -> AppError {
    AppError::new(
        ErrorCode::SkinSound,
        format!("sounds must be FLAC, WAV, MP3, M4A or Ogg Vorbis: {m}"),
    )
}

/// Returns the FLAC and its length in milliseconds.
pub fn encode(bytes: Vec<u8>) -> ApiResult<(Vec<u8>, f64)> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(&Hint::new(), mss, Default::default(), Default::default())
        .map_err(bad)?;
    let track = format.default_track(TrackType::Audio).ok_or_else(|| bad("no audio"))?;
    let id = track.id;
    let params =
        track.codec_params.as_ref().and_then(|p| p.audio()).ok_or_else(|| bad("unknown codec"))?;
    let rate = params
        .sample_rate
        .filter(|r| (8000..=96_000).contains(r))
        .ok_or_else(|| bad("sample rate"))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(bad)?;
    let most = (MAX_S * rate as f64) as usize + rate as usize / 10;
    let (mut raw, mut pcm): (Vec<f32>, Vec<i32>) = (vec![], vec![]);
    loop {
        // When the end of the file is slightly truncated, use what decodes before it.
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(bad(e)),
        };
        if packet.track_id != id {
            continue;
        }
        let audio = match decoder.decode(&packet) {
            Ok(a) => a,
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(bad(e)),
        };
        let ch = audio.spec().channels().count();
        if ch == 0 || audio.spec().rate() != rate {
            return Err(bad("the format changes inside the file"));
        }
        raw.resize(audio.samples_interleaved(), 0.0);
        audio.copy_to_slice_interleaved(&mut raw);
        // Mono is copied to both sides; multichannel keeps only the first two.
        for f in raw.chunks_exact(ch) {
            for s in [f[0], f[1.min(ch - 1)]] {
                pcm.push((s.clamp(-1.0, 1.0) * 32767.0) as i32);
            }
        }
        if pcm.len() > most * 2 + BLOCK * 3 {
            break;
        }
    }
    // Trim trailing silence first, so repeated export and import does not keep making it longer.
    while pcm.ends_with(&[0, 0]) {
        pcm.truncate(pcm.len() - 2);
    }
    if pcm.len() > most * 2 {
        return Err(AppError::new(ErrorCode::SkinSound, "sounds can be 10 seconds at most"));
    }
    if pcm.is_empty() {
        return Err(bad("no audio"));
    }
    let ms = pcm.len() as f64 / 2.0 * 1000.0 / rate as f64;
    // Some decoders cannot read a FLAC with only one block, so pad the end with silence to fill
    // whole blocks.
    pcm.resize((pcm.len().div_ceil(BLOCK) + 1) * BLOCK, 0);
    Ok((crate::demo::synth::flac(&pcm, rate).map_err(AppError::internal)?, ms))
}
