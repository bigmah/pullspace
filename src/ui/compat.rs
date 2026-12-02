//! The one clock primitive the UI uses: the browser's event loop, or off the browser a
//! timer of pullspace's own (see `backend::page`).

use std::time::Duration;

pub async fn sleep(d: Duration) {
    crate::backend::page::sleep(d.as_millis().min(u32::MAX as u128) as u32).await;
}
