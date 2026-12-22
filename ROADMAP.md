# Roadmap

*[Читать на русском](ROADMAP.ru.md)*

Scope for this repository is **desktop only: Windows + Linux**, no
Android/iOS/macOS. A phone client is planned as a **separate repository
with its own roadmap**, not a milestone in this one.

## Rules

- Each milestone lists concrete tasks with acceptance criteria. Don't
  start the next milestone's tasks until the current one's criteria are
  actually met. Exception: **spikes** (time-boxed experiments, e.g. the
  call architecture) and CI work may run in parallel; a spike's result
  is not a milestone task until its acceptance is met.
- Each milestone carries an area tag: `base`, `security`, `chat`,
  `spaces`, `media`, `calls`, `quality`.
- A task is `[x]` only when its acceptance criterion was checked
  against a real homeserver (and, where stated, a second client such
  as Element), not just unit-tested.
- Anything discovered mid-milestone that doesn't fit goes to
  **Backlog** at the bottom, not into the current milestone.

## Why this order

1. **Encryption comes before chat features.** Most DMs and private
   rooms are end-to-end encrypted by default, so replies/reactions/
   media can't be properly tested without working E2EE first.
2. **Accounts/onboarding right after.** Registration, invites and
   joining rooms are needed before anyone but the author can use the
   app.
3. **Chat → awareness → room management → media → calls.** Each step
   builds on the previous one; calls are last because they're the
   riskiest and least standardized part.
4. **CI for the app itself is early**, not at the end: it's cheap and
   catches regressions in every later milestone.

## Current state — backend verified 2026-11-09 (+ fixes through
2026-11-12); UI section rewritten 2026-12-09 for the Makepad port

**Backend** (`crates/matrix-client`, `matrix-sdk`/`matrix-sdk-ui` 0.20.1):
- Login (username/password, bare server name or full URL) and session
  restore (the session file is persisted by the UI crate).
- Sync via `SyncService`.
- Joined rooms and top-level spaces: snapshot + live updates. A
  space's child rooms: snapshot only.
- Per-room timeline: snapshot + live updates, background history
  backfill, plain-text send.
- Not built: E2EE verification, registration, replies, reactions,
  edits, search, read receipts, typing, media (only cache retention
  policy exists), notifications, voice/video.

**UI** (`crates/matrix-ui`, Makepad): **the 0.1.0 feature gap is
closed.** The app shell with its login/home switch, the login screen,
the three-pane layout and the dark theme's tokens all render against
live data, and both lists are real `PortalList`s. The four features
that were missing after the port — space navigation, the Direct
Messages tab, the member drawer, the settings panel, all of which *did*
work in the deleted Flutter UI — were written on 2026-12-09 and
verified the same day by the owner's click-through against
`voidfun.net`.

Each was UI-only: the worker half of every one of them was already
written and compiling (`FetchSpaceRooms`, `FetchRoomMembers`,
`FetchAccountDisplayName`, `SubscribeDirectRooms`), carrying an
`#[allow(dead_code)]` for want of a widget to call it. All four allows
are now gone, and `app_shell.rs` no longer discards any snapshot into
`let _`. No tab is a placeholder any more, so the `RailTabPending`
template was deleted rather than kept.

What remains for 0.1.0 is not UI work: scrolling a room past 64
messages (no room with that many exists yet), anything on Windows, and
one green CI run.

**Platforms:** Linux — runs. Verified 2026-12-09 under niri/Wayland
(XWayland): window opens, login, sync, real rooms in the list. Windows —
never built or run since the port; CI now has a `makepad-windows-build`
job producing an `.exe` artifact, but nothing has launched it yet.

**Testing/CI:** 21 Rust tests, all passing — 15 across `matrix-core`/
`matrix-client`/`matrix-storage` (including the 2026-12-09 room-name
regression test) and 6 in `matrix-ui`. CI runs
`fmt`/`check`/`clippy`/`test`/`cargo-deny`/`cargo-audit` on Ubuntu +
Windows, plus a Windows release build. Unlike the retired `flutter/rust`
bridge crate, `crates/matrix-ui` is a real workspace member, so all of
that covers it without a separate job.

Two CI facts worth keeping (both fixed 2026-12-09): the Ubuntu runner
needs Makepad's link-time deps (`libx11-dev libxcursor-dev
libgl1-mesa-dev libasound2-dev libpulse-dev`) or `cargo test --workspace`
fails at *link* time while `check`/`clippy` pass, since neither links;
and the `dtolnay/rust-toolchain@<version>` pins read 1.95.0 against a
`rust-toolchain.toml` floor of 1.96.0 — the `@ref` wins, so CI was
building below the declared MSRV.

**Build tag:** `0.1.0-alpha` — tagged against the Flutter UI. The
Makepad UI has not reached that bar again.

## 2026-12-09 — UI framework changed to Makepad

Decided by the owner 2026-12-03, acted on 2026-12-09: **Flutter and Dart
are dropped entirely** and the UI is rewritten in
[Makepad](https://makepad.dev) — pure Rust, GPU-rendered via wgpu, the
toolkit `git/robrix` is built on. Reason given: Dart itself, plus
Makepad covering every platform this project needs from one Rust
codebase.

What it costs, and what it doesn't:

- **`crates/matrix-client` is unaffected** and keeps its tests. It was
  deliberately framework-agnostic from the start, and that now pays off
  directly: the entire backend survives the change untouched.
- **The `flutter_rust_bridge` layer disappears rather than changes.**
  `crates/matrix-ui` depends on `matrix-client` directly. The bridge's
  mirror structs were exact duplicates of `matrix-client`'s own types,
  so deleting them loses nothing. There is now no FFI boundary anywhere
  in the project — `docs/SECURITY.md`'s "we own and must audit the
  bridge ourselves" section needs rewriting, in the project's favour.
- **Makepad comes from crates.io (`makepad-widgets 1.0.0`), not the git
  fork `git/robrix` uses.** `deny.toml` sets `sources.allow-git = []`
  workspace-wide; a git dependency here would need its own written
  exception, and the released crate is enough for this UI.
- **Five 0.1.0 items that were checked off are unchecked below.** They
  were genuinely done — on Dart, in code being deleted. By this file's
  own rules an item is `[x]` only against a verified criterion, so
  carrying them over to an unwritten Makepad UI would make this document
  lie. The Dart implementations remain the specification for the
  rewrite.
- **The race-condition work must survive the port, and does.**
  `reports/2026-11-15-active-room-controller.md`'s generation ticket,
  stop-before-cancel ordering and bounded backfill moved into the worker
  task — which is the better home for them, since that race happens
  entirely between the worker's own `.await`s. Read that report before
  touching `matrix_worker.rs`.
- ~~**One fixed bug is now unfixed again.**~~ **Carried over after all,
  corrected 2026-12-09.** Logout → login failed on Windows because a
  just-dropped client still held SQLite handles; the Dart fix was
  retry-with-backoff in `clearSession()`. That logic *was* ported — see
  `clear_session()` in `matrix_worker.rs` (5 attempts, 200ms × n
  backoff, `NotFound` treated as success), with the Windows repro
  written up in its comment. What's still missing is only the
  verification: nobody has run the logout → login cycle on Windows
  since the port.

### Fixed issues (history)

- Bare domain in the homeserver field now works
  (`server_name_or_homeserver_url`, `.well-known` discovery) — 2026-11-12.
- History backfill moved to a cancellable background task instead of
  blocking room-open — 2026-11-12.
- Room switching hang: the 2026-11-11 fix (disposing the old
  `RoomTimeline` in `_stopCurrentTimeline()`) was reverted 2026-11-12/13
  — disposing a timeline whose live stream hadn't yet noticed
  cancellation caused the same hang. The open/switch logic was later
  extracted into `ActiveRoomController` (2026-11-15). The actual cause —
  `_detach()` awaited the Dart-side stream cancellation *before* calling
  `stopTimeline`, the only thing that can end those streams — was found
  and fixed 2026-11-17 (call `stopTimeline` first). **Not yet confirmed
  against a live click-through.**
- Full history backfill via `paginate_backwards` (up to 10 × 50 events,
  stops at room start) — 2026-11-11.
- MSC3417 call rooms were hidden from a space's room list; filter
  narrowed to exclude only `RoomType::Space` — 2026-11-11.

---

## 0.0.1-alpha — done

- [x] Log in to a Matrix homeserver (username/password).
- [x] Start sync, confirm it runs against a real server.
- [x] Send a plain-text message and read it back.

## 0.1.0-alpha — UI shell (restarted on Makepad) `base`

**Goal:** a real, fully custom-styled desktop interface wired to live
data.

Everything below was built and verified on the Flutter UI and then
unchecked on 2026-12-09, when that UI was dropped (see the entry
above). The Dart code is the specification: each item is "the same
behaviour, in `crates/matrix-ui`".

**What is actually left, as of 2026-12-09** — the ten open items are
not ten pieces of work:

1. **Four UI features to write:** space navigation, the member drawer,
   the settings panel, the DM tab. The only code remaining in this
   milestone.
2. **One Linux click-through** closes four items at once (open a room,
   timeline, send, scroll past 64, clean-store room names, logout →
   login). All of that code is written and unexercised; it needs a real
   click, because synthesised ones don't reach an XWayland window.
3. **One Windows run** of the CI artifact closes the Windows item and
   the Windows half of logout → login.
4. **One green CI run**, plus a Linux release build, closes the CI item.

- [x] The app runs at all: window opens, login screen renders.
  **Verified 2026-12-09 on Linux** (niri/Wayland via XWayland):
  `cargo run -p matrix-ui` opens a window titled "Matrix client", the
  live design loads with no errors, and the login form renders, enables
  itself and accepts typing. Enabling is itself meaningful — the form
  starts disabled and is only unlocked by the worker's `NotLoggedIn`
  action, so this also proves `Cx::post_action` delivery from the Tokio
  thread to the UI works. Four runtime-only defects had to be fixed to
  get here, none of which `cargo check` could see; see
  `reports/2026-12-09-makepad-port-first-run.md`.
- [x] Log in and see live data.
  **Acceptance:** real credentials against a real homeserver reach
  `HomeScreen`, the room list fills from `SubscribeRooms`, opening a
  room shows its timeline, and sending a message works.
  **Verified 2026-12-09 on Linux** by the owner's click-through against
  `voidfun.net`. The first half (login reaching `HomeScreen`, the room
  list filling from `SubscribeRooms`) was already confirmed by
  screenshot earlier that day; the second half — opening a room, seeing
  its timeline, sending — needed a human click, because synthesised
  clicks don't reach an XWayland window under niri. That click happened
  and all of it worked.
- [x] 3-pane layout (rail / room list / room view) and the custom dark
  theme.
  **Acceptance:** matches `design/`'s widths (`--rail-w` 66,
  `--lobby-w` 290, `--members-w` 266, `--header-h` 58 — already in
  `crates/matrix-ui/src/theme.rs`) and its colour tokens; no default
  Makepad theme visible anywhere.
  **Verified 2026-12-09 on Linux** by screenshot: the three panes
  render from the tokens (measured lobby/rail ratio 4.40 against the
  mockup's 4.39), and the stock controls are restyled by the new
  `widgets.rs`, so no makepad default styling is left on screen. The
  `--members-w` drawer is a separate item below and is not part of this
  one. See `reports/2026-12-09-makepad-port-first-run.md`.
- [x] Room names must stay correct on a first login.
  **Acceptance:** logging in on a machine with no existing store shows
  real room names, not `Empty Room`, without restarting the app.
  Found 2026-12-09 against the real homeserver: `subscribe_rooms`
  (`crates/matrix-client/src/room.rs`) resolves each room's display
  name once, when the room enters the list, and `Client::rooms_stream()`
  never emits again for a state change — so on an empty store every
  room is stuck on matrix-sdk's `Empty` fallback until the next launch.
  A backend defect that predates the Makepad port, not a port
  regression. See `reports/2026-12-09-makepad-port-first-run.md`.
  **Fixed and verified 2026-12-09.** `subscribe_rooms` now also listens
  to `Client::subscribe_to_all_room_updates()` and re-reads the snapshot
  from the store on either trigger, covered by
  `subscribe_rooms_refreshes_name_without_a_list_change` (confirmed to
  fail against the old behaviour). The clean-store acceptance run came
  free with the logout → login item below: logout wipes the session file
  *and* the sqlite store, so the login that follows it is by definition a
  first login on an empty store. `Empty Room` does not appear once in
  that session's 1431-line log, and the room names rendered correctly
  (including the Cyrillic one) immediately, without a restart.
- [ ] Real list widgets instead of fixed slots.
  **Acceptance:** the room list and timeline use `PortalList`, not the
  skeleton's 16/64 fixed slots, and a room with more than 64 messages
  scrolls correctly.
  **Partly met 2026-12-09.** Both lists are `PortalList`s, and the
  room list now renders real rows against the real homeserver —
  verified by screenshot, both room names correct including a Cyrillic
  one. That last fact also demonstrates the room-name item above
  working outside its mock test.
  The earlier "renders empty" reading was wrong: rooms were arriving
  all along. `HomeScreen::draw_walk` read `widget_uid()` while holding
  a `borrow_mut()` on the same widget, which silently yields
  `WidgetUid(0)`, so the room list was mistaken for the timeline and
  given a zero-length item range. Found only after installing a
  `tracing` subscriber — the app had none, so `RUST_LOG` had been
  doing nothing and `matrix-sdk` logged nowhere.
  **Update 2026-12-09:** opening a room and its timeline *were*
  exercised in the owner's click-through and work. Still `[ ]` on the
  one remaining half: the criterion names scrolling past 64 messages
  specifically, and no room on the test account has anywhere near that
  many. This now needs a room with real history, not a click — until
  one exists the criterion cannot be checked either way.
  Original note, still true of why it sat unverified so long: the app
  is an XWayland window under niri and synthesised clicks do not reach
  it (`xdotool windowactivate` fails), so the click paths need a real
  click. `local-server/` (loopback tuwunel) is running with its stale
  `database_path` fixed, unused so far — and would be one way to
  manufacture a 64+ message room without touching the owner's server.

The next four items were the last ones in this milestone needing code
written. All four landed on 2026-12-09; see the "UI" paragraph at the
top.

- [x] Live room/space navigation: rail tabs and space selection.
  **Acceptance:** selecting a space re-renders the room list to that
  space's child rooms; unimplemented tabs are visibly marked, not fake.
  **Built and verified 2026-12-09.** `LobbyTab` gained a `Spaces`
  variant, `spaces_tab` became a real `RailTab`, and `app_shell.rs` now
  drains the spaces snapshot instead of discarding it into `let _`.
  Selecting a space sends `FetchSpaceRooms` and the room list re-renders
  to its child rooms; a Back control returns to the space list.
  Confirmed by the owner's click-through against `voidfun.net`.
  The "visibly marked, not fake" half resolved itself differently than
  written: by the end of the milestone no tab is pending at all, so the
  `RailTabPending` template was removed rather than kept.
  Known rough edge, since fixed: `SpaceRoomsAction` carried no space
  id, so leaving a space and entering another before the first fetch
  answered could briefly show the previous space's rooms under the new
  title. **Tagged 2026-12-16** with the space id and the session epoch;
  the UI drops any answer that matches neither.
- [x] Member list drawer.
  **Built and verified 2026-12-09.** The fourth pane renders at
  `MEMBERS_WIDTH` as a `PortalList`, split into "Admins"
  (`is_admin`, i.e. power level 50+) and "Members", with
  `theme::initials()` avatars coloured by `avatar_color(user_id)`. It
  stays hidden entirely when no room is open rather than showing an
  empty frame. `RoomMembersAction::Fetched` carries a `room_id` and the
  drawer drops snapshots for a room it no longer has open, so switching
  rooms quickly cannot leave the previous room's members on screen.
  Confirmed by the owner's click-through, including correct power
  levels read from the real server.
- [x] Settings panel (avatar initial, display name, user ID, logout).
  **Built and verified 2026-12-09.** The Settings tab swaps the lobby
  pane for a read-only account panel: initials avatar, display name,
  MXID and a logout control reusing `MatrixRequest::Logout`.
  `FetchAccountDisplayName` fires only on the transition into the tab,
  not per draw, and this is its first caller. A `None` or blank display
  name falls back to the MXID rather than rendering an empty row.
  Editing, notification/appearance settings and device management are
  deliberately out of this pass — the last is 0.2.0's own item.
  Confirmed by the owner's click-through, logout included.
- [x] Direct Messages tab (`Room::is_dm()`).
  **Acceptance:** a DM started from another client shows up with the
  other user's name. This check was still outstanding on the Dart UI
  too — no DM-flagged room existed at verification time.
  **Built 2026-12-09.** The rail's Direct tab is live: `HomeScreen`
  keeps a `direct_rooms` snapshot beside `rooms`, a `tab` field picks
  which one the lobby pane shows, and every room-list index now goes
  through `visible_rooms()` so the list, the hover index and
  `open_room` can't disagree about which list they meant. The header
  retitles ("Rooms"/"Direct"), the active tab is marked with a 2px
  underline, and an empty list says so instead of showing a blank pane.
  `app_shell.rs`'s `let _ = drain_direct_rooms();` is now a real call
  into `set_direct_rooms`. Nothing changed worker-side.
  Verified: clippy/fmt clean, 21 tests pass, the app runs and the rail
  renders with Direct bright and Spaces/Settings still dimmed.
  **Verified 2026-12-09.** The criterion had been blocked on data, not
  code: the test account had zero DM-flagged rooms. The owner started a
  DM from `@lor1kos` to `@test` and the room did not appear — which
  turned out to be the invite gap recorded under "Known open" below,
  not a tab defect. After accepting the invite from another client the
  log went to `1 direct room(s)` live, with no restart, and the tab
  rendered the DM under the other user's name. That also incidentally
  demonstrates the reactive room list working on a join.
- [ ] Logout → login works more than once, on both OSes.
  **Acceptance:** the full login → use → logout → login cycle
  succeeds. The Dart fix was retry-with-backoff around deleting the
  SQLite store while a just-dropped client still held handles to it (a
  Windows-only sharing violation; Linux allows unlinking open files).
  **The code is there** — `clear_session()` in `matrix_worker.rs` — so
  this is a verification item, not an implementation one, and the
  failure it guards against only reproduces on Windows. (An earlier
  note in the 2026-12-09 entry claimed the fix was lost in the port;
  it wasn't.)
  **Linux half verified 2026-12-09**, via the new Settings panel's
  logout control: all three snapshots dropped to zero at logout and
  refilled on the login that followed, in the same process, with the
  room names correct (see the first-login item above, which this run
  also closed). Still `[ ]` because the criterion says *both* OSes and
  the Windows sharing violation this guards against cannot reproduce on
  Linux, which allows unlinking open files.
- [ ] Windows desktop build actually works.
  **Acceptance:** a Windows build succeeds, the `.exe` launches, logs
  in and sends a message (CI runner or real machine). The previous
  Flutter/Cargokit route is gone; Makepad builds through plain `cargo`,
  so this needs re-establishing from scratch. Owner's access to a real
  Windows machine is unreliable due to power outages, so
  re-verification may stay pending longer than usual.
  **Build route re-established 2026-12-09:** the `makepad-windows-build`
  CI job runs `cargo build --release --bin matrix-client` on
  `windows-latest` and uploads the `.exe` as the
  `matrix-client-windows` artifact — which is now the owner's only
  practical path to a click-through, since clicks can't be synthesised
  on their Linux desktop either. Still `[ ]`: nobody has launched it.
  **Open risk, untested:** whether that bare `.exe` finds Makepad's own
  fonts and shaders at run time or needs `cargo-makepad`'s packaging
  step. A missing-resource error on first launch is that, not a code
  bug.
- [ ] The app is built and tested in CI on Linux + Windows.
  **Acceptance:** a CI run is green with `cargo clippy -- -D warnings`
  and `cargo test` covering `crates/matrix-ui`, plus a release build on
  both OSes.
  **Blockers cleared 2026-12-09.** The 13 warnings this item used to
  describe are gone: the two clippy suggestions were applied, and the
  11 dead-code warnings — all of them the worker halves of the four
  unbuilt UI features above — carry a justified `#[allow(dead_code)]`
  naming the caller that will remove it. `clippy --workspace
  --all-targets --all-features -- -D warnings` is clean locally, all 21
  tests pass, and `cargo fmt --all --check` is clean (it had been
  failing on 8 files, independently of the port).
  Still `[ ]` on two counts: **no green CI run has been observed yet**
  (these were verified locally, and the workflow's own changes —
  Makepad's apt deps, the MSRV pin — have never executed on a runner),
  and the criterion says a release build on *both* OSes while only the
  Windows one exists. Adding a Linux release build closes the gap.

## 0.2.0-alpha — encryption & session security `security`

**Goal:** encrypted rooms work like in any mainstream client, and
credentials aren't lying around in plaintext.

- [ ] Send and receive in an encrypted room.
  **Acceptance:** in a room created in Element with encryption on,
  messages sent from both sides decrypt correctly; no "unable to
  decrypt" for messages sent after login.
- [ ] Show encryption state in the UI.
  **Acceptance:** encrypted rooms show an indicator; undecryptable
  events show a clear placeholder instead of an empty or broken row.
- [ ] Device verification (SAS emoji) — incoming and outgoing.
  **Acceptance:** verifying this session against Element works in both
  directions and both sides show it as verified.
- [ ] Cross-signing and secret storage: bootstrap on a fresh account,
  recovery-key entry on an existing one.
  **Acceptance:** a new login on an account with encrypted history +
  recovery key makes old messages readable (key backup restored).
- [ ] Encrypted local store, secrets in the OS keyring.
  **Acceptance:** no access token or store passphrase in plaintext
  anywhere on disk (checked with a grep over the app's data dir) on
  Linux and Windows. Today `MatrixClient::login`/`restore` pass `None`
  as `sqlite_store`'s passphrase, so the Megolm keys are in a plain
  SQLite file, and the session file is plain JSON.
- [ ] Logout revokes the session on the homeserver.
  **Acceptance:** after logging out, the device is gone from the
  account's device list in another client, and the old access token is
  rejected. Found 2026-12-09: nothing in the project calls
  `matrix_auth().logout()` — "logout" only deletes local files, so the
  token stays valid on the server indefinitely. Framework-independent;
  lives in `crates/matrix-client`.
  **In the code since 2026-12-13, bounded 2026-12-22:** the worker calls
  `MatrixClient::logout()` after shutting its subscriptions down, waits
  at most 10 seconds, and clears local files either way. Covered by
  `worker_session_lifecycle` (accepted, refused and failing server). Left
  open for the acceptance itself: nobody has checked the device list in
  another client.
- [ ] Access-token refresh actually works.
  **Acceptance:** a session whose access token has expired is refreshed
  without bouncing the user back to the login screen. Found 2026-12-09:
  `Session::refresh_token` is persisted and restored, but the client
  builder never calls `handle_refresh_tokens()` and login never
  requests a refresh token, so the plumbed field is dead weight and an
  expired token wipes the store instead.
  **Mostly done — the 2026-12-09 text above is stale, re-read
  2026-12-12.** `build_client` now calls `.handle_refresh_tokens()`
  (`client.rs:40`) and login calls `.request_refresh_token()`
  (`client.rs:65`), each with a named regression test. So the SDK does
  refresh and retry in-process.
  **Persistence is wired too (since 2026-12-13):** `start_session_writer`
  saves every rotation, and `worker_session_lifecycle` restarts the
  worker on rotated tokens. Left open for the acceptance itself: not yet
  seen against a real server that expires tokens.
- [ ] Session list and remote sign-out.
  **Acceptance:** other sessions of the account are listed; signing one
  out in this app logs it out in the other client.

## 0.3.0-alpha — accounts & onboarding `base`

**Goal:** someone other than the author can sign up, log in, get
invited and join rooms.

- [ ] Registration from the app (UIAA flow; registration token, plus
  captcha/email if the server demands them).
  **Acceptance:** a brand-new account is created on a test homeserver
  from the app alone and lands in a working session. If a target
  server only offers OAuth/OIDC (MAS), the criterion is the browser
  hand-off flow instead.
- [ ] Optional: OAuth/OIDC or SSO login.
  **Acceptance:** login against a server that disables password login
  works via the system browser.
- [ ] Pending invites: list, accept, decline.
  **Acceptance:** an invite sent from another client appears, and
  accepting it opens the room.
- [ ] Join a room by alias, room ID or `matrix.to` link; leave a room.
  **Acceptance:** both work and the room list updates live.
- [ ] Account settings: change display name/avatar, change password.
  **Acceptance:** changes are visible in another client.
- [ ] Login/registration error handling: wrong password, unreachable
  server, bad server name, rate limit — each with a readable message.

## 0.4.0-alpha — core chat features `chat`

**Goal:** the timeline behaves like a real chat client.

- [x] Day separators in the timeline.
  **Not in `design/`** — the mockup has no date divider, so this is the
  owner's own addition, asked for 2026-12-10 because message groups
  from different days ran together with only a repeating `HH:MM` to
  tell them apart. **Pulled forward from this milestone into 0.1.0 by
  the owner's decision**, the same exception route the session-wipe fix
  took; the rest of the milestone order stands.
  A rule either side of a centred caption: `Сегодня`, `Вчера`, then
  `8 декабря`, with the year only outside the current year. Implemented
  as a third row template rather than an extra list item, so
  `PortalList` indices and the precomputed `continued` flags stay
  valid; a day opener is forced out of `continued` so it can't collapse
  into the message above. Compared by local date, not UTC.
  **Verified by the owner 2026-12-10.** First Russian strings in an
  otherwise English UI — localisation proper is a 1.0.0 item.
  Known cosmetic edge: a first message with an unconvertible
  `origin_server_ts` still draws the divider, with an empty caption.

- [ ] Reply to a message.
  **Acceptance:** shows the quoted original inline and round-trips
  correctly in Element.
- [ ] React with an emoji.
  **Acceptance:** reactions aggregate under the message and are visible
  in another client.
- [ ] Edit and delete (redact) own messages.
  **Acceptance:** edited message shows "(edited)"; deleted one
  disappears or shows "deleted" in both clients.
- [ ] Markdown input and safe HTML rendering (bold, code, quotes,
  links).
  **Acceptance:** formatted messages render the same in this app and in
  Element; no unsanitized HTML reaches the widget tree.
- [ ] Infinite scroll back in history.
  **Acceptance:** scrolling to the top loads older events without
  blocking the UI; no duplicates or gaps.
- [ ] Send queue with retry.
  **Acceptance:** a message sent while offline shows a failed/pending
  state and is delivered (or can be retried) once the network is back.
- [ ] Search within the open timeline.
  **Acceptance:** a query highlights/jumps to matches in loaded
  messages. (Server-side search doesn't work in encrypted rooms —
  see Backlog.)

## 0.5.0-alpha — awareness & notifications `chat`

**Goal:** you can tell what's new without opening every room.

- [ ] Read receipts and a fully-read marker.
  **Acceptance:** reading a room in this app marks it read in Element
  and vice versa.
- [ ] Unread counters and highlight/mention badges on rooms and spaces.
  **Acceptance:** counters match Element's for the same account.
- [ ] Typing indicators (show and send).
- [ ] Desktop notifications while the app is running, with per-room
  mute settings.
  **Acceptance:** a message in an unmuted, unfocused room raises an OS
  notification on Linux and Windows; muted rooms stay silent.
- [ ] System tray icon with unread state; app can run minimized.

## 0.6.0-beta — rooms & spaces management `spaces`

**Goal:** rooms and spaces are manageable, not just browsable.

- [x] List top-level joined spaces and a space's child rooms.
- [ ] Live updates for a space's child rooms (currently snapshot only).
  **Acceptance:** a room added to a space from another client appears
  without pressing refresh.
- [ ] Member roles from `m.room.power_levels`.
  **Acceptance:** the member drawer shows admin/moderator/member
  matching the room's real power levels.
- [ ] Gate admin actions (kick, ban, invite, room settings) by the
  current user's power level.
  **Acceptance:** a non-privileged user can't see or trigger what they
  lack permission for; a privileged user can.
- [ ] Create a room or space; edit name, topic, avatar.
  **Acceptance:** results are immediately visible in another client.
- [ ] Invite users to a room.
- [ ] Explore: public room directory with search and join.
  **Acceptance:** the placeholder is replaced by a working directory
  of the homeserver.
- [ ] Nested subspaces.

## 0.7.0-beta — media `media`

**Goal:** images and files actually work, including in encrypted rooms.

- [ ] Download and display images inline, via `matrix-storage` cache.
  **Acceptance:** an image from another client renders inline, in both
  plain and encrypted rooms, and isn't re-downloaded on every scroll.
- [ ] Avatars (users, rooms, spaces) from the media repository.
- [ ] Send image/file (picker, drag-and-drop, clipboard paste) with
  upload progress.
  **Acceptance:** a file sent from here opens correctly in Element,
  encrypted rooms included.
- [ ] Open/save received files; basic video and audio playback.
- [ ] Media gallery view for a room.
  **Acceptance:** all room images in a grid, loaded from cache where
  available.
- [ ] Media cache retention policy actually enforced.
  **Acceptance:** cache stays under the configured limit.

## 0.8.0-beta — voice (and video if feasible) `calls`

**Goal:** calls work well enough to be usable.

Technical note: the current Matrix calling standard is MatrixRTC
(MSC4143) with a LiveKit SFU, as used by Element Call — not legacy 1:1
WebRTC signalling. The implementation route (embed Element Call via the
SDK widget driver vs. a native LiveKit client in Rust) must be decided
and spiked **before** this milestone starts. The decision and its
rationale go into `docs/ARCHITECTURE.md`.

- [ ] Spike: choose the call architecture and prove a 2-party call.
- [ ] 1:1 voice call.
  **Acceptance:** call connects against the project's own homeserver
  stack, audio works both ways, and normal network conditions don't
  produce noticeable lag/dropouts. Interop with Element Call is
  verified.
- [ ] Incoming call notification and answer/decline.
- [ ] Group voice in a call room (MSC3417 rooms are already listed).
- [ ] Optional: video and screen sharing.

## 0.9.0-rc — stabilization & distribution `quality`

**Goal:** confidence to call it done, on both real target platforms.

- [ ] Full manual click-through pass on Linux and Windows.
  **Acceptance:** a written test log covering login, registration,
  E2EE + verification, rooms, spaces, timeline, send, media,
  reactions/replies/edits, notifications, voice — both OSes, no crashes.
- [ ] All critical bugs from that pass fixed.
- [ ] CI smoke-tests the app on both platforms (extends the
  0.1.0 CI job).
- [ ] Packaging: Linux (AppImage/Flatpak or Nix package) and a Windows
  installer or portable zip.
  **Acceptance:** a clean machine without a dev toolchain installs and
  runs it.
- [ ] Security pass against `docs/SECURITY.md`: dependency audit,
  secrets handling, log scrubbing (no tokens/keys/message bodies in
  logs or crash reports).
- [ ] Update path: documented way to upgrade (auto-update or manual).
- [ ] Basic accessibility and keyboard navigation (tab order, shortcuts
  for room switching and send).

## 1.0.0 — release `quality`

- [ ] UX polish pass against the `design/` reference, no rough edges
  in core flows.
- [ ] Localization: at least English and Russian.
- [ ] User documentation (install, log in/register, verify a device,
  basic usage).
- [ ] Android client: **not in this repository.** Future, separate
  project with its own roadmap once this one reaches 1.0.

## Release criteria for 1.0

1.0.0 does not mean "all of Matrix is implemented". It means the core
scenarios are reliable, secure and predictable. All of the following
must hold:

- Login, registration, E2EE with device verification and key recovery,
  text chat (reply/react/edit/delete), media and 1:1 voice calls work
  on **both** Linux and Windows, per the written test log from 0.9.0.
- No known crash, data-loss or credential-leak bug in the core flows.
- No secrets (tokens, keys, message bodies) in plaintext on disk or in
  logs.
- CI builds and smoke-tests the app on both platforms; a clean
  machine can install and run the released build.
- Anything in the UI that isn't implemented is either hidden or
  clearly marked — no fake data.
- Known limitations are listed in the user documentation.

## Out of scope

- Android, iOS and macOS clients (a phone client is a separate
  repository).
- A web version.
- Bridges, bots and a plugin system.
- Implementing a homeserver or custom protocol extensions.

## Backlog (post-1.0 / unscheduled)

- Threads.
- Server-side search; local search index for encrypted rooms (server
  search can't see encrypted content).
- Multi-account.
- Polls, location sharing, pinned messages, stickers/custom emoji.
- URL previews.
- Moderation tools: report content, ignore user, bulk redact.
- Room upgrades, knock/restricted join rules.
- Push on desktop beyond "app is running" (background service).

## Design reference audit — 2026-12-10

`design/` (the owner's HTML/CSS/JS mockup) was read line by line against
this file for the first time. It is the visual specification and has
been since before the Makepad port; until now only its colour tokens and
pane widths were ever transcribed.

**Why this was worth doing.** The 0.1.0 section above says "the feature
gap is closed" and "no tab is a placeholder any more". Both are true of
*the tabs*, and both read as though the mockup had been covered. It
hasn't: the mockup specifies four surfaces that have no implementation
and, in one case, no roadmap item at all. The port built the rail, the
lobby, the three-pane frame and the member drawer — roughly the left
half of the mockup.

### Already built

*As the audit found it on 2026-12-10, before any of that day's four
passes — see "Closed since the audit" below for what has landed since.*

*This section was written in two sittings, which matters when reading
it: the snapshot below predates all four passes, while the "Not yet
matched" list further down was refreshed at 23:02 that evening, after
the first three passes and before the fourth. So anything in it about
settings being a pane swap, or the inert controls being silent, is
stale by that fourth pass and has been corrected in place.*

Rail with icon tabs, spaces as rail avatars, the account avatar opening
settings; lobby with the room list and the DM tab; the three-pane frame;
the member drawer with its Admins/Members split; room topic in the
header; message grouping and timestamps; `initials()` and
`colorMXID()` (as `avatar_color`).

### Specified in the mockup, already covered by a later milestone

No action needed — recorded so the next audit doesn't re-flag them.
Explore and Add Space (0.6.0), call button (0.8.0), attach (0.7.0),
reactions (0.4.0), unread "new" divider and Mark as Read (0.5.0),
typing row (0.5.0), Invite and Leave Room (0.6.0/0.3.0), room avatar
(0.7.0), Voice & Video settings (0.8.0).

### Specified in the mockup, missing from this file

1. **The feedback feature has no roadmap item whatsoever.** The mockup
   has a dedicated rail tab (star) and a full modal: 5-star rating,
   free-text field, submit with a status line. `crates/feedback-dto`
   exists in the workspace and is a real member;
   `docs/ARCHITECTURE.md` describes it as "a serializable report type,
   no transport" and `docs/SECURITY.md` carries a whole
   "Owner-facing report/feedback feature" section. So the DTO, the
   architecture note, the security analysis and the UI design all
   exist, and the roadmap has never mentioned it. **Needs the owner's
   decision on which milestone it belongs to** — it is not obviously
   alpha-blocking, but it is also not backlog-sized, and a crate that
   nothing references will keep looking like dead weight until it is
   placed.
2. **Global search across all rooms.** The mockup's rail search tab
   opens "Search messages across all rooms". 0.4.0 specifies only
   *search within the open timeline*, and the Backlog has server-side
   search. The cross-room surface the mockup draws is neither.
3. **The Inbox surface.** A rail tab with an unread badge, rendering
   dismissible cards in the lobby pane. 0.3.0 covers pending invites
   and 0.5.0 covers unread counters, but neither describes an inbox as
   a place; the mockup treats it as a first-class destination.
4. **Pinned messages.** Header button, a count badge and a popout
   listing them. Currently in the **Backlog** as a post-1.0 item,
   which contradicts the mockup giving it permanent header space.
   Either the mockup is ahead of the plan or the backlog entry is
   wrong; the owner should pick one.
5. ~~**Room categories in the lobby.**~~ **Built 2026-12-10.** The
   mockup's collapsible `ROOMS` heading (`buildCategory`) is in the
   lobby, chevron and all. It is still one category, because the
   client has no notion of user-defined groups — the mockup does not
   either, so that matches it exactly.
6. **Appearance settings.** The settings dialog has an Appearance
   section. Nothing in this file covers theming or appearance options.
7. **Copy room link.** In the room's overflow menu. Minor, but
   unlisted; `matrix.to` links are only mentioned as a *join* input in
   0.3.0.
8. **Emoji picker in the composer.** 0.4.0 covers markdown input and
   reactions, but not the picker the mockup puts beside the send
   button.
9. **Tooltips.** Every interactive control in the mockup carries a
   `data-tip`. Nothing in the implementation has one, and 0.9.0's
   accessibility item mentions keyboard navigation only.

### Closed since the audit — 2026-12-10, four passes

The audit's "missing from the implementation" list is mostly spent.
Each item below has a dated report. **The first three passes were
verified on screen; the fourth was not** — its settings `Modal` and
`Soon` tip are written, built and clippy-clean but have never been
seen, because both need input that cannot be synthesised against an
XWayland window. "Closed" below means written and built, and says so
per item where no screenshot backs it.

- **The room header and the composer** were already built by the time
  the audit was read — avatar, name, topic, five controls, attach,
  room-aware placeholder, emoji, send. The audit text was stale when
  written. Only hover feedback was missing, and that landed too
  (`2026-12-10-icon-button-hover.md`).
- **The rail is the mockup's ten controls**, icons in outlined
  circles, with `.rail-item.is-active`'s left bar, filled circle and
  `--primary-main` icon. **The lobby** has the mockup's titles and the
  collapsible `ROOMS` heading
  (`2026-12-10-rail-and-lobby-to-mockup.md`).
- **The icon set is twenty Material Symbols**, Apache-2.0, replacing
  the hand-drawn set (`2026-12-10-material-symbols-icon-set.md`).
  Eleven are on screen; nine are wired to nothing yet.
- **A fourth pass landed after this list was written**
  (`2026-12-10-spaces-scroll-settings-modal-soon-tip.md`): the space
  list's phantom scroll bar is gone and its height follows the window,
  **settings is a real `Modal`** instead of a pane swap (560x330, scrim,
  Escape/click-outside, returning to the tab it was opened over), and
  every drawn-but-inert control raises a `Soon` tip on hover. The root
  became `flow: Overlay` with the three panes wrapped in `panes` to
  make that possible. Clippy clean, 47 tests pass. **The scroll-bar fix
  and the restructured panes were seen on screen; the dialog and the
  tip were not** — see the unverified items below.

### Not yet matched — tracked

What is left of the mockup, with where it belongs. None of it is
guesswork — but the grounds differ per line, and the difference
matters. Most were read off a screenshot taken beside the mockup; the
"needs a pointer" group is the opposite case, written code that no
screenshot can reach. Each item says which it is.

Needs data this client does not fetch:

- [ ] **Unread pills on room rows, and the inbox badge.** 0.5.0's
      "Unread counters" item owns the data; this is its mockup
      styling (`.unread-pill`, `.rail-badge`).
- [ ] **The lock icon on a room row.** In the mockup it marks an
      *invite* (`room.kind === 'invite'`), not encryption. Belongs
      with 0.3.0's pending invites, which are currently invisible
      entirely — see the Known-open entry below.

Needs a pointer, and so cannot be verified here at all — synthesised
input does not reach these XWayland windows:

- [ ] **Hover states.** The mockup shifts a rail item 2px and shows
      its marker, lightens a room row, and fills an icon button. The
      icon-button hover is written but **unverified on screen**; the
      rail and row hovers are not written.
      **Acceptance:** a human confirms each by pointing at it.
- [ ] **The settings dialog and the `Soon` tip.** Both written in the
      fourth pass of 2026-12-10 and **never seen** — the dialog needs a
      click on the account avatar, the tip needs a pointer held over an
      inert control. The dialog's *contents* were seen in an earlier
      build that mounted them unconditionally; the `Modal` version in
      place has not been.
      **Acceptance:** a human opens it and hovers one inert control.

Partly compared — the right half was first seen at the end of
2026-12-10:

- [x] **The room header and timeline.** Seen against the mockup with a
      room the owner had opened: avatar, name, five controls, sender
      colours, right-aligned timestamps and the day separator all draw
      correctly.
- [ ] **Per-sender avatars in the timeline.** The mockup puts a circle
      beside each message group; the timeline has none. Nothing blocks
      it — the same `theme::initials()` + `avatar_color()` the member
      drawer already uses. **This is the next obvious piece of work**
      (`reports/2026-12-10-handoff.md`).
- [ ] **The composer and member drawer against the mockup.** Not
      compared even in that screenshot.

Still true from the original audit:

- [ ] **Four of the mockup's five popouts are missing.** It specifies
      create-space, room overflow, pins, and the settings / search /
      feedback / topic overlays. Settings became a real `Modal` in the
      fourth pass of 2026-12-10 and the topic dialog has an equivalent;
      the rest do not exist.
- [ ] **Nine icons are wired to nothing** (`check`, `chevron-down`,
      `chevron-right`, `dots`, `link`, `lock`, `phone`, `pin`, `x`)
      and have never been drawn. They parse without error, which is
      weaker than having seen them.
- [ ] **Five rail controls are inert on purpose** — Explore, Add
      Space, feedback, search, inbox. Faint icon, arrow cursor, no
      action behind them, because none of their surfaces exist. Each becomes
      live with the surface it opens; three of them (feedback, global
      search, inbox) have no milestone at all — see the list above.
      Since the fourth pass of 2026-12-10 they are no longer silent:
      these five, four room-header controls, the composer's attach and
      three dialog sections raise a `Soon` tip on hover (unverified on
      screen — see the hover items above).

## Known open, unscheduled

### Reported on screen by the owner — 2026-12-16

Full write-up: `reports/2026-12-16-pane-and-scrollbar-defects.md`.
Three of the four are fixed; the fourth is narrowed, not closed.

- ~~**Closing the member list leaves its column behind.**~~ **Fixed:**
  `pane_layout` now takes the drawer's visibility, not just whether it
  would dock, so the hidden drawer's column and separator go to the
  timeline.
- ~~**A scroll bar appears on lists with nothing to scroll**, as a
  half-length "stub" bar.~~ **Fixed:** one rule for all four lists,
  driven by `PortalList::further_items_bellow_exist()`. The cause is
  the widget's `view_window = visible_items.max(4) - 3` heuristic,
  which makes a two-item list believe it shows half its contents --
  previously patched for the rail's space list only.
- ~~**Short lists can be dragged up into empty space.**~~ **Fixed:**
  `max_pull_down: 0.0` on all four lists.
- [ ] **The timeline's scrolling jumps instead of moving smoothly.**
  Narrowed, not closed. The pull-down rubber band was one cause and is
  gone; the remaining suspects are flick-scroll momentum
  (`flick_scroll_*`) and `auto_tail: true` re-sticking to the bottom
  when a new snapshot lands. Needs a room with real history and a
  human hand — it cannot be reproduced without clicks.


Found while working, too small or too unclear to be milestone items;
recorded here so they aren't rediscovered.

### From the joint audit with Codex — 2026-12-12

Full write-up, with the trigger and the confidence of each, in
`reports/2026-12-12-joint-audit-with-codex.md`. First review of this
project by a second model; eight findings stand, one of its seven was
refuted, and one it missed was found while refuting it.

**Four of them closed 2026-12-16** — findings 3, 4, 6 and the
unlisted `SpaceRoomsAction` instance — by the identity-tag pass in
`reports/2026-12-16-border-tags-and-per-room-drafts.md`, which
implements `docs/tasks-2026-12-13-border-tags.md` and
`docs/tasks-2026-12-12-per-room-drafts.md`. The border rule is now in
the code: a worker→UI payload whose meaning depends on the open room or
the logged-in account carries a `SESSION_EPOCH` and the room/space it
answers for, and the UI drops anything that does not match. Still open
from the audit: the cancelled subscription's initial snapshot, the
`expect` on the data directory, and the silently swallowed send.

**Two of its findings were already scheduled work, not discoveries:**
the unpersisted token rotation and the unrevoked logout are the two
0.2.0 `security` items above, open since 2026-12-09. What the audit
actually bought there was that both items' text had gone stale — the
client-crate half of each is now written and tested, and only the
worker's call is missing — so both have been corrected in place rather
than duplicated here. The findings that are genuinely new:

- ~~**A draft is sent to the wrong room.**~~ **Fixed 2026-12-16.**
  One draft per room, held in memory, restored on reopen, dropped on
  logout; `SendTextAction` now carries the room, the body it sent and a
  monotonic send id, so an answer clears the composer only when it is
  the room's newest send and the text is still exactly what went out.
  Eight unit tests on the extracted `Drafts` type. The original finding
  follows, for the record. Deterministic, no race.
  `message_input`'s text is cleared only on a successful send
  (`home_screen.rs:3343`) and on logout (`home_screen.rs:2804`);
  `open_room` changes the composer's *placeholder* but never its text,
  and the send guard (`home_screen.rs:3300`) only asks whether *some*
  room is open. Type a draft in A, click B, press Enter — it goes to B.
  Not clearing until the send succeeds is correct and matches the Dart
  original; what is missing is a decision about the draft when the room
  changes under it.
  **Decided 2026-12-12, spec written, not yet implemented:**
  `docs/tasks-2026-12-12-per-room-drafts.md`. One draft per room, kept
  in memory, restored when the room is reopened, dropped on logout
  (which is what makes it per-account). Clearing the composer on a
  switch was rejected by the owner: it removes the misdelivery risk by
  destroying what the user typed, and sending to the wrong people is
  worse than losing text — but losing it is not acceptable either.
  The spec also tags `SendTextAction` with the room, the body and a
  monotonic send id, because a fix confined to `open_room` still wipes
  the wrong draft when a send is in flight across a room switch, and
  body-matching alone cannot tell two identical sends apart.
- ~~**A stale timeline can render under a newly opened room's
  header.**~~ **Fixed 2026-12-16.** `TIMELINE_MESSAGES_QUEUE` carries
  `TimelineSnapshot { epoch, room_id, generation, messages }` and
  `set_messages` checks epoch, then room, then generation — in that
  order, because `accept_generation` mutates shared state. The stale
  snapshot for a *reopened* room (A → B → A) still passes and is
  documented in place as accepted. Original finding:
  `accept_generation` (`home_screen.rs:2093`) accepts `>=` for a
  documented and sound reason, but the optimistic room switch leaves
  `last_seen_generation` at the previous room's value, so a snapshot
  still carrying A's generation is accepted after the click to B.
  Cosmetic and self-correcting, same family as the spaces flicker
  below. The remedy already exists as a pattern: tag the snapshot with
  its `room_id` the way `RoomMembersAction` does.
- ~~**A send can be swallowed silently.**~~ **Fixed 2026-12-16.**
  `MatrixRequest::SendText` now carries the room the UI meant, the
  worker checks it against its own `OPEN_ROOM`, and a mismatch or a
  missing open room posts `SendTextAction::Failed` instead of
  `continue`. That also closes a wider hole the finding did not name:
  when the two disagreed, the message used to be sent to whatever the
  worker had open. The text stays in the composer either way.
- ~~**A display name is applied without checking which account asked
  for it.**~~ **Fixed 2026-12-16** — `AccountAction::DisplayName` now
  carries the session epoch and the panel drops a mismatch. Original: `AccountAction::DisplayName` (`matrix_worker.rs:420`)
  carries only the name; `home_screen.rs:3310` applies it
  unconditionally. Same missing tag, same remedy.
- ~~**A cancelled subscription still pushes its initial snapshot**~~
  **Fixed 2026-12-16.** The three subscription queues carry
  `Tagged { epoch, value }` and the UI drops a snapshot from another
  login; a `cancel.is_cancelled()` check before the push narrows the
  window but is explicitly not the invariant. **Verified on screen
  2026-12-16**: the owner logged in and the lobby rendered two rooms,
  two spaces and one DM, so the filter — which sits in front of every
  room-list snapshot — is not eating anything.
  Original finding:
  (`matrix_worker.rs:887` and the two alongside it): the `select!`
  against `cancel` guards only later updates. Whether the previous
  account's rooms ever become visible depends on whether the UI drains
  the queue before or after `reset()` — unverified.
- ~~**`matrix_worker.rs:69` resolves the data directory with
  `expect`.**~~ **Fixed 2026-12-16** — it falls back to a temporary
  directory with a loud warning instead of panicking before the login
  UI appears. Still unverified as *reachable*, and now unverifiable
  from here: `directories` reads the passwd database on Linux, so
  removing `HOME`/`XDG_DATA_HOME` does not produce the `None` the
  fallback guards. The fallback itself is tested; the three lines of
  wiring around it have never executed.
- **The client crate's API is ahead of its only consumer, and nothing
  catches it.** An unused `pub fn` in a library crate is not dead code
  to rustc, so a function can carry a doc comment explaining why the
  caller must use it and have no caller. Both 0.2.0 items below are
  this. Worth re-running the sweep (every `pub fn` in `matrix-client`
  with no live caller in `matrix-ui`) after any change to that surface
  — and excluding `.bak` files, which made one of them look called.

- ~~**An unreachable homeserver at startup leaves a blank window.**~~
  Fixed 2026-12-22. Found 2026-12-10: the restore failed, the session
  was correctly *kept*, but no screen was ever mounted. The worker now
  posts `RestoreFailed` (also when the restore takes over 30s or the data
  directory cannot be made private), and `App` shows an offline screen
  with the error and a Retry button that re-runs the saved-session
  restore. `session.json` and the store are left in place.
  "Sign in again" on the same screen opens the login form, for the
  failures a retry cannot cure: a server gone for good, a damaged store,
  a session saved for an `http://` LAN server, which is now refused. The
  old session is only set aside until the new login succeeds.
- **Two `404 M_NOT_FOUND` errors on every startup**, logged by
  `matrix_sdk::http_client` right after the initial room snapshot.
  Harmless so far — sync, the room list and the timeline all work — but
  unexplained, and the log line doesn't say which endpoint. Needs
  `RUST_LOG=matrix_sdk::http_client=trace` to identify.
- ~~**The session wipe on a failed restore is too broad.**~~ **Fixed
  2026-12-10**, pulled forward from 0.2.0 by the owner's decision after
  it destroyed a live session: a transient `502` on `.well-known` made
  the app delete the session file and the SQLite store mid-verification.
  `matrix_worker.rs` now wipes only when
  `ClientError::is_auth_rejection()`; every other failure keeps the
  session and reports the reason. Regression test in
  `matrix-client/src/error.rs`. 0.2.0's access-token-refresh item still
  touches this path.
- **The app fails to start about half the time.** Four consecutive
  launches on 2026-12-10 went crash, ok, crash, ok, each failure dying
  before the window appeared with
  `X Error ... BadAtom ... X_GetProperty ... Atom id 0x0` — a property
  requested on an atom that was never interned. An XWayland
  initialisation race inside Makepad, not in this project's code; once
  the window is up the app is stable. Undiagnosed. This is a 0.1.0
  release blocker in substance, but finding out whether it is our call
  or upstream's is an investigation, not a patch.
- ~~**The `#` room icon renders as a garbled glyph.**~~ **Fixed
  2026-12-10.** Two independent causes, neither the one guessed here:
  the icon was drawn at 11px while `design/style.css`'s
  `.room-avatar .icon` specifies 15px, and — the real defect — a
  `<path>` holding four disjoint subpaths had two of them silently
  dropped by Makepad. Split into one `<path>` per shape, it renders.
  See `CLAUDE.md` for the exact limits of that finding and
  `reports/2026-12-10-readability-pass-and-the-icon-subpath-trap.md`.
  **Superseded 2026-12-10:** the whole set is Material Symbols now
  (`2026-12-10-material-symbols-icon-set.md`), and the subpath trap
  still applies to it — `more_vert` and `mood` are split per shape for
  exactly this reason. Nine of the twenty are still wired to nothing
  and unverified on screen. That report also records a *second*
  loader limit found the same day: `parse_svg_path` has no smooth
  quadratic (`T`), and one of them voids the whole file.
- ~~**The timeline pane is unusably narrow at a 930px window.**~~
  **Fixed 2026-12-10.** `pane_layout()` in `home_screen.rs` derives
  the three-pane widths from the theme tokens: the member drawer is
  dropped first, then the lobby shrinks to its own minimum, and the
  rail never changes. At 930px the timeline went from 308px to 574px.
  Below ~706px the timeline still falls under its minimum — the rail
  plus the minimum lobby take 286px and there is nothing left to evict.
- ~~**Timeline senders render as raw MXIDs.**~~ **Fixed 2026-12-10.**
  `TimelineMessage` carries `sender_display_name`, read from the
  timeline item's own `sender_profile()` — no per-message request —
  and `theme::sender_name()` falls back to the localpart. Verified by
  the owner's click-through.
- ~~**An unidentified pink glyph trails most member names.**~~
  **Not a defect — closed 2026-12-10.** It is a 💕 that **tuwunel puts
  into the display name when it registers an account**; the app renders
  exactly what the server sent. Present on every account created that
  way, absent on the one that wasn't. Recorded because it looks like a
  rendering bug and isn't.
- **An invite is completely invisible.** `RoomFilter::accepts`
  (`crates/matrix-client/src/room.rs`) returns false for anything whose
  state isn't `RoomState::Joined`, so a room you've been invited to
  appears in neither the room list nor the Direct tab — and there is no
  invite UI anywhere. Found 2026-12-09: the owner sent a DM from a
  second account and nothing arrived; the message was on the server the
  whole time, waiting behind an unacceptable invite. Accepting it from
  another client made it appear instantly.
  Listing/accepting invites is already 0.3.0's "Pending invites" item,
  so this is not new scope — but that item reads like a missing
  convenience, and it is actually a dead end for any new user: someone
  invites you, you see nothing, and the app gives you no way forward.
  Worth weighing when 0.3.0's order is decided.
- **Spaces flicker into the room list on login.** During the first
  seconds of a fresh sync the room count overshoots — observed going
  2 → 4 → 5 → 3 with exactly 2 spaces present, i.e. the spaces are
  briefly counted as chat rooms before settling. `RoomFilter::Chats`
  excludes them via `!room.is_space()`, so the likely cause is the same
  shape as the old `Empty Room` bug: a decision made against room state
  that hasn't arrived from the store yet. Cosmetic (a visible flicker),
  not a correctness problem, and it self-corrects within a second.
- **The member drawer's "Admins" split is noise in a DM.** Both
  participants of a direct message sit at power level 100, because the
  `trusted_private_chat` preset gives every invitee the creator's power
  level, so `is_admin` (power level 50+) is true for both: everyone
  lands under "Admins" and "Members" is empty. The drawer is rendering
  the real power levels correctly — the grouping itself is just
  meaningless for a two-person room. Fix belongs with 0.2.0's "Member
  roles from `m.room.power_levels`": suppress the headings when every
  member falls in one bucket, or when the room is a DM.
- **`nix/flake.nix` uses deprecated attribute names**
  (`xorg.libX11`, `xorg.libXcursor`). Works today, warns.
- **`ROADMAP.ru.md` lags behind this file** and has done since the
  Makepad entry landed.
