//! TTML as written by Apple Music and the AMLL database: word timing, duet agents,
//! background vocals, translations, romanisation and ruby.
use super::{
    limits::{MAX_LINES, MAX_NOTE_CHARS, MAX_TRANSLATIONS, cut, too_large},
    parse_clock,
};
use crate::{
    error::{LyricsError, Result},
    text::class,
    types::{RawLine, RawLyrics, RawSection, RawWord},
};
use kara_core::{Part, SectionKind};
use quick_xml::{Reader, escape::escape, events::Event};
use std::collections::HashMap;

#[derive(Default)]
struct Node {
    /// Local name; empty for text.
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<Node>,
    text: String,
}

impl Node {
    /// Attribute by local name.
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    fn time(&self, name: &str) -> Option<u32> {
        self.attr(name).and_then(parse_clock)
    }
    fn all_text(&self) -> String {
        if self.name.is_empty() {
            self.text.clone()
        } else {
            self.children.iter().map(Self::all_text).collect()
        }
    }
    fn find<'a>(&'a self, name: &str, out: &mut Vec<&'a Self>) {
        for c in &self.children {
            if c.name == name {
                out.push(c);
            }
            c.find(name, out);
        }
    }
    /// The `<p>` of this section, without those of sections inside it.
    fn rows<'a>(&'a self, out: &mut Vec<&'a Self>) {
        for c in &self.children {
            match c.name.as_str() {
                "p" => out.push(c),
                "div" => {}
                _ => c.rows(out),
            }
        }
    }
    fn all(&self, name: &str) -> Vec<&Self> {
        let mut v = Vec::new();
        self.find(name, &mut v);
        v
    }
}

fn local(name: &[u8]) -> String {
    let s = String::from_utf8_lossy(name);
    s.rsplit(':').next().unwrap_or("").to_string()
}

fn dom(text: &str) -> Result<Node> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().check_end_names = false;
    let mut stack = vec![Node { name: "#root".into(), ..Default::default() }];
    let bad = |e: String| LyricsError::Parse(format!("ttml: {e}"));
    let open = |e: &quick_xml::events::BytesStart| Node {
        name: local(e.name().as_ref()),
        attrs: e
            .attributes()
            .flatten()
            .map(|a| {
                let v = String::from_utf8_lossy(&a.value).into_owned();
                (
                    local(a.key.as_ref()),
                    quick_xml::escape::unescape(&v).map(|x| x.into_owned()).unwrap_or(v),
                )
            })
            .collect(),
        ..Default::default()
    };
    let add_text = |stack: &mut Vec<Node>, s: &str| {
        if let Some(p) = stack.last_mut() {
            match p.children.last_mut() {
                Some(t) if t.name.is_empty() => t.text.push_str(s),
                _ => p.children.push(Node { text: s.to_string(), ..Default::default() }),
            }
        }
    };
    loop {
        match reader.read_event().map_err(|e| bad(e.to_string()))? {
            Event::Start(e) => {
                if stack.len() > 64 {
                    return Err(bad("nested too deeply".into()));
                }
                stack.push(open(&e));
            }
            Event::Empty(e) => {
                let n = open(&e);
                if let Some(p) = stack.last_mut() {
                    p.children.push(n);
                }
            }
            Event::End(_) => {
                if stack.len() > 1
                    && let Some(n) = stack.pop()
                    && let Some(p) = stack.last_mut()
                {
                    p.children.push(n);
                }
            }
            Event::Text(t) => add_text(&mut stack, &String::from_utf8_lossy(&t)),
            Event::CData(t) => add_text(&mut stack, &String::from_utf8_lossy(&t)),
            Event::GeneralRef(r) => {
                let name = String::from_utf8_lossy(&r).into_owned();
                let s = quick_xml::escape::unescape(&format!("&{name};"))
                    .map(|x| x.into_owned())
                    .unwrap_or_default();
                add_text(&mut stack, &s);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    while stack.len() > 1 {
        if let Some(n) = stack.pop()
            && let Some(p) = stack.last_mut()
        {
            p.children.push(n);
        }
    }
    stack.pop().ok_or_else(|| bad("empty".into()))
}

/// Text between spans: indentation is not a space, a literal space is.
fn gap(words: &mut [RawWord], text: &str) {
    if !text.is_empty()
        && !text.contains('\n')
        && text.chars().all(char::is_whitespace)
        && let Some(w) = words.last_mut()
        && !w.text.ends_with(' ')
    {
        w.text.push(' ');
    }
}

struct Body {
    line: RawLine,
    backing: Vec<RawLine>,
}

fn read_line(p: &Node) -> Body {
    let mut words: Vec<RawWord> = Vec::new();
    let mut line = RawLine::default();
    let mut backing = Vec::new();
    let mut plain = String::new();
    for c in &p.children {
        if c.name.is_empty() {
            plain.push_str(&c.text);
            gap(&mut words, &c.text);
            continue;
        }
        match c.attr("role") {
            Some("x-translation") => {
                let t = c.all_text().trim().to_string();
                if !t.is_empty() {
                    line.translations.insert(c.attr("lang").unwrap_or("und").to_string(), t);
                }
            }
            Some("x-roman") => {
                line.roman = Some(c.all_text().trim().to_string()).filter(|s| !s.is_empty())
            }
            Some("x-bg") => {
                let mut b = read_line(c).line;
                b.start_ms = b.start_ms.or(c.time("begin"));
                b.end_ms = b.end_ms.or(c.time("end"));
                b.background = true;
                strip_parens(&mut b);
                backing.push(b);
            }
            _ if c.name == "span" => {
                if c.attr("ruby") == Some("container") {
                    let mut base = String::new();
                    let mut ruby = String::new();
                    let (mut s, mut e) = (c.time("begin"), c.time("end"));
                    for x in c.all("span") {
                        match x.attr("ruby") {
                            Some("base") => base.push_str(&x.all_text()),
                            Some("text") => ruby.push_str(&x.all_text()),
                            _ => {}
                        }
                        if let Some(t) = x.time("begin") {
                            s = Some(s.map_or(t, |v| v.min(t)));
                        }
                        if let Some(t) = x.time("end") {
                            e = Some(e.map_or(t, |v| v.max(t)));
                        }
                    }
                    if let (Some(s), Some(e)) = (s, e) {
                        words.push(RawWord {
                            text: base,
                            start_ms: s,
                            end_ms: e.max(s),
                            ruby: Some(ruby).filter(|r| !r.is_empty()),
                            roman: None,
                        });
                    }
                    continue;
                }
                let t = c.all_text();
                plain.push_str(&t);
                match (c.time("begin"), c.time("end")) {
                    (Some(s), Some(e)) => words.push(RawWord {
                        text: t,
                        start_ms: s,
                        end_ms: e.max(s),
                        ..Default::default()
                    }),
                    _ => {
                        if let Some(w) = words.last_mut() {
                            w.text.push_str(&t);
                        }
                    }
                }
            }
            _ if c.name == "br" => plain.push(' '),
            _ => {}
        }
    }
    super::settle_spaces(&mut words);
    line.text = if words.is_empty() {
        plain.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        words.iter().map(|w| w.text.as_str()).collect()
    };
    line.start_ms = p.time("begin").or(words.first().map(|w| w.start_ms));
    line.end_ms = p.time("end").or(words.iter().map(|w| w.end_ms).max());
    line.words = words;
    line.trim();
    Body { line, backing }
}

fn strip_parens(l: &mut RawLine) {
    let cs: Vec<char> = l.text.chars().collect();
    if cs.len() > 2 && matches!(cs[0], '(' | '（') && matches!(cs[cs.len() - 1], ')' | '）') {
        l.remove(cs.len() - 1, cs.len());
        l.remove(0, 1);
    }
}

pub(super) fn parse(text: &str) -> Result<RawLyrics> {
    let root = dom(text)?;
    let mut raw = RawLyrics::default();
    // Voices in declaration order: persons get A, B…; groups sing together.
    let mut agents: HashMap<String, Part> = HashMap::new();
    let mut singers: HashMap<String, String> = HashMap::new();
    let mut next = 0;
    for a in root.all("agent") {
        let Some(id) = a.attr("id") else { continue };
        let part = if a.attr("type") == Some("group") {
            Part::All
        } else {
            next += 1;
            [Part::A, Part::B, Part::C, Part::D][(next - 1).min(3)]
        };
        agents.insert(id.to_string(), part);
        // Copied into every line of this singer.
        let name = cut(a.all_text().trim(), MAX_NOTE_CHARS).to_string();
        if !name.is_empty() {
            singers.insert(id.to_string(), name);
        }
    }
    for m in root.all("meta") {
        if let (Some(k), Some(v)) = (m.attr("key"), m.attr("value")) {
            match k {
                "musicName" if raw.title.is_none() => raw.title = Some(v.into()),
                "artists" if raw.artist.is_none() => raw.artist = Some(v.into()),
                "album" if raw.album.is_none() => raw.album = Some(v.into()),
                _ => {}
            }
            raw.meta(k, v);
        }
    }
    for w in root.all("songwriter") {
        raw.meta("credit:songwriter", w.all_text().trim());
    }
    // Apple keeps translations in the head, keyed by line.
    let mut head: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut head_roman: HashMap<String, String> = HashMap::new();
    for t in root.all("translation") {
        let lang = cut(t.attr("lang").unwrap_or("und"), 35).to_string();
        for x in t.all("text") {
            if let Some(k) = x.attr("for") {
                // Copied into every line with this key.
                let of = head.entry(k.into()).or_default();
                if of.len() < MAX_TRANSLATIONS {
                    of.push((lang.clone(), cut(x.all_text().trim(), MAX_NOTE_CHARS).into()));
                }
            }
        }
    }
    for t in root.all("transliteration") {
        for x in t.all("text") {
            if let Some(k) = x.attr("for") {
                head_roman.insert(k.into(), cut(x.all_text().trim(), MAX_NOTE_CHARS * 4).into());
            }
        }
    }
    let bodies = root.all("body");
    raw.duration_ms = bodies.first().and_then(|b| b.time("dur"));
    for div in bodies.iter().flat_map(|b| b.all("div")) {
        if let Some(p) = div.attr("song-part").or(div.attr("songPart")) {
            let kind = match p.to_lowercase().as_str() {
                "intro" => SectionKind::Intro,
                "verse" => SectionKind::Verse,
                "prechorus" | "pre-chorus" => SectionKind::PreChorus,
                "chorus" | "hook" | "refrain" => SectionKind::Chorus,
                "bridge" => SectionKind::Bridge,
                "instrumental" | "solo" => SectionKind::Solo,
                "outro" => SectionKind::Outro,
                _ => SectionKind::Other,
            };
            raw.sections.push(RawSection { kind, label: p.to_string(), line: raw.lines.len() });
        }
        let mut rows = Vec::new();
        div.rows(&mut rows);
        for p in rows {
            push_line(&mut raw, p, &agents, &singers, &head, &head_roman)?;
        }
    }
    if raw.lines.is_empty() {
        for p in root.all("p") {
            push_line(&mut raw, p, &agents, &singers, &head, &head_roman)?;
        }
    }
    Ok(raw)
}

fn push_line(
    raw: &mut RawLyrics,
    p: &Node,
    agents: &HashMap<String, Part>,
    singers: &HashMap<String, String>,
    head: &HashMap<String, Vec<(String, String)>>,
    head_roman: &HashMap<String, String>,
) -> Result<()> {
    if raw.lines.len() > MAX_LINES {
        return Err(too_large(&format!("more than {MAX_LINES} lines")));
    }
    let Body { mut line, backing } = read_line(p);
    if let Some(a) = p.attr("agent") {
        line.part = Some(agents.get(a).copied().unwrap_or(super::lrc::voice_part(a)));
        line.singer = singers.get(a).cloned();
    }
    if let Some(k) = p.attr("key") {
        for (l, t) in head.get(k).into_iter().flatten() {
            line.translations.entry(l.clone()).or_insert_with(|| t.clone());
        }
        if line.roman.is_none() {
            line.roman = head_roman.get(k).cloned();
        }
    }
    let part = line.part;
    if !line.text.is_empty() {
        raw.lines.push(line);
    }
    for mut b in backing {
        b.part = part;
        if !b.text.is_empty() {
            raw.lines.push(b);
        }
    }
    Ok(())
}

fn clock(ms: u32) -> String {
    let (m, s, f) = (ms / 60_000, ms / 1000 % 60, ms % 1000);
    if m > 0 { format!("{m}:{s:02}.{f:03}") } else { format!("{s}.{f:03}") }
}

fn spans(l: &RawLine, out: &mut String) {
    for w in super::words_of(l) {
        let body = w.text.trim_end();
        let (s, e) = (clock(w.start_ms), clock(w.end_ms));
        match w.ruby.as_deref().filter(|r| !r.is_empty() && body.chars().any(crate::text::is_han)) {
            Some(r) => out.push_str(&format!(
                "<span tts:ruby=\"container\"><span tts:ruby=\"base\">{}</span><span tts:ruby=\"textContainer\"><span tts:ruby=\"text\" begin=\"{s}\" end=\"{e}\">{}</span></span></span>",
                escape(body),
                escape(r)
            )),
            None => out.push_str(&format!("<span begin=\"{s}\" end=\"{e}\">{}</span>", escape(body))),
        }
        if body.len() < w.text.len() {
            out.push(' ');
        }
    }
}

pub(super) fn write(raw: &RawLyrics) -> String {
    let mut out = String::from(
        "<tt xmlns=\"http://www.w3.org/ns/ttml\" xmlns:ttm=\"http://www.w3.org/ns/ttml#metadata\" xmlns:tts=\"http://www.w3.org/ns/ttml#styling\" xmlns:amll=\"http://www.example.com/ns/amll\" xmlns:itunes=\"http://music.apple.com/lyric-ttml-internal\" itunes:timing=\"Word\"><head><metadata>",
    );
    let has = |p: Part| raw.lines.iter().any(|l| l.part == Some(p));
    let max = [Part::D, Part::C, Part::B].iter().position(|&p| has(p)).map_or(1, |i| 4 - i);
    for i in 1..=max {
        out.push_str(&format!("<ttm:agent type=\"person\" xml:id=\"v{i}\"/>"));
    }
    if has(Part::All) {
        out.push_str("<ttm:agent type=\"group\" xml:id=\"v1000\"/>");
    }
    for (k, v) in [("musicName", &raw.title), ("artists", &raw.artist), ("album", &raw.album)] {
        if let Some(v) = v {
            out.push_str(&format!("<amll:meta key=\"{k}\" value=\"{}\"/>", escape(v.as_str())));
        }
    }
    let first = raw.lines.first().and_then(|l| l.start_ms).unwrap_or(0);
    let last = raw.lines.iter().filter_map(|l| l.end_ms).max().unwrap_or(0);
    out.push_str(&format!(
        "</metadata></head><body dur=\"{}\"><div begin=\"{}\" end=\"{}\">",
        clock(raw.duration_ms.unwrap_or(last)),
        clock(first),
        clock(last)
    ));
    let mut key = 0;
    let mut i = 0;
    while i < raw.lines.len() {
        let l = &raw.lines[i];
        let s = l.start_ms.unwrap_or(0);
        key += 1;
        let agent = match l.part.unwrap_or_default() {
            Part::A => "v1",
            Part::B => "v2",
            Part::C => "v3",
            Part::D | Part::E | Part::F | Part::G | Part::H => "v4",
            Part::All => "v1000",
        };
        let mut end = l.end_ms.unwrap_or(s);
        // Backing lines right after a line live inside its <p>.
        let mut j = i + 1;
        while !l.background
            && j < raw.lines.len()
            && raw.lines[j].background
            && raw.lines[j].start_ms.is_some_and(|b| b >= s && b < end + 2000)
        {
            end = end.max(raw.lines[j].end_ms.unwrap_or(end));
            j += 1;
        }
        let _ = end;
        out.push_str(&format!(
            "<p begin=\"{}\" end=\"{}\" itunes:key=\"L{key}\" ttm:agent=\"{agent}\">",
            clock(s),
            clock(l.end_ms.unwrap_or(s))
        ));
        if l.background {
            backing(l, &mut out);
        } else {
            spans(l, &mut out);
            extras(l, &mut out);
        }
        for b in &raw.lines[i + 1..j] {
            backing(b, &mut out);
        }
        out.push_str("</p>");
        i = j;
    }
    out.push_str("</div></body></tt>");
    out
}

fn backing(l: &RawLine, out: &mut String) {
    let s = l.start_ms.unwrap_or(0);
    out.push_str(&format!(
        "<span ttm:role=\"x-bg\" begin=\"{}\" end=\"{}\">",
        clock(s),
        clock(l.end_ms.unwrap_or(s))
    ));
    spans(l, out);
    extras(l, out);
    out.push_str("</span>");
}

fn extras(l: &RawLine, out: &mut String) {
    for (k, t) in &l.translations {
        out.push_str(&format!(
            "<span ttm:role=\"x-translation\" xml:lang=\"{}\">{}</span>",
            escape(k.as_str()),
            escape(t.as_str())
        ));
    }
    let roman = l.roman.clone().or_else(|| {
        let r: Vec<&str> = l
            .words
            .iter()
            .filter_map(|w| w.roman.as_deref())
            .filter(|r| r.chars().any(|c| class(c) == crate::text::Class::Letter))
            .collect();
        (!r.is_empty()).then(|| r.join(" "))
    });
    if let Some(r) = roman {
        out.push_str(&format!("<span ttm:role=\"x-roman\">{}</span>", escape(r.as_str())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apple_and_amll_features() {
        let t = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="x" xmlns:ttm="y" xmlns:tts="s"><head><metadata><ttm:agent type="person" xml:id="v1"><ttm:name>甲</ttm:name></ttm:agent><ttm:agent type="person" xml:id="v2"/><ttm:agent type="group" xml:id="v1000"/>
<iTunesMetadata><translations><translation type="subtitle" xml:lang="en"><text for="L1">rain &amp; sun</text></translation></translations></iTunesMetadata></metadata></head>
<body dur="0:20.000"><div itunes:song-part="Chorus"><p begin="1.0" end="3.0" itunes:key="L1" ttm:agent="v1"><span tts:ruby="container"><span tts:ruby="base">雨</span><span tts:ruby="textContainer"><span tts:ruby="text" begin="1.0" end="1.2">あ</span><span tts:ruby="text" begin="1.2" end="1.5">め</span></span></span><span begin="1.5" end="2.0">と</span> <span begin="2.0" end="3.0">晴れ</span><span ttm:role="x-bg"><span begin="2.5" end="2.8">(la </span><span begin="2.8" end="3.4">la)</span></span></p>
<p begin="4.0" end="5.0" ttm:agent="v1000"><span begin="4.0" end="5.0">A&amp;B</span></p></div></body></tt>"#;
        let r = parse(t).unwrap();
        assert_eq!(r.lines.len(), 3);
        assert_eq!(r.lines[0].text, "雨と 晴れ");
        assert_eq!(r.lines[0].words[0].ruby.as_deref(), Some("あめ"));
        assert_eq!((r.lines[0].words[0].start_ms, r.lines[0].words[0].end_ms), (1000, 1500));
        assert_eq!(r.lines[0].translations["en"], "rain & sun");
        assert_eq!(r.lines[0].singer.as_deref(), Some("甲"));
        assert!(r.lines[1].background && r.lines[1].text == "la la");
        assert_eq!((r.lines[2].part, r.lines[2].text.as_str()), (Some(Part::All), "A&B"));
        assert_eq!(r.sections[0].kind, SectionKind::Chorus);
        assert_eq!(r.duration_ms, Some(20_000));
    }
}
