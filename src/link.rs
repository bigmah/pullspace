//! pullspace inside another Dioxus app, in the same module: the host answers in
//! Rust instead of over `postMessage`.
//!
//! It is the frame's protocol (see the `pullspace-embed` crate) with the
//! transport taken out. The two questions are methods of [`Host`]; the frame's
//! two notes, `quote` and `missing`, are calls on it; and the two events the
//! host sends, `changed` and `open`, go through the [`Link`] it renders
//! [`Embedded`] with. There is no `ready` to wait for: an event sent before the
//! app is listening waits in the link until it is.
//!
//! ```ignore
//! let link = use_hook(|| pullspace::Link::new(MyHost::new()));
//! // …later, after files changed: link.changed();
//! rsx! { pullspace::Embedded { link } }
//! ```
//!
//! One pullspace per page: it keeps the host it was rendered with where the
//! rest of the app finds it, and its stylesheet and keys assume a single copy.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use dioxus::prelude::*;
use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use pullspace_embed::protocol::{Open, Quote, Snapshot, Want};

/// What a [`Host`] answers with, in time: the answer, or why there is none.
pub type Reply<T> = Pin<Box<dyn Future<Output = Result<T, String>>>>;

/// The app pullspace is a part of: where the files come from, and where what
/// the reader asks about goes.
pub trait Host: 'static {
    /// Both sides, as the host has them now.
    fn snapshot(&self) -> Reply<Snapshot>;
    /// The bytes of whichever of these blobs the host has, by hash. One it
    /// doesn't have is left out; it may answer fewer than were asked for, and
    /// is asked again for the rest.
    fn blobs(&self, wants: Vec<Want>) -> Reply<Vec<(String, Vec<u8>)>>;
    /// The reader asked about this line, these lines, or this file.
    fn quote(&self, quote: Quote);
    /// An [`Event::Open`] named no file there is.
    fn missing(&self, open: Open);
}

/// What the host tells pullspace.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The files may have moved: read the snapshot again.
    Changed,
    /// Show this file.
    Open(Open),
}

/// The host, and the way to tell pullspace things: made once by the app and
/// rendered with [`Embedded`]. Cheap to clone; clones are the same link.
#[derive(Clone)]
pub struct Link {
    pub(crate) host: Rc<dyn Host>,
    events: UnboundedSender<Event>,
    /// Taken by the app while it is up, and put back when it goes, so that a
    /// pullspace rendered again carries on from the same queue.
    pub(crate) inbox: Rc<RefCell<Option<UnboundedReceiver<Event>>>>,
}

impl PartialEq for Link {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inbox, &other.inbox)
    }
}

impl Link {
    pub fn new(host: impl Host) -> Self {
        let (events, inbox) = unbounded();
        Self {
            host: Rc::new(host),
            events,
            inbox: Rc::new(RefCell::new(Some(inbox))),
        }
    }

    pub fn send(&self, event: Event) {
        let _ = self.events.unbounded_send(event);
    }

    /// [`Event::Changed`].
    pub fn changed(&self) {
        self.send(Event::Changed);
    }

    /// [`Event::Open`].
    pub fn open(&self, open: Open) {
        self.send(Event::Open(open));
    }
}

/// pullspace, reviewing what `link`'s host hands it. It fills the box it is
/// put in, and folds itself up to fit a narrow one.
#[component]
pub fn Embedded(link: Link) -> Element {
    // Before the app's first render, which asks whether it is embedded.
    use_hook(|| crate::backend::host::install(link.clone()));
    rsx! {
        // Focusable, so a host can hand it the keys (the box's own `focus()`), without being
        // a stop on the way through the page with Tab.
        div { class: "pullspace", tabindex: "-1", crate::ui::App {} }
    }
}
