pub mod auth;
pub mod blobs;
pub mod clip;
pub mod clone;
// The screen the page puts up when it stops: the standalone page's, not a host app's.
#[cfg(feature = "standalone")]
pub mod crash;
pub mod difftool;
pub mod drafts;
pub mod fuzzy;
pub mod github;
pub mod highlight;
pub mod host;
pub mod http;
pub mod images;
pub mod layout;
pub mod markdown;
pub mod opfs;
pub mod prefs;
pub mod route;
pub mod scan;
pub mod scope;
pub mod screen;
pub mod search;
pub mod store;
pub mod summary;
pub mod symbols;
pub mod tree;
pub mod viewed;

/// One side of a diff. `Absent` covers "not in this commit" — the base side of
/// an added file, the head side of a deleted one — which the viewer treats as
/// an empty side either way.
// `Eq` matters more than it looks: the viewer shares these behind `Rc`, and
// with `Eq` the standard library answers `Rc == Rc` by pointer first — which
// is what keeps re-checking an unchanged 400KB file from being a byte compare.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FileContent {
    Text(String),
    Binary,
    Absent,
}

impl FileContent {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        if looks_binary(bytes) {
            FileContent::Binary
        } else {
            FileContent::Text(String::from_utf8_lossy(bytes).into_owned())
        }
    }

    /// The text to diff. Absent sides diff as empty; binary has no text at all.
    pub fn text(&self) -> Option<&str> {
        match self {
            FileContent::Text(t) => Some(t),
            FileContent::Absent => Some(""),
            FileContent::Binary => None,
        }
    }
}

/// A NUL byte near the start is the same heuristic git uses.
pub fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8000).any(|&b| b == 0)
}

/// Let the browser get on with whatever it was doing.
///
/// A timer rather than an `await` on more work of our own: yielding to the
/// microtask queue only lets the next thing we queued run, and it is the
/// event loop underneath — the one that paints, and delivers clicks — that
/// has to be given a turn.
pub(crate) async fn breathe(ms: u32) {
    gloo_timers::future::TimeoutFuture::new(ms).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nul_bytes_mean_binary() {
        assert!(looks_binary(b"abc\0def"));
        assert!(!looks_binary(b"plain text"));
        // Only the first 8k is sampled.
        let mut late = vec![b'a'; 9000];
        late.push(0);
        assert!(!looks_binary(&late));
    }

    #[test]
    fn absent_diffs_as_empty_binary_does_not_diff() {
        assert_eq!(FileContent::Absent.text(), Some(""));
        assert_eq!(FileContent::Text("x".into()).text(), Some("x"));
        assert_eq!(FileContent::Binary.text(), None);
    }

    #[test]
    fn bytes_classify() {
        assert!(matches!(
            FileContent::from_bytes(b"hello"),
            FileContent::Text(_)
        ));
        assert!(matches!(
            FileContent::from_bytes(b"\0\0"),
            FileContent::Binary
        ));
    }
}
