//! cargo run -p kara-lyrics --example readings -- <song folder>...
//! How many lines of Japanese songs in a library are read as the romaji of their sources say: from
//! the dictionary alone, and with the romaji of the sources. Prints single words, never lines.
use kara_core::{Lang, Line};
use kara_lyrics::{RawLyrics, annotate, romaji, sung};

fn main() {
    for dir in std::env::args().skip(1) {
        let read = |f: &str| -> Option<serde_json::Value> {
            serde_json::from_slice(&std::fs::read(format!("{dir}/{f}")).ok()?).ok()
        };
        let (Some(song), Some(chart)) = (read("song.json"), read("chart.json")) else { continue };
        if song["lang"] != "ja" {
            continue;
        }
        let sheets: Vec<RawLyrics> = read("work/sheets.json")
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|s| serde_json::from_value(s["raw"].clone()).ok())
            .collect();
        let stored: Vec<Line> = serde_json::from_value(chart["lines"].clone()).unwrap();
        let mut plain = stored.clone();
        for t in plain.iter_mut().flat_map(|l| &mut l.tokens) {
            (t.ruby, t.roman) = (None, None)
        }
        annotate(&mut plain, Lang::Ja, None);
        let mut told = plain.clone();
        let changed = romaji::read_from(&mut told, Lang::Ja, &sheets);
        let show = |a: &[Line], b: &[Line]| {
            let mut out = vec![];
            for (x, y) in a.iter().zip(b) {
                if sung::kana(x).concat_all() != sung::kana(y).concat_all() {
                    let words = |l: &Line, m: &Line| {
                        l.tokens
                            .iter()
                            .filter(|t| {
                                t.ruby.is_some()
                                    && !m
                                        .tokens
                                        .iter()
                                        .any(|u| u.text == t.text && u.ruby == t.ruby)
                            })
                            .map(|t| {
                                format!("{}={}", t.text.trim(), t.ruby.as_deref().unwrap_or(""))
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    out.push(format!("{} -> {}", words(x, y), words(y, x)))
                }
            }
            out
        };
        println!(
            "## {} | {} lines | {changed} words from romaji",
            song["title"].as_str().unwrap_or(""),
            stored.len()
        );
        let open: Vec<_> = romaji::suggested(&plain, Lang::Ja, &sheets)
            .iter()
            .map(|t| {
                let text: String = plain[t.line].tokens.iter().map(|t| t.text.as_str()).collect();
                let word: String = text.chars().skip(t.start).take(t.len).collect();
                format!("{} {word}={}{}", t.line, t.kana, if t.most { "!" } else { "" })
            })
            .collect();
        println!("  suggested: {open:?}");
        println!("  dictionary -> told: {:?}", show(&plain, &told));
        println!("  stored -> told: {:?}", show(&stored, &told));
    }
}
trait All {
    fn concat_all(&self) -> String;
}
impl All for Vec<Option<String>> {
    fn concat_all(&self) -> String {
        self.iter().map(|x| x.as_deref().unwrap_or("?")).collect()
    }
}
