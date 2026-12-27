//! 檢查 skin 的 `style.css`，再整理成送給畫面的版本。
//!
//! skin 的 CSS 只能用 skin 裡的檔案。瀏覽器的 CSP 擋不住圖片（搜尋結果的縮圖來自別的網站），所以在這裡用真正的
//! 斷詞器看過每一個 token：跳脫字元、註解與大小寫都已經還原，看到的就是瀏覽器會看到的。
//! 規則一律採用允許清單，沒列出的 @ 規則與函式不接受，以後 CSS 多了新的載入方式也不會漏掉。
//!
//! 送出的版本包在 `@scope` 裡，對話框與通知在範圍外。`@font-face` 與 `@keyframes` 不能放在 `@scope` 裡，所以移到前面。
use cssparser::{ParseError, Parser, SourceLocation, SourcePosition, Token};
use kara_core::{CssProblem, CssRule};

pub const MAX_CSS: usize = 512 << 10;
const MAX_PROBLEMS: usize = 20;
/// 接在最後面的記號。前面的括號、引號或註解沒有結束時，它會被吃掉，就看不到了。
const END: &str = "keyup-end";
/// skin 的規則碰不到的元素：對話框、通知，與標明 `data-safe` 的地方。
const SAFE: &str = "dialog, [popover], [data-safe]";

/// 對話框的大小與通知的位置用的變數。改了它們，就能把對話框變得看不到。
const RESERVED: [&str; 2] = ["--safe-", "--toast-"];

/// 可以包住其他規則的 @ 規則。
const GROUPS: [&str; 4] = ["media", "supports", "container", "starting-style"];
/// 只能放在最外層的 @ 規則。
const TOP: [&str; 3] = ["font-face", "keyframes", "-webkit-keyframes"];
const FUNCTIONS: &[&str] = &[
    // 選擇器
    "not", "is", "where", "has", "nth-child", "nth-last-child", "nth-of-type", "nth-last-of-type", "lang", "dir", "selector", "style",
    // 數值
    "var", "env", "calc", "min", "max", "clamp", "round", "mod", "rem", "abs", "sign", "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "pow", "sqrt", "hypot", "log", "exp", "minmax", "repeat", "fit-content", "counter", "counters",
    // 顏色與漸層
    "rgb", "rgba", "hsl", "hsla", "hwb", "lab", "lch", "oklab", "oklch", "color", "color-mix", "light-dark", "linear-gradient", "radial-gradient", "conic-gradient", "repeating-linear-gradient", "repeating-radial-gradient", "repeating-conic-gradient",
    // 變形、濾鏡、形狀與動畫
    "matrix", "matrix3d", "translate", "translatex", "translatey", "translatez", "translate3d", "scale", "scalex", "scaley", "scalez", "scale3d", "rotate", "rotatex", "rotatey", "rotatez", "rotate3d", "skew", "skewx", "skewy", "perspective",
    "blur", "brightness", "contrast", "drop-shadow", "grayscale", "hue-rotate", "invert", "opacity", "saturate", "sepia", "inset", "circle", "ellipse", "polygon", "path", "rect", "xywh", "ray", "cubic-bezier", "steps", "linear",
    // @font-face
    "format", "tech", "local",
];

struct Check<'a> { problems: Vec<CssProblem>, exists: &'a dyn Fn(&str) -> bool }
type Res<'i> = Result<(), ParseError<()>>;

impl Check<'_> {
    fn add(&mut self, at: SourceLocation, rule: CssRule, text: &str) {
        if self.problems.len() < MAX_PROBLEMS { self.problems.push(CssProblem { line: at.line + 1, column: at.column, rule, text: crate::util::clean_text(text, 80) }); }
    }
    /// 只接受「資料夾/檔名」，前面可以有 `./`。不接受任何其他字元，所以不會是網址、`..` 或編碼過的路徑。
    fn url(&mut self, at: SourceLocation, u: &str) {
        let p = u.strip_prefix("./").unwrap_or(u);
        if super::pack::slot(p).is_none_or(|s| !s.in_css()) { self.add(at, CssRule::Url, u); } else if !(self.exists)(p) { self.add(at, CssRule::Missing, u); }
    }
    /// `url("…")` 與 `src("…")`：裡面只能是一個字串。
    fn only_string<'i>(&mut self, p: &mut Parser<'i>, at: SourceLocation) -> Res<'i> {
        let mut found = None;
        while let Ok(t) = p.next().cloned() { match t { Token::QuotedString(s) if found.is_none() => found = Some(s), _ => { self.add(at, CssRule::Url, "url()"); skip(p); return Ok(()); } } }
        match found { Some(s) => self.url(at, &s), None => self.add(at, CssRule::Url, "url()") }
        Ok(())
    }
    /// `image-set()` 裡的字串也是網址，而且可以用 `var()` 組出來，所以只接受直接寫出的檔名。
    fn image_set<'i>(&mut self, p: &mut Parser<'i>) -> Res<'i> {
        loop {
            let at = p.current_source_location();
            let Ok(t) = p.next().cloned() else { return Ok(()) };
            match t {
                Token::QuotedString(s) | Token::UnquotedUrl(s) => self.url(at, &s),
                Token::Function(n) if n.eq_ignore_ascii_case("url") => p.parse_nested_block(|p| self.only_string(p, at))?,
                Token::Function(n) if n.eq_ignore_ascii_case("type") => p.parse_nested_block(|p| { while p.next().is_ok() {} Ok::<_, ParseError<()>>(()) })?,
                Token::Dimension { .. } | Token::Comma => {}
                _ => { self.add(at, CssRule::Url, "image-set()"); skip(p); return Ok(()); }
            }
        }
    }
    /// 一個 token；有子層時一起看完。`at` 是它的位置。
    fn token<'i>(&mut self, t: Token<'i>, p: &mut Parser<'i>, at: SourceLocation) -> Res<'i> {
        match t {
            Token::UnquotedUrl(u) => self.url(at, &u),
            Token::Function(n) => match n.to_ascii_lowercase().as_str() {
                "url" | "src" => p.parse_nested_block(|p| self.only_string(p, at))?,
                "image-set" | "-webkit-image-set" => p.parse_nested_block(|p| self.image_set(p))?,
                f => {
                    if !FUNCTIONS.contains(&f) { self.add(at, CssRule::Function, &format!("{n}()")); }
                    p.parse_nested_block(|p| self.walk(p))?;
                }
            },
            Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => p.parse_nested_block(|p| self.walk(p))?,
            Token::AtKeyword(n) => if !GROUPS.contains(&n.to_ascii_lowercase().as_str()) { self.add(at, if n == END { CssRule::Unbalanced } else { CssRule::AtRule }, &if n == END { String::new() } else { format!("@{n}") }); },
            Token::Ident(n) if RESERVED.iter().any(|r| n.starts_with(r)) => self.add(at, CssRule::Reserved, &n),
            Token::BadUrl(u) => self.add(at, CssRule::Url, &u),
            Token::BadString(_) | Token::CloseParenthesis | Token::CloseSquareBracket | Token::CloseCurlyBracket | Token::CDO | Token::CDC => self.add(at, CssRule::Unbalanced, ""),
            _ => {}
        }
        Ok(())
    }
    fn walk<'i>(&mut self, p: &mut Parser<'i>) -> Res<'i> {
        loop {
            let at = p.current_source_location();
            let Ok(t) = p.next_including_whitespace_and_comments().cloned() else { return Ok(()) };
            self.token(t, p, at)?;
        }
    }
    /// 字型的名稱要以 `skin-` 開頭，才不會蓋掉對話框用的系統字型。
    fn font_face<'i>(&mut self, p: &mut Parser<'i>) -> Res<'i> {
        let (mut last, mut names) = (None, false);
        loop {
            let at = p.current_source_location();
            let Ok(t) = p.next().cloned() else { return Ok(()) };
            match &t {
                Token::Colon => names = last.take().is_some_and(|l: String| l.eq_ignore_ascii_case("font-family")),
                Token::Semicolon => names = false,
                Token::Ident(n) | Token::QuotedString(n) => {
                    if names && !n.to_ascii_lowercase().starts_with("skin-") { self.add(at, CssRule::FontName, n); }
                    names = false;
                    last = Some(n.to_string());
                }
                _ => if names { self.add(at, CssRule::FontName, "font-family"); names = false; },
            }
            self.token(t, p, at)?;
        }
    }
}
fn skip(p: &mut Parser<'_>) { while p.next().is_ok() {} }

/// 通過時回傳送給畫面的版本。`exists` 是 skin 裡有沒有這個檔案。
pub fn check(css: &str, exists: &dyn Fn(&str) -> bool) -> Result<String, Vec<CssProblem>> {
    let mut c = Check { problems: vec![], exists };
    if css.len() > MAX_CSS { return Err(vec![CssProblem { line: 1, column: 1, rule: CssRule::TooLarge, text: String::new() }]); }
    let css = css.trim_start_matches('\u{feff}');
    // 很多工具會在第一行加上編碼。這裡一律是 UTF-8，所以換成空白，行號不變。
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
            Token::AtKeyword(n) if *n == END => { ended = p.next().is_ok_and(|t| *t == Token::Semicolon) && p.is_exhausted(); break; }
            Token::AtKeyword(n) => {
                let l = n.to_ascii_lowercase();
                (face, lift) = (l == "font-face", TOP.contains(&&*l));
                if !lift && !GROUPS.contains(&&*l) { c.add(at, CssRule::AtRule, &format!("@{n}")); }
            }
            _ => {}
        }
        // 前半段是選擇器或條件，接著一定是大括號。
        let mut next = Some((t, at));
        let closed = loop {
            let (t, at) = match next.take() { Some(x) => x, None => { let at = p.current_source_location(); match p.next_including_whitespace_and_comments().cloned() { Ok(t) => (t, at), Err(_) => break false } } };
            let r = match t {
                Token::CurlyBracketBlock => { if p.parse_nested_block(|p| if face { c.font_face(p) } else { c.walk(p) }).is_err() { c.add(at, CssRule::Unbalanced, ""); } break true; }
                // 沒有大括號的 @ 規則（例如 @import）；一開始已經記下來了。
                Token::Semicolon => break false,
                Token::AtKeyword(n) if n == END => { c.add(at, CssRule::Unbalanced, ""); break false; }
                Token::AtKeyword(_) => Ok(()),
                t => c.token(t, &mut p, at),
            };
            if r.is_err() { c.add(at, CssRule::Unbalanced, ""); break false; }
        };
        if !closed && c.problems.is_empty() { c.add(at, CssRule::Unbalanced, slice(&p, from)); }
        let to = if lift { &mut top } else { &mut scoped };
        to.push_str(p.slice_from(from));
        to.push('\n');
    }
    if !ended && c.problems.is_empty() { let at = p.current_source_location(); c.add(at, CssRule::Unbalanced, ""); }
    if !c.problems.is_empty() { return Err(c.problems); }
    Ok(if scoped.is_empty() { top } else { format!("{top}@scope (:root) to ({SAFE}) {{\n{scoped}}}\n") })
}
fn slice<'i>(p: &Parser<'i>, from: SourcePosition) -> &'i str { p.slice_from(from) }

#[cfg(test)]
mod tests {
    use super::*;
    fn has(p: &str) -> bool { matches!(p, "images/a.png" | "fonts/title.woff2" | "backgrounds/stage.jpg") }
    fn run(s: &str) -> Result<String, Vec<CssProblem>> { check(s, &has) }
    fn rules(s: &str) -> Vec<CssRule> { run(s).err().unwrap_or_default().iter().map(|p| p.rule).collect() }

    #[test]
    fn ordinary_styles_pass() {
        let css = r#"@charset "UTF-8";
/* 註解裡的 @import "x" 與 url(https://a) 沒有作用 */
@font-face { font-family: "skin-title"; src: url("fonts/title.woff2") format("woff2"), local("Noto Sans"); }
@keyframes glow { from { opacity: .4 } to { opacity: 1; filter: drop-shadow(0 0 4px rgb(0 0 0 / .5)) } }
:root { --edge: color-mix(in oklab, var(--a) 40%, #000); }
[data-skin='song-row']:not([aria-selected]):nth-child(2n + 1) { background: url(images/a.png) center / cover, linear-gradient(90deg, #000, transparent); }
[data-skin~='rank']::before { content: "url(https://example.com)"; width: calc(100% - env(safe-area-inset-left)); }
@media (min-width: 900px) and (hover) { [data-skin='nav'] { background-image: image-set("images/a.png" 1x, url("images/a.png") type("image/png") 2x); &:hover { color: red; } } }
@supports (color: oklch(0 0 0)) { a { cursor: url( './images/a.png' ) 4 4, auto; } }
"#;
        let out = run(css).unwrap();
        let (top, scoped) = out.split_once("@scope (:root) to (dialog, [popover], [data-safe]) {").unwrap();
        assert!(top.contains("@font-face") && top.contains("@keyframes glow") && !scoped.contains("@keyframes"));
        assert!(scoped.contains("@media") && scoped.contains("&:hover") && scoped.trim_end().ends_with('}'));
        // 送出的版本再檢查一次，括號仍然是成對的
        assert_eq!(rules(&out), [CssRule::AtRule]);
        assert_eq!(run("").unwrap(), "");
        assert_eq!(run("/* only a comment */;;").unwrap(), "");
        assert!(run("\u{feff}a{color:red}\r\nb{color:blue}").is_ok());
    }

    #[test]
    fn nothing_outside_the_skin_is_loaded() {
        for s in [
            "a{background:url(https://evil.example/x.png)}", "a{background:URL('//evil.example/x')}", "a{background:Url(\"http:evil\")}",
            r"a{background:\75rl(https://evil.example)}", r"a{background:u\72 l('https://evil.example')}", r"a{background:\000075\000072\00006C(https://evil.example)}",
            r"a{background:url(\68ttps://evil.example)}", r#"a{background:url("\2f\2f evil.example")}"#, "a{background:url(/**/https://evil.example)}", "a{background:url(\n  https://evil.example\n)}",
            "a{background:src('https://evil.example')}", "a{background:src(var(--x))}", "a{background:url(var(--x))}",
            "a{background:image-set('https://evil.example' 1x)}", "a{background:-webkit-image-set('images/a.png' 1x, 'https://evil.example' 2x)}", "a{--x:'https://evil.example';background:image-set(var(--x) 1x)}", "a{background:image-set(var(--x, 'https://evil.example') 1x)}", "a{background:image-set(env(--x, 'https://evil.example') 1x)}",
            "a{--x:url(https://evil.example)}", "a{--x:{b:url(https://evil.example)}}", "a{cursor:url(https://evil.example),auto}", "a{filter:url(#blur)}", "a{filter:url(images/a.png#x)}",
            "@font-face{font-family:skin-a;src:url(https://evil.example/a.woff2)}", "@media all{a{b{background:url(https://evil.example)}}}", "a{background:url(data:image/png;base64,AAAA)}", "a{background:url(blob:x)}", "a{background:url(javascript:alert(1))}",
            // 這台主機的其他網址
            "a{background:url(/api/v1/me)}", "a{background:url(../../../me)}", "a{background:url(images/../../../../me)}", "a{background:url(images/%2e%2e/x.png)}", r"a{background:url(images\5c a.png)}", "a{background:url(images/a.png?x=1)}", "a{background:url(style.css)}", "a{background:url(skin.json)}", "a{background:url('')}", "a{background:url()}", "a{background:url('images/a.png' x)}",
            "@supports (background:url(https://evil.example)){a{b:c}}", "a[b=url(https://evil.example)]{c:d}",
        ] { assert!(rules(s).contains(&CssRule::Url), "{s}: {:?}", run(s)); }
        assert_eq!(rules("a{background:url(images/b.png)}"), [CssRule::Missing]);
        for s in ["a{background:image('https://evil.example')}", "a{background:cross-fade(url(images/a.png), 'x')}", "a{background:element(#x)}", "a{background:paint(x)}", "a{content:attr(data-x type(<url>))}", "a{b:expression(alert(1))}", r"a{b:\69mage('x')}", "a{b:future-loader('https://evil.example')}"] { let r = rules(s); assert!(!r.is_empty() && r.iter().all(|r| *r == CssRule::Function), "{s}: {r:?}"); }
    }

    #[test]
    fn only_known_at_rules() {
        for s in ["@import 'https://evil.example';", "@import url(images/a.png);", "@IMPORT 'x';", r"@\69mport 'x';", "@/**/import 'x';", "a{color:red}@import 'x';", "@namespace url(http://www.w3.org/1999/xhtml);", "@layer app{dialog{display:none!important}}", "@layer a;", "@scope (a){b{c:d}}", "@property --ink{syntax:'*';inherits:false}", "@document url(https://evil.example){a{b:c}}", "@page{margin:0}", "@media all{@import 'x';}", "@media all{@font-face{font-family:skin-a}}", "@media all{@keyframes a{from{b:c}}}", "@charset 'big5';", "@view-transition{navigation:auto}", "a{@layer app{b:c}}"] {
            assert!(run(s).is_err_and(|p| p.iter().any(|x| x.rule != CssRule::Function)), "{s}: {:?}", run(s));
        }
        assert_eq!(rules("@import 'x';"), [CssRule::AtRule]);
        assert_eq!(rules("@media all{@layer app{a{b:c}}}"), [CssRule::AtRule]);
    }

    #[test]
    fn nothing_escapes_the_scope() {
        // 多出的 } 會提早結束 @scope，沒結束的 { 或註解會吃掉後面的內容
        for s in ["a{b:c}}", "}dialog{display:none}", "a{b:c", "a{b:(c}", "a{b:c]}", "a{b:'x", "a{b:'x\n'}", "/* a", "a{b:c} /* x", "a{b:url(images/a.png", "a{b:c}\\", "a", "@media all", "@media all{a{b:c}", "<!-- a{b:c} -->", "a{b:c)}", "@keyframes x{from{a:b}", "a;b{c:d}"] {
            assert!(run(s).is_err(), "{s}: {:?}", run(s));
        }
        let deep = format!("a{{b:{}1{}}}", "(".repeat(200), ")".repeat(200));
        assert!(run(&deep).is_err());
        assert_eq!(rules(&"a".repeat(MAX_CSS + 1)), [CssRule::TooLarge]);
    }

    #[test]
    fn dialogs_keep_their_size() {
        for s in [":root{--safe-scale:9}", "main{--toast-bottom:200vh}", r":root{--\73 afe-scale:9 !important}", "a{b:var(--toast-size)}"] { assert_eq!(rules(s), [CssRule::Reserved], "{s}"); }
        assert!(run(":root{--scale:1.1;--safety:1}").is_ok());
    }

    #[test]
    fn fonts_keep_their_own_names() {
        for s in ["@font-face{font-family:'Segoe UI';src:url(fonts/title.woff2)}", "@font-face{font-family:Arial}", r"@font-face{FONT-FAMILY:\41rial}", "@font-face{font-family:'skin-a';font-family:system-ui}", "@font-face{font-family:var(--x)}"] { assert_eq!(rules(s), [CssRule::FontName], "{s}"); }
        assert!(run(r"@font-face{font-family:SKIN-Title;src:url(fonts/title.woff2)}").is_ok());
    }

    #[test]
    fn problems_say_where_they_are() {
        let p = run("a { color: red }\n\n  b { background: url(https://evil.example/x) }\n@import 'y';").unwrap_err();
        assert_eq!(p.iter().map(|p| (p.line, p.rule)).collect::<Vec<_>>(), [(3, CssRule::Url), (4, CssRule::AtRule)]);
        assert_eq!((p[0].column, &p[0].text[..], &p[1].text[..]), (19, "https://evil.example/x", "@import"));
        assert_eq!(run(&"a{b:url(x)}".repeat(100)).unwrap_err().len(), 20);
    }
}
