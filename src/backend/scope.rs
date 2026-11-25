//! The stylesheet, for a page pullspace shares with the app it is a part of:
//! scoped to the box it is drawn in, by `pullspace_embed::css` — which is
//! where the host's half of the same arrangement is, too.

pub use pullspace_embed::css::{ROOT, scope_rules};

/// The app's stylesheet, scoped, worked out the first time it is asked for.
pub fn stylesheet(css: &'static str) -> &'static str {
    static SCOPED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SCOPED.get_or_init(|| pullspace_embed::css::scope(css))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real one: every rule comes out under the box, and every brace that
    /// went in comes out.
    #[test]
    fn the_stylesheet_scopes_whole() {
        let css = include_str!("../../assets/style.css");
        let scoped = pullspace_embed::css::scope(css);
        let count = |s: &str, c: char| s.chars().filter(|x| *x == c).count();
        let plain = pullspace_embed::css::strip_comments(css);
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
