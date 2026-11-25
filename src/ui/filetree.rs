use std::path::PathBuf;
use std::rc::Rc;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use crate::backend::symbols::{Symbol, enclosing};
use crate::backend::tree::{FileNode, Row, RowKind, matching_rows, seed_expansion, visible_rows};

use super::app::St;
use super::panes::{Edge, Splitter};
use super::prcache::ensure_hover;
use super::summary;

/// How many matches the filter draws. Typing one letter in a large repository
/// matches thousands of files, and nobody scrolls past the first screen of a
/// filter — they type another letter. The count of what was left out is shown,
/// so the list is never quietly short.
const MATCH_LIMIT: usize = 400;

/// One listener for the whole tree, living in the page, reporting the row the
/// pointer has settled on.
///
/// A Dioxus handler hung off every row would put a trip into Rust — and a
/// re-render's worth of work — on every row the pointer crosses, which is the
/// one thing a hover highlight cannot afford. This costs nothing to cross,
/// says nothing until the pointer stops, and what it does say goes back
/// asynchronously.
const HOVER_JS: &str = r#"
    let timer = null;
    let last = null;
    document.addEventListener('mouseover', function (e) {
        const row = e.target.closest('.row.file[data-path]');
        const path = row ? row.getAttribute('data-path') : null;
        if (path === last) return;
        last = path;
        clearTimeout(timer);
        if (path === null) return;
        // Long enough that sweeping past a row on the way somewhere else is
        // free, short enough to still be ahead of the click it precedes.
        timer = setTimeout(function () { dioxus.send(path); }, 80);
    });
"#;

/// Scroll the open file's row back into view.
///
/// A file can be opened from somewhere other than the tree — a search hit, a
/// link in a README, a jump to a definition — and land on a row scrolled miles
/// off. `nearest` moves the list only when it has to, so clicking a row that is
/// already on screen never twitches it.
///
/// A frame late on purpose: the rows this is looking for are written by the
/// same mutation batch that triggered it.
const REVEAL_JS: &str = r#"
    requestAnimationFrame(function () {
        const row = document.querySelector('.tree .row.active');
        if (row) row.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
    });
"#;

/// What the open file defines, under the tree of what the repository holds.
///
/// The same list the picker shows for `@`, kept open beside the code for
/// reading rather than for jumping — which is the difference between the two,
/// and why both are worth having. The definition the top of the pane is
/// sitting inside is marked, so the list says where you are as well as what is
/// there.
#[component]
fn Outline() -> Element {
    let st = use_context::<St>();
    let syms = use_context::<Memo<Rc<Vec<Symbol>>>>();
    let mut open = st.outline_open;
    let held = syms.read();
    if held.is_empty() {
        return rsx! {};
    }
    let showing = *open.read();
    // Which row to mark: the innermost definition the top of the pane is in.
    //
    // Through a memo, and that is the whole point of it: the line at the top
    // of the pane changes on every line crossed by a scroll, and the outline
    // is a list of several hundred rows. Reading it here directly would redraw
    // all of them sixty times a second to move one highlight; read in a memo,
    // the list is only redrawn when the answer actually changes, which is once
    // per definition scrolled past.
    let here = use_memo(move || {
        let top = (*st.top_line.read())?;
        let held = syms.read();
        enclosing(&held, top).last().map(|s| s.line)
    });
    let here = *here.read();
    let count = held.len();
    rsx! {
        div { class: if showing { "outline open" } else { "outline" },
            button {
                class: "outline-hdr",
                title: "What this file defines",
                onclick: move |_| {
                    let now = *open.peek();
                    open.set(!now);
                },
                span { class: "outline-caret", if showing { "⌄" } else { "›" } }
                span { class: "side-title", "OUTLINE" }
                span { class: "side-count", "{count}" }
            }
            if showing {
                div { class: "outline-list",
                    for sym in held.iter() {
                        {
                            let line = sym.line;
                            let cls = if here == Some(line) {
                                "outline-row on"
                            } else {
                                "outline-row"
                            };
                            let indent = 8 + (sym.indent as usize).min(16) * 4;
                            rsx! {
                                button {
                                    key: "{line}-{sym.name}",
                                    class: cls,
                                    style: "padding-left:{indent}px",
                                    title: "{sym.preview}",
                                    onclick: move |_| st.jump_line(line),
                                    span { class: "outline-kind", "{sym.kind}" }
                                    span { class: "outline-name", "{sym.name}" }
                                    span { class: "outline-line", "{line}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Open the explorer down to the file being read, and scroll its row into
/// view.
///
/// A file can be opened from somewhere other than the tree — a search hit, a
/// link in a README, a jump to a definition, the picker — and land on a row
/// three folders deep and miles off screen. This is what the explorer does
/// about it on its own, and what the command of the same name asks for
/// directly.
pub fn reveal(st: &St) {
    let Some(path) = st.open.peek().clone() else {
        return;
    };
    let mut expanded = st.expanded;
    let mut shut: Vec<PathBuf> = Vec::new();
    {
        let known = expanded.peek();
        let mut dir = path.parent();
        while let Some(d) = dir {
            if known.get(d).copied() != Some(true) {
                shut.push(d.to_path_buf());
            }
            dir = d.parent();
        }
    }
    if !shut.is_empty() {
        let mut w = expanded.write();
        for dir in shut {
            w.insert(dir, true);
        }
    }
    // In the root scope, not this one. The explorer's own effect could own
    // this task safely, but the command in the picker cannot: choosing it
    // closes the picker, and a task owned by a component that has just
    // unmounted is a task that is dropped before it runs.
    spawn_forever(async move {
        let _ = document::eval(REVEAL_JS).await;
    });
}

/// One row as drawn: the tree's own row, plus the two facts about it that
/// come from signals — settled here, in the listing memo, rather than read
/// inside [`TreeRow`]. A row that read them itself would subscribe every row
/// to `open` and `viewed`, and opening one file would re-render the whole
/// tree instead of the two rows that changed.
#[derive(Clone, PartialEq)]
struct RowState {
    row: Row,
    active: bool,
    viewed: bool,
}

/// The rows to draw, and how many matches were cut off the end of them.
#[derive(Clone, PartialEq)]
struct Listing {
    rows: Vec<RowState>,
    hidden: usize,
}

#[component]
pub fn FileTreePane() -> Element {
    let st = use_context::<St>();
    let tree = use_context::<Memo<Option<Rc<FileNode>>>>();
    let mut expanded = st.expanded;
    let mut query = st.tree_filter;
    let mut changes_only = st.changes_only;

    // Fetch whatever the pointer comes to rest on, so opening it is instant.
    // Mounted once, and the listener is on the document, so it goes on working
    // across every rebuild of the tree under it.
    use_future(move || async move {
        let mut hover = document::eval(HOVER_JS);
        while let Ok(path) = hover.recv::<String>().await {
            ensure_hover(st, &PathBuf::from(path));
        }
    });

    // Settle every directory's open/closed state the first time it is seen, and
    // never revisit it — see `seed_expansion`.
    use_effect(move || {
        let held = tree.read();
        let Some(root) = held.as_ref() else { return };
        let mut seeded = expanded.peek().clone();
        let before = seeded.len();
        let first = !*st.tree_seeded.peek();
        seed_expansion(root, first, &mut seeded);
        // Only when something new turned up: an unconditional write would
        // re-render the tree on every refresh that changed nothing.
        if seeded.len() != before {
            expanded.set(seeded);
        }
        if first {
            let mut flag = st.tree_seeded;
            flag.set(true);
        }
    });

    // Open the way to whatever is being read, so a file reached from a search
    // result or a link is where the tree says it is rather than shut inside
    // three folders.
    use_effect(move || {
        // Read reactively, so this runs again when the file changes; `reveal`
        // itself only peeks, being also called from a click.
        if st.open.read().is_none() {
            return;
        }
        reveal(&st);
    });

    let listing = use_memo(move || {
        let needle = query.read().trim().to_string();
        let held = tree.read();
        let Some(root) = held.as_ref() else {
            return Listing {
                rows: Vec::new(),
                hidden: 0,
            };
        };
        let (rows, hidden) = if needle.is_empty() {
            (visible_rows(root, &expanded.read()), 0)
        } else {
            let (rows, total) = matching_rows(root, &needle, MATCH_LIMIT);
            let hidden = total - rows.len();
            (rows, hidden)
        };
        let open = st.open.read();
        let open = open.as_deref();
        let rows = rows
            .into_iter()
            .map(|row| {
                let (active, viewed) = match &row.kind {
                    RowKind::File { .. } => {
                        (open == Some(row.path.as_path()), st.is_viewed(&row.path))
                    }
                    RowKind::Dir { .. } => (false, false),
                };
                RowState {
                    row,
                    active,
                    viewed,
                }
            })
            .collect();
        Listing { rows, hidden }
    });

    // Directories with a summary of their own, which get a way into it on
    // their row. See `super::summary`.
    let summarized = use_memo(move || summary::summarized_dirs(&st.workspace.read()));
    // Memoised, because the answer for a repository with no summaries is a
    // scan of every file in it, and the explorer redraws on every click.
    let has_map = use_memo(move || summary::available(&st.workspace.read()));
    let has_map = has_map();
    let summary_on = *st.summary_on.read();

    let filtering = !query.read().trim().is_empty();
    let showing_all = !changes_only();
    let filter_cls = if showing_all {
        "iconbtn sm filter"
    } else {
        "iconbtn sm filter on"
    };
    // A toggle that describes the same thing in both states says nothing about
    // which one it is in.
    let filter_title = if showing_all {
        "Show changed files only"
    } else {
        "Showing changed files only — click to show every file"
    };
    let changed = st.statuses.read().len();
    // How far through them the review is, once any of it has been ticked off.
    // Before that the count is what it always was — a bare `0/12` on arrival
    // would be a progress bar nobody asked to start.
    //
    // Memoised because counting means hashing every changed file's blob out of
    // the tree, and the explorer re-renders on every click in it. This way it
    // is counted when a box is ticked and not otherwise.
    let read = use_memo(move || st.viewed_count());
    let read = read();
    let changed_label = if read > 0 {
        format!("{read}/{changed}")
    } else {
        changed.to_string()
    };
    let changed_title = match (read, changed) {
        (0, 1) => "1 changed file".to_string(),
        (0, n) => format!("{n} changed files"),
        (r, n) => format!("{r} of {n} changed files marked read"),
    };
    // Why the list is empty is not the same question every time, and "no
    // changed files" under a filter that matched nothing is an answer to a
    // question nobody asked.
    let embedded = crate::backend::host::embedded();
    let empty = if !listing.read().rows.is_empty() {
        None
    } else if filtering {
        Some(format!("No file matches “{}”", query.read().trim()))
    } else if !showing_all && embedded {
        Some("Nothing has changed since the last commit.".to_string())
    } else if !showing_all {
        Some("No changed files".to_string())
    } else {
        Some("Nothing to show".to_string())
    };
    // The two trees, by name. Flipping between them forgets the folds: they
    // are different trees, and carrying one's folds over to the other lands
    // you in a changed-files view with the changed files folded away.
    let mut show = move |only: bool| {
        if *changes_only.peek() != only {
            changes_only.set(only);
            st.reset_tree_folds();
        }
    };

    rsx! {
        div { class: "sidebar",
            div { class: "side-hdr",
                // Embedded, what changed is what the pane was opened to see,
                // so the choice between that and the whole repository is the
                // heading — two words, rather than a Δ to be worked out.
                if embedded {
                    div { class: "sideseg",
                        button {
                            class: if showing_all { "segbtn" } else { "segbtn on" },
                            title: "{changed_title}",
                            onclick: move |_| show(true),
                            "Changes"
                            // Only once there are some: a zero in the colour
                            // of a change is a change that is not there.
                            if changed > 0 {
                                span { class: "segcount", "{changed_label}" }
                            }
                        }
                        button {
                            class: if showing_all { "segbtn on" } else { "segbtn" },
                            title: "Every file in the repository",
                            onclick: move |_| show(false),
                            "Files"
                        }
                    }
                    span { class: "spacer" }
                } else {
                    span { class: "side-title", "EXPLORER" }
                    if changed > 0 {
                        span {
                            class: "side-count",
                            title: "{changed_title}",
                            "{changed_label}"
                        }
                    }
                    button {
                        class: filter_cls,
                        title: filter_title,
                        onclick: move |_| show(showing_all),
                        "Δ"
                    }
                }
                // Two ways out of a tree that has got away from you: shut all
                // of it, or go to the one row that matters.
                button {
                    class: "iconbtn sm",
                    title: "Collapse every folder",
                    onclick: move |_| st.collapse_tree(),
                    "⊟"
                }
                if has_map {
                    button {
                        class: if summary_on { "iconbtn sm sumbtn on" } else { "iconbtn sm sumbtn" },
                        title: "Open the summaries this repository keeps in .pullspace/",
                        onclick: move |_| {
                            if let Some(page) = summary::home(&st) {
                                st.open_summary(page);
                            }
                        },
                        "\u{25c8}"
                    }
                }
                button {
                    class: "iconbtn sm",
                    title: "Show the open file in the tree",
                    disabled: st.open.read().is_none(),
                    onclick: move |_| reveal(&st),
                    "◎"
                }
            }
            div { class: "tree-find",
                input {
                    class: "findbox",
                    r#type: "text",
                    placeholder: "Filter files…",
                    spellcheck: "false",
                    autocomplete: "off",
                    value: "{query}",
                    oninput: move |e| query.set(e.value()),
                    onkeydown: move |e| {
                        if e.key() == Key::Escape {
                            query.set(String::new());
                        }
                    },
                }
                if filtering {
                    button {
                        class: "findclear",
                        title: "Clear the filter (Esc)",
                        onclick: move |_| query.set(String::new()),
                        "✕"
                    }
                }
            }
            div {
                // Filtered, the list is no longer a tree: no folds, no indents,
                // and the guides that explain both would be drawing structure
                // that is not there.
                class: if filtering { "tree flat" } else { "tree" },
                // How far down the explorer somebody had scrolled — see
                // `super::tabs`, which keeps it per space rather than in a
                // signal written at every notch of the wheel.
                "data-keep": "tree",
                for rs in listing.read().rows.iter() {
                    TreeRow {
                        key: "{rs.row.path.display()}",
                        row: rs.row.clone(),
                        active: rs.active,
                        viewed: rs.viewed,
                        summarized: summarized.read().contains(&rs.row.path),
                    }
                }
                if let Some(note) = empty {
                    div { class: "tree-empty", "{note}" }
                }
                if listing.read().hidden > 0 {
                    div { class: "tree-more", "+{listing.read().hidden} more — keep typing" }
                }
            }
            Outline {}
        }
        // The divider belongs to the pane it moves, so nothing above has to
        // know which panes happen to be on screen.
        Splitter { edge: Edge::Sidebar }
    }
}

#[component]
fn TreeRow(row: Row, active: bool, viewed: bool, summarized: bool) -> Element {
    let st = use_context::<St>();
    let mut expanded = st.expanded;
    // The guides run down the chevrons of every directory above this row, and
    // the stylesheet draws them from the count alone.
    let indent = format!(
        "padding-left:{}px;--lvl:{}",
        row.depth * 14 + 8,
        row.depth.saturating_sub(1)
    );

    match row.kind {
        RowKind::Dir { open, changed } => {
            let path = row.path.clone();
            let cls = match (open, row.depth) {
                (true, 0) => "row dir root open",
                (false, 0) => "row dir root",
                (true, _) => "row dir open",
                (false, _) => "row dir",
            };
            rsx! {
                div {
                    class: cls,
                    style: "{indent}",
                    onclick: move |_| {
                        expanded.write().insert(path.clone(), !open);
                    },
                    span { class: "arrow" }
                    span { class: "dirname", "{row.name}" }
                    // Only while it is closed. Open, the badges below say the
                    // same thing in more detail, and a count beside them is one
                    // more thing on screen saying nothing new.
                    if !open && changed > 0 {
                        span { class: "dcount", "{changed}" }
                    }
                    if summarized {
                        {
                            let dir = row.path.clone();
                            rsx! {
                                button {
                                    class: "dsum",
                                    title: "Read this directory's summary",
                                    onclick: move |e| {
                                        // Not a fold: the row under it would
                                        // otherwise open or shut on the way.
                                        e.stop_propagation();
                                        st.open_summary(summary::page_of(&dir));
                                    },
                                    "\u{25c8}"
                                }
                            }
                        }
                    }
                }
            }
        }
        RowKind::File { status, hint } => {
            // Read already: the row steps back out of the way, so what is left
            // to do is what stands out. Never the file being read, which is the
            // one row that has to stay legible.
            let cls = match (active, viewed) {
                (true, _) => "row file active",
                (false, true) => "row file viewed",
                (false, false) => "row file",
            };
            let path = row.path.clone();
            let badge = status.map(|s| (s.badge(), s.css()));
            let name_cls = match status {
                Some(s) => format!("fname {}", s.css()),
                None => "fname".to_string(),
            };
            let path_attr = row.path.display().to_string();
            rsx! {
                div {
                    class: cls,
                    style: "{indent}",
                    // What the hover listener reads to start the fetch on the way to
                    // the click. An attribute rather than an `onmouseenter`, because
                    // a handler here would put a blocking round trip to Rust in the
                    // way of the highlight — see `HOVER_JS`.
                    "data-path": "{path_attr}",
                    // A summary page opens as one, where its links work — see
                    // `super::summary`. Its HTML is the pane's Source button.
                    onclick: move |_| {
                        // Lying over the code, the explorer has done what it
                        // was brought out for.
                        st.close_drawer();
                        if crate::backend::summary::is_page(&path) {
                            st.open_summary(path.clone());
                        } else {
                            st.open_file(path.clone());
                        }
                    },
                    span { class: "arrow" }
                    span { class: "{name_cls}", "{row.name}" }
                    if let Some(dir) = hint {
                        span { class: "fpath", "{dir}" }
                    }
                    if let Some((b, c)) = badge {
                        span { class: "badge {c}", "{b}" }
                    }
                    // After the badge, not instead of it: what the file is
                    // still says M or A, and this says you have read it.
                    if viewed {
                        span { class: "vtick", title: "Marked read", "✓" }
                    }
                }
            }
        }
    }
}
