//! Two stylesheets on one page, kept apart at pullspace's box.
//!
//! A host that renders pullspace in its own page (the `pullspace` crate's
//! `Embedded`, rather than a frame) has two stylesheets that were each written
//! for a page of their own: both set variables on `:root`, reset `*`, style
//! bare `button`s and `svg`s, and use some of the same class names (`.app`,
//! `.main`, `.topbar`…). So each is rewritten, once, to stop at the box
//! pullspace is drawn in, which has the class [`ROOT`]:
//!
//! - [`scope`] is pullspace's own: every selector under [`ROOT`], with `:root`,
//!   `html` and `body` being it. The box is a size container named
//!   [`CONTAINER`], so a query about the width is about the box (`@media
//!   (max-width: …)` becomes `@container`) and so are `vh` and `vw`; and it
//!   contains layout, so what is `position: fixed` covers the box and not the
//!   page. Its `@keyframes` are renamed, since the names are global.
//! - [`outside`] is the host's: every rule as it was, except that it no longer
//!   matches anything inside the box. Zero specificity is added, so the host's
//!   rules win and lose against each other exactly as before.
//!
//! It is a rewrite of stylesheets like these, not a full CSS parser: comments,
//! strings, nested at-rules and selector lists with parentheses are handled;
//! the tests say what else.

/// The class of the box pullspace is drawn in, inside a host's page.
pub const ROOT: &str = ".pullspace";
/// The name of the container that box is.
pub const CONTAINER: &str = "pullspace";
/// What each of pullspace's animations' names starts with, scoped.
const KEYFRAMES: &str = "ps-";
/// What keeps a host's rule out of the box, added to its subject.
const NOT_INSIDE: &str = ":where(:not(.pullspace *))";

/// What the box itself needs, ahead of everything the stylesheet says.
const BOX: &str = ".pullspace{container:pullspace/size;contain:layout;position:relative;\
isolation:isolate;width:100%;height:100%;overflow:hidden;outline:none;}\n";

/// pullspace's stylesheet, scoped to the box, after what the box itself needs.
pub fn scope(css: &str) -> String {
    format!("{BOX}{}", scope_rules(css))
}

/// A stylesheet's rules, scoped to the box: for one that goes after
/// [`scope`]'s, like a sheet of the reader's own variables on `:root`.
pub fn scope_rules(css: &str) -> String {
    let css = strip_comments(css);
    let names = keyframe_names(&css);
    let mut out = String::with_capacity(css.len() + css.len() / 4);
    rules(&css, &Mode::Scope(names), &mut out);
    out
}

/// A host's stylesheet, kept out of the box.
pub fn outside(css: &str) -> String {
    let css = strip_comments(css);
    let mut out = String::with_capacity(css.len() + css.len() / 4);
    rules(&css, &Mode::Outside, &mut out);
    out
}

enum Mode {
    /// pullspace's, and the names of its keyframes.
    Scope(Vec<String>),
    Outside,
}

/// A run of rules: style rules, and the at-rules around them.
fn rules(css: &str, mode: &Mode, out: &mut String) {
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
                "media" | "supports" | "container" | "layer" | "document" => {
                    match (&keyword[..], mode, width_only(condition)) {
                        ("media", Mode::Scope(_), Some(query)) => {
                            out.push_str(&format!("@container {CONTAINER} {query}"))
                        }
                        _ => out.push_str(prelude),
                    }
                    out.push('{');
                    rules(body, mode, out);
                    out.push_str("}\n");
                }
                "keyframes" | "-webkit-keyframes" if matches!(mode, Mode::Scope(_)) => {
                    out.push_str(&format!("@{keyword} {KEYFRAMES}{condition}{{"));
                    out.push_str(body.trim());
                    out.push_str("}\n");
                }
                // `@font-face`, the host's keyframes: about the document, said once.
                _ => {
                    out.push_str(prelude);
                    out.push('{');
                    out.push_str(body.trim());
                    out.push_str("}\n");
                }
            }
            continue;
        }
        match mode {
            Mode::Scope(names) => {
                out.push_str(&scoped_selectors(prelude));
                out.push('{');
                out.push_str(&declarations(body, names));
            }
            Mode::Outside => {
                out.push_str(&outside_selectors(prelude));
                out.push('{');
                out.push_str(body.trim());
            }
        }
        out.push_str("}\n");
    }
}

/// A selector list, each one under [`ROOT`].
fn scoped_selectors(list: &str) -> String {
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

/// A selector list, each one kept from matching inside the box: [`NOT_INSIDE`]
/// on its subject, ahead of any pseudo-element (which can't be followed by
/// anything but a few pseudo-classes).
fn outside_selectors(list: &str) -> String {
    split_top(list, ',')
        .into_iter()
        .map(str::trim)
        .filter(|sel| !sel.is_empty())
        .map(|sel| {
            let subject = last_compound(sel);
            let at = pseudo_element(&sel[subject..]).map_or(sel.len(), |p| subject + p);
            format!("{}{NOT_INSIDE}{}", &sel[..at], &sel[at..])
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Where the last compound selector of `sel` starts: after its last
/// combinator outside parentheses and brackets.
fn last_compound(sel: &str) -> usize {
    let mut depth = 0i32;
    let mut start = 0;
    let mut quote: Option<char> = None;
    for (i, c) in sel.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ' ' | '>' | '+' | '~' if depth == 0 => start = i + 1,
            _ => {}
        }
    }
    start
}

/// Where a pseudo-element starts in a compound selector, if it has one.
fn pseudo_element(compound: &str) -> Option<usize> {
    const OLD: [&str; 4] = [":before", ":after", ":first-line", ":first-letter"];
    let mut depth = 0i32;
    for (i, c) in compound.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ':' if depth == 0 => {
                let rest = &compound[i..];
                if rest.starts_with("::")
                    || OLD
                        .iter()
                        .any(|p| rest.starts_with(p) && !continues_ident(&rest[p.len()..]))
                {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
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
pub fn strip_comments(css: &str) -> String {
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

    #[test]
    fn a_hosts_rules_stop_at_the_box() {
        let css = "* { margin: 0; }\n:root { --bg: #000; }\nhtml, body { height: 100%; }\n\
                   button { font: inherit; }\n.a > .b, .c:is(.d, .e) span { color: red; }\n\
                   ::-webkit-scrollbar-thumb:hover { x: y; }\nbody.chef .x::after { content: \"a, b\"; }\n\
                   .q:before { a: b; }\n.r:first-child { a: b; }\na[href~=\"x y\"] { a: b; }\n\
                   @media (max-width: 720px) { .a + .b { c: d; } }\n@keyframes spin { from { a: b; } }\n\
                   .s { animation: spin 1s; height: 100vh; }";
        assert_eq!(
            outside(css),
            "*:where(:not(.pullspace *)){margin: 0;}\n\
             :root:where(:not(.pullspace *)){--bg: #000;}\n\
             html:where(:not(.pullspace *)),body:where(:not(.pullspace *)){height: 100%;}\n\
             button:where(:not(.pullspace *)){font: inherit;}\n\
             .a > .b:where(:not(.pullspace *)),.c:is(.d, .e) span:where(:not(.pullspace *)){color: red;}\n\
             :where(:not(.pullspace *))::-webkit-scrollbar-thumb:hover{x: y;}\n\
             body.chef .x:where(:not(.pullspace *))::after{content: \"a, b\";}\n\
             .q:where(:not(.pullspace *)):before{a: b;}\n\
             .r:first-child:where(:not(.pullspace *)){a: b;}\n\
             a[href~=\"x y\"]:where(:not(.pullspace *)){a: b;}\n\
             @media (max-width: 720px){.a + .b:where(:not(.pullspace *)){c: d;}\n}\n\
             @keyframes spin{from { a: b; }}\n\
             .s:where(:not(.pullspace *)){animation: spin 1s; height: 100vh;}\n"
        );
    }
}
