// SPDX-License-Identifier: MPL-2.0

use super::*;

#[tokio::test]
async fn persist_queue_state_retries_until_store_succeeds() {
    let cancel = CancellationToken::new();
    let mut tries = 0usize;
    let res = persist_queue_state_with_delays(&cancel, "item-1", "complete", &[1, 1, 1], || {
        tries += 1;
        if tries < 3 { Err(Error::Storage("database is locked".into())) } else { Ok(42usize) }
    })
    .await;
    assert_eq!(res.unwrap(), 42);
    assert_eq!(tries, 3);
}

#[tokio::test]
async fn persist_queue_state_returns_err_after_exhausting_retries() {
    let cancel = CancellationToken::new();
    let mut tries = 0usize;
    let res: Result<()> =
        persist_queue_state_with_delays(&cancel, "item-2", "mark_failed", &[1, 1], || {
            tries += 1;
            Err(Error::Storage("disk full".into()))
        })
        .await;
    assert!(res.is_err());
    assert_eq!(tries, 3);
}

#[tokio::test]
async fn persist_queue_state_stops_when_cancelled() {
    let cancel = CancellationToken::new();
    cancel.cancel();
    let mut tries = 0usize;
    let res: Result<()> =
        persist_queue_state_with_delays(&cancel, "item-3", "complete", &[60_000], || {
            tries += 1;
            Err(Error::Storage("busy".into()))
        })
        .await;
    assert!(res.is_err());
    assert_eq!(tries, 1);
}
