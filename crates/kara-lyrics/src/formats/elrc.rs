//! Enhanced LRC (A2): `[line]<t>word <t>word<t>`, `v1:`/`v2:` voices and `[bg:…]` backing lines.
//! Parsing shares the LRC reader.
use super::{lrc::end_marker, lrc_clock, words_of, write_header};
use crate::types::{RawLine, RawLyrics};
use kara_core::Part;

fn body(l: &RawLine) -> String {
    let mut s = String::new();
    let mut last = None;
    for w in words_of(l) {
        if let Some(e) = last
            && e != w.start_ms
        {
            s.push_str(&format!("<{}>", lrc_clock(e)));
        }
        s.push_str(&format!("<{}>{}", lrc_clock(w.start_ms), w.text));
        last = Some(w.end_ms);
    }
    if let Some(e) = last {
        s.push_str(&format!("<{}>", lrc_clock(e)));
    }
    s
}

pub(super) fn write(raw: &RawLyrics) -> String {
    let mut out = String::new();
    write_header(raw, &mut out);
    let duet = raw.lines.iter().any(|l| !matches!(l.part, None | Some(Part::A)));
    for (i, l) in raw.lines.iter().enumerate() {
        if l.background && i > 0 {
            out.push_str(&format!("[bg:{}]\n", body(l)));
        } else {
            let start = l.start_ms.unwrap_or(0);
            let voice = match l.part {
                _ if !duet => "",
                Some(Part::B) => "v2: ",
                Some(Part::C) => "v3: ",
                Some(Part::D) => "v4: ",
                Some(Part::All) => "v1000: ",
                _ => "v1: ",
            };
            out.push_str(&format!("[{}]{voice}{}\n", lrc_clock(start), body(l)));
            for t in l.translations.values() {
                out.push_str(&format!("[{}]{}\n", lrc_clock(start), t.replace('\n', " ")));
            }
        }
        end_marker(raw, i, &mut out);
    }
    out
}
