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

pub use matrix_client::{
    BackPaginationStatus, MatrixClient, RoomMemberSummary, RoomSummary, RoomTimeline, Session,
    SpaceSummary, TimelineMessage,
};

/// Replaces Dart's `sqliteStorePath()` (`session_store.dart`) -- the
/// directory handed to `MatrixClient::login`/`restore` as `store_path`.
/// `path_provider`'s `getApplicationSupportDirectory()` has no Rust
/// equivalent in this crate list yet; `directories::ProjectDirs` is the
/// same idea (an OS-appropriate app-data directory), not yet wired to
/// anything Robius-specific the way Robrix's own `app_data_dir()`
/// (`lib.rs`, via `robius_directories`) is -- fine for this sketch,
/// worth revisiting once Robius's own platform abstractions are pulled
/// in for other reasons (window chrome, etc.).
fn app_data_dir() -> std::path::PathBuf {
    directories::ProjectDirs::from("", "", "matrix-client")
        .expect("no home directory found for this OS user")
        .data_dir()
        .to_owned()
}

pub fn sqlite_store_path() -> String {
    let dir = app_data_dir().join("store");
    std::fs::create_dir_all(&dir).ok();
    dir.to_string_lossy().into_owned()
}

fn session_file_path() -> std::path::PathBuf {
    app_data_dir().join("session.json")
}

/// Replaces Dart's `saveSession()`. Overwrites any previously-saved
/// session, same as the original.
async fn save_session(session: &Session) -> std::io::Result<()> {
    let path = session_file_path();
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let json = serde_json::to_vec(session).expect("Session always serializes");
    tokio::fs::write(path, json).await
}

/// Replaces Dart's `loadSession()`. `None` for "no saved session" and
/// for "saved session exists but didn't parse" alike -- a corrupt file
/// shouldn't block startup, same as the original's reasoning.
async fn load_session() -> Option<Session> {
    let bytes = tokio::fs::read(session_file_path()).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Replaces Dart's `clearSession()`: deletes the saved session file and
/// wipes the `matrix-sdk-sqlite` store directory. Both `sqlite_store_path`
/// and `session_file_path` are fixed paths regardless of which account
/// logs in next, so leaving the store behind poisons every later login
/// attempt (same account *or* a different one) with matrix-sdk's "account
/// in the store doesn't match the account in the constructor" guard --
/// see `session_store.dart`'s doc comment on `clearSession` for the full
/// story, including the real Windows repro that motivated it.
async fn clear_session() {
    let _ = tokio::fs::remove_file(session_file_path()).await;
    let store = sqlite_store_path();
    // Same Windows-only race `clearSession()` retries around: a
    // just-dropped `MatrixClient`'s background tasks (e.g.
    // `matrix-sdk-ui`'s `SpaceService`) can still hold a SQLite file
    // handle open for a brief window after the `Arc<MatrixClient>` in
    // `CLIENT` reaches a refcount of zero -- a delete attempted in that
    // window can leave a *partially* deleted, corrupted store that then
    // hangs on the next open attempt. Retrying with backoff rides out the
    // transient lock instead of corrupting the store.
    for attempt in 0..5u32 {
        match tokio::fs::remove_dir_all(&store).await {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) if attempt < 4 => {
                tokio::time::sleep(std::time::Duration::from_millis(200 * (attempt as u64 + 1)))
                    .await;
            }
            Err(_) => return,
        }
    }
}

/// Posted when startup finds no saved session, or a saved session the
/// homeserver actually rejected (expired/revoked token, deleted device).
/// Deliberately carries no error message: both cases mean the login
/// screen is the right place to land, and a stale session on disk is an
/// expected, unremarkable thing to find on startup. A restore that
/// failed for some other reason -- most often the homeserver being
/// unreachable -- is *not* this: the session is kept, and the reason is
/// reported loudly via `LoginAction::Failure` instead.
#[derive(Clone, Debug)]
pub struct NotLoggedIn;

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

/// Installs a freshly logged-in/restored client, replacing whatever was
/// there before. In practice never anything: every call site here only
/// runs after `shutdown_client` has fully drained the previous one (at
/// `Logout`) or at startup with nothing installed yet -- the single
/// `matrix_worker_task` loop processing one request at a time is what
/// guarantees that (a `Login` submitted during `Logout`'s drain just
/// waits in the channel). The defensive `take`+cancel below only matters
/// if that invariant is ever violated; it does NOT wait for the old
/// `tasks` to finish the way `shutdown_client` does -- `JoinSet::drop`
/// aborts whatever's left, which is a safety net for a bug, not the
/// intended path.
fn install_client(client: MatrixClient) -> Arc<MatrixClient> {
    let client = Arc::new(client);
    let mut guard = CLIENT.lock().unwrap();
    if let Some(old) = guard.take() {
        old.cancel.cancel();
    }
    *guard = Some(ActiveClient {
        client: Arc::clone(&client),
        cancel: CancellationToken::new(),
        tasks: JoinSet::new(),
    });
    client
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
/// Only once all three are done does `active` (and the `Arc<MatrixClient>`
/// clone it held) actually drop -- running `MatrixClient`'s `Drop` and
/// closing its SQLite handles, same as Dart's explicit `client.dispose()`
/// -- unless some *other* clone (a request already mid-flight when
/// `Logout` arrived) is still alive, in which case that one drops last.
async fn shutdown_client() {
    let Some(mut active) = CLIENT.lock().unwrap().take() else {
        return;
    };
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
        store_path: String,
    },
    RestoreSession {
        store_path: String,
        session: Session,
    },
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
        body: String,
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
    DisplayName(Option<String>),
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
pub enum SendTextAction {
    Sent,
    Failed(String),
}

/// One-shot result of `FetchSpaceRooms`, posted as an action and
/// applied into the Spaces tab's state by `HomeScreen`
/// (`set_space_rooms`). The room/DM/space *snapshot* lists arrive as
/// drained queues instead, because those are subscriptions rather
/// than request/response pairs.
#[derive(Clone, Debug)]
pub struct SpaceRoomsAction(pub Result<Vec<RoomSummary>, String>);

/// High-frequency snapshots: pushed from the worker with no cap, drained
/// on the UI thread every signal. Same choice Robrix made for its room
/// list (`PENDING_ROOM_UPDATES`): an unbounded `SegQueue` plus waking the
/// UI is simpler than a `watch` channel here because these are already
/// full snapshots, not deltas -- a widget that's behind by two pushes
/// just wants the newest one, which is exactly what draining to
/// exhaustion and keeping the last gives it.
static ROOMS_QUEUE: SegQueue<Vec<RoomSummary>> = SegQueue::new();
static DIRECT_ROOMS_QUEUE: SegQueue<Vec<RoomSummary>> = SegQueue::new();
static SPACES_QUEUE: SegQueue<Vec<SpaceSummary>> = SegQueue::new();
/// Tagged with the generation they were produced for (see
/// `MatrixRequest::OpenRoom`'s doc comment) so the UI's own monotonic
/// "last-seen" comparison is the thing that decides staleness -- not
/// delivery order relative to `RoomOpenAction`. The worker-side
/// `is_current` check in `open_room` still applies too (belt-and-
/// suspenders, as its own comment says): this tag is what lets the UI
/// reach the same conclusion independently, without trusting that these
/// queues and `Cx::post_action` happen to arrive in the order they were
/// produced.
static TIMELINE_MESSAGES_QUEUE: SegQueue<(u64, Vec<TimelineMessage>)> = SegQueue::new();
static BACK_PAGINATION_QUEUE: SegQueue<(u64, BackPaginationStatus)> = SegQueue::new();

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

pub fn drain_rooms() -> Option<Vec<RoomSummary>> {
    drain_latest(&ROOMS_QUEUE)
}
pub fn drain_direct_rooms() -> Option<Vec<RoomSummary>> {
    drain_latest(&DIRECT_ROOMS_QUEUE)
}
pub fn drain_spaces() -> Option<Vec<SpaceSummary>> {
    drain_latest(&SPACES_QUEUE)
}
pub fn drain_timeline_messages() -> Option<(u64, Vec<TimelineMessage>)> {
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
                error: e.to_string(),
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
        tokio::spawn(async move {
            let (initial, updates) = timeline.subscribe_messages().await;
            futures_util::pin_mut!(updates);
            if is_current(generation) {
                TIMELINE_MESSAGES_QUEUE.push((generation, initial));
                SignalToUI::set_ui_signal();
            }
            while let Some(snapshot) = updates.next().await {
                if !is_current(generation) {
                    return;
                }
                TIMELINE_MESSAGES_QUEUE.push((generation, snapshot));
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

async fn matrix_worker_task(mut requests: UnboundedReceiver<MatrixRequest>) {
    // Replaces Dart's `_tryRestore()` (`main.dart`): attempt a saved
    // session before processing any request, exactly once, at startup.
    // Deliberately posts the quiet `NotLoggedIn` action (not
    // `LoginAction::Failure`) on a missing or unusable session -- see
    // that type's doc comment for why.
    match load_session().await {
        Some(session) => {
            match MatrixClient::restore(Path::new(&sqlite_store_path()), session).await {
                Ok(client) => {
                    let restored_session = client.session();
                    install_client(client);
                    match restored_session {
                        Some(s) => Cx::post_action(LoginAction::Success(s)),
                        None => Cx::post_action(NotLoggedIn),
                    }
                }
                Err(e) => {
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
                    if e.is_auth_rejection() {
                        tracing::warn!("the homeserver rejected the saved session, clearing it: {e}");
                        clear_session().await;
                        Cx::post_action(NotLoggedIn);
                    } else {
                        tracing::warn!("restoring the saved session failed, keeping it: {e}");
                        Cx::post_action(LoginAction::Failure(format!(
                            "Could not reach the homeserver to restore the saved session. \
                             The saved session was kept and will be retried on the next \
                             launch. ({e})"
                        )));
                    }
                }
            }
        }
        None => Cx::post_action(NotLoggedIn),
    }

    while let Some(request) = requests.recv().await {
        match request {
            MatrixRequest::Login {
                homeserver_url,
                username,
                password,
                store_path,
            } => {
                // A password login always mints a *new* device, so any
                // store left on disk belongs to a different device and
                // will fail matrix-sdk's "account in the store doesn't
                // match the account in the constructor" guard (observed
                // on Windows 2026-12-11: expected `mEgiBJ4E2a`, got
                // `9uItqAkPgZ`). Clear it up front rather than waiting
                // for that failure. Safe to do: reaching `Login` means no
                // session was restored, so whatever is on disk is not
                // something the app could otherwise be using. This gap
                // became reachable when the restore path was narrowed on
                // 2026-12-10 to keep a session through transient
                // failures (`ClientError::is_auth_rejection`): the stale
                // store now survives that failed restore too, and the
                // next login walks into the guard. See `clear_session`'s
                // doc comment for the history of this exact error.
                clear_session().await;
                match MatrixClient::login(
                    &homeserver_url,
                    &username,
                    &password,
                    Path::new(&store_path),
                )
                .await
                {
                    Ok(client) => {
                        let session = client.session();
                        install_client(client);
                        // Mirrors `login_screen.dart`'s `_login()` saving
                        // on success -- a failure to write the file is
                        // not fatal to the login itself, just means next
                        // launch asks again; logged rather than silently
                        // swallowed.
                        if let Some(s) = &session
                            && let Err(e) = save_session(s).await
                        {
                            makepad_widgets::error!("save_session failed: {e}");
                        }
                        Cx::post_action(match session {
                            Some(s) => LoginAction::Success(s),
                            None => LoginAction::Failure("logged in but no session?".into()),
                        });
                    }
                    Err(e) => {
                        // A failed attempt can still leave a partially
                        // created store behind, so wipe it here as well
                        // as up front -- the pre-login clear above means
                        // this is no longer the only guard, just cleanup
                        // for this specific failure.
                        clear_session().await;
                        Cx::post_action(LoginAction::Failure(e.to_string()));
                    }
                }
            }

            MatrixRequest::RestoreSession {
                store_path,
                session,
            } => match MatrixClient::restore(Path::new(&store_path), session).await {
                Ok(client) => {
                    let session = client.session();
                    install_client(client);
                    if let Some(s) = session {
                        Cx::post_action(LoginAction::Success(s));
                    }
                }
                Err(e) => {
                    clear_session().await;
                    Cx::post_action(LoginAction::Failure(e.to_string()));
                }
            },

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
                        Ok(name) => Cx::post_action(AccountAction::DisplayName(name)),
                        Err(e) => makepad_widgets::error!("account_display_name failed: {e}"),
                    }
                }
            }

            MatrixRequest::Logout => {
                if let Some(client) = current_client() {
                    client.stop_sync().await;
                }
                // Mirrors the room-switch race's own fix (see
                // `open_room`'s doc comments): invalidate whatever room
                // is open so its subscriber tasks stop touching the
                // queues below a screen that's about to disappear.
                ROOM_GENERATION.fetch_add(1, Ordering::SeqCst);
                close_open_room();
                // Cancels the three client-level subscriptions below
                // (see `ActiveClient`'s doc comment) and drops the slot.
                // Dropping the last `Arc<MatrixClient>` clone -- not
                // necessarily this call, if a request is mid-flight --
                // is what actually runs `MatrixClient`'s `Drop` and
                // closes its SQLite handles, same as Dart's explicit
                // `client.dispose()`.
                // Does not return until every client-level subscription
                // below is confirmed finished (see `shutdown_client`'s
                // own doc comment) -- the request after this one in the
                // channel (a fresh `Login`, say) only starts once this
                // `.await` resolves, which is what makes "no second set
                // of subscriptions starts before the first fully stops"
                // true by construction, not by a separate guard.
                shutdown_client().await;
                clear_session().await;
                Cx::post_action(NotLoggedIn);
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
                spawn_client_task(async move {
                    let (initial, updates) = client.subscribe_rooms().await;
                    futures_util::pin_mut!(updates);
                    // The two numbers that tell apart "sync returned no
                    // rooms" from "rooms arrived but the UI didn't draw
                    // them" — indistinguishable on screen, and the
                    // whole reason the empty room list could not be
                    // diagnosed.
                    tracing::info!(
                        "room subscription: {} room(s) in the initial snapshot",
                        initial.len()
                    );
                    ROOMS_QUEUE.push(initial);
                    SignalToUI::set_ui_signal();
                    loop {
                        let snapshot = tokio::select! {
                            _ = cancel.cancelled() => break,
                            snapshot = updates.next() => snapshot,
                        };
                        let Some(snapshot) = snapshot else { break };
                        tracing::debug!("room subscription update: {} room(s)", snapshot.len());
                        ROOMS_QUEUE.push(snapshot);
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
                spawn_client_task(async move {
                    let (initial, updates) = client.subscribe_direct_rooms().await;
                    futures_util::pin_mut!(updates);
                    DIRECT_ROOMS_QUEUE.push(initial);
                    SignalToUI::set_ui_signal();
                    loop {
                        let snapshot = tokio::select! {
                            _ = cancel.cancelled() => break,
                            snapshot = updates.next() => snapshot,
                        };
                        let Some(snapshot) = snapshot else { break };
                        DIRECT_ROOMS_QUEUE.push(snapshot);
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
                spawn_client_task(async move {
                    let (initial, mut updates) = client.subscribe_top_level_joined_spaces().await;
                    SPACES_QUEUE.push(initial);
                    SignalToUI::set_ui_signal();
                    loop {
                        let snapshot = tokio::select! {
                            _ = cancel.cancelled() => break,
                            snapshot = updates.next() => snapshot,
                        };
                        let Some(snapshot) = snapshot else { break };
                        SPACES_QUEUE.push(snapshot);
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
                    .map_err(|e| e.to_string());
                Cx::post_action(SpaceRoomsAction(result));
            }

            MatrixRequest::FetchRoomMembers { room_id } => {
                let Some(client) = current_client() else {
                    continue;
                };
                match client.room_members(&room_id).await {
                    Ok(members) => Cx::post_action(RoomMembersAction::Fetched { room_id, members }),
                    Err(e) => Cx::post_action(RoomMembersAction::Failed {
                        room_id,
                        error: e.to_string(),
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

            MatrixRequest::SendText { body } => {
                let timeline = OPEN_ROOM
                    .lock()
                    .unwrap()
                    .as_ref()
                    .map(|s| s.timeline.clone());
                let Some(timeline) = timeline else { continue };
                match timeline.send_text(&body).await {
                    Ok(()) => Cx::post_action(SendTextAction::Sent),
                    Err(e) => Cx::post_action(SendTextAction::Failed(e.to_string())),
                }
            }
        }
    }
}
