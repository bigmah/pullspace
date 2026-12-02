//! Local storage: where a page keeps what a desktop app would put in
//! `~/.config`.
//!
//! It is per-origin, which is the whole security story of this build — the
//! token is readable by the page it was typed into and by nothing else.
//!
//! Every operation is best effort. Storage can be full, disabled, or refused
//! outright in a private window, and none of those are worth interrupting
//! anyone over: the cost is retyping a token, not losing work.
//!
//! Off the browser — rendered by an app in a window of its own — it is that
//! `~/.config` after all: one file of pullspace's, in the user's data
//! directory, so the pane sizes and the theme are still there the next time.

const PREFIX: &str = "pullspace.";

/// The GitHub token, as pasted into the sign-in form.
pub const TOKEN: &str = "token";
/// Pane sizes, as JSON.
pub const LAYOUT: &str = "layout";
/// Theme, accent, font and code size, as JSON.
pub const PREFS: &str = "prefs";
/// Which files of which pull requests have been marked read, as JSON.
pub const VIEWED: &str = "viewed";
/// Reviews being written and not yet submitted, as JSON — see
/// [`crate::backend::drafts`].
pub const DRAFTS: &str = "drafts";
/// The spaces this browser tab has open, as JSON — see [`crate::ui::spaces`].
/// Session-scoped, unlike everything above it: spaces belong to the window
/// they were opened in, and a second window is a second set of them.
pub const SPACES: &str = "spaces";

#[cfg(target_arch = "wasm32")]
use browser as kept;
#[cfg(not(target_arch = "wasm32"))]
use machine as kept;

pub fn get(key: &str) -> Option<String> {
    let value = kept::get(false, &format!("{PREFIX}{key}"))?;
    // An empty string is how a cleared field reads back; treat it as absent so
    // callers do not have to.
    (!value.is_empty()).then_some(value)
}

pub fn set(key: &str, value: &str) {
    kept::set(false, &format!("{PREFIX}{key}"), Some(value));
}

pub fn remove(key: &str) {
    kept::set(false, &format!("{PREFIX}{key}"), None);
}

/// [`get`], out of the session rather than out of the origin.
pub fn session_get(key: &str) -> Option<String> {
    let value = kept::get(true, &format!("{PREFIX}{key}"))?;
    (!value.is_empty()).then_some(value)
}

/// [`set`], likewise.
pub fn session_set(key: &str, value: &str) {
    kept::set(true, &format!("{PREFIX}{key}"), Some(value));
}

/// The browser's two stores. `session` picks the one cleared when the tab
/// closes, and — unlike local storage — not shared with any other tab on this
/// origin.
///
/// Which is exactly the lifetime a set of spaces has. Reloading is a mistake
/// somebody makes with twelve reviews open, and it should cost nothing;
/// opening pullspace in a second window is asking for a second desk, not for
/// this one's contents to arrive in it and be fought over by two tabs writing
/// the same key.
#[cfg(target_arch = "wasm32")]
mod browser {
    fn storage(session: bool) -> Option<web_sys::Storage> {
        let window = crate::backend::page::window()?;
        if session {
            window.session_storage().ok().flatten()
        } else {
            window.local_storage().ok().flatten()
        }
    }

    pub fn get(session: bool, key: &str) -> Option<String> {
        storage(session)?.get_item(key).ok().flatten()
    }

    pub fn set(session: bool, key: &str, value: Option<&str>) {
        if let Some(s) = storage(session) {
            let _ = match value {
                Some(value) => s.set_item(key, value),
                None => s.remove_item(key),
            };
        }
    }
}

/// Off the browser: a file for what a page keeps for good, and this run's
/// memory for what it keeps for a tab.
#[cfg(not(target_arch = "wasm32"))]
mod machine {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    type Kept = BTreeMap<String, String>;

    thread_local! {
        /// The file's contents, once read.
        static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) };
        static SESSION: RefCell<Kept> = const { RefCell::new(Kept::new()) };
    }

    /// `pullspace/store.json` in the user's data directory. Nowhere under
    /// `cargo test`, which has no business writing there: memory will do.
    fn file() -> Option<PathBuf> {
        if cfg!(test) {
            return None;
        }
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))?;
        Some(data.join("pullspace").join("store.json"))
    }

    fn with<T>(f: impl FnOnce(&mut Kept) -> T) -> T {
        KEPT.with(|kept| {
            let mut kept = kept.borrow_mut();
            let kept = kept.get_or_insert_with(|| {
                file()
                    .and_then(|path| std::fs::read_to_string(path).ok())
                    .and_then(|text| serde_json::from_str(&text).ok())
                    .unwrap_or_default()
            });
            f(kept)
        })
    }

    pub fn get(session: bool, key: &str) -> Option<String> {
        if session {
            return SESSION.with(|s| s.borrow().get(key).cloned());
        }
        with(|kept| kept.get(key).cloned())
    }

    pub fn set(session: bool, key: &str, value: Option<&str>) {
        let change = |kept: &mut Kept| match value {
            Some(value) => {
                kept.insert(key.to_string(), value.to_string()).as_deref() != Some(value)
            }
            None => kept.remove(key).is_some(),
        };
        if session {
            SESSION.with(|s| change(&mut s.borrow_mut()));
            return;
        }
        let Some(text) =
            with(|kept| change(kept).then(|| serde_json::to_string_pretty(kept).ok())).flatten()
        else {
            return;
        };
        let Some(path) = file() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Written beside it and moved over it, so a crash cannot leave half a file.
        let draft = path.with_extension("json.new");
        if write_private(&draft, &text).is_ok() {
            let _ = std::fs::rename(&draft, &path);
        }
    }

    /// For this user's eyes: the page's storage is its origin's alone, and so is this.
    fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path)?.write_all(text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_reads_back_and_a_cleared_key_is_absent() {
        assert_eq!(get("test-key"), None);
        set("test-key", "one");
        assert_eq!(get("test-key").as_deref(), Some("one"));
        // The session's is its own.
        assert_eq!(session_get("test-key"), None);
        session_set("test-key", "two");
        assert_eq!(session_get("test-key").as_deref(), Some("two"));
        assert_eq!(get("test-key").as_deref(), Some("one"));
        set("test-key", "");
        assert_eq!(get("test-key"), None);
        set("test-key", "three");
        remove("test-key");
        assert_eq!(get("test-key"), None);
    }
}
