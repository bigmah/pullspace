//! The page pullspace is drawn in, where there is one to ask.
//!
//! In a browser that is `window`, and nearly everything in [`super`] that is not
//! pure goes through it: storage, the address bar, the clipboard, the screen.
//! Built for a machine instead — another Dioxus app rendering
//! [`crate::Embedded`] in a window of its own, or `cargo test` — there is no
//! such thing. web-sys reaches for a wasm import on the way in and panics, and
//! a panic in the middle of a render is the app gone.
//!
//! So nothing asks web-sys for the window directly. They ask here, and off the
//! browser the answer is `None`: the same answer a browser gives a page it has
//! refused storage or a clipboard, which every caller already takes in its
//! stride. What a machine can do better than nothing (keep the pane sizes in a
//! file, put text on the clipboard) is done beside the browser's way, in the
//! module that owns it.

/// The window, in a browser.
#[cfg(target_arch = "wasm32")]
pub fn window() -> Option<web_sys::Window> {
    web_sys::window()
}

/// Off the browser there is none.
#[cfg(not(target_arch = "wasm32"))]
pub fn window() -> Option<web_sys::Window> {
    None
}

/// A timer: the browser's own, on its event loop.
#[cfg(target_arch = "wasm32")]
pub async fn sleep(ms: u32) {
    gloo_timers::future::TimeoutFuture::new(ms).await;
}

/// A timer, off the browser: one thread that keeps them all.
///
/// Not a thread a sleep. A scan yields with one of these every few
/// milliseconds for as long as it runs, and that would be a thread started
/// and thrown away each time.
#[cfg(not(target_arch = "wasm32"))]
pub async fn sleep(ms: u32) {
    let (done, waited) = futures_channel::oneshot::channel::<()>();
    let due = std::time::Instant::now() + std::time::Duration::from_millis(u64::from(ms));
    if timers::keeper().send((due, done)).is_ok() {
        let _ = waited.await;
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod timers {
    use std::collections::BinaryHeap;
    use std::sync::OnceLock;
    use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
    use std::time::Instant;

    use futures_channel::oneshot;

    /// One timer: when it is due, and who is waiting on it. Ordered soonest
    /// first, which is the reverse of what a `BinaryHeap` pops.
    struct Timer(Instant, oneshot::Sender<()>);

    impl PartialEq for Timer {
        fn eq(&self, other: &Self) -> bool {
            self.0 == other.0
        }
    }
    impl Eq for Timer {}
    impl PartialOrd for Timer {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }
    impl Ord for Timer {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            other.0.cmp(&self.0)
        }
    }

    /// Where timers are handed to the thread that keeps them, which is started
    /// by the first.
    pub fn keeper() -> &'static Sender<(Instant, oneshot::Sender<()>)> {
        static KEEPER: OnceLock<Sender<(Instant, oneshot::Sender<()>)>> = OnceLock::new();
        KEEPER.get_or_init(|| {
            let (hand, handed) = channel::<(Instant, oneshot::Sender<()>)>();
            std::thread::spawn(move || {
                let mut waiting: BinaryHeap<Timer> = BinaryHeap::new();
                loop {
                    let now = Instant::now();
                    while waiting.peek().is_some_and(|t| t.0 <= now) {
                        if let Some(Timer(_, done)) = waiting.pop() {
                            let _ = done.send(());
                        }
                    }
                    let next = match waiting.peek() {
                        Some(t) => handed.recv_timeout(t.0.saturating_duration_since(now)),
                        None => handed.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    };
                    match next {
                        Ok((due, done)) => waiting.push(Timer(due, done)),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            });
            hand
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_no_window_off_the_browser() {
        assert!(window().is_none());
    }

    /// Polls `f` on this thread until it is done.
    fn block_on<T>(f: impl Future<Output = T>) -> T {
        use std::sync::Arc;
        use std::task::{Context, Poll, Wake, Waker};
        struct Unpark(std::thread::Thread);
        impl Wake for Unpark {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
        let mut cx = Context::from_waker(&waker);
        let mut f = std::pin::pin!(f);
        loop {
            match f.as_mut().poll(&mut cx) {
                Poll::Ready(out) => return out,
                Poll::Pending => std::thread::park(),
            }
        }
    }

    #[test]
    fn timers_come_due_in_their_own_order() {
        let started = std::time::Instant::now();
        // The later one is asked for first.
        let (late, soon) = block_on(async {
            let late = sleep(60);
            let soon = sleep(10);
            let soon = async {
                soon.await;
                started.elapsed()
            };
            let late = async {
                late.await;
                started.elapsed()
            };
            futures_util::future::join(late, soon).await
        });
        assert!(soon.as_millis() >= 10 && soon < late, "{soon:?} {late:?}");
        assert!(late.as_millis() >= 60, "{late:?}");
    }
}
