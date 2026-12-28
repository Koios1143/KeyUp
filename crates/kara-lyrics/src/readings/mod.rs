//! Readings: characters → pinyin, jyutping, Tâi-lô, kana, romaja.
//! Chinese-script languages share one phrase table with longest-segment lookup.

pub mod en;
pub mod ja;
pub mod ko;
pub mod nan;
pub mod yue;
pub mod zh;

use flate2::read::ZlibDecoder;
use std::{collections::HashMap, io::Read};

/// Character and phrase readings, embedded as zlib-compressed TSV
/// (`text<TAB>r1,r2` for characters, `text<TAB>r1 r2` for phrases).
pub(crate) struct PhraseTable {
    map: HashMap<&'static str, &'static str>,
    max_len: usize,
}

impl PhraseTable {
    pub(crate) fn load(data: &'static [u8]) -> Self {
        let mut s = String::new();
        if let Err(e) = ZlibDecoder::new(data).read_to_string(&mut s) {
            // Only possible if the binary itself is damaged.
            tracing::error!("embedded reading table is corrupt: {e}");
            s.clear();
        }
        let s: &'static str = Box::leak(s.into_boxed_str());
        let map: HashMap<_, _> = s.lines().filter_map(|l| l.split_once('\t')).collect();
        let max_len = map.keys().map(|k| k.chars().count()).max().unwrap_or(1);
        Self { map, max_len }
    }

    /// All readings of one character, most common first.
    pub(crate) fn char_readings(&self, c: char) -> impl Iterator<Item = &'static str> + use<> {
        let mut buf = [0; 4];
        self.map
            .get(&*c.encode_utf8(&mut buf))
            .copied()
            .unwrap_or("")
            .split(',')
            .filter(|s| !s.is_empty())
    }

    /// Reading of every character, using the segmentation with the fewest words
    /// (ties: the one with the longest words). `None` where the table knows nothing.
    /// The flag says whether the reading came from a phrase.
    pub(crate) fn read(&self, chars: &[char]) -> Vec<Option<(&'static str, bool)>> {
        let n = chars.len();
        let mut offsets = Vec::with_capacity(n + 1);
        let mut s = String::new();
        for &c in chars {
            offsets.push(s.len());
            s.push(c);
        }
        offsets.push(s.len());
        // best[i] = (words, -Σlen², next)
        let mut best = vec![(0usize, 0i64, 0usize, None::<&'static str>); n + 1];
        for i in (0..n).rev() {
            let (w, q, ..) = best[i + 1];
            best[i] = (w + 1, q - 1, i + 1, None);
            for len in 2..=self.max_len.min(n - i) {
                if let Some(r) = self.map.get(&s[offsets[i]..offsets[i + len]]) {
                    let (w, q, ..) = best[i + len];
                    let cand = (w + 1, q - (len * len) as i64);
                    if cand < (best[i].0, best[i].1) {
                        best[i] = (cand.0, cand.1, i + len, Some(r));
                    }
                }
            }
        }
        let mut out = Vec::with_capacity(n);
        let mut i = 0;
        while i < n {
            let (_, _, next, phrase) = best[i];
            match phrase {
                Some(r) => out.extend(r.split(' ').take(next - i).map(|x| Some((x, true)))),
                None => out.push(self.char_readings(chars[i]).next().map(|r| (r, false))),
            }
            out.resize(next, None);
            i = next;
        }
        out
    }
}
