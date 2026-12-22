// NOTE: `open_room()` below needs a raised `recursion_limit`, but the
// attribute is crate-level and therefore lives in `lib.rs` — see the
// comment there. It used to sit here because this file was its own
// crate root in the `worker-check` scratch crate the draft was
// verified in.

//! Sketch of a Makepad-side replacement for `flutter/rust/src/api/matrix.rs`
//! and `flutter/lib/active_room_controller.dart`, following the
//! Tokio<->UI bridge pattern used by project-robius/robrix
//! (`src/sliding_sync.rs`, `src/app.rs`, `src/home/rooms_list.rs`).
//!
//! This is a DRAFT for discussion, not wired into any build, but now
//! checked against the real signatures in `crates/matrix-client/src/
//! {client,room,space,member,timeline,session,error}.rs` (2026-12-03).
//! It assumes a new Makepad crate depending directly on `matrix-client`
//! -- no bridge-tooling layer, no mirror structs: `matrix_client`'s real
//! types (`Session`, `RoomSummary`, `RoomMemberSummary`, `SpaceSummary`,
//! `BackPaginationStatus`, `TimelineMessage`, `MatrixClient`,
//! `RoomTimeline`) are used as-is -- they're already flat/`Serialize`
//! (the bridge file's mirror structs in `flutter/rust/src/api/matrix.rs`
//! were exact duplicates, not a conversion from richer types).
//!
//! One real signature mismatch from the first draft, now fixed:
//! `RoomTimeline` has no `Clone` (`flutter_rust_bridge` was silently
//! wrapping it in an `Arc` for every opaque-type argument it crossed) --
//! `OpenRoomState` and every subscriber task below now share an
//! `Arc<RoomTimeline>` instead.
//!
//! Scope mapped 1:1 from the current bridge surface:
//!   - discrete request/response calls -> `MatrixRequest` variants,
//!     answered with `Cx::post_action(...)`.
//!   - the five `*_stream` functions -> lock-free queues drained on
//!     `handle_signal`, woken with `SignalToUI::set_ui_signal()`.
//!   - `ActiveRoomController`'s race-safe room-switch logic (the
//!     generation counter, "stop before cancel" ordering, bounded
//!     backfill) moves here essentially unchanged, since the worker
//!     task is where that race actually happens.

use std::path::Path;
use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;

use crossbeam_queue::SegQueue;
use futures_util::StreamExt;
use makepad_widgets::{Cx, SignalToUI};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::i18n::{tr, trf};

use matrix_client::ClientError;
pub use matrix_client::{
    BackPaginationStatus, MatrixClient, RoomMemberSummary, RoomSummary, RoomTimeline, Session,
    SpaceSummary, TimelineMessage,
};

/// Where the app keeps its session file and `matrix-sdk-sqlite` store.
///
/// Only a location: anything about to *write* there goes through
/// [`private_data_dir`]. Used directly just for deleting, which has to
/// work even when the directory cannot be made private.
///
/// Never panics. It used to `expect`, which killed the worker before the
/// login screen could appear on any account with no discoverable home
/// directory -- a restricted Windows service account is the plausible
/// case (2026-12-12 audit, finding 7). A temporary directory is a poor
/// home for a session, so the fallback says so loudly; it is still
/// better than an app that cannot start.
pub fn app_data_dir() -> std::io::Result<std::path::PathBuf> {
    match directories::ProjectDirs::from("", "", "matrix-client") {
        Some(dirs) => Ok(dirs.data_dir().to_owned()),
        None => {
            let fallback = fallback_data_dir()?;
            tracing::warn!(
                path = %fallback.display(),
                "no application data directory for this user; falling back to a temporary one \
                 -- the saved session will not survive a restart"
            );
            Ok(fallback)
        }
    }
}

/// Where `app_data_dir` goes when the OS can name no application data
/// directory for this user.
///
/// Separate from its only caller because that branch cannot be reached
/// from a test on Linux: `directories` falls back to the passwd
/// database, so unsetting `HOME` and `XDG_DATA_HOME` still yields a real
/// directory. The branch it guards against is a restricted Windows
/// service account, which this machine cannot produce either. So the
/// property tested here is this function's, and the `None` arm above is
/// three lines of wiring that have never executed anywhere.
///
/// Randomly named and private (mode 0700), one per process: a guessable name in the shared temporary directory could be
/// created in advance by another local user, who would then own the
/// directory the access token and the E2EE keys are written to. For the
/// same reason there is no second choice when creating it fails.
fn fallback_data_dir() -> std::io::Result<std::path::PathBuf> {
    static DIR: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);
    let mut dir = DIR.lock().unwrap();
    if let Some(dir) = dir.as_ref() {
        return Ok(dir.clone());
    }
    let created = private_temp_dir(&std::env::temp_dir())?;
    *dir = Some(created.clone());
    Ok(created)
}

fn private_temp_dir(parent: &Path) -> std::io::Result<std::path::PathBuf> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("matrix-client-");
    // Unlike its files, `tempfile`'s directories follow the umask.
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    Ok(builder.tempdir_in(parent)?.keep())
}

/// Creates `dir` readable by this user only, and tightens it if an earlier
/// version already created it with the default (world-readable) mode.
///
/// It holds the access token and an unencrypted SQLite store with the E2EE
/// keys, so on a shared machine the default mode hands both to every other
/// local account. On Windows the per-user profile ACLs already do this.
///
/// An error means the directory must not be used. The mode is set even
/// when it already looks right, because only the owner may do that: it
/// fails on a directory that belongs to somebody else. It is then read
/// back, since some filesystems accept the call and ignore it.
pub fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        if std::fs::metadata(dir)?.permissions().mode() & 0o077 != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the data directory cannot be made private to this user",
            ));
        }
        Ok(())
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(dir)
}

/// The data directory, guaranteed private, or an error -- in which case no
/// token or key may be written and no login attempted.
fn private_data_dir() -> std::io::Result<std::path::PathBuf> {
    let dir = app_data_dir()?;
    ensure_private_dir(&dir)?;
    Ok(dir)
}

fn storage_failure(error: &std::io::Error) -> LoginAction {
    tracing::error!(%error, "could not prepare private local storage");
    LoginAction::Failure(trf(
        "error.storage_unsafe",
        &[("error", &error.to_string())],
    ))
}

/// Replaces Dart's `saveSession()`. Overwrites any previously-saved
/// session, same as the original.
async fn save_session(dir: &Path, session: &Session) -> std::io::Result<()> {
    use std::io::Write;
    let json = serde_json::to_vec(session)?;
    let dir = dir.to_owned();
    tokio::task::spawn_blocking(move || {
        ensure_private_dir(&dir)?;
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        file.write_all(&json)?;
        file.as_file().sync_all()?;
        file.persist(dir.join("session.json"))?;
        // Callers delete the replaced session on the strength of this
        // `Ok`, so the rename itself has to survive a power cut too.
        #[cfg(unix)]
        std::fs::File::open(&dir)?.sync_all()?;
        Ok(())
    })
    .await?
}

/// Replaces Dart's `loadSession()`. `None` for "no saved session" and
/// for "saved session exists but didn't parse" alike -- a corrupt file
/// shouldn't block startup, same as the original's reasoning.
async fn load_session(dir: &Path) -> Option<Session> {
    let bytes = tokio::fs::read(dir.join("session.json")).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Replaces Dart's `clearSession()`: deletes the saved session file and
/// wipes the `matrix-sdk-sqlite` store directory. Both
/// are fixed paths regardless of which account
/// logs in next, so leaving the store behind poisons every later login
/// attempt (same account *or* a different one) with matrix-sdk's "account
/// in the store doesn't match the account in the constructor" guard --
/// see `session_store.dart`'s doc comment on `clearSession` for the full
/// story, including the real Windows repro that motivated it.
///
/// Also removes a session set aside by [`set_aside_session`]: after a
/// logout or an auth rejection no copy of the token or keys may remain.
///
/// An error (the first one, naming its path) means some of it is still on
/// disk, and the user must not be told otherwise.
async fn clear_session() -> std::io::Result<()> {
    clear_session_in(&app_data_dir()?).await
}

async fn clear_session_in(dir: &Path) -> std::io::Result<()> {
    let mut result = forget_session(dir).await;
    for name in ["store", PREVIOUS_STORE] {
        let removed = remove_named(dir, name).await;
        result = result.and(removed);
    }
    result
}

/// Deletes both session files, so that no later start can log in again.
///
/// The set-aside one goes first: with the current one gone and that one
/// still there, the next start would bring back the earlier account. This
/// way round, stopping in between leaves the user simply still logged in.
async fn forget_session(dir: &Path) -> std::io::Result<()> {
    let mut result = Ok(());
    for name in [PREVIOUS_SESSION, "session.json"] {
        let mut removed = remove_named(dir, name).await;
        // A file that cannot be unlinked can often still be emptied, and
        // an empty one holds no token and restores nothing.
        if removed.is_err() && tokio::fs::write(dir.join(name), "").await.is_ok() {
            removed = Ok(());
        }
        result = result.and(removed);
    }
    result
}

async fn remove_named(dir: &Path, name: &str) -> std::io::Result<()> {
    let path = dir.join(name);
    remove_path(&path).await.map_err(|error| {
        tracing::error!(%error, name, "could not delete local session data");
        std::io::Error::new(error.kind(), format!("{}: {error}", path.display()))
    })
}

/// Completes a logout that was cut short after [`forget_session`]: a store
/// with no session file, current or set aside, belongs to nobody. An
/// unreadable but non-empty session file is left alone with its store.
async fn finish_interrupted_logout(dir: &Path) -> std::io::Result<()> {
    for name in ["session.json", PREVIOUS_SESSION] {
        match tokio::fs::metadata(dir.join(name)).await {
            Ok(file) if file.is_file() && file.len() == 0 => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Ok(()),
        }
    }
    clear_session_in(dir).await
}

/// What the user has to be told after a logout, or `None` when the server
/// confirmed it and nothing is left on this device.
fn logout_warning(revoked: bool, cleared: &std::io::Result<()>) -> Option<String> {
    let mut parts = Vec::new();
    if !revoked {
        parts.push(tr("error.logout_unconfirmed"));
    }
    if let Err(error) = cleared {
        parts.push(leftover_warning(error));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn leftover_warning(error: &std::io::Error) -> String {
    trf("error.leftover", &[("error", &error.to_string())])
}

/// What to tell the user about a failed client call. The library's own
/// text is kept in brackets: it is what a bug report needs, and it is not
/// translatable.
fn client_error_text(error: &ClientError) -> String {
    let key = match error {
        ClientError::InsecureHomeserver(host) => {
            return trf("error.insecure", &[("host", host)]);
        }
        ClientError::Sdk(_) if error.is_forbidden() => "error.forbidden",
        ClientError::Sdk(_) if error.is_auth_rejection() => "error.session_expired",
        ClientError::Sdk(_) => "error.server",
        ClientError::ClientBuild(_) => "error.client_build",
        ClientError::Store(_) => "error.store",
        ClientError::InvalidRoomId { .. } => "error.invalid_room",
        ClientError::RoomNotFound(_) => "error.room_not_found",
        ClientError::SyncService(_) => "error.sync",
        ClientError::Timeline(_) => "error.timeline",
        ClientError::UnsupportedSession => "error.unsupported_session",
    };
    trf(key, &[("error", &error.to_string())])
}

/// Ends the current session here and on the homeserver. Returns what went
/// wrong, for the user.
async fn log_out() -> Option<String> {
    if let Some(client) = current_client() {
        client.stop_sync().await;
    }
    // Mirrors the room-switch race's own fix (see `open_room`'s doc
    // comments): invalidate whatever room is open so its subscriber tasks
    // stop touching the queues below a screen that's about to disappear.
    ROOM_GENERATION.fetch_add(1, Ordering::SeqCst);
    close_open_room();
    // With no client there is no token to revoke.
    let mut revoked = true;
    // All worker requests run serially. Only the joined client
    // subscriptions can have held another Arc at this point.
    if let Some(client) = shutdown_client().await {
        // The writer has been joined, so nothing recreates the file.
        // Deleting before the network call means that quitting while the
        // server is slow cannot bring any session back on the next start.
        // A failure is reported by `clear_session`, which tries again.
        if let Ok(dir) = app_data_dir() {
            let _ = forget_session(&dir).await;
        }
        revoked = match Arc::try_unwrap(client) {
            Ok(client) => match tokio::time::timeout(LOGOUT_TIMEOUT, client.logout()).await {
                Ok(Ok(())) => true,
                Ok(Err(error)) => {
                    tracing::warn!(
                        auth_rejection = error.is_auth_rejection(),
                        "homeserver logout failed; clearing local session"
                    );
                    false
                }
                Err(_) => {
                    tracing::warn!("homeserver logout timed out; clearing local session");
                    false
                }
            },
            Err(_) => {
                tracing::error!("client still shared after subscription shutdown");
                false
            }
        };
    }
    logout_warning(revoked, &clear_session().await)
}

const PREVIOUS_SESSION: &str = "session.json.previous";
const PREVIOUS_STORE: &str = "store.previous";

/// Runs a filesystem operation, treating "not found" as success and
/// retrying the rest with backoff.
///
/// Same Windows-only race `clearSession()` retries around: a just-dropped
/// `MatrixClient`'s background tasks (e.g. `matrix-sdk-ui`'s
/// `SpaceService`) can still hold a SQLite file handle open for a brief
/// window after the last `Arc<MatrixClient>` is gone -- a delete attempted
/// in that window can leave a *partially* deleted, corrupted store that
/// then hangs on the next open attempt.
async fn retry_fs<F>(mut operation: impl FnMut() -> F) -> std::io::Result<()>
where
    F: std::future::Future<Output = std::io::Result<()>>,
{
    let mut attempt = 0u64;
    loop {
        match operation().await {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) if attempt == 4 => return Err(e),
            Err(_) => {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(200 * attempt)).await;
            }
        }
    }
}

/// Deletes a file or a whole directory; a missing one is fine.
async fn remove_path(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        retry_fs(|| tokio::fs::remove_dir_all(path)).await
    } else {
        retry_fs(|| tokio::fs::remove_file(path)).await
    }
}

/// Clears the way for a password login without destroying what is there.
///
/// A login mints a new device and needs an empty store, but a saved
/// session can still be alive at this point: a restore that failed on a
/// network error keeps it on purpose. Deleting it up front meant one
/// mistyped password lost that session and its E2EE keys for good. So it
/// is moved aside, then brought back by [`recover_previous_session`] if
/// the login fails, or dropped by [`discard_previous_session`].
///
/// The session file moves first and returns last, so "there is a previous
/// session file and no current one" always means "not finished", and the
/// next startup can complete the recovery after a crash at any point.
async fn set_aside_session(dir: &Path) -> std::io::Result<()> {
    // An earlier recovery may have failed half-way, with `store` already
    // or still the old one. Finish it before anything below deletes it.
    recover_previous_session(dir).await?;
    let session = dir.join("session.json");
    let store = dir.join("store");
    if !session.exists() {
        // A store without a session belongs to no usable device.
        return remove_path(&store).await;
    }
    discard_previous_session(dir).await?;
    let previous_session = dir.join(PREVIOUS_SESSION);
    let previous_store = dir.join(PREVIOUS_STORE);
    retry_fs(|| tokio::fs::rename(&session, &previous_session)).await?;
    retry_fs(|| tokio::fs::rename(&store, &previous_store)).await
}

/// Puts a set-aside session back, replacing whatever a failed login left.
/// Does nothing when a current session exists or none was set aside.
async fn recover_previous_session(dir: &Path) -> std::io::Result<()> {
    let session = dir.join("session.json");
    let previous_session = dir.join(PREVIOUS_SESSION);
    if session.exists() || !previous_session.exists() {
        return Ok(());
    }
    let store = dir.join("store");
    let previous_store = dir.join(PREVIOUS_STORE);
    // Without a set-aside store, `store` still is the previous one.
    if previous_store.exists() {
        remove_path(&store).await?;
        retry_fs(|| tokio::fs::rename(&previous_store, &store)).await?;
    }
    retry_fs(|| tokio::fs::rename(&previous_session, &session)).await
}

async fn discard_previous_session(dir: &Path) -> std::io::Result<()> {
    remove_path(&dir.join(PREVIOUS_SESSION)).await?;
    remove_path(&dir.join(PREVIOUS_STORE)).await
}

/// How long a logout may wait for the homeserver. The SDK keeps retrying a
/// request on its own, so without a limit logging out offline never ends.
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });

/// Posted when startup finds no saved session, or a saved session the
/// homeserver actually rejected (expired/revoked token, deleted device).
/// Deliberately carries no error message: both cases mean the login
/// screen is the right place to land, and a stale session on disk is an
/// expected, unremarkable thing to find on startup. A restore that
/// failed for some other reason -- most often the homeserver being
/// unreachable -- is *not* this: the session is kept, and the reason is
/// reported loudly via [`RestoreFailed`] instead.
#[derive(Clone, Debug)]
pub struct NotLoggedIn;

/// The saved session could not be restored, for a reason other than the
/// homeserver rejecting it. It and its store are still on disk; the string
/// is shown to the user next to a retry button.
#[derive(Clone, Debug)]
pub struct RestoreFailed(pub String);

/// How long a restore may take before the user is offered a retry.
const RESTORE_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 10 } else { 30 });

// ---------------------------------------------------------------------
// Runtime + request channel (mirrors sliding_sync.rs almost verbatim)
// ---------------------------------------------------------------------

fn tokio_runtime() -> &'static tokio::runtime::Runtime {
    static RT: LazyLock<tokio::runtime::Runtime> =
        LazyLock::new(|| tokio::runtime::Runtime::new().expect("failed to create tokio runtime"));
    &RT
}

static REQUEST_SENDER: Mutex<Option<UnboundedSender<MatrixRequest>>> = Mutex::new(None);

/// The logged-in client, once we have one, plus everything needed to
/// shut its client-level subscriptions (`SubscribeRooms`/
/// `SubscribeDirectRooms`/`SubscribeSpaces`) down *and confirm they
/// actually stopped* before a new login is allowed to replace this slot.
///
/// `cancel` closes the gap `MatrixRequest::Logout`'s own doc comment
/// flagged: Dart's `rooms_stream`/`direct_rooms_stream`/`spaces_stream`
/// terminate when `HomeScreen.dispose()` cancels the Dart
/// `StreamSubscription` -- the dropped `StreamSink` makes the next
/// `sink.add(...)` on the Rust side return `Err`, and that loop returns
/// (`flutter/rust/src/api/matrix.rs`'s `rooms_stream` etc.). The Makepad
/// side has no `StreamSink`/listener-drop signal at all -- a `SegQueue`
/// doesn't notice nobody's draining it -- so without an explicit
/// cancellation, those three loops would run forever against an orphaned
/// client once `Logout` clears `CLIENT`. One token per *client*, not one
/// per subscription: `MatrixClient` itself has no `stop()` the way
/// `RoomTimeline` does, and all three streams only ever need to die
/// together, at logout -- unlike per-room timelines, nothing here closes
/// one of these three while the client otherwise stays logged in.
///
/// `tasks` is what upgrades "told them to stop" into "confirmed they
/// stopped": cancelling `cancel` only *asks* each loop to break out, and
/// each still has to actually be polled again to notice. Without
/// tracking the `JoinHandle`s, `Logout` had no way to tell "cancelled,
/// still unwinding" apart from "actually gone" -- and a second `Login`
/// right after a quick logout could start a fresh set of subscriptions
/// while the old client's were still mid-shutdown, both pushing into the
/// *same* `ROOMS_QUEUE`/etc. (they're per-queue statics, not per-client)
/// -- which is exactly how a second account on the same machine could
/// see a flash of the first account's stale room list. `shutdown_client`
/// is the only place that drains this.
struct ActiveClient {
    client: Arc<MatrixClient>,
    cancel: CancellationToken,
    tasks: JoinSet<()>,
    session_writer: tokio::task::JoinHandle<()>,
}

/// Originally `Mutex<Option<Arc<MatrixClient>>>` with a cancel token but
/// no task tracking -- wrong for the reason `ActiveClient`'s doc comment
/// explains (cancelling isn't the same as confirming cancelled). Before
/// that, an `OnceLock<MatrixClient>` -- wrong once `Logout` entered the
/// picture: `OnceLock::set` fails permanently after the first successful
/// login, so a second login after logging out would have had nowhere to
/// go. The `Mutex` here is only ever held for the instant it takes to
/// clone the `Arc`/token out or push one task into the `JoinSet` (see
/// `current_client`/`spawn_client_task`), never across an `.await`, so it
/// doesn't serialize unrelated requests the way holding a
/// `tokio::sync::Mutex` guard across awaits would.
static CLIENT: Mutex<Option<ActiveClient>> = Mutex::new(None);

fn current_client() -> Option<Arc<MatrixClient>> {
    CLIENT
        .lock()
        .unwrap()
        .as_ref()
        .map(|active| Arc::clone(&active.client))
}

fn current_cancel() -> Option<CancellationToken> {
    CLIENT
        .lock()
        .unwrap()
        .as_ref()
        .map(|active| active.cancel.clone())
}

/// Spawns `future` into the current client's `tasks` `JoinSet`, if
/// there is one -- used by `SubscribeRooms`/`SubscribeDirectRooms`/
/// `SubscribeSpaces` so `shutdown_client` can later confirm each one
/// actually finished, not just that it was asked to. A no-op if logged
/// out from under the caller (`current_client`/`current_cancel`
/// returned `Some` a moment ago but `Logout` raced in between) --
/// correct either way, since there would be nothing left for the
/// spawned future to usefully push into.
fn spawn_client_task(future: impl std::future::Future<Output = ()> + Send + 'static) {
    if let Some(active) = CLIENT.lock().unwrap().as_mut() {
        active.tasks.spawn(future);
    }
}

/// Register the receiver before sampling the tokens. Write the snapshot
/// before starting the only task allowed to write later revisions.
///
/// The flag says whether the session is safely on disk. Until it is, an
/// earlier session that was set aside must not be deleted.
async fn install_client(client: MatrixClient, dir: &Path) -> (Option<Session>, bool) {
    let updates = client.subscribe_to_session_updates();
    let session = client.session();
    let cancel = CancellationToken::new();
    let (session_writer, persisted) =
        start_session_writer(dir.to_owned(), session.as_ref(), updates, cancel.clone()).await;
    *CLIENT.lock().unwrap() = Some(ActiveClient {
        client: Arc::new(client),
        cancel,
        tasks: JoinSet::new(),
        session_writer,
    });
    // A new login is a new epoch: everything tagged from here on belongs
    // to this client and nothing tagged before it may be applied.
    SESSION_EPOCH.fetch_add(1, Ordering::SeqCst);
    (session, persisted)
}

async fn start_session_writer(
    dir: std::path::PathBuf,
    session: Option<&Session>,
    updates: impl futures_util::Stream<Item = Session> + Send + 'static,
    cancel: CancellationToken,
) -> (tokio::task::JoinHandle<()>, bool) {
    let persisted = match session {
        Some(snapshot) => match save_session(&dir, snapshot).await {
            Ok(()) => true,
            Err(error) => {
                tracing::error!(%error, "could not persist current session");
                false
            }
        },
        None => false,
    };
    let writer = tokio::spawn(async move {
        futures_util::pin_mut!(updates);
        loop {
            let snapshot = tokio::select! {
                biased;
                () = cancel.cancelled() => break,
                snapshot = updates.next() => snapshot,
            };
            let Some(snapshot) = snapshot else { break };
            if let Err(error) = save_session(&dir, &snapshot).await {
                tracing::warn!(%error, "could not persist rotated session");
            }
        }
    });
    (writer, persisted)
}

/// Logs the current client out, in the order that actually guarantees
/// "fully stopped before a new login can start" (see `ActiveClient`'s
/// doc comment):
///
/// 1. Flip `cancel` -- every `SubscribeRooms`/`SubscribeDirectRooms`/
///    `SubscribeSpaces` loop's `tokio::select!` sees this on its next
///    poll and breaks.
/// 2. Drain `tasks` (`join_next` to exhaustion) with a 2-second budget --
///    each loop's current `.await` (most likely already resolved or
///    about to be, since step 1 just woke it) finishes normally.
/// 3. If the budget runs out, `abort_all` the stragglers and drain the
///    resulting `Err(Cancelled)` completions too, so this function still
///    doesn't return until every task is actually gone, not just asked
///    to abort.
///
/// Join the disk writer without aborting it. A blocking filesystem operation
/// may keep running after its awaiting task is aborted.
async fn shutdown_client() -> Option<Arc<MatrixClient>> {
    let mut active = CLIENT.lock().unwrap().take()?;
    // Leaving this account also ends its epoch, so a payload still in
    // flight from its subscriptions can no longer match the UI's.
    SESSION_EPOCH.fetch_add(1, Ordering::SeqCst);
    active.cancel.cancel();
    let drained = tokio::time::timeout(Duration::from_secs(2), async {
        while active.tasks.join_next().await.is_some() {}
    })
    .await
    .is_ok();
    if !drained {
        active.tasks.abort_all();
        // Bounded by `abort_all` having already fired: each remaining
        // task's next poll returns `Err(Cancelled)` almost immediately,
        // so this doesn't need its own timeout.
        while active.tasks.join_next().await.is_some() {}
    }
    if active.session_writer.await.is_err() {
        tracing::warn!("session writer terminated unexpectedly");
    }
    Some(active.client)
}

/// Called once from `App::handle_startup`. Spawns the worker task and
/// returns a runtime handle, same as Robrix's `start_matrix_tokio`.
pub fn start_matrix_tokio() -> tokio::runtime::Handle {
    let rt = tokio_runtime().handle().clone();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    *REQUEST_SENDER.lock().unwrap() = Some(tx);
    rt.spawn(matrix_worker_task(rx));
    rt
}

/// Called from any widget, non-blocking. Replaces every `await
/// someBridgeFunction(...)` call on the Dart side.
pub fn submit_async_request(req: MatrixRequest) {
    if let Some(sender) = REQUEST_SENDER.lock().unwrap().as_ref() {
        let _ = sender.send(req);
    }
}

// ---------------------------------------------------------------------
// Requests (UI -> worker)
// ---------------------------------------------------------------------

// `RestoreSession`, `StopSync` and `CloseRoom` are handled in
// `handle_request` below but not yet sent by any widget -- they're the
// paths only a second session or an explicit detach reaches. Keeping
// them is deliberate: the worker side is written and compiled against
// the SDK, so wiring the UI up is a one-line `submit_async_request`.
// Remove the allow once every variant has a caller --
// `FetchSpaceRooms`, `FetchRoomMembers` and now
// `FetchAccountDisplayName` (the settings panel) each gained one in a
// pass, and are off this list for that reason.
#[allow(dead_code)]
pub enum MatrixRequest {
    Login {
        homeserver_url: String,
        username: String,
        password: String,
    },
    RestoreSession {
        session: Session,
    },
    /// Re-runs the startup restore of the saved session, after
    /// [`RestoreFailed`].
    RetryRestore,
    StartSync,
    StopSync,
    FetchAccountDisplayName,
    /// Replaces `main.dart`'s `_logout()`: stops sync, drops the client
    /// (ending its background sync/SpaceService tasks and closing its
    /// SQLite handles -- Rust's `Drop` doing automatically what Dart's
    /// explicit `client.dispose()` had to call out), and wipes the saved
    /// session + store so the next launch doesn't try to restore it.
    ///
    /// Also cancels and confirms the shutdown of any
    /// `SubscribeRooms`/`SubscribeDirectRooms`/`SubscribeSpaces`
    /// background task started before this, via `shutdown_client` --
    /// without it, those tasks would keep running against their own
    /// `Arc`-held client clone, pushing into the rooms/spaces queues
    /// forever even after nobody re-subscribes (and a fresh login right
    /// after could start a second set racing the first into the same
    /// queues). Same leak class as
    /// `reports/2026-11-09-timeline-stream-leak-fix.md`, just one level
    /// up (client-level streams instead of per-room ones).
    Logout,

    /// Replaces `rooms`/`rooms_stream`: one request starts the live
    /// subscription; updates arrive on `ROOMS_QUEUE` for as long as the
    /// client lives (there's no per-screen unsubscribe in the current
    /// Dart code either -- `rooms_stream` runs for the app's lifetime).
    SubscribeRooms,
    SubscribeDirectRooms,
    SubscribeSpaces,
    FetchSpaceRooms {
        space_id: String,
    },
    FetchRoomMembers {
        room_id: String,
    },

    /// Replaces `ActiveRoomController.open()`. No `generation` field --
    /// the worker mints its own (`ROOM_GENERATION.fetch_add`) when it
    /// handles this request, and stamps it into every `RoomOpenAction`/
    /// timeline/pagination update this open produces. Earlier draft had
    /// the UI supply the number instead (mirroring Dart's
    /// `_generation`/`_isStale`), which meant two independent counters
    /// had to agree by construction; the worker is the only side that
    /// can actually tell "a newer request already landed" in the first
    /// place (that race happens entirely inside `open_room`, between
    /// its own `.await`s), so it's the only side that should hand the
    /// number out. The UI now only ever *compares* a generation it was
    /// told, never generates one.
    OpenRoom {
        room_id: String,
    },
    /// Replaces `_detach()`: stop the live timeline, if any.
    CloseRoom,
    SendText {
        /// The room the UI believes it is sending to. The worker checks
        /// it against its own open room instead of trusting that the
        /// two agree: if the open failed, or a `CloseRoom` is queued in
        /// front of this, they do not -- and the old code sent to
        /// whatever happened to be open, or dropped the request with no
        /// answer at all.
        room_id: String,
        body: String,
        /// Minted by the UI and only echoed back on the answer -- the
        /// worker neither generates nor interprets it. It is what lets
        /// the composer tell an older send's answer from the newest
        /// one's when two sends with identical bodies are in flight.
        send_id: u64,
    },
}

// ---------------------------------------------------------------------
// Responses (worker -> UI)
// ---------------------------------------------------------------------

/// Discrete, one-shot results. Picked up in `App::handle_actions` /
/// individual widgets' `handle_actions`, same as Robrix's `LoginAction`
/// etc.
#[derive(Clone, Debug)]
pub enum LoginAction {
    Success(Session),
    Failure(String),
}

/// Posted by `FetchAccountDisplayName`, sent when the settings tab is
/// opened. `None` means the account has no display name set, not that
/// the request failed -- the panel falls back to the MXID either way.
/// See `MatrixRequest`.
#[derive(Clone, Debug)]
pub enum AccountAction {
    /// `epoch` is the login this answer was fetched for (see
    /// `SESSION_EPOCH`): the settings panel drops a name that belongs to
    /// an account it is no longer showing.
    DisplayName { epoch: u64, name: Option<String> },
}

/// Posted by `FetchRoomMembers` and consumed by `home_screen.rs`'s
/// member drawer. `room_id` is the staleness guard: the drawer ignores a
/// snapshot for a room it no longer has open. See `MatrixRequest`'s note
/// above.
#[derive(Clone, Debug)]
pub enum RoomMembersAction {
    Fetched {
        room_id: String,
        members: Vec<RoomMemberSummary>,
    },
    Failed {
        room_id: String,
        error: String,
    },
}

/// `room_id` is matched with `..` everywhere today -- the UI decides by
/// `generation` alone, on purpose (see the doc comment below). It stays
/// because it's what makes the `Debug` output of these actions readable
/// when diagnosing an open, which is the only reason it was added.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub enum RoomOpenAction {
    /// `generation` is the worker's own number for this open (see
    /// `MatrixRequest::OpenRoom`'s doc comment) -- the UI compares it
    /// against the highest it's seen so far (monotonic "last-seen",
    /// never decreasing) and only applies this if it's not older. That
    /// rule, not an `Opened`-vs-not-yet-seen ordering assumption, is
    /// what lets a `TimelineMessagesAction`/`BackPaginationAction` for
    /// this same generation be accepted even if it happens to arrive
    /// before this `Opened` action does -- `Cx::post_action` and the
    /// `SegQueue`s it's paired with aren't delivered in a single
    /// guaranteed order relative to each other.
    Opened { generation: u64, room_id: String },
    Failed {
        generation: u64,
        room_id: String,
        error: String,
    },
}

#[derive(Clone, Debug)]
/// Both variants carry the room they answer for, so an answer that
/// arrives after the user switched rooms cannot touch the composer of
/// the room now open. `Sent` also carries the body it actually sent:
/// the UI clears the composer only when it still holds exactly that
/// text, so anything typed after Enter survives.
pub enum SendTextAction {
    Sent {
        room_id: String,
        body: String,
        send_id: u64,
    },
    Failed {
        room_id: String,
        error: String,
        send_id: u64,
    },
}

/// One-shot result of `FetchSpaceRooms`, posted as an action and
/// applied into the Spaces tab's state by `HomeScreen`
/// (`set_space_rooms`). The room/DM/space *snapshot* lists arrive as
/// drained queues instead, because those are subscriptions rather
/// than request/response pairs.
#[derive(Clone, Debug)]
/// `epoch` and `space_id` are the identity tags: the UI applies the
/// answer only when both still match what is selected, so an older
/// space's rooms cannot land under a newer space's title and a previous
/// login's answer cannot land at all.
pub struct SpaceRoomsAction {
    pub epoch: u64,
    pub space_id: String,
    pub result: Result<Vec<RoomSummary>, String>,
}

/// High-frequency snapshots: pushed from the worker with no cap, drained
/// on the UI thread every signal. Same choice Robrix made for its room
/// list (`PENDING_ROOM_UPDATES`): an unbounded `SegQueue` plus waking the
/// UI is simpler than a `watch` channel here because these are already
/// full snapshots, not deltas -- a widget that's behind by two pushes
/// just wants the newest one, which is exactly what draining to
/// exhaustion and keeping the last gives it.
static ROOMS_QUEUE: SegQueue<Tagged<Vec<RoomSummary>>> = SegQueue::new();
static DIRECT_ROOMS_QUEUE: SegQueue<Tagged<Vec<RoomSummary>>> = SegQueue::new();
static SPACES_QUEUE: SegQueue<Tagged<Vec<SpaceSummary>>> = SegQueue::new();
/// Tagged with the generation they were produced for (see
/// `MatrixRequest::OpenRoom`'s doc comment) so the UI's own monotonic
/// "last-seen" comparison is the thing that decides staleness -- not
/// delivery order relative to `RoomOpenAction`. The worker-side
/// `is_current` check in `open_room` still applies too (belt-and-
/// suspenders, as its own comment says): this tag is what lets the UI
/// reach the same conclusion independently, without trusting that these
/// queues and `Cx::post_action` happen to arrive in the order they were
/// produced.
static TIMELINE_MESSAGES_QUEUE: SegQueue<TimelineSnapshot> = SegQueue::new();
static BACK_PAGINATION_QUEUE: SegQueue<(u64, BackPaginationStatus)> = SegQueue::new();

/// A subscription snapshot with the login it belongs to.
///
/// These three subscriptions have no room or space to match on -- they
/// *are* the account's own lists -- so the epoch is their whole
/// identity, and it is what closes the 2026-12-12 audit's finding 5:
/// `subscribe_*().await` can resolve after `cancel` has already been
/// flipped, and the initial snapshot was then pushed unconditionally,
/// where it sat in a queue nothing drains on logout. A worker-side
/// cancellation check before the push narrows that window but cannot
/// close it (cancellation can land between the check and the push), so
/// the tag is the invariant and the check is only an optimisation.
pub struct Tagged<T> {
    pub epoch: u64,
    pub value: T,
}

/// One timeline snapshot with the full identity of what produced it:
/// the login (`epoch`), the room, and the open's own `generation`. A
/// named struct rather than a tuple because three numbers and a vector
/// in one tuple stopped being readable.
pub struct TimelineSnapshot {
    pub epoch: u64,
    pub room_id: String,
    pub generation: u64,
    pub messages: Vec<TimelineMessage>,
}

/// Drain helper every queue above shares. Call from `App::handle_signal`
/// or a widget's own signal handling; returns only the newest snapshot,
/// since that's all a redraw needs.
fn drain_latest<T>(queue: &SegQueue<T>) -> Option<T> {
    let mut latest = None;
    while let Some(item) = queue.pop() {
        latest = Some(item);
    }
    latest
}

pub fn drain_rooms() -> Option<Tagged<Vec<RoomSummary>>> {
    drain_latest(&ROOMS_QUEUE)
}
pub fn drain_direct_rooms() -> Option<Tagged<Vec<RoomSummary>>> {
    drain_latest(&DIRECT_ROOMS_QUEUE)
}
pub fn drain_spaces() -> Option<Tagged<Vec<SpaceSummary>>> {
    drain_latest(&SPACES_QUEUE)
}
pub fn drain_timeline_messages() -> Option<TimelineSnapshot> {
    drain_latest(&TIMELINE_MESSAGES_QUEUE)
}
pub fn drain_back_pagination_status() -> Option<(u64, BackPaginationStatus)> {
    drain_latest(&BACK_PAGINATION_QUEUE)
}

// ---------------------------------------------------------------------
// The open room: generation-guarded, exactly like ActiveRoomController
// ---------------------------------------------------------------------

/// Bumped by every `OpenRoom`/`CloseRoom`. The *UI* also keeps its own
/// copy to stamp requests with (see `MatrixRequest::OpenRoom`'s doc) --
/// this one is the worker's source of truth for "is this still current".
static ROOM_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The account identity carried on every worker->UI payload whose
/// meaning depends on *which login* asked for it (see the border rule in
/// `reports/2026-12-13-audit-remediation-plan.md`). Bumped in exactly
/// two places -- `install_client` and `shutdown_client` -- so every
/// login and every logout starts a new epoch.
///
/// An epoch rather than the MXID, for two reasons: the worker has no
/// cheap user-id accessor (only `client.session()`), and a re-login of
/// the *same* account has to count as a different session here, which an
/// MXID cannot express. Room id alone is not enough either -- `reset()`
/// does not drain the queues, so a payload left over from the previous
/// login passes a room-only check whenever the next account happens to
/// open the same Matrix room id.
static SESSION_EPOCH: AtomicU64 = AtomicU64::new(0);

/// The epoch payloads produced right now belong to. Read by the UI once
/// per login (`LoginAction::Success` handling in `app_shell.rs`) and by
/// every tagging site below.
pub fn current_session_epoch() -> u64 {
    SESSION_EPOCH.load(Ordering::SeqCst)
}

/// Live handle + its cancellation-ordering, mirrors `_detach()`.
///
/// `RoomTimeline` has no `Clone` (it's a thin handle over `Timeline` +
/// a `CancellationToken`, both private fields) -- in the Dart bridge
/// that was never visible because `flutter_rust_bridge` already wraps
/// every opaque type crossing it in an `Arc` so the Dart object can be
/// handed to several async bridge calls at once. Doing this ourselves
/// now that there's no bridge: wrap it once here, share the `Arc` with
/// every subscriber task below instead of trying to clone the type
/// itself.
struct OpenRoomState {
    generation: u64,
    /// The room this timeline belongs to, so `SendText` can say which
    /// room its answer is about without taking the lock twice.
    room_id: String,
    timeline: Arc<RoomTimeline>,
}

static OPEN_ROOM: Mutex<Option<OpenRoomState>> = Mutex::new(None);

/// Stops the current open room's timeline, if any, in the same order
/// Dart's `_detach()` required: flip `RoomTimeline`'s cancellation token
/// (`stop()`) *before* anything stops polling its streams. Getting this
/// backwards is the exact bug `active_room_controller.dart`'s comment on
/// `_detach()` documents (a 3-click-to-take-effect deadlock) --
/// `timeline.stop()` is what unblocks the `subscribe_messages` /
/// `subscribe_back_pagination_status` loops below, so it must happen
/// first, not after we've already stopped reading from them.
fn close_open_room() {
    if let Some(state) = OPEN_ROOM.lock().unwrap().take() {
        state.timeline.stop();
    }
}

async fn open_room(client: &MatrixClient, room_id: String, generation: u64) {
    // Sampled once, here: the login this open belongs to. Re-reading it
    // at each push would tag a snapshot produced for the previous
    // account with the new account's epoch.
    let epoch = current_session_epoch();
    // Stale before we even start -- a newer OpenRoom/CloseRoom already
    // landed. Equivalent to Dart's `_isStale` check right after `_detach`.
    if generation != ROOM_GENERATION.load(Ordering::SeqCst) {
        return;
    }
    close_open_room();

    let timeline = match client.timeline_for(&room_id).await {
        Ok(t) => t,
        Err(e) => {
            Cx::post_action(RoomOpenAction::Failed {
                generation,
                room_id,
                error: client_error_text(&e),
            });
            return;
        }
    };

    // A newer request won the race while we were awaiting `timeline_for`:
    // stop what we just built (it has no subscriber) and leave, same as
    // Dart's "loser must still not write any state" branch.
    if generation != ROOM_GENERATION.load(Ordering::SeqCst) {
        timeline.stop();
        return;
    }

    let timeline = Arc::new(timeline);
    *OPEN_ROOM.lock().unwrap() = Some(OpenRoomState {
        generation,
        room_id: room_id.clone(),
        timeline: Arc::clone(&timeline),
    });
    Cx::post_action(RoomOpenAction::Opened {
        generation,
        room_id: room_id.clone(),
    });

    // Fan out the two live subscriptions, each on its own `Arc` clone --
    // cheap (refcount bump), and each task owning its clone is what lets
    // `subscribe_messages`/`subscribe_back_pagination_status`'s `&self`-
    // borrowed stream (`impl Stream<..> + use<'_>`) live for the task's
    // whole lifetime without borrowing from anything outside it. Each
    // also checks `OPEN_ROOM`'s current generation on every tick instead
    // of relying on `stop()` alone -- belt-and-suspenders against a push
    // that was already in-flight the instant `close_open_room` ran.
    {
        let timeline = Arc::clone(&timeline);
        let snapshot_room_id = room_id.clone();
        tokio::spawn(async move {
            let (initial, updates) = timeline.subscribe_messages().await;
            futures_util::pin_mut!(updates);
            if is_current(generation) {
                TIMELINE_MESSAGES_QUEUE.push(TimelineSnapshot {
                    epoch,
                    room_id: snapshot_room_id.clone(),
                    generation,
                    messages: initial,
                });
                SignalToUI::set_ui_signal();
            }
            while let Some(snapshot) = updates.next().await {
                if !is_current(generation) {
                    return;
                }
                TIMELINE_MESSAGES_QUEUE.push(TimelineSnapshot {
                    epoch,
                    room_id: snapshot_room_id.clone(),
                    generation,
                    messages: snapshot,
                });
                SignalToUI::set_ui_signal();
            }
        });
    }
    {
        let timeline = Arc::clone(&timeline);
        tokio::spawn(async move {
            let Some((initial, statuses)) = timeline.subscribe_back_pagination_status().await
            else {
                return;
            };
            futures_util::pin_mut!(statuses);
            if is_current(generation) {
                BACK_PAGINATION_QUEUE.push((generation, initial));
                SignalToUI::set_ui_signal();
            }
            while let Some(status) = statuses.next().await {
                if !is_current(generation) {
                    return;
                }
                BACK_PAGINATION_QUEUE.push((generation, status));
                SignalToUI::set_ui_signal();
            }
        });
    }

    // Fire-and-forget bounded backfill, same budget as
    // `ActiveRoomController._backfill` (3 pages x 30 events) and same
    // "silently stop, don't surface an error" policy for a room that's
    // already usable from the local cache.
    tokio::spawn(backfill(timeline, generation));
}

fn is_current(generation: u64) -> bool {
    OPEN_ROOM
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|s| s.generation == generation)
}

async fn backfill(timeline: Arc<RoomTimeline>, generation: u64) {
    const PAGE_SIZE: u16 = 30;
    const MAX_PAGES: u8 = 3;
    for _ in 0..MAX_PAGES {
        if !is_current(generation) {
            return;
        }
        match timeline.paginate_backwards(PAGE_SIZE).await {
            Ok(hit_start) if hit_start => return,
            Ok(_) => continue,
            Err(_) => return,
        }
    }
}

// ---------------------------------------------------------------------
// The worker loop
// ---------------------------------------------------------------------

/// Replaces Dart's `_tryRestore()` (`main.dart`): runs at startup, before
/// any request, and again on [`MatrixRequest::RetryRestore`].
///
/// Posts exactly one of `LoginAction::Success`, [`NotLoggedIn`] or
/// [`RestoreFailed`], so the window always has a screen to show.
/// `NotLoggedIn` is the quiet one for a missing or rejected session --
/// see that type's doc comment for why.
async fn restore_saved_session() {
    let mut leftover = None;
    let saved = match private_data_dir() {
        Ok(dir) => {
            // A crash in the middle of a login can leave the earlier session
            // set aside; with a readable current one the leftovers are stale.
            let mut session = load_session(&dir).await;
            let leftovers = if session.is_some() {
                discard_previous_session(&dir).await
            } else {
                let recovered = recover_previous_session(&dir).await;
                session = load_session(&dir).await;
                recovered
            };
            match leftovers {
                Ok(()) if session.is_none() => {
                    leftover = finish_interrupted_logout(&dir).await.err();
                }
                Ok(()) => {}
                Err(error) => {
                    tracing::error!(%error, "could not tidy up after an interrupted login");
                }
            }
            Ok(session.map(|session| (dir, session)))
        }
        Err(error) => Err(error),
    };
    match saved {
        Err(error) => {
            tracing::error!(%error, "could not prepare private local storage");
            Cx::post_action(RestoreFailed(trf(
                "error.storage",
                &[("error", &error.to_string())],
            )));
        }
        Ok(Some((dir, session))) => {
            // A server that accepts the connection and then stalls must end
            // in the offline screen too, not in an empty window.
            let store = dir.join("store");
            let restore = MatrixClient::restore(&store, session);
            let Ok(restored) = tokio::time::timeout(RESTORE_TIMEOUT, restore).await else {
                tracing::warn!("restoring the saved session timed out, keeping it");
                Cx::post_action(restore_failure(&tr("error.restore_timeout")));
                return;
            };
            match restored {
                Ok(client) => {
                    let (restored_session, _) = install_client(client, &dir).await;
                    match restored_session {
                        Some(s) => Cx::post_action(LoginAction::Success(s)),
                        None => Cx::post_action(NotLoggedIn),
                    }
                }
                Err(e) => {
                    report_restore_error(e.is_auth_rejection(), &e).await;
                }
            }
        }
        Ok(None) => {
            Cx::post_action(NotLoggedIn);
            if let Some(error) = leftover {
                Cx::post_action(LoginAction::Failure(leftover_warning(&error)));
            }
        }
    }
}

async fn report_restore_error(auth_rejected: bool, error: &(dyn std::fmt::Display + Sync)) {
    // The error was discarded here (`Err(_)`) until
    // 2026-12-09, which made this the single most
    // opaque failure in the app: a saved session that
    // fails to restore for *any* reason — including a
    // transient network failure or an unreachable
    // homeserver — landed here, got wiped from disk, and
    // dropped the user on the login screen with no
    // explanation and no trace of why. On 2026-12-10 a
    // momentary `502` on the owner's `.well-known`
    // lookup did exactly that, destroying a working
    // session over a server hiccup.
    //
    // The wipe is now narrowed to an actual auth
    // rejection: only the homeserver saying the token is
    // dead justifies deleting it. Everything else — DNS,
    // TLS, a `502`, a store failure — keeps the session
    // on disk so the next launch retries it, and is
    // reported loudly because the user deserves to know
    // why the app did not start logged in.
    //
    // The asymmetry is deliberate. A false negative
    // (keeping a genuinely dead session) costs one more
    // failed restore on the next launch and is
    // recoverable; a false positive (wiping a live
    // session because the connection blipped) logs the
    // user out irrecoverably. So when in doubt, keep it.
    if auth_rejected {
        tracing::warn!("the homeserver rejected the saved session, clearing it: {error}");
        let cleared = clear_session().await;
        Cx::post_action(NotLoggedIn);
        if let Err(error) = cleared {
            Cx::post_action(LoginAction::Failure(leftover_warning(&error)));
        }
    } else {
        tracing::warn!("restoring the saved session failed, keeping it: {error}");
        Cx::post_action(restore_failure(error));
    }
}

fn restore_failure(error: &dyn std::fmt::Display) -> RestoreFailed {
    RestoreFailed(trf("error.restore", &[("error", &error.to_string())]))
}

async fn matrix_worker_task(mut requests: UnboundedReceiver<MatrixRequest>) {
    restore_saved_session().await;

    while let Some(request) = requests.recv().await {
        match request {
            MatrixRequest::Login {
                homeserver_url,
                username,
                password,
            } => {
                if current_client().is_some() {
                    continue;
                }
                // Before the password goes anywhere: the token and keys it
                // buys would have no safe place to be written to.
                let data_dir = match private_data_dir() {
                    Ok(dir) => dir,
                    Err(error) => {
                        Cx::post_action(storage_failure(&error));
                        continue;
                    }
                };
                // A password login always mints a *new* device, so any
                // store left on disk belongs to a different device and
                // will fail matrix-sdk's "account in the store doesn't
                // match the account in the constructor" guard (observed
                // on Windows 2026-12-11: expected `mEgiBJ4E2a`, got
                // `9uItqAkPgZ`). Clear it up front rather than waiting
                // for that failure -- but only set a saved
                // session aside, because it may still be alive (see
                // `set_aside_session`). This gap
                // became reachable when the restore path was narrowed on
                // 2026-12-10 to keep a session through transient
                // failures (`ClientError::is_auth_rejection`): the stale
                // store now survives that failed restore too, and the
                // next login walks into the guard. See `clear_session`'s
                // doc comment for the history of this exact error.
                if let Err(error) = set_aside_session(&data_dir).await {
                    tracing::error!(%error, "could not prepare the store for a login");
                    if let Err(error) = recover_previous_session(&data_dir).await {
                        tracing::error!(%error, "could not bring the saved session back");
                    }
                    Cx::post_action(LoginAction::Failure(trf(
                        "error.storage_login",
                        &[("error", &error.to_string())],
                    )));
                    continue;
                }
                match MatrixClient::login(
                    &homeserver_url,
                    &username,
                    &password,
                    &data_dir.join("store"),
                )
                .await
                {
                    Ok(client) => {
                        let (session, persisted) = install_client(client, &data_dir).await;
                        // Not saved (a full disk, say): this login works
                        // until the app closes, and the next start brings
                        // the earlier session back instead of nothing.
                        if persisted && let Err(error) = discard_previous_session(&data_dir).await {
                            tracing::error!(%error, "could not delete the replaced session");
                        }
                        Cx::post_action(match session {
                            Some(s) => LoginAction::Success(s),
                            None => LoginAction::Failure(tr("error.no_session")),
                        });
                    }
                    Err(e) => {
                        // A failed attempt can still leave a partially
                        // created store behind: replace it with the
                        // session set aside above, or just delete it.
                        let cleanup = if data_dir.join(PREVIOUS_SESSION).exists() {
                            recover_previous_session(&data_dir).await
                        } else {
                            remove_path(&data_dir.join("store")).await
                        };
                        if let Err(error) = cleanup {
                            tracing::error!(%error, "could not clean up after a failed login");
                        }
                        Cx::post_action(LoginAction::Failure(client_error_text(&e)));
                    }
                }
            }

            MatrixRequest::RetryRestore => {
                if current_client().is_none() {
                    restore_saved_session().await;
                }
            }

            MatrixRequest::RestoreSession { session } => {
                if current_client().is_some() {
                    continue;
                }
                let data_dir = match private_data_dir() {
                    Ok(dir) => dir,
                    Err(error) => {
                        Cx::post_action(storage_failure(&error));
                        continue;
                    }
                };
                match MatrixClient::restore(&data_dir.join("store"), session).await {
                    Ok(client) => {
                        let (session, _) = install_client(client, &data_dir).await;
                        if let Some(s) = session {
                            Cx::post_action(LoginAction::Success(s));
                        }
                    }
                    Err(e) => {
                        // Same rule as the startup restore above.
                        let mut message = client_error_text(&e);
                        if e.is_auth_rejection()
                            && let Err(error) = clear_session().await
                        {
                            message = format!("{message} {}", leftover_warning(&error));
                        }
                        Cx::post_action(LoginAction::Failure(message));
                    }
                }
            }

            MatrixRequest::StartSync => {
                if let Some(client) = current_client() {
                    client.start_sync().await;
                }
            }
            MatrixRequest::StopSync => {
                if let Some(client) = current_client() {
                    client.stop_sync().await;
                }
            }

            MatrixRequest::FetchAccountDisplayName => {
                if let Some(client) = current_client() {
                    match client.account_display_name().await {
                        Ok(name) => Cx::post_action(AccountAction::DisplayName {
                            epoch: current_session_epoch(),
                            name,
                        }),
                        Err(e) => makepad_widgets::error!("account_display_name failed: {e}"),
                    }
                }
            }

            MatrixRequest::Logout => {
                let warning = log_out().await;
                Cx::post_action(NotLoggedIn);
                // After `NotLoggedIn`, so it lands on the login screen.
                if let Some(warning) = warning {
                    Cx::post_action(LoginAction::Failure(warning));
                }
            }

            // All three below race their stream against `cancel`, and
            // are spawned into the current client's `tasks` `JoinSet`
            // (via `spawn_client_task`) rather than bare `tokio::spawn`,
            // so `shutdown_client` can confirm each one actually
            // finished -- see `ActiveClient`'s doc comment for why a
            // plain `while let Some(..) = updates.next().await` into a
            // detached `tokio::spawn` (this file's first two drafts)
            // would otherwise run forever against an orphaned client, or
            // race a fresh login's subscriptions into the same queues.
            MatrixRequest::SubscribeRooms => {
                let Some(client) = current_client() else {
                    continue;
                };
                let Some(cancel) = current_cancel() else {
                    continue;
                };
                // Sampled before the task starts, while this client is
                // installed: the login these snapshots belong to.
                let epoch = current_session_epoch();
                spawn_client_task(async move {
                    let (initial, updates) = client.subscribe_rooms().await;
                    futures_util::pin_mut!(updates);
                    // Best-effort only -- see `Tagged`. The UI's epoch
                    // check is what actually keeps this snapshot out of
                    // the next account's room list.
                    if cancel.is_cancelled() {
                        return;
                    }
                    // The two numbers that tell apart "sync returned no
                    // rooms" from "rooms arrived but the UI didn't draw
                    // them" — indistinguishable on screen, and the
                    // whole reason the empty room list could not be
                    // diagnosed.
                    tracing::info!(
                        "room subscription: {} room(s) in the initial snapshot",
                        initial.len()
                    );
                    ROOMS_QUEUE.push(Tagged {
                        epoch,
                        value: initial,
                    });
                    SignalToUI::set_ui_signal();
                    loop {
                        let snapshot = tokio::select! {
                            _ = cancel.cancelled() => break,
                            snapshot = updates.next() => snapshot,
                        };
                        let Some(snapshot) = snapshot else { break };
                        tracing::debug!("room subscription update: {} room(s)", snapshot.len());
                        ROOMS_QUEUE.push(Tagged {
                            epoch,
                            value: snapshot,
                        });
                        SignalToUI::set_ui_signal();
                    }
                });
            }
            MatrixRequest::SubscribeDirectRooms => {
                let Some(client) = current_client() else {
                    continue;
                };
                let Some(cancel) = current_cancel() else {
                    continue;
                };
                let epoch = current_session_epoch();
                spawn_client_task(async move {
                    let (initial, updates) = client.subscribe_direct_rooms().await;
                    futures_util::pin_mut!(updates);
                    if cancel.is_cancelled() {
                        return;
                    }
                    DIRECT_ROOMS_QUEUE.push(Tagged {
                        epoch,
                        value: initial,
                    });
                    SignalToUI::set_ui_signal();
                    loop {
                        let snapshot = tokio::select! {
                            _ = cancel.cancelled() => break,
                            snapshot = updates.next() => snapshot,
                        };
                        let Some(snapshot) = snapshot else { break };
                        DIRECT_ROOMS_QUEUE.push(Tagged {
                            epoch,
                            value: snapshot,
                        });
                        SignalToUI::set_ui_signal();
                    }
                });
            }
            MatrixRequest::SubscribeSpaces => {
                let Some(client) = current_client() else {
                    continue;
                };
                let Some(cancel) = current_cancel() else {
                    continue;
                };
                let epoch = current_session_epoch();
                spawn_client_task(async move {
                    let (initial, mut updates) = client.subscribe_top_level_joined_spaces().await;
                    if cancel.is_cancelled() {
                        return;
                    }
                    SPACES_QUEUE.push(Tagged {
                        epoch,
                        value: initial,
                    });
                    SignalToUI::set_ui_signal();
                    loop {
                        let snapshot = tokio::select! {
                            _ = cancel.cancelled() => break,
                            snapshot = updates.next() => snapshot,
                        };
                        let Some(snapshot) = snapshot else { break };
                        SPACES_QUEUE.push(Tagged {
                            epoch,
                            value: snapshot,
                        });
                        SignalToUI::set_ui_signal();
                    }
                });
            }

            MatrixRequest::FetchSpaceRooms { space_id } => {
                let Some(client) = current_client() else {
                    continue;
                };
                let result = client
                    .space_rooms(&space_id)
                    .await
                    .map_err(|e| client_error_text(&e));
                Cx::post_action(SpaceRoomsAction {
                    epoch: current_session_epoch(),
                    space_id,
                    result,
                });
            }

            MatrixRequest::FetchRoomMembers { room_id } => {
                let Some(client) = current_client() else {
                    continue;
                };
                match client.room_members(&room_id).await {
                    Ok(members) => Cx::post_action(RoomMembersAction::Fetched { room_id, members }),
                    Err(e) => Cx::post_action(RoomMembersAction::Failed {
                        room_id,
                        error: client_error_text(&e),
                    }),
                }
            }

            MatrixRequest::OpenRoom { room_id } => {
                // The worker's own number for this open -- see
                // `MatrixRequest::OpenRoom`'s doc comment on why the UI
                // no longer supplies one.
                let generation = ROOM_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
                if let Some(client) = current_client() {
                    open_room(&client, room_id, generation).await;
                }
            }
            MatrixRequest::CloseRoom => {
                ROOM_GENERATION.fetch_add(1, Ordering::SeqCst);
                close_open_room();
            }

            MatrixRequest::SendText {
                room_id,
                body,
                send_id,
            } => {
                let open = OPEN_ROOM
                    .lock()
                    .unwrap()
                    .as_ref()
                    .map(|s| (s.room_id.clone(), s.timeline.clone()));
                // One lock acquisition above; the guard is dropped
                // before the `.await` below.
                let Some(timeline) = open
                    .filter(|(open_id, _)| *open_id == room_id)
                    .map(|(_, timeline)| timeline)
                else {
                    // Never silent. The text stays in the composer (a
                    // failure touches neither it nor the draft map) and
                    // the user is told it did not go out, instead of
                    // the 2026-12-12 audit's "kept but nothing says it
                    // did not go out".
                    tracing::warn!(%room_id, send_id, "send dropped: that room is not open");
                    Cx::post_action(SendTextAction::Failed {
                        room_id,
                        error: tr("error.room_not_open"),
                        send_id,
                    });
                    continue;
                };
                match timeline.send_text(&body).await {
                    Ok(()) => Cx::post_action(SendTextAction::Sent {
                        room_id,
                        body,
                        send_id,
                    }),
                    Err(e) => Cx::post_action(SendTextAction::Failed {
                        room_id,
                        error: client_error_text(&e),
                        send_id,
                    }),
                }
            }
        }
    }
    // A normal worker stop keeps the session. A rotation may already be
    // queued when cancellation wakes the writer.
    if let Some(client) = shutdown_client().await
        && let Some(session) = client.session()
    {
        let saved = match app_data_dir() {
            Ok(dir) => save_session(&dir, &session).await,
            Err(error) => Err(error),
        };
        if let Err(error) = saved {
            tracing::warn!(%error, "could not persist final session");
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod session_tests {
    use super::*;
    use serde_json::json;
    use wiremock::{
        Mock, MockServer, ResponseTemplate,
        matchers::{body_partial_json, header, method, path, path_regex},
    };

    #[tokio::test]
    async fn queued_rotation_follows_initial_save() {
        let dir = tempfile::tempdir().unwrap();
        let initial: Session = serde_json::from_value(json!({
            "homeserver_url": "https://localhost", "device_id": "TEST",
            "user_id": "@test:localhost", "access_token": "old", "refresh_token": "old-refresh"
        }))
        .unwrap();
        let mut rotated = initial.clone();
        rotated.access_token = "new".into();
        rotated.refresh_token = Some("new-refresh".into());
        let (writer, persisted) = start_session_writer(
            dir.path().to_owned(),
            Some(&initial),
            futures_util::stream::iter([rotated]),
            CancellationToken::new(),
        )
        .await;
        assert!(persisted);
        writer.await.unwrap();
        let saved: Session =
            serde_json::from_slice(&std::fs::read(dir.path().join("session.json")).unwrap())
                .unwrap();
        assert_eq!(saved.access_token, "new");
        assert_eq!(saved.refresh_token.as_deref(), Some("new-refresh"));
        assert_eq!(saved.device_id, initial.device_id);
    }

    // ProjectDirs and the worker slot are process-wide. Run the worker in a
    // child with its own XDG directory, including on developer machines.
    #[test]
    fn worker_session_lifecycle() {
        const CHILD: &str = "MATRIX_SESSION_TEST_DIR";
        if let Some(dir) = std::env::var_os(CHILD) {
            assert_eq!(
                app_data_dir().unwrap(),
                Path::new(&dir).join("matrix-client")
            );
            let posted = Arc::new(Mutex::new(Vec::new()));
            let sink = Arc::clone(&posted);
            let mut cx = Cx::new(Box::new(move |_, event| {
                if let makepad_widgets::Event::Actions(actions) = event {
                    for action in actions {
                        let mut sink = sink.lock().unwrap();
                        if let Some(RestoreFailed(error)) = action.downcast_ref() {
                            sink.push(format!("failed: {error}"));
                        } else if action.downcast_ref::<NotLoggedIn>().is_some() {
                            sink.push("not logged in".to_owned());
                        } else if let Some(LoginAction::Success(_)) = action.downcast_ref() {
                            sink.push("success".to_owned());
                        }
                    }
                }
            }));
            tokio_runtime().block_on(async {
                // 500: the SDK retries it without end, like an offline
                // logout; only `LOGOUT_TIMEOUT` gets past it.
                for status in [200, 403, 500] {
                    tokio::time::timeout(Duration::from_secs(30), lifecycle(status))
                        .await
                        .unwrap();
                }
                tokio::time::timeout(
                    Duration::from_secs(30),
                    a_failed_login_keeps_the_saved_session(),
                )
                .await
                .unwrap();
                assert_eq!(mode(&app_data_dir().unwrap()), 0o700);
                tokio::time::timeout(
                    Duration::from_secs(30),
                    an_unsaved_login_keeps_the_earlier_session(),
                )
                .await
                .unwrap();
                tokio::time::timeout(
                    Duration::from_secs(30),
                    an_unreachable_homeserver_can_be_retried(&mut cx, &posted),
                )
                .await
                .unwrap();
                tokio::time::timeout(
                    Duration::from_secs(30),
                    no_login_without_a_private_directory(),
                )
                .await
                .unwrap();
            });
            return;
        }

        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "matrix_worker::session_tests::worker_session_lifecycle",
                "--nocapture",
            ])
            .env(CHILD, dir.path())
            .env("XDG_DATA_HOME", dir.path())
            .status()
            .unwrap();
        assert!(status.success());
    }

    /// The fallback itself. Its caller's `None` arm is unreachable from
    /// here -- see `fallback_data_dir`'s doc comment for why an
    /// environment test cannot force it on Linux, which is also why the
    /// first attempt at this test (a child process with `HOME` and
    /// `XDG_DATA_HOME` removed) failed: `directories` read the passwd
    /// database and returned the real home directory anyway.
    #[test]
    fn the_fallback_data_dir_is_a_writable_temporary_one() {
        let dir = fallback_data_dir().unwrap();
        assert!(dir.starts_with(std::env::temp_dir()));
        assert!(dir.is_absolute());
        // The point of the fallback is that the app starts: the
        // directory has to exist, not merely be nameable -- and nobody
        // else may be able to read it or guess its name.
        assert_eq!(mode(&dir), 0o700);
        assert_ne!(dir, std::env::temp_dir().join("matrix-client"));
        assert_eq!(
            dir,
            fallback_data_dir().unwrap(),
            "one directory per process"
        );
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn a_temporary_dir_that_cannot_be_created_is_an_error() {
        let base = tempfile::tempdir().unwrap();
        assert!(private_temp_dir(&base.path().join("missing")).is_err());
    }

    // `/` stands in for a directory owned by somebody else.
    #[test]
    fn a_foreign_dir_is_refused() {
        use std::os::unix::fs::MetadataExt;
        let own = tempfile::tempdir().unwrap();
        if std::fs::metadata(own.path()).unwrap().uid() == 0 {
            return; // root may change any directory
        }
        assert!(ensure_private_dir(Path::new("/")).is_err());
    }

    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_world_readable_data_dir_is_tightened() {
        use std::os::unix::fs::PermissionsExt;
        let base = tempfile::tempdir().unwrap();
        let fresh = base.path().join("fresh");
        ensure_private_dir(&fresh).unwrap();
        assert_eq!(mode(&fresh), 0o700);

        let old = base.path().join("old");
        std::fs::create_dir(&old).unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
        ensure_private_dir(&old).unwrap();
        assert_eq!(mode(&old), 0o700);
    }

    /// A data directory holding one saved session and its store.
    fn saved_session_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("session.json"), "old").unwrap();
        std::fs::create_dir(dir.path().join("store")).unwrap();
        std::fs::write(dir.path().join("store/keys"), "old keys").unwrap();
        dir
    }

    fn assert_old_session_is_back(dir: &Path) {
        assert_eq!(std::fs::read(dir.join("session.json")).unwrap(), b"old");
        assert_eq!(std::fs::read(dir.join("store/keys")).unwrap(), b"old keys");
        assert!(!dir.join(PREVIOUS_SESSION).exists());
        assert!(!dir.join(PREVIOUS_STORE).exists());
    }

    #[tokio::test]
    async fn a_set_aside_session_comes_back_over_a_half_made_store() {
        let dir = saved_session_dir();
        let dir = dir.path();
        set_aside_session(dir).await.unwrap();
        assert!(!dir.join("session.json").exists());
        assert!(!dir.join("store").exists());

        std::fs::create_dir(dir.join("store")).unwrap();
        std::fs::write(dir.join("store/keys"), "half-made").unwrap();
        recover_previous_session(dir).await.unwrap();
        assert_old_session_is_back(dir);
    }

    // A crash between the two renames, in either direction, leaves the
    // session file set aside and the store in place.
    #[tokio::test]
    async fn an_interrupted_move_keeps_the_store() {
        let dir = saved_session_dir();
        let dir = dir.path();
        std::fs::rename(dir.join("session.json"), dir.join(PREVIOUS_SESSION)).unwrap();
        recover_previous_session(dir).await.unwrap();
        assert_old_session_is_back(dir);
    }

    #[tokio::test]
    async fn a_successful_login_drops_the_set_aside_session() {
        let dir = saved_session_dir();
        let dir = dir.path();
        set_aside_session(dir).await.unwrap();
        std::fs::write(dir.join("session.json"), "new").unwrap();
        // A current session always wins over a leftover.
        recover_previous_session(dir).await.unwrap();
        assert_eq!(std::fs::read(dir.join("session.json")).unwrap(), b"new");

        discard_previous_session(dir).await.unwrap();
        assert!(!dir.join(PREVIOUS_SESSION).exists());
        assert!(!dir.join(PREVIOUS_STORE).exists());
    }

    /// The app is closed while the logout waits for the homeserver.
    #[tokio::test]
    async fn an_interrupted_logout_brings_no_session_back() {
        let dir = saved_session_dir();
        let dir = dir.path();
        set_aside_session(dir).await.unwrap();
        std::fs::write(dir.join("session.json"), "new").unwrap();
        std::fs::create_dir(dir.join("store")).unwrap();
        forget_session(dir).await.unwrap();

        // The next start.
        recover_previous_session(dir).await.unwrap();
        assert!(!dir.join("session.json").exists());
        finish_interrupted_logout(dir).await.unwrap();
        assert_eq!(std::fs::read_dir(dir).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn a_store_with_a_session_file_is_not_an_interrupted_logout() {
        let dir = saved_session_dir();
        finish_interrupted_logout(dir.path()).await.unwrap();
        assert_old_session_is_back(dir.path());
    }

    // A read-only directory: its files can be emptied but not removed.
    #[tokio::test]
    async fn session_data_that_cannot_be_deleted_is_reported() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let base = saved_session_dir();
        let dir = base.path();
        if std::fs::metadata(dir).unwrap().uid() == 0 {
            return; // root ignores the mode
        }
        std::fs::write(dir.join(PREVIOUS_SESSION), "earlier").unwrap();
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let cleared = clear_session_in(dir).await;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();

        let error = cleared.unwrap_err().to_string();
        assert!(error.contains("store"), "{error}");
        assert_eq!(std::fs::read(dir.join("session.json")).unwrap(), b"");
        assert_eq!(std::fs::read(dir.join(PREVIOUS_SESSION)).unwrap(), b"");
        // The next start tries again.
        finish_interrupted_logout(dir).await.unwrap();
        assert_eq!(std::fs::read_dir(dir).unwrap().count(), 0);
    }

    #[test]
    fn a_logout_reports_what_did_not_happen() {
        let failed = || Err(std::io::Error::other("/data/store: denied"));
        assert_eq!(logout_warning(true, &Ok(())), None);
        let server = logout_warning(false, &Ok(())).unwrap();
        assert!(server.contains("may still be active") && !server.contains("this device. "));
        let local = logout_warning(true, &failed()).unwrap();
        assert!(local.contains("/data/store") && !local.contains("homeserver"));
        let both = logout_warning(false, &failed()).unwrap();
        assert!(both.contains("may still be active") && both.contains("/data/store"));
    }

    /// The whole path through the worker: the restore fails without the
    /// server rejecting the token, then the user mistypes the password.
    async fn a_failed_login_keeps_the_saved_session() {
        let server = MockServer::start().await;
        Mock::given(path("/_matrix/client/versions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"versions":["v1.11"]})))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r"/login$"))
            .respond_with(
                ResponseTemplate::new(403)
                    .set_body_json(json!({"errcode":"M_FORBIDDEN","error":"wrong password"})),
            )
            .expect(1)
            .mount(&server)
            .await;

        // Refused locally (plain HTTP), so no network is involved.
        let saved = serde_json::to_vec(&json!({
            "homeserver_url": "http://matrix.invalid", "device_id": "OLD",
            "user_id": "@test:matrix.invalid", "access_token": "old", "refresh_token": null
        }))
        .unwrap();
        let dir = private_data_dir().unwrap();
        let keys = dir.join("store/keys");
        std::fs::create_dir(dir.join("store")).unwrap();
        std::fs::write(dir.join("session.json"), &saved).unwrap();
        std::fs::write(&keys, "old keys").unwrap();

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = tokio::spawn(matrix_worker_task(rx));
        tx.send(MatrixRequest::Login {
            homeserver_url: server.uri(),
            username: "test".into(),
            password: "mistyped".into(),
        })
        .unwrap();
        drop(tx);
        worker.await.unwrap();

        server.verify().await;
        assert_eq!(std::fs::read(dir.join("session.json")).unwrap(), saved);
        assert_eq!(std::fs::read(&keys).unwrap(), b"old keys");

        clear_session().await.unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }

    /// The login succeeds but its session cannot be written: the earlier
    /// one has to survive and come back.
    async fn an_unsaved_login_keeps_the_earlier_session() {
        let dir = private_data_dir().unwrap();
        std::fs::create_dir(dir.join("store")).unwrap();
        std::fs::write(dir.join("session.json"), "old").unwrap();
        std::fs::write(dir.join("store/keys"), "old keys").unwrap();

        let server = MockServer::start().await;
        Mock::given(path("/_matrix/client/versions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"versions":["v1.11"]})))
            .mount(&server)
            .await;
        // A non-empty directory in the file's place, appearing only after
        // the old session was set aside, makes every save fail.
        let blocker = dir.join("session.json");
        let blocked = blocker.clone();
        Mock::given(method("POST"))
            .and(path_regex(r"/login$"))
            .respond_with(move |_: &wiremock::Request| {
                std::fs::create_dir_all(blocked.join("x")).unwrap();
                ResponseTemplate::new(200).set_body_json(json!({
                    "user_id": "@test:localhost", "device_id": "NEW", "access_token": "new"
                }))
            })
            .expect(1)
            .mount(&server)
            .await;

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = tokio::spawn(matrix_worker_task(rx));
        tx.send(MatrixRequest::Login {
            homeserver_url: server.uri(),
            username: "test".into(),
            password: "test".into(),
        })
        .unwrap();
        drop(tx);
        worker.await.unwrap();
        server.verify().await;

        assert!(dir.join(PREVIOUS_SESSION).exists());
        std::fs::remove_dir_all(&blocker).unwrap();
        recover_previous_session(&dir).await.unwrap();
        assert_old_session_is_back(&dir);
        clear_session().await.unwrap();
    }

    async fn an_unreachable_homeserver_can_be_retried(cx: &mut Cx, posted: &Mutex<Vec<String>>) {
        let mut take = || {
            cx.handle_action_receiver();
            std::mem::take(&mut *posted.lock().unwrap())
        };
        take();

        // A port with nothing listening on it until the "server comes back".
        let address = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let saved = serde_json::to_vec(&json!({
            "homeserver_url": format!("http://{address}"), "device_id": "TEST",
            "user_id": "@test:localhost", "access_token": "access", "refresh_token": null
        }))
        .unwrap();
        let dir = private_data_dir().unwrap();
        std::fs::write(dir.join("session.json"), &saved).unwrap();

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = tokio::spawn(matrix_worker_task(rx));
        drop(tx);
        worker.await.unwrap();
        let actions = take();
        assert!(
            matches!(&actions[..], [only] if only.starts_with("failed: ")),
            "{actions:?}"
        );
        assert!(current_client().is_none());
        assert_eq!(std::fs::read(dir.join("session.json")).unwrap(), saved);
        assert!(dir.join("store").exists());

        let server = MockServer::builder()
            .listener(std::net::TcpListener::bind(address).unwrap())
            .start()
            .await;
        Mock::given(path("/_matrix/client/versions"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"versions":["v1.11"]})))
            .mount(&server)
            .await;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        // The startup attempt succeeds here, so fail it first to make the
        // request itself do the restoring.
        std::fs::rename(dir.join("session.json"), dir.join("aside")).unwrap();
        std::fs::rename(dir.join("store"), dir.join("aside-store")).unwrap();
        let worker = tokio::spawn(matrix_worker_task(rx));
        while take() != ["not logged in"] {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        std::fs::rename(dir.join("aside-store"), dir.join("store")).unwrap();
        std::fs::rename(dir.join("aside"), dir.join("session.json")).unwrap();
        tx.send(MatrixRequest::RetryRestore).unwrap();
        drop(tx);
        worker.await.unwrap();
        assert_eq!(take(), ["success"]);

        // A restore makes no authenticated request, so a mock server cannot
        // provoke a rejection: hand the verdict in directly.
        report_restore_error(true, &"M_UNKNOWN_TOKEN").await;
        assert_eq!(take(), ["not logged in"]);
        assert!(!dir.join("session.json").exists());
        assert!(!dir.join("store").exists());
        clear_session().await.unwrap();
    }

    /// Leaves a file where the data directory belongs, so it runs last.
    async fn no_login_without_a_private_directory() {
        let dir = app_data_dir().unwrap();
        std::fs::remove_dir(&dir).unwrap();
        std::fs::write(&dir, "").unwrap();
        let server = MockServer::start().await;

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let worker = tokio::spawn(matrix_worker_task(rx));
        tx.send(MatrixRequest::Login {
            homeserver_url: server.uri(),
            username: "test".into(),
            password: "secret".into(),
        })
        .unwrap();
        drop(tx);
        worker.await.unwrap();

        assert!(server.received_requests().await.unwrap().is_empty());
        assert!(current_client().is_none());
    }

    #[tokio::test]
    async fn a_retried_login_first_finishes_a_broken_recovery() {
        let dir = saved_session_dir();
        let dir = dir.path();
        std::fs::rename(dir.join("session.json"), dir.join(PREVIOUS_SESSION)).unwrap();
        set_aside_session(dir).await.unwrap();
        recover_previous_session(dir).await.unwrap();
        assert_old_session_is_back(dir);
    }

    async fn lifecycle(logout_status: u16) {
        let server = MockServer::start().await;
        Mock::given(path("/_matrix/client/versions"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"versions":["v1.11","v1.16"]})),
            )
            .mount(&server)
            .await;
        let login = json!({
            "user_id": "@test:localhost",
            "device_id": "TEST",
            "access_token": "access1",
            "refresh_token": "refresh1"
        });
        Mock::given(method("POST"))
            .and(path_regex(r"/login$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(login))
            .expect(1)
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path_regex(r"/logout$"))
            .and(header("authorization", "Bearer access3"))
            .respond_with(ResponseTemplate::new(logout_status).set_body_json(
                if logout_status == 200 {
                    json!({})
                } else {
                    json!({"errcode":"M_FORBIDDEN","error":"refused"})
                },
            ))
            .expect(1..)
            .mount(&server)
            .await;
        let dir = app_data_dir().unwrap();
        for n in 1..=2 {
            Mock::given(method("GET"))
                .and(path_regex(r"/profile/"))
                .and(header(
                    "authorization",
                    format!("Bearer access{n}").as_str(),
                ))
                .respond_with(
                    ResponseTemplate::new(401)
                        .set_body_json(json!({"errcode":"M_UNKNOWN_TOKEN","error":"expired"})),
                )
                .up_to_n_times(1)
                .mount(&server)
                .await;
            let next_access = format!("access{}", n + 1);
            let tokens = json!({
                "access_token": next_access,
                "refresh_token": format!("refresh{}", n + 1)
            });
            Mock::given(method("POST"))
                .and(path_regex(r"/refresh$"))
                .and(body_partial_json(
                    json!({"refresh_token": format!("refresh{n}")}),
                ))
                .respond_with(ResponseTemplate::new(200).set_body_json(tokens))
                .expect(1)
                .mount(&server)
                .await;
            let _retry = Mock::given(method("GET"))
                .and(path_regex(r"/profile/"))
                .and(header(
                    "authorization",
                    format!("Bearer {next_access}").as_str(),
                ))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!({"displayname": "Test"})),
                )
                .expect(1)
                .mount_as_scoped(&server)
                .await;
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            let worker = tokio::spawn(matrix_worker_task(rx));
            if n == 1 {
                tx.send(MatrixRequest::Login {
                    homeserver_url: server.uri(),
                    username: "test".into(),
                    password: "test".into(),
                })
                .unwrap();
            }
            tx.send(MatrixRequest::FetchAccountDisplayName).unwrap();
            loop {
                if let Some(saved) = load_session(&dir).await
                    && saved.access_token == format!("access{}", n + 1)
                {
                    assert_eq!(saved.refresh_token, Some(format!("refresh{}", n + 1)));
                    assert_eq!(saved.device_id.as_str(), "TEST");
                    assert_eq!(saved.user_id.as_str(), "@test:localhost");
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            if n == 2 {
                // As left by a login over a kept session that could not
                // be saved: logging out must not bring that one back.
                std::fs::write(dir.join(PREVIOUS_SESSION), "earlier").unwrap();
                std::fs::create_dir(dir.join(PREVIOUS_STORE)).unwrap();
                if logout_status == 500 {
                    tx.send(MatrixRequest::Logout).unwrap();
                } else {
                    // Directly, to see what the user is told.
                    assert_eq!(log_out().await.is_none(), logout_status == 200);
                }
            }
            drop(tx);
            worker.await.unwrap();
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        assert!(current_client().is_none());
        server.verify().await;
    }
}
