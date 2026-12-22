# Task — per-room composer drafts

One task, two files. Fixes a defect where a message is sent to the
wrong room. Written 2026-12-12 after the joint audit
(`reports/2026-12-12-joint-audit-with-codex.md`, finding 3).

## The defect

`message_input`'s text is cleared in exactly two places: on a
successful send and on logout. `open_room` changes the composer's
*placeholder* but never its text. So:

1. Type a draft in room A. Do not send it.
2. Click room B.
3. Press Enter.

The words composed for A are sent to **B**. No confirmation, nothing on
screen to suggest it happened.

Not clearing the composer until the send succeeds is deliberate and
mirrors the Dart original — do not change that. What is missing is a
decision about the draft when the room changes under it.

## What to build

**Keep one draft per room and restore it when that room is reopened.**
Clearing the composer on a room switch would also remove the risk, and
is explicitly **not** what is wanted: it silently destroys what the user
typed. Owner's decision, 2026-12-12.

Drafts live in memory for the lifetime of the process and are dropped on
logout, which is what makes them per *account* as well as per room.
Surviving an app restart is a separate, larger question (it needs
`matrix-storage` and a key that includes the account) and is **out of
scope here** — do not add any disk I/O.

### Why the send path also has to change

A fix that only touches `open_room` still misdelivers, one step later.
`SendTextAction::Sent` carries no room id, and the UI clears whatever is
in the composer when it arrives. So: type in A, press Enter, click B
while the send is in flight — `Sent` arrives and wipes **B's** draft.

So the response must say which room it answers for, the same way
`RoomMembersAction` already does. That is the second half of this task
and it is not optional.

### And the response must carry the body it sent

Tagging the room is still not enough to stop the composer losing text.
Without the body too:

1. Type `first` in A, press Enter.
2. Before `Sent` arrives, type more — in A, or switch to B and back.
3. `Sent { room_id: A }` arrives and clears the composer, destroying
   text that was never sent.

This is possible in the code as it stands today, without any of this
task's changes; per-room drafts just make the cross-room version easy to
hit. It is the same class of loss the whole task exists to prevent, so
it is in scope: **the action carries the body it sent, and the UI clears
only if the composer still holds exactly that text.**

Comparing the body alone is not quite enough, which is why there is a
send id as well. Send `ok` in A, type `ok` again, press Enter: two sends
are now in flight with identical bodies. The *first* `Sent` matches the
composer's text and clears it — and if the second send then fails, that
text is gone. So each send also carries a monotonic id, and a room's
newest id is the only one allowed to clear anything. The two conditions
cover the two different losses:

- the body differs → the user edited it after Enter, so keep it;
- the id is not the room's newest → an older send is answering, so
  keep whatever the newer one is about to resolve.

## File 1 — `crates/matrix-ui/src/matrix_worker.rs`

Read **only** these ranges: `540-610`, `990-1018`, `455-470`,
`390-400`.

1. `OpenRoomState` (**547-550**) has `generation` and `timeline`. Add
   `room_id: String`.
2. The write at **596-600** is inside `open_room`, which already holds
   `room_id` (it is cloned for the `Opened` action just below, line
   602). Fill the new field there.
3. `MatrixRequest::SendText` (**397**) currently carries `{ body }`.
   Add `send_id: u64` — the UI mints it, the worker only echoes it back
   and must not generate or interpret it.
4. `SendTextAction` (**465-469**) is `Sent` / `Failed(String)`. Change
   it to carry the room, the body it sent, and that id:
   - `Sent { room_id: String, body: String, send_id: u64 }`
   - `Failed { room_id: String, error: String, send_id: u64 }`
   `body` is the `body` the request already owns — move it into the
   action rather than cloning it twice.
5. The `MatrixRequest::SendText` arm (**1004-1015**) reads the timeline
   out of `OPEN_ROOM` under its lock. Read the `room_id` out in the
   same `.map(..)`, in one lock acquisition — **do not** take the lock
   twice, and **do not** hold it across the `.await`.
6. Post both actions with that `room_id`, the body, and the `send_id`
   from the request.

Leave the `let Some(timeline) = timeline else { continue };` line
exactly as it is. It is a known separate defect (a send can be swallowed
silently) and it is **not** part of this task.

## File 2 — `crates/matrix-ui/src/home_screen.rs`

Read **only** these ranges: `1578-1586`, `1715-1725`, `2748-2760`,
`2796-2810`, `2848-2900`, `3278-3306`, `3330-3352`.

1. **New field.** The struct's fields end at **1721-1722**
   (`last_seen_generation`, then `}`). Add, with a doc comment in the
   style of its neighbours:
   ```rust
   #[rust]
   drafts: std::collections::HashMap<String, String>,
   /// The id of the newest send submitted for each room, so an older
   /// send's answer cannot clear what a newer one is about to resolve.
   #[rust]
   newest_send: std::collections::HashMap<String, u64>,
   /// Source of those ids. Monotonic for the process; never reset, so
   /// an id cannot be reused across a logout.
   #[rust]
   next_send_id: u64,
   ```
2. **Save on the way out, restore on the way in.** In `open_room`
   (**2848-2896**): `self.open_room_id` still holds the *previous* room
   when the function is entered, and is overwritten at line **2866**.
   Before that line:
   - read the composer's current text;
   - if the previous room exists, store the text under it when
     non-empty and `remove` its entry when empty (do not store empty
     strings);
   After the room id is set:
   - `set_text` the composer to `self.drafts.get(&room_id)` or `""`.
   Set the text explicitly in **both** cases — leaving it untouched for
   a room with no draft is the bug this task is fixing.
3. **Mint an id on submit.** At the submit block (**3298-3303**), when
   a send actually goes out: take `send_id = self.next_send_id`,
   increment `next_send_id`, record
   `newest_send.insert(room_id, send_id)` for the open room, and pass
   `send_id` in the request.
4. **Clear the right draft on a successful send, and only if it is
   still the text that was sent.** In the `SendTextAction` handler
   (**3335-3350**), for `Sent { room_id, body, send_id }`, do nothing
   at all unless `self.newest_send.get(room_id) == Some(&send_id)` —
   an older send's answer must not touch anything. When it is the
   newest:
   - remove `room_id`'s map entry **only if** the stored draft equals
     `body`; a draft that has since been edited must survive;
   - clear the live composer **only if** both
     `self.open_room_id.as_deref() == Some(room_id.as_str())` **and**
     the composer's current text equals `body`.
   These conditions exist so that text the user typed after pressing
   Enter is never destroyed, whichever room they are looking at and
   however many sends are in flight.
   For `Failed { room_id, error, send_id }` keep the current behaviour
   (`set_lobby_error`) and ignore the id — a failure must never touch
   the composer or the map at all.
   For `Failed { room_id, error }`: keep showing the error through
   `set_lobby_error` as it does now. Do not touch the composer or the
   draft map on a failure — the text must stay recoverable.
5. **Drop every draft on logout.** `reset` (**2748**, composer cleared
   at **2804-2806**) must also empty `drafts` **and** `newest_send`.
   Without this the next account inherits the previous one's drafts,
   which is the cross-account leak this field could otherwise
   introduce. Leave `next_send_id` alone — it must keep counting, so an
   id from before the logout can never match one after it.
6. **New field names only.** Do not rename or repurpose
   `last_seen_generation`; it is a different mechanism (timeline
   staleness) and the two must not be conflated.
7. The submit guard at **3300** stays `self.open_room_id.is_some()`.

## Acceptance

- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
  is clean.
- `cargo fmt --all --check` is clean.
- `cargo test --workspace` passes. Every test that passed before must
  still pass; do not treat the absolute count as the criterion, it
  changes between reports.
- `cargo build -p matrix-ui` succeeds.
- Add unit tests for the draft map itself: storing, restoring, the
  empty-text case, `reset` emptying it, and — the case that justifies
  tagging the action at all — **a send in room A completing while room
  B is open with its own draft, which must leave B's draft intact**.
  Add one for an A draft edited after Enter but before `Sent`, which
  must survive. Add one for **two identical sends in a row**: send
  `ok`, type `ok` again and send it, let the first `Sent` arrive — it
  is not the newest id, so it must clear nothing, and if the second
  then fails the text is still there.
- Put them wherever `home_screen.rs`'s tests already live; you may read
  that `#[cfg(test)]` module in full to match its style, and it is the
  one place in these files you may read outside the ranges listed
  above. If the file has no test module, add one at its end.
- Do **not** write a test that needs a window, a `Cx`, or a running
  homeserver. If the draft logic cannot be tested without a `Cx`, say
  so in your summary rather than faking one — that is a signal the
  logic should be extracted into a plain function, and the owner will
  decide.

Do not run the app and do not take screenshots; this build cannot be
driven headlessly here, and the owner verifies on screen.

## Prohibitions

- **Do not read any file outside the two named above**, and inside them
  read only the ranges listed. `home_screen.rs` is 3600+ lines; reading
  it whole has killed three agent runs on this project.
- **Do not search or read `~/.cargo/registry`**, or any crate source
  outside this repository. A previous run spent eleven `bash` calls
  grepping makepad's sources there and produced nothing.
- Do not run `cargo clean`, and do not touch `target/`.
- Do not reformat, re-order or "tidy" code you were not asked to
  change. Do not remove existing comments — the long doc comments in
  these files record traps that cost real debugging time.
- Do not change the Dart-derived behaviour of keeping the composer's
  text until a send succeeds.
- If something in the ranges above contradicts this spec, stop and say
  so instead of guessing.

## Notes for whoever reviews the diff

- Makepad trap: opening state must be written into the DSL, because
  `sync_*` helpers only run on a change. Not a risk here — the composer
  text is set from Rust on every room open, including the empty case —
  but worth checking the reviewer understands why point 2 insists on
  setting it in both branches.
- `set_text` takes `cx`; the existing calls at **3343** and **2804**
  show the exact shape.
