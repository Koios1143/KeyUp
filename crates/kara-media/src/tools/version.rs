//! Parsing and comparing tool versions.

use std::time::{SystemTime, UNIX_EPOCH};

/// Days since 1970-01-01 for a civil date.
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn today() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| (d.as_secs() / 86_400) as i64)
}

/// Leading dot-separated numbers: "v2.9.10 (stable)" → [2, 9, 10].
pub fn numbers(s: &str) -> Vec<u32> {
    let start = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    let s = &s[start..];
    let end = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    s[..end].split('.').map_while(|p| p.parse().ok()).collect()
}

/// yt-dlp versions are release dates: "2026.12.12" or "2026.12.12.123456".
pub fn ytdlp_day(version: &str) -> Option<i64> {
    match numbers(version)[..] {
        [y, m, d, ..]
            if (2020..2200).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) =>
        {
            Some(days(y.into(), m.into(), d.into()))
        }
        _ => None,
    }
}

/// First line of `ffmpeg -version` → version token.
pub fn ffmpeg_token(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|l| {
            l.strip_prefix("ffmpeg version ").or_else(|| l.strip_prefix("ffprobe version "))
        })
        .and_then(|r| r.split_whitespace().next())
        .map(str::to_owned)
}

/// Release 5 or newer. Snapshot builds are judged by date ("2024-06-30-git-…") or commit count
/// ("N-129895-…").
pub fn ffmpeg_is_recent(token: &str) -> bool {
    if let Some(n) = token.strip_prefix("N-") {
        return numbers(n).first().is_some_and(|n| *n >= 105_000);
    }
    let n = numbers(token);
    match n.first() {
        Some(y) if *y >= 2000 => *y >= 2022,
        Some(major) => *major >= 5,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_versions() {
        assert_eq!(numbers("v24.2.0"), [24, 2, 0]);
        assert_eq!(numbers("uv 0.14.0 (5fa93ac02 2026-12-17)"), [0, 14, 0]);
        assert_eq!(numbers("none"), Vec::<u32>::new());
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2026, 12, 23), 20_810);
        assert_eq!(ytdlp_day("2026.12.12"), Some(days(2026, 12, 12)));
        assert_eq!(ytdlp_day("2.1"), None);
        assert_eq!(
            ffmpeg_token("ffmpeg version 2024-06-30-git-b818dff8d8-essentials_build Copyright")
                .as_deref(),
            Some("2024-06-30-git-b818dff8d8-essentials_build")
        );
        for (t, ok) in [
            ("2024-06-30-git-b8", true),
            ("n9.1-3-gabc", true),
            ("6.1.1-3ubuntu5", true),
            ("4.2.7-0ubuntu0.1", false),
            ("N-129895-g2e35c08f41", true),
            ("N-60000-gabc", false),
            ("git", false),
        ] {
            assert_eq!(ffmpeg_is_recent(t), ok, "{t}");
        }
    }
}
