//! pullspace inside another Dioxus app, in the same module: a page with a bar of
//! its own and pullspace under it, reviewing three files this example makes up.
//!
//! ```sh
//! dx serve --example host --platform web
//! ```

use std::collections::BTreeMap;

use dioxus::prelude::*;
use pullspace::protocol::{Entry, Open, Quote, Side, Snapshot, Want};
use pullspace::{Embedded, Host, Link, Reply};

fn main() {
    dioxus::launch(Page);
}

/// git's blob hash, which is what pullspace keeps contents by.
fn blob_sha(bytes: &[u8]) -> String {
    let mut h = sha1_smol::Sha1::new();
    h.update(format!("blob {}\0", bytes.len()).as_bytes());
    h.update(bytes);
    h.digest().to_string()
}

struct Files {
    blobs: BTreeMap<String, Vec<u8>>,
    snapshot: Snapshot,
    /// What the reader asked about last, for the page's bar.
    asked: Signal<String>,
}

impl Files {
    fn new(asked: Signal<String>) -> Self {
        let base = [
            (
                "src/lib.rs",
                "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
            ),
            ("README.md", "# demo\n"),
            ("old.txt", "bye\n"),
        ];
        let head = [
            (
                "src/lib.rs",
                "pub fn add(a: i64, b: i64) -> i64 {\n    a + b\n}\n\npub fn sub(a: i64, b: i64) -> i64 {\n    a - b\n}\n",
            ),
            ("README.md", "# demo\n"),
            ("new.md", "# new file\n"),
        ];
        let mut blobs = BTreeMap::new();
        let mut side = |label: &str, commit: &str, files: &[(&str, &str)]| Side {
            label: label.into(),
            commit: commit.into(),
            files: files
                .iter()
                .map(|(path, text)| {
                    let sha = blob_sha(text.as_bytes());
                    blobs.insert(sha.clone(), text.as_bytes().to_vec());
                    Entry {
                        path: path.to_string(),
                        sha,
                        size: text.len() as u64,
                    }
                })
                .collect(),
        };
        let snapshot = Snapshot {
            name: "demo".into(),
            base: side("HEAD", &"a".repeat(40), &base),
            head: side("working tree", "worktree", &head),
        };
        Self {
            blobs,
            snapshot,
            asked,
        }
    }
}

impl Host for Files {
    fn snapshot(&self) -> Reply<Snapshot> {
        let snap = self.snapshot.clone();
        Box::pin(async move { Ok(snap) })
    }

    fn blobs(&self, wants: Vec<Want>) -> Reply<Vec<(String, Vec<u8>)>> {
        let found = wants
            .into_iter()
            .filter_map(|w| Some((w.sha.clone(), self.blobs.get(&w.sha)?.clone())))
            .collect();
        Box::pin(async move { Ok(found) })
    }

    fn quote(&self, quote: Quote) {
        let mut asked = self.asked;
        asked.set(format!("{} {:?}", quote.path, quote.line));
    }

    fn missing(&self, open: Open) {
        let mut asked = self.asked;
        asked.set(format!("no such file: {}", open.path));
    }
}

#[component]
fn Page() -> Element {
    let asked = use_signal(String::new);
    let link = use_hook(|| Link::new(Files::new(asked)));
    let open = {
        let link = link.clone();
        move |_| {
            link.open(Open {
                path: "src/lib.rs".into(),
                line: Some(5),
                diff: false,
            })
        }
    };
    // The host's half of the page, beside pullspace's: a column of its own,
    // with a text box whose keys are the host's and not pullspace's.
    rsx! {
        div { style: "display:flex;height:100vh;font:15px sans-serif",
            div { id: "hostbar", style: "flex:0 0 40%;padding:8px;display:flex;flex-direction:column;gap:8px",
                p { id: "hostp", "The host's own page." }
                button { id: "open-sub", onclick: open, "Open src/lib.rs:5" }
                textarea { id: "hostinput", rows: 3 }
                span { id: "asked", "{asked}" }
            }
            div { style: "flex:1;min-width:0;position:relative",
                Embedded { link }
            }
        }
    }
}
