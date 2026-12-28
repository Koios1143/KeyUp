//! Latin-script helpers: phonetic keys for comparison and approximate syllable splits.

/// Rough sound key: `night`/`nite`, `there`/`their` collide. Not for display.
pub fn sound_key(word: &str) -> String {
    let w: Vec<char> = word
        .chars()
        .map(crate::text::strip_diacritic)
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let mut s: String = w.iter().collect();
    for (a, b) in [
        ("tch", "c"),
        ("sch", "sk"),
        ("ough", "o"),
        ("augh", "o"),
        ("igh", "ai"),
        ("eigh", "ei"),
        ("ph", "f"),
        ("wh", "w"),
        ("ck", "k"),
        ("sh", "S"),
        ("ch", "c"),
        ("th", "0"),
        ("gh", ""),
        ("dge", "j"),
        ("mb", "m"),
        ("tion", "Sn"),
        ("qu", "kw"),
        ("x", "ks"),
    ] {
        s = s.replace(a, b);
    }
    if let Some(r) = s.strip_prefix("kn").or_else(|| s.strip_prefix("gn")) {
        s = format!("n{r}");
    }
    if let Some(r) = s.strip_prefix("wr") {
        s = format!("r{r}");
    }
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let vowel = |c: char| "aeiouy".contains(c);
    for (i, &c) in cs.iter().enumerate() {
        let next = cs.get(i + 1).copied();
        let k = match c {
            'c' if i > 0 && !word.contains("ch") && matches!(next, Some('e' | 'i' | 'y')) => 's',
            'c' if !word.contains("ch") => 'k',
            'z' => 's',
            'q' => 'k',
            // Silent final e, and h between vowels
            'e' if i + 1 == cs.len() && i > 1 => continue,
            'h' | 'w' if i > 0 && !next.is_some_and(vowel) => continue,
            c if vowel(c) => {
                if i == 0 || !vowel(cs[i - 1]) {
                    if i == 0 { 'a' } else { '-' }
                } else {
                    continue;
                }
            }
            c => c,
        };
        if !out.ends_with(k) {
            out.push(k);
        }
    }
    // Vowels are what speech models confuse most in singing: keep only their positions.
    out.trim_end_matches('-').to_string()
}

/// Splits a word into sung syllables by spelling rules. Approximate: there is no
/// pronunciation dictionary behind it. Returns lengths in chars.
pub fn syllables(word: &[char]) -> Vec<usize> {
    let low: Vec<char> =
        word.iter().map(|&c| crate::text::strip_diacritic(c).to_ascii_lowercase()).collect();
    let n = low.len();
    let vowel = |i: usize| match low[i] {
        'a' | 'e' | 'i' | 'o' | 'u' => true,
        'y' => i > 0 && !(i + 1 < n && "aeiou".contains(low[i + 1])),
        _ => false,
    };
    // Vowel groups
    let mut nuclei: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < n {
        if vowel(i) {
            let s = i;
            while i + 1 < n && vowel(i + 1) {
                let pair = (low[i], low[i + 1]);
                // Hiatus: "li-on", "cre-ate", "qui-et"
                if matches!(pair, ('i', 'o') | ('i', 'a') | ('e', 'o') | ('u', 'a') | ('i', 'e'))
                    && s == i
                    && !(i > 0 && matches!(low[i - 1], 't' | 's' | 'c' | 'q' | 'g'))
                    && i + 2 < n
                    && !matches!(low[i + 2], 'd' | 's' | 'n' if pair.1 == 'e')
                    && !matches!(pair, ('i', 'e'))
                {
                    break;
                }
                i += 1;
            }
            nuclei.push((s, i));
        }
        i += 1;
    }
    // Silent endings: -e, -es, -ed
    if nuclei.len() > 1 {
        let (s, e) = nuclei[nuclei.len() - 1];
        let silent = s == e
            && low[s] == 'e'
            && match n - 1 - e {
                0 => !(n >= 3 && low[n - 2] == 'l' && !"aeiou".contains(low[n - 3])),
                1 if low[n - 1] == 'd' => s > 0 && !matches!(low[s - 1], 't' | 'd'),
                1 if low[n - 1] == 's' => {
                    s > 0 && !matches!(low[s - 1], 's' | 'z' | 'x' | 'c' | 'g' | 'h')
                }
                _ => false,
            };
        if silent {
            nuclei.pop();
        }
    }
    if nuclei.len() < 2 {
        return vec![n];
    }
    let mut cuts = vec![0];
    for w in nuclei.windows(2) {
        let (from, to) = (w[0].1 + 1, w[1].0);
        let cons = to - from;
        let cut = match cons {
            0 | 1 => from,
            _ => {
                let two: String = low[to - 2..to].iter().collect();
                // lit-tle, ta-ble
                let le = to + 1 == n && low[to] == 'e' && low[to - 1] == 'l';
                let cluster = le
                    || matches!(
                        two.as_str(),
                        "th" | "sh"
                            | "ch"
                            | "ph"
                            | "wh"
                            | "tr"
                            | "dr"
                            | "br"
                            | "cr"
                            | "gr"
                            | "pr"
                            | "fr"
                            | "bl"
                            | "cl"
                            | "fl"
                            | "gl"
                            | "pl"
                            | "qu"
                    );
                if cluster && cons == 2 && matches!(two.as_str(), "th" | "sh" | "ch" | "ph") {
                    from
                } else if cluster {
                    to - 2
                } else {
                    to - 1
                }
            }
        };
        cuts.push(cut);
    }
    cuts.push(n);
    cuts.dedup();
    cuts.windows(2).map(|w| w[1] - w[0]).filter(|&l| l > 0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys() {
        for (a, b) in [
            ("there", "their"),
            ("write", "right"),
            ("know", "no"),
            ("sea", "see"),
            ("knight", "nite"),
        ] {
            assert_eq!(sound_key(a), sound_key(b), "{a} {b}");
        }
        assert_ne!(sound_key("love"), sound_key("night"));
    }
    #[test]
    fn split() {
        let s = |w: &str| {
            let c: Vec<char> = w.chars().collect();
            let mut o = vec![];
            let mut i = 0;
            for l in syllables(&c) {
                o.push(c[i..i + l].iter().collect::<String>());
                i += l;
            }
            o.join("-")
        };
        for (w, e) in [
            ("love", "love"),
            ("forever", "fo-re-ver"),
            ("window", "win-dow"),
            ("little", "lit-tle"),
            ("walked", "walked"),
            ("wanted", "wan-ted"),
            ("remember", "re-mem-ber"),
            ("baby", "ba-by"),
            ("mother", "mo-ther"),
            ("lion", "li-on"),
        ] {
            assert_eq!(s(w), e);
        }
    }
}
