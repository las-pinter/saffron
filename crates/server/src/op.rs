//! The OP fund list, cached so lookups share one read.

use std::{sync::Arc, time::Duration};

use saffron_market::op::OpFund;
use tokio::{sync::Mutex, time::Instant};

use crate::state::AppState;

/// How long one read serves every caller.
pub const TTL: Duration = Duration::from_mins(10);
/// How long a failed read keeps callers from asking again, so an OP outage
/// does not cost every lookup its own timeout.
pub const RETRY: Duration = Duration::from_secs(60);

/// One cached read of the OP fund list.
#[derive(Debug, Default)]
pub struct OpList {
    read: Mutex<Option<Read>>,
    /// Held while one read is in flight, so a burst of lookups makes one page
    /// and one list request. The cache lock is never held across the request.
    reading: Mutex<()>,
}

#[derive(Debug)]
struct Read {
    at: Instant,
    funds: Option<Arc<Vec<OpFund>>>,
}

/// What the cache holds: a value still inside its window, or nothing usable.
enum Cached {
    Fresh(Option<Arc<Vec<OpFund>>>),
    Stale,
}

impl OpList {
    /// The OP fund list, read when the cache is empty or stale, or `None` when
    /// the last read failed.
    pub async fn funds(&self, state: &AppState) -> Option<Arc<Vec<OpFund>>> {
        if let Cached::Fresh(funds) = self.cached().await {
            return funds;
        }
        let _reading = self.reading.lock().await;
        // A read that finished while this caller waited is good enough.
        if let Cached::Fresh(funds) = self.cached().await {
            return funds;
        }
        let funds = match state.market.op.funds().await {
            Ok(funds) => Some(Arc::new(funds)),
            Err(error) => {
                tracing::warn!(%error, "the OP fund list could not be read");
                None
            }
        };
        *self.read.lock().await = Some(Read {
            at: Instant::now(),
            funds: funds.clone(),
        });
        funds
    }

    async fn cached(&self) -> Cached {
        let read = self.read.lock().await;
        let Some(read) = read.as_ref() else {
            return Cached::Stale;
        };
        let window = if read.funds.is_some() { TTL } else { RETRY };
        if read.at.elapsed() < window {
            Cached::Fresh(read.funds.clone())
        } else {
            Cached::Stale
        }
    }
}
