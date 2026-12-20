// SPDX-License-Identifier: MPL-2.0

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[tokio::test]
async fn a_wake_between_the_check_and_the_wait_is_not_lost() {
    let notify = Notify::new();
    let cancel = CancellationToken::new();
    let checks = AtomicUsize::new(0);
    // The first check fails and the state changes right after it, before the
    // wait starts: exactly the window a wake-up registered after the check
    // would miss, leaving the wait to run into the far deadline.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    let found = tokio::time::timeout(
        Duration::from_secs(5),
        wait_until_notified(&notify, deadline, &cancel, || {
            if checks.fetch_add(1, Ordering::SeqCst) == 0 {
                notify.notify_waiters();
                None
            } else {
                Some("connected")
            }
        }),
    )
    .await
    .expect("the wake-up was lost");
    assert_eq!(found, Some("connected"));
    assert_eq!(checks.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn waiting_gives_up_at_the_deadline_and_on_cancel() {
    let notify = Notify::new();
    let cancel = CancellationToken::new();
    let deadline = tokio::time::Instant::now() + Duration::from_millis(50);
    let found: Option<()> = wait_until_notified(&notify, deadline, &cancel, || None).await;
    assert_eq!(found, None);

    cancel.cancel();
    let far = tokio::time::Instant::now() + Duration::from_secs(60);
    let found: Option<()> =
        tokio::time::timeout(Duration::from_secs(5), wait_until_notified(&notify, far, &cancel, || None))
            .await
            .expect("cancel ends the wait");
    assert_eq!(found, None);
}

#[tokio::test]
async fn a_later_wake_from_another_task_ends_the_wait() {
    let notify = Arc::new(Notify::new());
    let cancel = CancellationToken::new();
    let ready = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (n, r) = (notify.clone(), ready.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        r.store(true, Ordering::SeqCst);
        n.notify_waiters();
    });
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    let found = tokio::time::timeout(
        Duration::from_secs(5),
        wait_until_notified(&notify, deadline, &cancel, || ready.load(Ordering::SeqCst).then_some(())),
    )
    .await
    .expect("the wake-up ends the wait well before the deadline");
    assert_eq!(found, Some(()));
}
