//! The stylesheet, for a page pullspace shares with the app it is a part of.
//!
//! On its own, or in a frame, the page is pullspace's: `style.css` sets the
//! document's variables on `:root`, its font on `body`, a reset on `*`, and
//! sizes the app to the viewport. Rendered inside another app (`crate::link`)
//! none of that may reach past pullspace's own box, nor anything of the host's
//! be mistaken for pullspace's. So the same stylesheet is rewritten, once, to
//! hang every rule off the box it was given:
//!
//! - every selector is under [`ROOT`]; `:root`, `html` and `body` *are* it;
//! - the box is a size container named [`CONTAINER`], so a query about the
//!   width is about the box (`@media (max-width: …)` becomes `@container`) and
//!   so are `vh` and `vw` (`cqh`, `cqw`); and it contains the layout, so what
//!   is `position: fixed` — a palette's mask, say — covers the box and not the
//!   host's page;
//! - every `@keyframes` is renamed with a prefix, since the names are global.
//!
//! It is a rewrite of this one stylesheet, not a CSS parser: what it has to
//! handle is what `style.css` has in it, and the tests say what that is.

/// The class of the box pullspace is drawn in, inside a host's page.
pub const ROOT: &str = ".pullspace";
/// The name of the container that box is.
pub const CONTAINER: &str = "pullspace";
/// What every animation's name starts with, scoped.
const KEYFRAMES: &str = "ps-";

/// What the box itself needs, ahead of everything the stylesheet says.
const BOX: &str = ".pullspace{container:pullspace/size;contain:layout;position:relative;isolation:isolate;\
width:100%;height:100%;overflow:hidden;}\n";

/// `css`, scoped under [`ROOT`], after what the box itself needs.
pub fn scope(css: &str) -> String {
    format!("{BOX}{}", scope_rules(css))
}

/// `css`'s rules, scoped under [`ROOT`]: for a sheet that goes after
/// [`scope`]'s, like the look's own `:root` of variables.
pub fn scope_rules(css: &str) -> String {
    let css = strip_comments(css);
    let names = keyframe_names(&css);
    let mut out = String::with_capacity(css.len() + css.len() / 4);
    rules(&css, &names, &mut out);
    out
}

/// The app's stylesheet, scoped, worked out the first time it is asked for.
pub fn stylesheet(css: &'static str) -> &'static str {
    static SCOPED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SCOPED.get_or_init(|| scope(css))
}

/// A run of rules: style rules, and the at-rules around them.
fn rules(css: &str, names: &[String], out: &mut String) {
    let mut rest = css;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return;
        }
        let Some(open) = find_top(rest, |c| c == '{' || c == ';') else {
            out.push_str(rest);
            return;
        };
        let prelude = rest[..open].trim();
        if rest.as_bytes()[open] == b';' {
            // `@import`, `@charset`: nothing to scope.
            out.push_str(prelude);
            out.push_str(";\n");
            rest = &rest[open + 1..];
            continue;
        }
        let Some(close) = matching(rest, open) else {
            out.push_str(rest);
            return;
        };
        let body = &rest[open + 1..close];
        rest = &rest[close + 1..];
        if let Some(at) = prelude.strip_prefix('@') {
            let keyword: String = at
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            let condition = at[keyword.len()..].trim();
            match keyword.as_str() {
                "media" => {
                    match width_only(condition) {
                        Some(query) => out.push_str(&format!("@container {CONTAINER} {query}")),
                        None => out.push_str(prelude),
                    }
                    out.push('{');
                    rules(body, names, out);
                    out.push_str("}\n");
                }
                "supports" | "container" | "layer" | "document" => {
                    out.push_str(prelude);
                    out.push('{');
                    rules(body, names, out);
                    out.push_str("}\n");
                }
                "keyframes" | "-webkit-keyframes" => {
                    out.push_str(&format!("@{keyword} {KEYFRAMES}{condition}{{"));
                    out.push_str(body.trim());
                    out.push_str("}\n");
                }
                // `@font-face` and the like: about the document, said once.
                _ => {
                    out.push_str(prelude);
                    out.push('{');
                    out.push_str(body.trim());
                    out.push_str("}\n");
                }
            }
            continue;
        }
        out.push_str(&selectors(prelude));
        out.push('{');
        out.push_str(&declarations(body, names));
        out.push_str("}\n");
    }
}

/// A selector list, each one under [`ROOT`].
fn selectors(list: &str) -> String {
    let mut seen: Vec<String> = Vec::new();
    for sel in split_top(list, ',') {
        let sel = sel.trim();
        if sel.is_empty() {
            continue;
        }
        let scoped = match ["html", "body", ":root"]
            .iter()
            .find_map(|root| sel.strip_prefix(root).filter(|rest| !continues_ident(rest)))
        {
            // The document is the box: `:root:fullscreen`, `body.x`.
            Some(rest) if !rest.starts_with(char::is_whitespace) || rest.trim().is_empty() => {
                format!("{ROOT}{}", rest.trim_end())
            }
            Some(rest) => format!("{ROOT} {}", rest.trim()),
            None => format!("{ROOT} {sel}"),
        };
        if !seen.contains(&scoped) {
            seen.push(scoped);
        }
    }
    seen.join(",")
}

fn continues_ident(rest: &str) -> bool {
    rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A rule's declarations, with the viewport's units made the box's and the
/// animations' names made the scoped ones.
fn declarations(body: &str, names: &[String]) -> String {
    let body = viewport_units(body.trim());
    if names.is_empty() || !body.contains("animation") {
        return body;
    }
    // Split and joined on the same `;`, so whatever is not changed comes back
    // exactly as it went.
    body.split(';')
        .map(|decl| {
            let Some((prop, value)) = decl.split_once(':') else {
                return decl.to_string();
            };
            let p = prop.trim();
            if p != "animation" && p != "animation-name" {
                return decl.to_string();
            }
            format!("{prop}:{}", rename_animations(value, names))
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// The keyframes named in an `animation` value, renamed.
fn rename_animations(value: &str, names: &[String]) -> String {
    let mut out = String::with_capacity(value.len() + 8);
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if names.iter().any(|n| n == word) {
            out.push_str(KEYFRAMES);
        }
        out.push_str(word);
        word.clear();
    };
    for c in value.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// `100vh` → `100cqh`, `100vw` → `100cqw`: the box's height and width.
fn viewport_units(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let bytes = body.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let unit = &bytes[i..];
        let after_number = i > 0 && (bytes[i - 1].is_ascii_digit() || bytes[i - 1] == b'.');
        if after_number
            && (unit.starts_with(b"vh") || unit.starts_with(b"vw"))
            && !unit
                .get(2)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'-')
        {
            out.push_str(if unit[1] == b'h' { "cqh" } else { "cqw" });
            i += 2;
            continue;
        }
        let ch = body[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8().max(1);
    }
    out
}

/// A media query that asks only about the width, as the same question of the
/// container: `(max-width: 720px)`, or two of them joined with `and`.
fn width_only(condition: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in condition.split(" and ") {
        let inner = part.trim().strip_prefix('(')?.strip_suffix(')')?;
        let (feature, value) = inner.split_once(':')?;
        if !matches!(feature.trim(), "max-width" | "min-width") {
            return None;
        }
        parts.push(format!("({}: {})", feature.trim(), value.trim()));
    }
    (!parts.is_empty()).then(|| parts.join(" and "))
}

/// The names `@keyframes` gives in `css`.
fn keyframe_names(css: &str) -> Vec<String> {
    let mut names = Vec::new();
    for piece in css.split("@keyframes").skip(1) {
        let name: String = piece
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// `css` without its comments, leaving strings alone.
fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.char_indices().peekable();
    let mut quote: Option<char> = None;
    while let Some((i, c)) = chars.next() {
        match quote {
            Some(q) => {
                out.push(c);
                if c == '\\' {
                    if let Some((_, next)) = chars.next() {
                        out.push(next);
                    }
                } else if c == q {
                    quote = None;
                }
            }
            None if c == '/' && css[i..].starts_with("/*") => {
                chars.next();
                match css[i + 2..].find("*/") {
                    Some(end) => {
                        let resume = i + 2 + end + 2;
                        while chars.peek().is_some_and(|(j, _)| *j < resume) {
                            chars.next();
                        }
                    }
                    None => break,
                }
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

/// The first `c` in `s` that matches, outside strings and parentheses.
fn find_top(s: &str, want: impl Fn(char) -> bool) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 && want(c) => return Some(i),
            _ => {}
        }
    }
    None
}

/// Where the brace at `open` closes.
fn matching(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in s[open..].char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// `s` split on `sep` where it is outside parentheses and strings.
fn split_top(s: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = s;
    while let Some(at) = find_top(rest, |c| c == sep) {
        parts.push(&rest[..at]);
        rest = &rest[at + sep.len_utf8()..];
    }
    parts.push(rest);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(scoped: &str) -> &str {
        scoped.strip_prefix(BOX).unwrap()
    }

    #[test]
    fn the_document_is_the_box_and_everything_else_is_in_it() {
        let css = "/* a { b } */\n* { margin: 0; }\n:root { --bg: #000; }\nhtml, body { height: 100%; }\n\
                   :root:fullscreen { background: red; }\n.a > .b, .c:is(.d, .e) { color: red; }\n\
                   ::-webkit-scrollbar { width: 12px; }\nbody.dragging .x { cursor: grab; }";
        assert_eq!(
            body(&scope(css)),
            ".pullspace *{margin: 0;}\n\
             .pullspace{--bg: #000;}\n\
             .pullspace{height: 100%;}\n\
             .pullspace:fullscreen{background: red;}\n\
             .pullspace .a > .b,.pullspace .c:is(.d, .e){color: red;}\n\
             .pullspace ::-webkit-scrollbar{width: 12px;}\n\
             .pullspace.dragging .x{cursor: grab;}\n"
        );
    }

    #[test]
    fn a_query_about_the_width_asks_the_box() {
        let css = "@media (max-width: 720px) { .a { b: c; } }\n\
                   @media (min-width: 721px) and (max-width: 980px) { .a { b: c; } }\n\
                   @media (prefers-reduced-motion: reduce) { *, *::before { animation: none; } }\n\
                   @container codepane (max-width: 640px) { .a { b: c; } }\n\
                   .app { height: 100vh; max-width: calc(100vw - 48px); width: 10vwx; }";
        assert_eq!(
            body(&scope(css)),
            "@container pullspace (max-width: 720px){.pullspace .a{b: c;}\n}\n\
             @container pullspace (min-width: 721px) and (max-width: 980px){.pullspace .a{b: c;}\n}\n\
             @media (prefers-reduced-motion: reduce){.pullspace *,.pullspace *::before{animation: none;}\n}\n\
             @container codepane (max-width: 640px){.pullspace .a{b: c;}\n}\n\
             .pullspace .app{height: 100cqh; max-width: calc(100cqw - 48px); width: 10vwx;}\n"
        );
    }

    #[test]
    fn animations_get_names_of_their_own() {
        let css = "@keyframes spin { from { a: b; } to { a: c; } }\n\
                   .x { animation: spin 1s linear infinite; transition: spin 1s; }\n\
                   .y { animation-name: spin, spinner; content: \"spin; }\"; }";
        assert_eq!(
            body(&scope(css)),
            "@keyframes ps-spin{from { a: b; } to { a: c; }}\n\
             .pullspace .x{animation: ps-spin 1s linear infinite; transition: spin 1s;}\n\
             .pullspace .y{animation-name: ps-spin, spinner; content: \"spin; }\";}\n"
        );
    }

    /// The real one: every rule comes out under the box, and every brace that
    /// went in comes out.
    #[test]
    fn the_stylesheet_scopes_whole() {
        let css = include_str!("../../assets/style.css");
        let scoped = scope(css);
        let count = |s: &str, c: char| s.chars().filter(|x| *x == c).count();
        let plain = strip_comments(css);
        assert_eq!(count(&scoped, '{') - 1, count(&plain, '{'));
        assert_eq!(count(&scoped, '}') - 1, count(&plain, '}'));
        assert!(!scoped.contains(":root"));
        assert!(!scoped.contains("100vh"));
        assert!(!scoped.contains("@media (max-width"));
        assert!(!scoped.contains("animation: spin "));
        assert!(scoped.contains("@keyframes ps-spin"));
        for line in scoped.lines().skip(1) {
            let line = line.trim_start().trim_start_matches('}');
            if line.is_empty() || line.starts_with('@') || !line.contains('{') {
                continue;
            }
            // Inside a keyframes block: `from`, `to`, percentages.
            if line.starts_with(|c: char| c.is_ascii_digit())
                || line.starts_with("from")
                || line.starts_with("to")
            {
                continue;
            }
            assert!(line.starts_with(ROOT), "unscoped: {line}");
        }
    }
}
