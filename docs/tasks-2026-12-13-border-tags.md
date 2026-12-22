# Task: identity tags on the worker→UI border

Step 1 of `reports/2026-12-13-audit-remediation-plan.md` (Tasks 1, 2, 2b).
Three worker→UI responses get an identity so the UI can drop an answer
that belongs to a room or a login session it no longer has open.

## Rules — read before anything else

- **Do not explore the repository.** Every file and line range you need
  is listed below. Do not open any other file. Do not run `rg`, `grep`
  or `find` to look for more context; if something seems missing, stop
  and say what is missing instead of searching.
- **Never read `~/.cargo/registry`** or any dependency source outside
  this repository. Not for makepad, not for matrix-sdk, not for tokio.
  If you need an API signature you do not have, stop and say so.
- **Never run `cargo clean`.** It has previously discarded 16 GiB here.
- **Ignore `*.bak-*` files.** `crates/matrix-ui/src/home_screen.rs.bak-2026-12-10-hover`
  and `theme.rs.bak-2026-12-10-hover` are stale copies. Never read or
  edit them.
- Edit only these three files:
  `crates/matrix-ui/src/matrix_worker.rs`,
  `crates/matrix-ui/src/home_screen.rs`,
  `crates/matrix-ui/src/app_shell.rs`.
- Do all four numbered items. Do not stop after the first.

## Already verified — take as given, do not re-check

- `RoomMembersAction` (`matrix_worker.rs:453-463`) is the pattern to
  copy. It carries `room_id`, and the UI really does filter on it:
  `set_members` (`home_screen.rs:2299`) and `set_members_error`
  (`:2336`) both take `room_id: &str` and drop a snapshot for a room
  that is no longer open.
- `RoomOpenAction` (`matrix_worker.rs:471-488`) **already** carries
  `room_id`. It is matched with `..` everywhere and the enum is
  `#[allow(dead_code)]`. You do not need to add it there.
- `accept_generation` (`home_screen.rs:2093-2100`) accepts `>=`
  deliberately; its doc comment at `:2080-2092` explains why `==` would
  be wrong. **Do not change the comparison or that comment.**
- Room ids in this codebase are `String`, not an imported `RoomId` type.
- `ROOM_GENERATION` (`matrix_worker.rs:560`) is the existing precedent
  for a worker-minted monotonic counter.

## Line ranges to read — and only these

`crates/matrix-ui/src/matrix_worker.rs`
- `215-320` — `current_client`, `install_client`, `shutdown_client`
- `440-463` — `AccountAction`, `RoomMembersAction`
- `496-560` — `SpaceRoomsAction`, the `SegQueue` statics, `ROOM_GENERATION`
- `540-560` — the `drain_*` helpers
- `640-660` — the two `TIMELINE_MESSAGES_QUEUE` push sites
- `855-870` — the `FetchAccountDisplayName` handler
- `985-1010` — the `FetchSpaceRooms` and `FetchRoomMembers` handlers

`crates/matrix-ui/src/home_screen.rs`
- `2080-2100` — `accept_generation` and its doc comment
- `2160-2175` — where `self.user_id` is assigned
- `2260-2300` — `set_space_rooms` and its "known gap" doc comment
- `2299-2360` — `set_members` / `set_members_error`, the reference filter
- `2700-2780` — `set_messages` and `reset`
- `3300-3335` — the action dispatch block

`crates/matrix-ui/src/app_shell.rs`
- `155-170` — the `drain_timeline_messages` call site

## 1. Session epoch in the worker

Add `static SESSION_EPOCH: AtomicU64 = AtomicU64::new(0);` next to
`ROOM_GENERATION` (`matrix_worker.rs:560`), with a private
`fn current_epoch() -> u64` reading it `Ordering::SeqCst`.

Bump it with `fetch_add(1, Ordering::SeqCst)` in exactly two places:
- `install_client` (`:247`), after the client is stored;
- `shutdown_client` (`:306`), after the client is taken.

This is the account identity for items 2–4. Use the epoch, **not** the
MXID string: the worker has no cheap user-id accessor (only
`client.session()`), and an epoch also distinguishes a re-login of the
*same* account, which an MXID cannot.

On the UI side add a `session_epoch: u64` field to the screen's state,
set it from the epoch carried on `LoginAction::Success` handling (or,
if that is awkward, from the first tagged response that arrives after
`reset()`), and reset it to `0` in `reset()` (`home_screen.rs:2748-2780`)
alongside `last_seen_generation`.

Acceptance: `SESSION_EPOCH` is bumped on login and on logout, and
nowhere else.

## 2. Tag the timeline snapshot

`TIMELINE_MESSAGES_QUEUE` is `SegQueue<(u64, Vec<TimelineMessage>)>`
(`matrix_worker.rs:523`). Replace the tuple with a named struct — the
tuple is already at the limit of readability:

```rust
struct TimelineSnapshot {
    epoch: u64,
    room_id: String,
    generation: u64,
    messages: Vec<TimelineMessage>,
}
```

Thread it through both push sites (`:645`, `:652`), through
`drain_timeline_messages` (`:546-548`), through the call site in
`app_shell.rs:162-164`, and into `set_messages`
(`home_screen.rs:2712`).

In `set_messages`, check in this exact order:
1. drop if `epoch != self.session_epoch`;
2. drop if `Some(&room_id) != self.open_room_id.as_ref()`;
3. only then the existing `accept_generation` call, unchanged.

**The order matters.** `accept_generation` mutates
`last_seen_generation`; a snapshot from another room or another session
must be rejected before it can advance that shared number.

Known and accepted, do **not** try to fix it here: a stale snapshot for
a *reopened* room (open A, go to B, return to A) still passes all three
checks and renders A's slightly-stale list under A's own header. It is
cosmetic and self-correcting. Leave a short comment saying so.

Acceptance: open A, click B while an A timeline update is already
queued — B's header never shows A's messages. Log out and log in as an
account sharing a room id — no snapshot from the previous session is
applied.

## 3. Tag the display-name answer

`AccountAction::DisplayName(Option<String>)` (`matrix_worker.rs:446`),
posted at `:865`, carries only the name, and
`home_screen.rs:3310-3312` applies any answer unconditionally.

Change it to carry the epoch:
`DisplayName { epoch: u64, name: Option<String> }`. In the UI, apply it
only when `epoch == self.session_epoch`.

`None` must stay a real answer meaning "no display name set", not
"still loading" — the existing doc comment at `matrix_worker.rs:440-444`
and the UI comment at `home_screen.rs:3306-3309` both say so. Keep that
behaviour.

Acceptance: open settings, log out, log in as a different account
before the first request answers — the previous account's name never
appears in the new session's settings panel.

## 4. Tag the space-rooms answer

`SpaceRoomsAction(pub Result<Vec<RoomSummary>, String>)`
(`matrix_worker.rs:502`), posted at `:998` from the `FetchSpaceRooms`
handler at `:990`, carries no space id. The bug is already documented
in `home_screen.rs:2267-2275` as a known alpha gap.

Change it to a struct carrying `epoch`, `space_id` and the existing
`Result`. In `set_space_rooms` (`home_screen.rs:2277`), drop the answer
unless both the epoch and the space id match the current selection. The
handler at `:990` already has `space_id` in scope.

Then **delete** the "Known gap, accepted for the alpha" paragraph from
the doc comment (`home_screen.rs:2267-2275`) and replace it with one
sentence saying the action is tagged and matched. Leave the rest of that
doc comment alone.

Acceptance: select space A then space B quickly — B's title never shows
A's rooms.

## Checks to run when done

```
nix develop ./nix#makepad --command cargo test --locked -p matrix-ui --lib
nix develop ./nix#makepad --command cargo clippy --locked -p matrix-ui --all-targets
```

Both must be clean. Report the real output — do not report a cached run
as proof. Existing tests must still pass; you are not required to add
new ones, but say plainly which acceptance criteria above you could not
exercise from tests alone.
