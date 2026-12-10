//! Runtime (not just compile-time) check of the shutdown *mechanism*
//! `matrix_worker.rs`'s `shutdown_client` uses: cancel, drain the
//! `JoinSet` with a timeout, `abort_all` + drain again if that timeout
//! fires. Doesn't touch a real `MatrixClient` at all -- that's not
//! reachable from here (see below) -- so this isn't the full login ->
//! list -> open -> send -> logout -> login cycle the lifecycle task
//! asked for verified against a live homeserver. It IS a real,
//! `#[tokio::test]`-executed run of the identical cancellation/timeout/
//! abort structure, with a stand-in loop instead of
//! `MatrixClient::subscribe_rooms()`'s real stream.
//!
//! Why not the real thing: `matrix-client`'s own
//! `client::test_support::test_client` (the only way to get a
//! `MatrixClient` without a real homeserver, via
//! `matrix_sdk::test_utils::mocks::MatrixMockServer`) is `pub(crate)`
//! and `#[cfg(test)]` -- invisible from here even as a dev-dependency,
//! by design (`client.rs`'s own doc comment: "Lives in this module...
//! because `MatrixClient`'s fields are `pub(crate)`, not public").
//! Exposing it would mean modifying `crates/matrix-client` itself, which
//! this whole exercise has deliberately stayed out of.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// The exact sequence `shutdown_client` runs, extracted so it can be
/// driven against a fake `tasks`/`cancel` pair instead of a real
/// `ActiveClient`. Returns whether the 2s budget was enough (`true`) or
/// the `abort_all` fallback had to fire (`false`), so each test can
/// assert which path it expects.
async fn shutdown(cancel: CancellationToken, mut tasks: JoinSet<()>) -> bool {
    cancel.cancel();
    let drained = tokio::time::timeout(Duration::from_secs(2), async {
        while tasks.join_next().await.is_some() {}
    })
    .await
    .is_ok();
    if !drained {
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
    }
    drained
}

/// A task that behaves like the real `SubscribeRooms`/etc. loops: reacts
/// to `cancel` promptly. Shutdown should finish well inside the 2s
/// budget, without needing `abort_all` at all.
#[tokio::test]
async fn cooperative_tasks_join_within_budget() {
    let cancel = CancellationToken::new();
    let mut tasks = JoinSet::new();
    let polls = Arc::new(AtomicU32::new(0));

    for _ in 0..3 {
        let cancel = cancel.clone();
        let polls = Arc::clone(&polls);
        tasks.spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_millis(10)) => {
                        polls.fetch_add(1, Ordering::SeqCst);
                    }
                }
            }
        });
    }

    let started = tokio::time::Instant::now();
    let drained_within_budget = shutdown(cancel, tasks).await;
    let elapsed = started.elapsed();

    assert!(drained_within_budget, "expected the cooperative path, not the abort_all fallback");
    assert!(
        elapsed < Duration::from_secs(1),
        "cancellation should stop all three tasks almost immediately, took {elapsed:?}"
    );
}

/// A task that ignores `cancel` entirely (stuck in a non-cancellable
/// await, e.g. a hung network call) -- this is exactly the case
/// `shutdown_client`'s `abort_all` fallback exists for. Confirms the
/// fallback actually fires, actually clears the `JoinSet`, and the
/// whole thing still returns in roughly 2s, not hanging forever.
#[tokio::test(start_paused = true)]
async fn stuck_task_is_aborted_after_timeout() {
    let cancel = CancellationToken::new();
    let mut tasks = JoinSet::new();
    // Never observes `cancel` -- the failure mode `abort_all` is for.
    tasks.spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });

    let drained_within_budget = shutdown(cancel, tasks).await;

    assert!(!drained_within_budget, "a task that ignores cancellation should hit the abort_all fallback");
}
