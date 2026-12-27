//! Korean: jamo decomposition and Revised Romanisation with the sound changes
//! that cross syllable boundaries.

/// (initial, medial, final) jamo indices of a precomposed syllable; final 0 = none.
pub fn jamo(c: char) -> Option<(u8, u8, u8)> {
    let i = (c as u32).checked_sub(0xAC00)?;
    (i < 11172).then_some(((i / 588) as u8, (i % 588 / 28) as u8, (i % 28) as u8))
}

const INITIAL: [&str; 19] = [
    "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p",
    "h",
];
const MEDIAL: [&str; 21] = [
    "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we",
    "wi", "yu", "eu", "ui", "i",
];
/// Final consonant in isolation, and the initial it becomes before a vowel (rest, moved).
const FINAL: [(&str, u8, i8); 28] = [
    ("", 0, -1),
    ("k", 0, 0),
    ("k", 0, 1),
    ("k", 1, 9),
    ("n", 0, 2),
    ("n", 4, 12),
    ("n", 0, 2),
    ("t", 0, 3),
    ("l", 0, 5),
    ("k", 8, 0),
    ("m", 8, 6),
    ("l", 8, 7),
    ("l", 8, 9),
    ("l", 8, 16),
    ("p", 8, 17),
    ("l", 0, 5),
    ("m", 0, 6),
    ("p", 0, 7),
    ("p", 17, 9),
    ("t", 0, 9),
    ("t", 0, 10),
    ("ng", 21, -1),
    ("t", 0, 12),
    ("t", 0, 14),
    ("k", 0, 15),
    ("t", 0, 16),
    ("p", 0, 17),
    ("t", 0, -1),
];
const SILENT: u8 = 11;

/// Romanises each character; non-Hangul gives `None`. Sound changes apply inside one
/// unbroken run of Hangul.
pub fn romanize(text: &[char]) -> Vec<Option<String>> {
    let mut syl: Vec<Option<(u8, u8, String)>> = Vec::new(); // onset text resolved below
    let raw: Vec<_> = text.iter().map(|&c| jamo(c)).collect();
    let mut onset: Vec<Option<&'static str>> =
        raw.iter().map(|j| j.map(|(i, ..)| INITIAL[i as usize])).collect();
    let mut coda: Vec<&'static str> =
        raw.iter().map(|j| j.map_or("", |(.., f)| FINAL[f as usize].0)).collect();
    for k in 0..raw.len().saturating_sub(1) {
        let (Some((_, _, f)), Some((i, m, _))) = (raw[k], raw[k + 1]) else { continue };
        if f == 0 {
            continue;
        }
        let (base, rest, moved) = FINAL[f as usize];
        if i == SILENT {
            if moved >= 0 {
                coda[k] = FINAL[rest as usize].0;
                // 같이 → gachi, 굳이 → guji
                onset[k + 1] = Some(match (moved, m) {
                    (16, 20) => "ch",
                    (3, 20) => "j",
                    _ => INITIAL[moved as usize],
                });
            } else if f == 27 {
                coda[k] = "";
            }
            continue;
        }
        let h_final = matches!(f, 6 | 15 | 27);
        if h_final && matches!(i, 0 | 3 | 12) {
            // 좋다 → jota
            coda[k] = match f {
                6 => "n",
                15 => "l",
                _ => "",
            };
            onset[k + 1] = Some(match i {
                0 => "k",
                3 => "t",
                _ => "ch",
            });
            continue;
        }
        match (base, i) {
            ("k", 2 | 6) => coda[k] = "ng",
            ("t", 2 | 6) => coda[k] = "n",
            ("p", 2 | 6) => coda[k] = "m",
            ("k", 5) => {
                coda[k] = "ng";
                onset[k + 1] = Some("n")
            }
            ("p", 5) => {
                coda[k] = "m";
                onset[k + 1] = Some("n")
            }
            ("m" | "ng", 5) => onset[k + 1] = Some("n"),
            ("n", 5) => {
                coda[k] = "l";
                onset[k + 1] = Some("l")
            }
            ("l", 2 | 5) => onset[k + 1] = Some("l"),
            ("t", 18) => {
                coda[k] = "";
                onset[k + 1] = Some("t")
            }
            _ => {}
        }
    }
    for (k, j) in raw.iter().enumerate() {
        syl.push(j.map(|(i, m, _)| {
            (i, m, format!("{}{}{}", onset[k].unwrap_or(""), MEDIAL[m as usize], coda[k]))
        }));
    }
    syl.into_iter().map(|s| s.map(|(.., t)| t)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sound_changes() {
        let r = |s: &str| {
            romanize(&s.chars().collect::<Vec<_>>())
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("")
        };
        for (k, e) in [
            ("백마", "baengma"),
            ("신라", "silla"),
            ("좋다", "jota"),
            ("같이", "gachi"),
            ("한국어", "hangugeo"),
            ("독립", "dongnip"),
            ("사랑해", "saranghae"),
            ("없어", "eopseo"),
            ("읽어", "ilgeo"),
            ("음악", "eumak"),
            ("좋아", "joa"),
            ("종로", "jongno"),
        ] {
            assert_eq!(r(k), e, "{k}");
        }
    }
}
