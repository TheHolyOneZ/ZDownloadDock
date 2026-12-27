use std::future::{pending, poll_fn};

use if_watch::tokio::IfWatcher;

pub struct Changes(Option<IfWatcher>);

impl Changes {
    pub fn listen() -> Self {
        Self(
            IfWatcher::new()
                .inspect_err(|error| tracing::warn!(%error, "network changes are only noticed by looking"))
                .ok(),
        )
    }

    pub async fn next(&mut self) {
        let heard = match &mut self.0 {
            Some(watcher) => poll_fn(|context| watcher.poll_if_event(context)).await,
            None => return pending().await,
        };
        if let Err(error) = heard {
            tracing::warn!(%error, "network changes are only noticed by looking");
            self.0 = None;
        }
    }
}
