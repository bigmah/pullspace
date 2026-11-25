//! pullspace: an IDE-style code reviewer, as a page of its own or as a part of
//! another Dioxus app's page.
//!
//! On its own (`src/main.rs`, the `standalone` feature) it reviews pull
//! requests on GitHub, and with `?embed` in a frame it reviews whatever its
//! parent page posts it. As a library it is [`Embedded`]: a component another
//! app renders in its own tree, answering the same questions in Rust through a
//! [`Link`] — no frame, no `postMessage`, one module.

mod backend;
pub mod link;
mod ui;

pub use link::{Embedded, Event, Host, Link, Reply};
/// The shapes a host answers in: [`protocol::Snapshot`], [`protocol::Want`] and the rest.
pub use pullspace_embed::protocol;

/// pullspace as the whole page: the app, and the screen it puts up if it stops.
#[cfg(feature = "standalone")]
pub fn launch() {
    dioxus::launch(ui::App);
    // After, not before: see `crash::catch`.
    backend::crash::catch();
}
