//! Keeping the local store in step with monday.com. Plain async functions over the API
//! client and the store, with no GPUI and no timers: `app` decides when to run them
//! (docs/plan.md, section 3).

pub mod first_sync;
pub mod governor;
pub mod outbox;
pub mod poll;

use std::sync::Arc;

use monday_api::{ApiError, Client, queries};
use tuesday_store::Store;

pub use first_sync::{FirstSyncReport, Progress, first_sync_board};
pub use governor::{Activity, Governor};
pub use outbox::{FlushReport, Refused, flush};
pub use poll::{PollReport, Poller};

/// Account, workspaces, boards (with groups and columns) and people: about 4 calls.
pub async fn sync_structure(client: &Client, store: &Arc<Store>) -> Result<(), SyncError> {
    let (account, workspaces, structure, (users, teams)) = futures::try_join!(
        queries::me(client),
        queries::workspaces(client),
        queries::boards(client),
        queries::users(client),
    )?;
    let t = std::time::Instant::now();
    store.save_account(&account)?;
    log::debug!("save account {:?}", t.elapsed());
    store.save_structure(&workspaces, &structure)?;
    log::debug!("save structure {:?}", t.elapsed());
    store.save_people(&users, &teams)?;
    log::debug!("save people {:?}", t.elapsed());
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error("local database: {0:#}")]
    Store(#[from] anyhow::Error),
}
