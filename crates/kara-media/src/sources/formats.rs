//! Reads yt-dlp's format list and chooses what to download.

use super::{AudioFormat, VideoFormat};
use serde_json::Value;

#[derive(Debug, Clone)]
struct Raw<'a> {
    id: &'a str,
    video: Option<VideoFormat>,
    audio: Option<AudioFormat>,
    hls: bool,
    hdr: bool,
    drc: bool,
    channels: u64,
    language_preference: i64,
    kbps: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub audio: String,
    /// `None` when there is no video or it is the same format as `audio`.
    pub video: Option<String>,
    /// The audio format also contains the picture.
    pub muxed: bool,
    pub audio_bytes: Option<u64>,
    pub video_bytes: Option<u64>,
}

pub fn codec_family(c: &str) -> String {
    let c = c.to_ascii_lowercase();
    let head = c.split('.').next().unwrap_or(&c);
    match head {
        "avc1" | "avc3" | "h264" => "h264",
        "vp9" | "vp09" => "vp9",
        "av01" | "av1" => "av1",
        "hev1" | "hvc1" | "hevc" | "h265" | "dvh1" | "dvhe" => "hevc",
        "mp4a" | "aac" => "aac",
        h => h,
    }
    .to_owned()
}

fn read(formats: &Value) -> Vec<Raw<'_>> {
    // YouTube leaves the codecs of a few experimental formats blank; other sites do so for all of
    // them.
    let blank = |f: &Value| f["vcodec"].is_null() && f["acodec"].is_null();
    let any_known =
        formats.as_array().is_some_and(|l| l.iter().any(|f| !blank(f) && f["ext"] != "mhtml"));
    let set = |v: &Value| v.as_str().filter(|c| *c != "none" && !c.is_empty()).map(codec_family);
    formats
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let id = f["format_id"].as_str()?;
            if f["has_drm"].as_bool() == Some(true) || f["ext"].as_str() == Some("mhtml") {
                return None;
            }
            let protocol = f["protocol"].as_str().unwrap_or_default();
            // Others (rtmp, rtsp, mms, websocket) are live streams, and would not go through a
            // proxy.
            if !protocol.is_empty()
                && !protocol
                    .split('+')
                    .all(|p| ["http", "m3u8", "ism", "f4m"].iter().any(|k| p.starts_with(k)))
            {
                return None;
            }
            let bytes =
                f["filesize"].as_u64().or_else(|| f["filesize_approx"].as_f64().map(|b| b as u64));
            let height = f["height"].as_u64().unwrap_or(0) as u32;
            let width = f["width"].as_u64().unwrap_or(0) as u32;
            let kbps = f["tbr"].as_f64().unwrap_or(0.0) as f32;
            // Sites that list no codecs at all serve ordinary files with both streams.
            let unknown = blank(f) && !any_known;
            let video = set(&f["vcodec"]).or_else(|| {
                (unknown && (height > 0 || f["video_ext"].as_str().is_some_and(|e| e != "none")))
                    .then(|| "unknown".into())
            });
            let audio = set(&f["acodec"]).or_else(|| unknown.then(|| "unknown".into()));
            if video.is_none() && audio.is_none() {
                return None;
            }
            Some(Raw {
                id,
                video: video.map(|codec| VideoFormat {
                    width,
                    height,
                    fps: f["fps"].as_f64().unwrap_or(0.0) as f32,
                    codec,
                    bytes,
                }),
                audio: audio.map(|codec| AudioFormat {
                    codec,
                    kbps: f["abr"].as_f64().filter(|a| *a > 0.0).map_or(kbps, |a| a as f32),
                    bytes,
                }),
                hls: protocol.contains("m3u8"),
                hdr: f["dynamic_range"].as_str().is_some_and(|d| d != "SDR"),
                drc: id.contains("-drc")
                    || f["format_note"].as_str().is_some_and(|n| n.contains("DRC")),
                channels: f["audio_channels"].as_u64().unwrap_or(2),
                language_preference: f["language_preference"].as_i64().unwrap_or(-1),
                kbps,
            })
        })
        .collect()
}

/// How good an audio format sounds, in AAC-equivalent kbit/s.
fn audio_score(a: &AudioFormat) -> f32 {
    let weight = match a.codec.as_str() {
        "flac" | "alac" => 10.0,
        "opus" => 1.35,
        "vorbis" => 1.1,
        "aac" | "unknown" => 1.0,
        "mp3" => 0.8,
        // Object and surround codecs are made for other speaker layouts.
        "iamf" | "ec-3" | "ac-3" | "ac-4" | "mhm1" => 0.1,
        _ => 0.7,
    };
    a.kbps.max(1.0) * weight
}

fn best_audio<'a, 'b>(all: &'b [Raw<'a>]) -> Option<&'b Raw<'a>> {
    all.iter().filter(|f| f.audio.is_some()).max_by(|a, b| {
        let key =
            |f: &Raw| (f.video.is_none(), f.language_preference, !f.drc, f.channels <= 2, !f.hls);
        key(a).cmp(&key(b)).then_with(|| {
            let s = |f: &Raw| f.audio.as_ref().map_or(0.0, audio_score);
            s(a).total_cmp(&s(b))
        })
    })
}

fn best_video<'a, 'b>(all: &'b [Raw<'a>], max: u32) -> Option<&'b Raw<'a>> {
    let q = |f: &Raw| f.video.as_ref().map_or(0, VideoFormat::quality);
    let codec = |f: &Raw| f.video.as_ref().map_or(String::new(), |v| v.codec.clone());
    let videos: Vec<&Raw> = all.iter().filter(|f| f.video.is_some()).collect();
    // When everything is above the limit, take the smallest rather than nothing.
    let limit =
        if videos.iter().any(|f| q(f) <= max) { max } else { videos.iter().map(|f| q(f)).min()? };
    let fits: Vec<&Raw> = videos.into_iter().filter(|f| q(f) <= limit).collect();
    let playable = |f: &&&Raw| matches!(codec(f).as_str(), "h264" | "vp9" | "av1");
    // HEVC and others would have to be converted, so they count only when nothing else exists.
    let pool: Vec<&Raw> = if fits.iter().any(|f| playable(&f)) {
        fits.iter().filter(playable).copied().collect()
    } else {
        fits
    };
    let top = pool.iter().map(|f| q(f)).max()?;
    pool.into_iter().filter(|f| q(f) == top).max_by(|a, b| {
        let key = |f: &Raw| {
            let c = codec(f);
            // Up to 1080p every device decodes H.264; above that VP9 and AV1 are the common ones.
            let preference = match (c.as_str(), top <= 1080) {
                ("h264", true) => 3,
                ("vp9", true) => 2,
                ("av1", true) => 1,
                ("vp9", false) => 3,
                ("av1", false) => 2,
                ("h264", false) => 1,
                _ => 0,
            };
            let fps = f.video.as_ref().map_or(0.0, |v| v.fps);
            (!f.hdr, preference, f.audio.is_none(), !f.hls, fps <= 61.0, fps.round() as u32)
        };
        key(a).cmp(&key(b)).then_with(|| a.kbps.total_cmp(&b.kbps))
    })
}

/// Chooses formats from the `formats` array. `None` when nothing has sound.
pub fn choose(formats: &Value, want_video: bool, max_height: u32) -> Option<Choice> {
    let all = read(formats);
    let audio = best_audio(&all)?;
    let video = if want_video { best_video(&all, max_height) } else { None };
    let muxed = audio.video.is_some();
    let video = video.filter(|v| v.id != audio.id);
    let bytes = |f: &Raw| {
        f.video.as_ref().and_then(|v| v.bytes).or_else(|| f.audio.as_ref().and_then(|a| a.bytes))
    };
    Some(Choice {
        audio: audio.id.to_owned(),
        audio_bytes: bytes(audio),
        video_bytes: video.and_then(bytes),
        video: video.map(|v| v.id.to_owned()),
        muxed,
    })
}

/// Distinct qualities for display, best first.
pub fn describe(formats: &Value) -> (Vec<VideoFormat>, Vec<AudioFormat>) {
    let all = read(formats);
    let mut videos: Vec<VideoFormat> = Vec::new();
    for v in all
        .iter()
        .filter(|f| !f.hls)
        .chain(all.iter().filter(|f| f.hls))
        .filter_map(|f| f.video.clone())
    {
        if !videos.iter().any(|o| {
            o.quality() == v.quality() && o.codec == v.codec && (o.fps > 31.0) == (v.fps > 31.0)
        }) {
            videos.push(v);
        }
    }
    videos.sort_by(|a, b| {
        b.quality().cmp(&a.quality()).then(b.fps.total_cmp(&a.fps)).then(a.codec.cmp(&b.codec))
    });
    let mut audios: Vec<AudioFormat> = Vec::new();
    for a in all
        .iter()
        .filter(|f| f.video.is_none() && !f.drc && f.channels <= 2)
        .filter_map(|f| f.audio.clone())
        .filter(|a| a.kbps > 0.0)
    {
        if !audios.iter().any(|o| o.codec == a.codec && (o.kbps - a.kbps).abs() < 4.0) {
            audios.push(a);
        }
    }
    audios.sort_by(|a, b| audio_score(b).total_cmp(&audio_score(a)));
    (videos, audios)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn v(id: &str, codec: &str, w: u32, h: u32, fps: u32, proto: &str) -> Value {
        json!({"format_id": id, "vcodec": codec, "acodec": "none", "width": w, "height": h, "fps": fps, "tbr": h, "protocol": proto, "dynamic_range": "SDR"})
    }
    fn a(id: &str, codec: &str, abr: f32, extra: Value) -> Value {
        let mut f = json!({"format_id": id, "vcodec": "none", "acodec": codec, "abr": abr, "tbr": abr, "protocol": "https", "audio_channels": 2, "language_preference": -1});
        f.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        f
    }
    fn list() -> Value {
        json!([
            {"format_id": "sb0", "ext": "mhtml", "vcodec": "none", "acodec": "none"},
            a("140", "mp4a.40.2", 129.0, json!({})),
            a("251-drc", "opus", 140.0, json!({"format_note": "medium, DRC"})),
            a("251", "opus", 128.0, json!({})),
            a("258", "mp4a.40.2", 388.0, json!({"audio_channels": 6})),
            a("338", "iamf.001.001.Opus", 480.0, json!({})),
            {"format_id": "773", "ext": "m4a", "abr": 336.0, "protocol": "https", "video_ext": "m4a"},
            v("137", "avc1.640028", 1920, 1080, 30, "https"),
            v("299", "avc1.64002A", 1920, 1080, 60, "https"),
            v("312", "avc1.64002A", 1920, 1080, 60, "m3u8_native"),
            v("303", "vp9", 1920, 1080, 60, "https"),
            v("399", "av01.0.09M.08", 1920, 1080, 60, "https"),
            v("308", "vp9", 2560, 1440, 60, "https"),
            v("400", "av01.0.12M.08", 2560, 1440, 60, "https"),
        ])
    }

    #[test]
    fn prefers_h264_up_to_1080p_and_stereo_audio() {
        let c = choose(&list(), true, 1080).unwrap();
        assert_eq!((c.audio.as_str(), c.video.as_deref(), c.muxed), ("251", Some("299"), false));
        assert_eq!(choose(&list(), true, 2160).unwrap().video.as_deref(), Some("308"));
        assert_eq!(choose(&list(), false, 1080).unwrap().video, None);
        // Everything is larger than asked for: the smallest wins.
        assert_eq!(choose(&list(), true, 480).unwrap().video.as_deref(), Some("299"));
    }

    #[test]
    fn hevc_only_as_a_last_resort() {
        let bili = json!([
            a("30280", "mp4a.40.2", 161.0, json!({})),
            v("30077", "hev1.1.6.L120.90", 1920, 1080, 30, "https"),
            v("30064", "avc1.64001F", 1280, 720, 30, "https")
        ]);
        assert_eq!(choose(&bili, true, 1080).unwrap().video.as_deref(), Some("30064"));
        let only = json!([
            a("30280", "mp4a.40.2", 161.0, json!({})),
            v("30077", "hev1.1.6.L120.90", 1920, 1080, 30, "https")
        ]);
        assert_eq!(choose(&only, true, 1080).unwrap().video.as_deref(), Some("30077"));
    }

    #[test]
    fn portrait_videos_use_the_short_side() {
        let f = json!([
            a("a", "opus", 100.0, json!({})),
            v("p1080", "avc1", 1080, 1920, 30, "https"),
            v("p720", "avc1", 720, 1280, 30, "https")
        ]);
        assert_eq!(choose(&f, true, 1080).unwrap().video.as_deref(), Some("p1080"));
        assert_eq!(choose(&f, true, 720).unwrap().video.as_deref(), Some("p720"));
    }

    #[test]
    fn original_language_beats_dubs() {
        let f = json!([
            a("251-0", "opus", 160.0, json!({"language_preference": -1})),
            a("251-1", "opus", 120.0, json!({"language_preference": 10}))
        ]);
        assert_eq!(choose(&f, false, 0).unwrap().audio, "251-1");
    }

    #[test]
    fn muxed_and_unknown_formats() {
        let f = json!([{"format_id": "http", "ext": "mp4", "protocol": "https", "height": 720, "width": 1280}]);
        let c = choose(&f, true, 1080).unwrap();
        assert_eq!((c.audio.as_str(), c.video, c.muxed), ("http", None, true));
        assert!(
            choose(&json!([v("1", "avc1", 640, 360, 30, "https")]), true, 1080).is_none(),
            "silent video"
        );
        assert!(choose(&Value::Null, true, 1080).is_none());
    }

    #[test]
    fn lists_each_quality_once() {
        let (videos, audios) = describe(&list());
        assert_eq!(
            videos.iter().map(|v| (v.quality(), v.codec.as_str())).take(2).collect::<Vec<_>>(),
            [(1440, "av1"), (1440, "vp9")]
        );
        assert_eq!(videos.iter().filter(|v| v.codec == "h264").count(), 2);
        assert_eq!(audios.first().map(|a| a.codec.as_str()), Some("opus"));
    }
}
