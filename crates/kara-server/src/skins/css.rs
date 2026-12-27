//! Check a skin's `style.css` and turn it into the version sent to screens.
//! A skin's CSS may only use files inside the skin. The browser's CSP cannot block images (search
//! result thumbnails come from other sites), so every token is examined here with a real tokenizer:
//! escapes, comments and letter case are already resolved, and what is seen is what the browser
//! will see.
//! All rules use allowlists; unlisted at-rules and functions are not accepted, so new ways of
//! loading added to CSS later do not slip through.
//! The sent version is wrapped in `@scope`, which leaves dialogs and notifications outside.
//! `@font-face` and `@keyframes` cannot go inside `@scope`, so they are moved to the front.
use cssparser::{ParseError, Parser, SourceLocation, SourcePosition, Token};
use kara_core::{CssProblem, CssRule};

pub const MAX_CSS: usize = 512 << 10;
const MAX_PROBLEMS: usize = 20;
/// A marker appended at the end. If an earlier parenthesis, quote or comment is not closed, it gets
/// swallowed and can no longer be seen.
const END: &str = "keyup-end";
/// Elements that skin rules cannot reach: dialogs, notifications and places marked `data-safe`.
const SAFE: &str = "dialog, [popover], [data-safe]";

/// Variables used for dialog size and notification position. Changing them could make a dialog
/// invisible.
const RESERVED: [&str; 2] = ["--safe-", "--toast-"];

/// At-rules that can wrap other rules.
const GROUPS: [&str; 4] = ["media", "supports", "container", "starting-style"];
/// At-rules that may only appear at the top level.
const TOP: [&str; 3] = ["font-face", "keyframes", "-webkit-keyframes"];
const FUNCTIONS: &[&str] = &[
    // Selectors
    "not",
    "is",
    "where",
    "has",
    "nth-child",
    "nth-last-child",
    "nth-of-type",
    "nth-last-of-type",
    "lang",
    "dir",
    "selector",
    "style",
    // Values
    "var",
    "env",
    "calc",
    "min",
    "max",
    "clamp",
    "round",
    "mod",
    "rem",
    "abs",
    "sign",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "pow",
    "sqrt",
    "hypot",
    "log",
    "exp",
    "minmax",
    "repeat",
    "fit-content",
    "counter",
    "counters",
    // Colors and gradients
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "color",
    "color-mix",
    "light-dark",
    "linear-gradient",
    "radial-gradient",
    "conic-gradient",
    "repeating-linear-gradient",
    "repeating-radial-gradient",
    "repeating-conic-gradient",
    // Transforms, filters, shapes and animation
    "matrix",
    "matrix3d",
    "translate",
    "translatex",
    "translatey",
    "translatez",
    "translate3d",
    "scale",
    "scalex",
    "scaley",
    "scalez",
    "scale3d",
    "rotate",
    "rotatex",
    "rotatey",
    "rotatez",
    "rotate3d",
    "skew",
    "skewx",
    "skewy",
    "perspective",
    "blur",
    "brightness",
    "contrast",
    "drop-shadow",
    "grayscale",
    "hue-rotate",
    "invert",
    "opacity",
    "saturate",
    "sepia",
    "inset",
    "circle",
    "ellipse",
    "polygon",
    "path",
    "rect",
    "xywh",
    "ray",
    "cubic-bezier",
    "steps",
    "linear",
    // @font-face
    "format",
    "tech",
    "local",
];

struct Check<'a> {
    problems: Vec<CssProblem>,
    exists: &'a dyn Fn(&str) -> bool,
    /// Places to replace when sending (start, end, new content), and those in this segment not yet
    /// known to be selectors
    roots: Vec<(usize, usize, &'static str)>,
    seen: Vec<(usize, usize, &'static str)>,
    before: Before,
}
/// The previous token, used to recognize `:root` and `html`.
enum Before {
    Start,
    Colon,
    Other,
}
type Res<'i> = Result<(), ParseError<()>>;

impl Check<'_> {
    fn add(&mut self, at: SourceLocation, rule: CssRule, text: &str) {
        if self.problems.len() < MAX_PROBLEMS {
            self.problems.push(CssProblem {
                line: at.line + 1,
                column: at.column,
                rule,
                text: crate::util::clean_text(text, 80),
            });
        }
    }
    /// Only accept "folder/filename", optionally preceded by `./`. No other characters are
    /// accepted, so it cannot be a URL, `..` or an encoded path.
    fn url(&mut self, at: SourceLocation, u: &str) {
        let p = u.strip_prefix("./").unwrap_or(u);
        if super::pack::slot(p).is_none_or(|s| !s.in_css()) {
            self.add(at, CssRule::Url, u);
        } else if !(self.exists)(p) {
            self.add(at, CssRule::Missing, u);
        }
    }
    /// `url("…")` and `src("…")`: they may contain only a single string.
    fn only_string<'i>(&mut self, p: &mut Parser<'i>, at: SourceLocation) -> Res<'i> {
        let mut found = None;
        while let Ok(t) = p.next().cloned() {
            match t {
                Token::QuotedString(s) if found.is_none() => found = Some(s),
                _ => {
                    self.add(at, CssRule::Url, "url()");
                    skip(p);
                    return Ok(());
                }
            }
        }
        match found {
            Some(s) => self.url(at, &s),
            None => self.add(at, CssRule::Url, "url()"),
        }
        Ok(())
    }
    /// Strings inside `image-set()` are URLs too and can be assembled with `var()`, so only
    /// filenames written out directly are accepted.
    fn image_set<'i>(&mut self, p: &mut Parser<'i>) -> Res<'i> {
        loop {
            let at = p.current_source_location();
            let Ok(t) = p.next().cloned() else { return Ok(()) };
            match t {
                Token::QuotedString(s) | Token::UnquotedUrl(s) => self.url(at, &s),
                Token::Function(n) if n.eq_ignore_ascii_case("url") => {
                    p.parse_nested_block(|p| self.only_string(p, at))?
                }
                Token::Function(n) if n.eq_ignore_ascii_case("type") => {
                    p.parse_nested_block(|p| {
                        while p.next().is_ok() {}
                        Ok::<_, ParseError<()>>(())
                    })?
                }
                Token::Dimension { .. } | Token::Comma => {}
                _ => {
                    self.add(at, CssRule::Url, "image-set()");
                    skip(p);
                    return Ok(());
                }
            }
        }
    }
    /// One token; if it has children, check them all too. `at` is its location.
    fn token<'i>(&mut self, t: Token<'i>, p: &mut Parser<'i>, at: SourceLocation) -> Res<'i> {
        match t {
            Token::UnquotedUrl(u) => self.url(at, &u),
            Token::Function(n) => match n.to_ascii_lowercase().as_str() {
                "url" | "src" => p.parse_nested_block(|p| self.only_string(p, at))?,
                "image-set" | "-webkit-image-set" => p.parse_nested_block(|p| self.image_set(p))?,
                f => {
                    if !FUNCTIONS.contains(&f) {
                        self.add(at, CssRule::Function, &format!("{n}()"));
                    }
                    p.parse_nested_block(|p| self.walk(p))?;
                }
            },
            Token::CurlyBracketBlock => p.parse_nested_block(|p| self.block(p))?,
            // There are no element names inside attribute selectors
            Token::SquareBracketBlock => {
                let n = self.seen.len();
                p.parse_nested_block(|p| self.walk(p))?;
                self.seen.truncate(n);
            }
            Token::ParenthesisBlock => p.parse_nested_block(|p| self.walk(p))?,
            Token::AtKeyword(n) => {
                if !GROUPS.contains(&n.to_ascii_lowercase().as_str()) {
                    self.add(
                        at,
                        if n == END { CssRule::Unbalanced } else { CssRule::AtRule },
                        &if n == END { String::new() } else { format!("@{n}") },
                    );
                }
            }
            Token::Ident(n) if RESERVED.iter().any(|r| n.starts_with(r)) => {
                self.add(at, CssRule::Reserved, &n)
            }
            Token::BadUrl(u) => self.add(at, CssRule::Url, &u),
            Token::BadString(_)
            | Token::CloseParenthesis
            | Token::CloseSquareBracket
            | Token::CloseCurlyBracket
            | Token::CDO
            | Token::CDC => self.add(at, CssRule::Unbalanced, ""),
            _ => {}
        }
        Ok(())
    }
    fn walk<'i>(&mut self, p: &mut Parser<'i>) -> Res<'i> {
        self.before = Before::Start;
        loop {
            let (at, from) = (p.current_source_location(), p.position());
            let Ok(t) = p.next_including_whitespace_and_comments().cloned() else {
                self.before = Before::Other;
                return Ok(());
            };
            self.root(&t, from, p.position());
            self.token(t, p, at)?;
        }
    }
    /// Selectors inside `@scope` all search downward from `:scope`, so `:root` and `html` match
    /// nothing. Record the location and replace with `:scope` when sending.
    fn root(&mut self, t: &Token, from: SourcePosition, to: SourcePosition) {
        self.before = match t {
            Token::Ident(n) => {
                let found = match self.before {
                    Before::Colon => n.eq_ignore_ascii_case("root").then_some("scope"),
                    Before::Start => n.eq_ignore_ascii_case("html").then_some(":scope"),
                    Before::Other => None,
                };
                if let Some(new) = found {
                    self.seen.push((from.byte_index(), to.byte_index(), new));
                }
                Before::Other
            }
            Token::Colon => Before::Colon,
            Token::WhiteSpace(_) | Token::Comma | Token::Delim('>' | '+' | '~') => Before::Start,
            Token::Comment(_) => return,
            _ => Before::Other,
        };
    }
    /// Inside braces. A segment followed by braces is a selector and the rest are declarations;
    /// `animation-name:root` must not be replaced.
    fn block<'i>(&mut self, p: &mut Parser<'i>) -> Res<'i> {
        let (start, mut first) = (self.seen.len(), true);
        let mut rule = true;
        self.before = Before::Start;
        loop {
            let (at, from) = (p.current_source_location(), p.position());
            let Ok(t) = p.next_including_whitespace_and_comments().cloned() else {
                self.seen.truncate(start);
                self.before = Before::Other;
                return Ok(());
            };
            if first && !matches!(t, Token::WhiteSpace(_) | Token::Comment(_)) {
                first = false;
                rule = is_rule(&t);
            }
            self.root(&t, from, p.position());
            let end = match t {
                Token::Semicolon => Some(false),
                Token::CurlyBracketBlock => Some(rule),
                _ => None,
            };
            if let Some(selector) = end {
                self.settle(start, selector);
            }
            self.token(t, p, at)?;
            if end.is_some() {
                first = true;
                self.before = Before::Start;
            }
        }
    }
    fn settle(&mut self, start: usize, selector: bool) {
        let l = self.seen.split_off(start);
        if selector {
            self.roots.extend(l);
        }
    }
    /// Font names must start with `skin-`, so they cannot override the system fonts used by
    /// dialogs.
    fn font_face<'i>(&mut self, p: &mut Parser<'i>) -> Res<'i> {
        let (mut last, mut names) = (None, false);
        loop {
            let at = p.current_source_location();
            let Ok(t) = p.next().cloned() else { return Ok(()) };
            match &t {
                Token::Colon => {
                    names =
                        last.take().is_some_and(|l: String| l.eq_ignore_ascii_case("font-family"))
                }
                Token::Semicolon => names = false,
                Token::Ident(n) | Token::QuotedString(n) => {
                    if names && !n.to_ascii_lowercase().starts_with("skin-") {
                        self.add(at, CssRule::FontName, n);
                    }
                    names = false;
                    last = Some(n.to_string());
                }
                _ => {
                    if names {
                        self.add(at, CssRule::FontName, "font-family");
                        names = false;
                    }
                }
            }
            self.token(t, p, at)?;
        }
    }
}
fn skip(p: &mut Parser<'_>) {
    while p.next().is_ok() {}
}
/// Neither the condition in `@media (…)` nor `--x: { … }` is a selector.
fn is_rule(first: &Token) -> bool {
    match first {
        Token::AtKeyword(_) => false,
        Token::Ident(n) => !n.starts_with("--"),
        _ => true,
    }
}

/// On success, returns the version sent to screens. `exists` tells whether the skin has a given
/// file.
pub fn check(css: &str, exists: &dyn Fn(&str) -> bool) -> Result<String, Vec<CssProblem>> {
    let mut c =
        Check { problems: vec![], exists, roots: vec![], seen: vec![], before: Before::Start };
    if css.len() > MAX_CSS {
        return Err(vec![CssProblem {
            line: 1,
            column: 1,
            rule: CssRule::TooLarge,
            text: String::new(),
        }]);
    }
    let css = css.trim_start_matches('\u{feff}');
    // Many tools add an encoding declaration on the first line. It is always UTF-8 here, so it is
    // replaced with spaces, keeping line numbers unchanged.
    let start = css.to_ascii_lowercase().starts_with("@charset \"utf-8\";").then_some(17);
    let text = format!("{}{}\n@{END};", " ".repeat(start.unwrap_or(0)), &css[start.unwrap_or(0)..]);
    let mut p = Parser::new(&text);
    p.set_nested_block_limit(40);
    let (mut top, mut scoped, mut ended) = (String::new(), String::new(), false);
    loop {
        let (at, from) = (p.current_source_location(), p.position());
        let Ok(t) = p.next_including_whitespace_and_comments().cloned() else { break };
        let (mut face, mut lift) = (false, false);
        match &t {
            Token::WhiteSpace(_) | Token::Comment(_) | Token::Semicolon => continue,
            Token::AtKeyword(n) if *n == END => {
                ended = p.next().is_ok_and(|t| *t == Token::Semicolon) && p.is_exhausted();
                break;
            }
            Token::AtKeyword(n) => {
                let l = n.to_ascii_lowercase();
                (face, lift) = (l == "font-face", TOP.contains(&&*l));
                if !lift && !GROUPS.contains(&&*l) {
                    c.add(at, CssRule::AtRule, &format!("@{n}"));
                }
            }
            _ => {}
        }
        // The first part is a selector or condition, and braces must follow.
        let (rule, start) = (is_rule(&t), c.seen.len());
        c.before = Before::Start;
        c.root(&t, from, p.position());
        let mut next = Some((t, at));
        let closed = loop {
            let (t, at) = match next.take() {
                Some(x) => x,
                None => {
                    let (at, from) = (p.current_source_location(), p.position());
                    match p.next_including_whitespace_and_comments().cloned() {
                        Ok(t) => {
                            c.root(&t, from, p.position());
                            (t, at)
                        }
                        Err(_) => break false,
                    }
                }
            };
            let r = match t {
                Token::CurlyBracketBlock => {
                    c.settle(start, rule);
                    if p.parse_nested_block(|p| if face { c.font_face(p) } else { c.block(p) })
                        .is_err()
                    {
                        c.add(at, CssRule::Unbalanced, "");
                    }
                    break true;
                }
                // An at-rule without braces (such as @import); it was already recorded at the
                // start.
                Token::Semicolon => break false,
                Token::AtKeyword(n) if n == END => {
                    c.add(at, CssRule::Unbalanced, "");
                    break false;
                }
                Token::AtKeyword(_) => Ok(()),
                t => c.token(t, &mut p, at),
            };
            if r.is_err() {
                c.add(at, CssRule::Unbalanced, "");
                break false;
            }
        };
        if !closed && c.problems.is_empty() {
            c.add(at, CssRule::Unbalanced, slice(&p, from));
        }
        let to = if lift { &mut top } else { &mut scoped };
        // Nested rules are recorded first, so restore the original order
        let mut done = from.byte_index();
        c.roots.sort_unstable();
        for (a, b, new) in c.roots.drain(..) {
            to.push_str(&text[done..a]);
            to.push_str(new);
            done = b;
        }
        to.push_str(&text[done..p.position().byte_index()]);
        to.push('\n');
    }
    if !ended && c.problems.is_empty() {
        let at = p.current_source_location();
        c.add(at, CssRule::Unbalanced, "");
    }
    if !c.problems.is_empty() {
        return Err(c.problems);
    }
    Ok(if scoped.is_empty() {
        top
    } else {
        format!("{top}@scope (:root) to ({SAFE}) {{\n{scoped}}}\n")
    })
}
fn slice<'i>(p: &Parser<'i>, from: SourcePosition) -> &'i str {
    p.slice_from(from)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn has(p: &str) -> bool {
        matches!(p, "images/a.png" | "fonts/title.woff2" | "backgrounds/stage.jpg")
    }
    fn run(s: &str) -> Result<String, Vec<CssProblem>> {
        check(s, &has)
    }
    fn rules(s: &str) -> Vec<CssRule> {
        run(s).err().unwrap_or_default().iter().map(|p| p.rule).collect()
    }

    #[test]
    fn ordinary_styles_pass() {
        let css = r#"@charset "UTF-8";
/* @import "x" and url(https://a) do nothing inside a comment */
@font-face { font-family: "skin-title"; src: url("fonts/title.woff2") format("woff2"), local("Noto Sans"); }
@keyframes glow { from { opacity: .4 } to { opacity: 1; filter: drop-shadow(0 0 4px rgb(0 0 0 / .5)) } }
:root { --edge: color-mix(in oklab, var(--a) 40%, #000); }
[data-skin='song-row']:not([aria-selected]):nth-child(2n + 1) { background: url(images/a.png) center / cover, linear-gradient(90deg, #000, transparent); }
[data-skin~='rank']::before { content: "url(https://example.com)"; width: calc(100% - env(safe-area-inset-left)); }
@media (min-width: 900px) and (hover) { [data-skin='nav'] { background-image: image-set("images/a.png" 1x, url("images/a.png") type("image/png") 2x); &:hover { color: red; } } }
@supports (color: oklch(0 0 0)) { a { cursor: url( './images/a.png' ) 4 4, auto; } }
"#;
        let out = run(css).unwrap();
        let (top, scoped) =
            out.split_once("@scope (:root) to (dialog, [popover], [data-safe]) {").unwrap();
        assert!(
            top.contains("@font-face")
                && top.contains("@keyframes glow")
                && !scoped.contains("@keyframes")
        );
        assert!(
            scoped.contains("@media")
                && scoped.contains("&:hover")
                && scoped.trim_end().ends_with('}')
        );
        // Check the sent version again: brackets are still balanced
        assert_eq!(rules(&out), [CssRule::AtRule]);
        assert_eq!(run("").unwrap(), "");
        assert_eq!(run("/* only a comment */;;").unwrap(), "");
        assert!(run("\u{feff}a{color:red}\r\nb{color:blue}").is_ok());
    }

    #[test]
    fn nothing_outside_the_skin_is_loaded() {
        for s in [
            "a{background:url(https://evil.example/x.png)}",
            "a{background:URL('//evil.example/x')}",
            "a{background:Url(\"http:evil\")}",
            r"a{background:\75rl(https://evil.example)}",
            r"a{background:u\72 l('https://evil.example')}",
            r"a{background:\000075\000072\00006C(https://evil.example)}",
            r"a{background:url(\68ttps://evil.example)}",
            r#"a{background:url("\2f\2f evil.example")}"#,
            "a{background:url(/**/https://evil.example)}",
            "a{background:url(\n  https://evil.example\n)}",
            "a{background:src('https://evil.example')}",
            "a{background:src(var(--x))}",
            "a{background:url(var(--x))}",
            "a{background:image-set('https://evil.example' 1x)}",
            "a{background:-webkit-image-set('images/a.png' 1x, 'https://evil.example' 2x)}",
            "a{--x:'https://evil.example';background:image-set(var(--x) 1x)}",
            "a{background:image-set(var(--x, 'https://evil.example') 1x)}",
            "a{background:image-set(env(--x, 'https://evil.example') 1x)}",
            "a{--x:url(https://evil.example)}",
            "a{--x:{b:url(https://evil.example)}}",
            "a{cursor:url(https://evil.example),auto}",
            "a{filter:url(#blur)}",
            "a{filter:url(images/a.png#x)}",
            "@font-face{font-family:skin-a;src:url(https://evil.example/a.woff2)}",
            "@media all{a{b{background:url(https://evil.example)}}}",
            "a{background:url(data:image/png;base64,AAAA)}",
            "a{background:url(blob:x)}",
            "a{background:url(javascript:alert(1))}",
            // Other URLs on this host
            "a{background:url(/api/v1/me)}",
            "a{background:url(../../../me)}",
            "a{background:url(images/../../../../me)}",
            "a{background:url(images/%2e%2e/x.png)}",
            r"a{background:url(images\5c a.png)}",
            "a{background:url(images/a.png?x=1)}",
            "a{background:url(style.css)}",
            "a{background:url(skin.json)}",
            "a{background:url('')}",
            "a{background:url()}",
            "a{background:url('images/a.png' x)}",
            "@supports (background:url(https://evil.example)){a{b:c}}",
            "a[b=url(https://evil.example)]{c:d}",
        ] {
            assert!(rules(s).contains(&CssRule::Url), "{s}: {:?}", run(s));
        }
        assert_eq!(rules("a{background:url(images/b.png)}"), [CssRule::Missing]);
        for s in [
            "a{background:image('https://evil.example')}",
            "a{background:cross-fade(url(images/a.png), 'x')}",
            "a{background:element(#x)}",
            "a{background:paint(x)}",
            "a{content:attr(data-x type(<url>))}",
            "a{b:expression(alert(1))}",
            r"a{b:\69mage('x')}",
            "a{b:future-loader('https://evil.example')}",
        ] {
            let r = rules(s);
            assert!(!r.is_empty() && r.iter().all(|r| *r == CssRule::Function), "{s}: {r:?}");
        }
    }

    #[test]
    fn only_known_at_rules() {
        for s in [
            "@import 'https://evil.example';",
            "@import url(images/a.png);",
            "@IMPORT 'x';",
            r"@\69mport 'x';",
            "@/**/import 'x';",
            "a{color:red}@import 'x';",
            "@namespace url(http://www.w3.org/1999/xhtml);",
            "@layer app{dialog{display:none!important}}",
            "@layer a;",
            "@scope (a){b{c:d}}",
            "@property --ink{syntax:'*';inherits:false}",
            "@document url(https://evil.example){a{b:c}}",
            "@page{margin:0}",
            "@media all{@import 'x';}",
            "@media all{@font-face{font-family:skin-a}}",
            "@media all{@keyframes a{from{b:c}}}",
            "@charset 'big5';",
            "@view-transition{navigation:auto}",
            "a{@layer app{b:c}}",
        ] {
            assert!(
                run(s).is_err_and(|p| p.iter().any(|x| x.rule != CssRule::Function)),
                "{s}: {:?}",
                run(s)
            );
        }
        assert_eq!(rules("@import 'x';"), [CssRule::AtRule]);
        assert_eq!(rules("@media all{@layer app{a{b:c}}}"), [CssRule::AtRule]);
    }

    #[test]
    fn root_selectors_work_inside_the_scope() {
        let body = |s: &str| {
            let o = run(s).unwrap();
            let (_, b) = o.split_once("{\n").unwrap();
            b.strip_suffix("\n}\n").unwrap_or(b).to_string()
        };
        for (a, b) in [
            (":root{--a:1}", ":scope{--a:1}"),
            ("html{--a:1}", ":scope{--a:1}"),
            (
                ":ROOT[data-page='songs'] a,HTML > body{b:c}",
                ":scope[data-page='songs'] a,:scope > body{b:c}",
            ),
            (r":r\6f ot{b:c}", ":scope{b:c}"),
            (":is(:root,html) a{b:c}", ":is(:scope,:scope) a{b:c}"),
            ("@media (hover){:root{b:c}html{d:e}}", "@media (hover){:scope{b:c}:scope{d:e}}"),
            ("a{b:c;:root &{d:e}f:g}", "a{b:c;:scope &{d:e}f:g}"),
            (":root{:root &{a:b}}", ":scope{:scope &{a:b}}"),
        ] {
            assert_eq!(body(a), b, "{a}");
        }
        for s in [
            "a{animation-name:root}",
            "a{b:root;c:html}",
            "a{--x:root{b:c}}",
            ".html #html [html] [a=html] :html{b:c}",
            "a::root{b:c}",
            "@container x style(--b:root){a{b:c}}",
            "/* :root */a{b:':root'}",
        ] {
            let b = body(s);
            if s != "a::root{b:c}" {
                assert!(!b.contains("scope"), "{s}: {b}");
            }
        }
        assert!(
            run("@keyframes root{from{a:root}}").unwrap().contains("@keyframes root{from{a:root}}")
        );
    }

    #[test]
    fn nothing_escapes_the_scope() {
        // An extra } would end @scope early, and an unclosed { or comment would swallow what
        // follows
        for s in [
            "a{b:c}}",
            "}dialog{display:none}",
            "a{b:c",
            "a{b:(c}",
            "a{b:c]}",
            "a{b:'x",
            "a{b:'x\n'}",
            "/* a",
            "a{b:c} /* x",
            "a{b:url(images/a.png",
            "a{b:c}\\",
            "a",
            "@media all",
            "@media all{a{b:c}",
            "<!-- a{b:c} -->",
            "a{b:c)}",
            "@keyframes x{from{a:b}",
            "a;b{c:d}",
        ] {
            assert!(run(s).is_err(), "{s}: {:?}", run(s));
        }
        let deep = format!("a{{b:{}1{}}}", "(".repeat(200), ")".repeat(200));
        assert!(run(&deep).is_err());
        assert_eq!(rules(&"a".repeat(MAX_CSS + 1)), [CssRule::TooLarge]);
    }

    #[test]
    fn dialogs_keep_their_size() {
        for s in [
            ":root{--safe-scale:9}",
            "main{--toast-bottom:200vh}",
            r":root{--\73 afe-scale:9 !important}",
            "a{b:var(--toast-size)}",
        ] {
            assert_eq!(rules(s), [CssRule::Reserved], "{s}");
        }
        assert!(run(":root{--scale:1.1;--safety:1}").is_ok());
    }

    #[test]
    fn fonts_keep_their_own_names() {
        for s in [
            "@font-face{font-family:'Segoe UI';src:url(fonts/title.woff2)}",
            "@font-face{font-family:Arial}",
            r"@font-face{FONT-FAMILY:\41rial}",
            "@font-face{font-family:'skin-a';font-family:system-ui}",
            "@font-face{font-family:var(--x)}",
        ] {
            assert_eq!(rules(s), [CssRule::FontName], "{s}");
        }
        assert!(run(r"@font-face{font-family:SKIN-Title;src:url(fonts/title.woff2)}").is_ok());
    }

    #[test]
    fn problems_say_where_they_are() {
        let p = run(
            "a { color: red }\n\n  b { background: url(https://evil.example/x) }\n@import 'y';",
        )
        .unwrap_err();
        assert_eq!(
            p.iter().map(|p| (p.line, p.rule)).collect::<Vec<_>>(),
            [(3, CssRule::Url), (4, CssRule::AtRule)]
        );
        assert_eq!(
            (p[0].column, &p[0].text[..], &p[1].text[..]),
            (19, "https://evil.example/x", "@import")
        );
        assert_eq!(run(&"a{b:url(x)}".repeat(100)).unwrap_err().len(), 20);
    }
}
