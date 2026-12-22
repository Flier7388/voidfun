# Remediation plan for the 2026-12-12 joint audit

State verified against the working tree on 2026-12-13, after
`2026-12-13-worker-session-lifecycle.md` landed. Line numbers below are
from the current files, not from the audit.

## Already closed — do not re-task

- **Finding 1 (rotated token not persisted, critical).** Closed.
  `subscribe_to_session_updates` now has a caller at
  `crates/matrix-ui/src/matrix_worker.rs:248`, and a final persist runs
  on worker stop at `matrix_worker.rs:1043-1049`. The sweep from the
  audit now reports no never-called surface.
- **Finding 2 (logout does not revoke server-side, high).** Closed.
  `client.logout().await` is called at `matrix_worker.rs:886`, before
  local cleanup, with the error logged rather than swallowed.

Both are **conditionally** closed, not unconditionally:

- The regression for both has never executed — the editing sandbox denied
  a loopback listener. It needs one run where loopback is permitted.
- The final `client.session()` snapshot (`matrix_worker.rs:1042-1049`) is
  not a barrier against an SDK refresh still in flight, and an abrupt
  process kill skips it entirely. A rotation that *completed* while the
  worker was alive does reach disk; one still in flight at shutdown may
  not.
- Server-side logout runs **after** `shutdown_client()`, not before as
  the audit's requirement stated — and that is correct, because
  `shutdown_client()` is what drops the other `Arc` owners so
  `Arc::try_unwrap()` can succeed. If `try_unwrap()` fails the code logs
  and skips revocation (`matrix_worker.rs:893-895`) while still clearing
  local state. So revocation depends on an ownership invariant holding,
  and its failure mode is silent-but-logged.

## Root cause to fix as a rule, not as three bugs

Three open findings (3 is adjacent, 4 and 6 are instances) and one
*non*-defect are the same disease: a worker→UI message that does not say
which room or which account it is about. The cure already exists in the
codebase — `RoomMembersAction::Fetched { room_id, .. }`
(`matrix_worker.rs:1006`) carries its room precisely so a late answer for
the wrong room can be dropped.

Make it a border rule: every worker→UI payload whose meaning depends on
the open room or the logged-in account carries **both** identities —
room id *and* the account it was fetched for — and the UI drops any
payload whose identity does not match current state.

Room id alone is not enough. `reset()` zeroes `last_seen_generation`
(`home_screen.rs:2770`) and sets `open_room_id = None` (`:2758`), but the
static queues are not drained, so if the next account opens the same
Matrix room id, a previous account's queued payload passes a room-only
check. This applies to the proposed timeline tag *and* to the existing
`RoomMembersAction`, which is the pattern being copied.

The UI-side identity filter is the load-bearing layer. Worker-side
cancellation checks (Task 5) are best-effort and cannot be made
race-free — see that task. Do not treat them as the invariant.

Known instances of the disease, all four to be covered:
`set_messages` (Task 1), `AccountAction::DisplayName` (Task 2),
`SpaceRoomsAction` (Task 2b), `SendText`/`SendTextAction` (Task 4b).

`MatrixRequest::SendText` (`home_screen.rs:3301`) is correct *today* only
because the worker's single FIFO loop awaits each request to completion,
so a room switch cannot land mid-send. That correctness lives three
functions away from the call site and is written down nowhere there. Tag
it anyway, in the same pass, as latent-trap removal.

## Task 1 — tag the timeline snapshot (finding 4, medium)

`TIMELINE_MESSAGES_QUEUE` is `SegQueue<(u64, Vec<TimelineMessage>)>`
(`matrix_worker.rs:523`); pushes at `:645` and `:652`.

`accept_generation` (`home_screen.rs:2093-2100`) accepts `>=`, and its
doc comment's reasoning is sound — `Event::Signal` and `Event::Actions`
have no mutual ordering guarantee, so `==` would drop whichever arrived
first. Do not change it to `==`.

The gap is its interaction with the optimistic switch: `open_room`
(`home_screen.rs:2848-2896`) immediately swaps header, avatar and
placeholder and clears `messages`, but deliberately leaves
`last_seen_generation` alone (comment at `:2869-2875`). A snapshot
carrying room A's generation therefore satisfies `>=` and renders A's
messages under B's header until B's snapshot arrives.

Change: make the queue element `(RoomId, u64, Vec<TimelineMessage>)`
(or a small named struct — preferred, the tuple is already at the limit
of readability), thread `room_id` through both push sites, and widen
`set_messages` (`home_screen.rs:2712`) to take it. Keep the generation
check exactly as it is and add a room check in front of it: if the
snapshot's `room_id != self.open_room_id`, drop it and return without
touching `last_seen_generation`.

Both checks must stay, and **the room check must run first** — otherwise
a snapshot from another room advances the shared `last_seen_generation`
on its way to being rejected.

The pair still has a hole, and it is not closed by this task: `>=` does
not reject a stale snapshot for a *reopened* room. Open A (gen 1), click
B (gen 2), click A again (gen 3); the queued gen-1 snapshot has a
matching room id and `1 >= 1`, so it renders. What appears is A's own
slightly-stale message list under A's header — cosmetic and
self-correcting when gen 3 lands, strictly milder than finding 4. The
cross-account variant is worse and is handled by the account tag above,
not by the generation.

Closing the same-room hole properly means the UI learning the authoritative
generation from `RoomOpenAction::Opened` and rejecting anything older,
which changes the ordering argument that `accept_generation`'s doc comment
rests on. Out of scope here; record it as a follow-up rather than
half-changing the comparison.

Also update, or the change will not compile: `drain_timeline_messages()`
(`matrix_worker.rs:546-548`) and the call site in
`app_shell.rs:162-164`. Note the codebase uses `String` for room ids,
not an imported `RoomId` type.

Acceptance: (a) open A, click B while an A timeline update is already in
`TIMELINE_MESSAGES_QUEUE` — B's header never shows A's messages;
(b) log out and log in as another account that shares a room id — no
payload from the previous account is applied; (c) A → B → A renders only
A's content (stale-but-same-room is accepted for now, documented, not
silently ignored). Existing `matrix_worker` and `home_screen` tests still
pass.

## Task 2 — tag the display-name answer (finding 6, low/medium)

`AccountAction::DisplayName(Option<String>)` (`matrix_worker.rs:446`,
posted at `:865`) carries only the name;
`home_screen.rs:3310-3312` applies any answer unconditionally.

Change: carry the `user_id` the request was answered for, and in the UI
apply it only when it equals `self.user_id`.

Acceptance: open settings, log out, log in as a different account before
the first request completes — the previous account's name never reaches
the new session's settings panel.

## Task 2b — tag the space-rooms answer (not in the audit's list)

`SpaceRoomsAction` is a fourth instance of the same disease and the
codebase already documents it as a known gap:
`home_screen.rs:2267-2275` says the action carries no space id, that
requests are answered in submission order, and that selecting another
space before the first fetch answers lands an older space's rooms under
the newer space's title. The comment calls the real fix "a worker-side
change outside this pass" — this is that pass.

Change: carry the `space_id` (and the account, per the border rule) on
the action; apply only on a match.

Acceptance: select space A then B quickly — B's title never shows A's
rooms. Delete the "known gap, accepted for the alpha" paragraph once it
is no longer true.

## Task 3 — per-room drafts (finding 3, high) — owner decision made

Decision: **keep one draft per room.** Not "clear on switch."

Composer text is written in three places today:
`SendTextAction::Sent` (`home_screen.rs:3341`), `reset()` on logout
(`home_screen.rs:2804-2805`), and the emoji button, which appends to the
current text and returns early (`home_screen.rs:3288-3289`). The audit's
"exactly two places" missed the emoji path; it does not change the fix,
but it is a third site to keep in mind. `open_room` touches none of
them. The send
guard at `:3300` is only `self.open_room_id.is_some()`, which is true for
whichever room is open *now* — so a draft typed in A is sent to B.

Not clearing the composer before a confirmed send is correct and matches
the Dart original. Keep that. What is missing is a decision about the
draft when the room changes under it.

Change: add `drafts: HashMap<RoomId, String>` to the screen. In
`open_room`, before `self.open_room_id` is reassigned, store the current
composer text under the *outgoing* room id, then set the composer to the
incoming room's stored draft (empty string if none). Clear the whole map
in `reset()` — drafts belong to the account that typed them.

Details that are easy to get wrong:
- store the outgoing draft even when it is empty, or stale text survives
  a round trip A → B → A after the user clears it in A;
- read and store the outgoing text while `open_room_id` still names the
  outgoing room — i.e. before the reassignment at `home_screen.rs:2866`;
- `reset()` must clear the map, not just the visible composer
  (`home_screen.rs:2803-2805`);
- the early return when `visible_rooms().get(index)` is `None`
  (`home_screen.rs:2848-2851`) must stay *before* any draft handling. No
  room transition happened, so the composer must be left alone;
- clicking the already-open room (A → A) is a no-op by construction:
  store A's text, restore A's text. Correct, including the case where the
  user cleared it.

Only two places assign `open_room_id` — `reset()` (`:2758`) and
`open_room()` (`:2866`) — so these two are the complete set of hook
points. Verified, not assumed.

Acceptance: type in A without sending, click B — composer is empty (or
shows B's own draft); go back to A — A's text is there; send from B —
nothing from A is sent; log out and back in — all composers empty.

## Task 4 — never swallow a send (finding 5, medium)

`matrix_worker.rs:1034`: `let Some(timeline) = timeline else { continue };`
posts no action at all — neither `Sent` nor `Failed`. The composer keeps
the text, so nothing is lost, but the user is told nothing.

Change: post `SendTextAction::Failed` with a message naming the cause
(no open room/timeline) instead of `continue`.

Reachable because the UI's `open_room_id` is optimistic: if `OpenRoom`
fails, `OPEN_ROOM` stays empty while the UI still permits Enter. Also
reachable via a `SendText` queued behind a `CloseRoom`.

Safe for the current handler: `home_screen.rs:3335-3348` only expects a
`String`, and `set_lobby_error` (`:2830-2837`) just sets text and shows
the row. It assumes no live timeline, room or successful send. The
composer keeps its text, which is what a retry needs.

Acceptance: a send with no live timeline surfaces an error in the UI.

## Task 4b — tag the send result (latent trap, promoted to a real task)

`SendTextAction` carries no identity at all, so both arms are applied to
whatever is displayed when they arrive. `Failed` can show an error in the
wrong room; worse, `Sent` clears the *current* composer
(`home_screen.rs:3341-3345`) — which, once Task 3 lands, means a
confirmation for room A can wipe the draft the user is typing in B.

So Task 3 and this task are coupled: shipping per-room drafts without
tagging `Sent` trades one draft-loss bug for another.

Change: carry room id and account on `MatrixRequest::SendText`
(`home_screen.rs:3301`) and echo them on both `SendTextAction` arms;
in the UI, clear the composer only for the matching room, and route the
error to the matching room.

This also removes the latent trap the audit flagged: `SendText` is
correct today only because the worker's single FIFO loop awaits each
request to completion (`matrix_worker.rs` request loop), a property that
lives three functions from the call site and is documented nowhere there.

Acceptance: type and send in A, switch to B and start typing before the
confirmation lands — B's draft survives, and A's composer is the one
cleared.

## Task 5 — cancelled subscription still pushes its first snapshot (finding 7, low)

Confirmed still open. Each of the three subscription tasks pushes
`initial` *before* entering the `tokio::select!` loop, so the cancel
token guards only subsequent updates:
`matrix_worker.rs:930-931` (rooms), `:953-954` (direct rooms), and the
spaces task around `:975-980`.

Change: check `cancel.is_cancelled()` after the subscribe call returns and
before pushing `initial`; skip the push and return if cancelled.

**This is best-effort and cannot be made race-free.** Three reasons, all
of them reasons to rely on the UI-side identity filter instead:
- check-then-push is itself a race: the check can see "not cancelled",
  logout can cancel, and the push still happens;
- the loops' `tokio::select!` blocks are unbiased
  (`matrix_worker.rs:933-935`, `:957-959`, `:979-981`), so when
  cancellation and an update are both ready the update branch can win and
  push after cancellation. Add `biased;` with the cancel arm first, plus
  a post-selection cancel check — that narrows it, it does not close it;
- anything already pushed before cancellation stays in the static queue;
  `reset()` does not drain the queues.

So: make the cheap guards (pre-push check, `biased;`, post-selection
check) because they remove the common case, and let Task 1's account tag
be what actually guarantees a previous account's snapshot is never
applied. Fix as correctness, not as a reproduced bug.

## Task 6 — data-directory `expect` (finding 8, low)

`matrix_worker.rs:69`: `.expect("no home directory found for this OS user")`.
Precisely: it panics inside the spawned `matrix_worker_task`, reached
during startup at `matrix_worker.rs:719-723`, so the detached Tokio task
dies and the app loses its worker — the UI process does not necessarily
die with it. "Kills the worker thread" (the audit's phrasing and my
earlier draft's) overstates it; the user-visible result is an app whose
backend is silently gone. Plausible on a restricted Windows service
account; not reproduced.

Change: return an error the login screen can display instead of
panicking. Scope is wider than the one `expect`: `app_data_dir()` also
feeds `sqlite_store_path()`, `session_file_path()`, `install_client()`,
logout cleanup and the final persist, so the fallible result has to be
threaded through all of them.

Noted while reading, not a defect: every worker lock is
`.lock().unwrap()`, so one panic inside any critical section poisons the
mutex and turns every later access into a panic. Relevant when reading a
crash report; no change requested.

## Order of work

1. Tasks 1 + 2 + 2b together — one pattern (room + account tag), one
   review, smallest diff per bug. This is the task that carries the
   border rule; everything after it depends on the account tag existing.
2. Tasks 3 + 4b together, in that order, as one change. Per-room drafts
   without a tagged `Sent` would replace one draft-loss bug with another.
3. Task 4 — small, independent.
4. Tasks 5 + 6 — correctness hardening, unreproduced.
5. Run the finding-1/2 mock-homeserver regression somewhere loopback is
   permitted. Until then, the critical fix is unverified end to end.

Follow-up, not in this pass: the same-room stale-generation hole in
Task 1, which needs the UI to take its authoritative generation from
`RoomOpenAction::Opened`.

## Note for whoever runs a grep sweep

`crates/matrix-ui/src/home_screen.rs.bak-2026-12-10-hover` (2722 lines)
and `theme.rs.bak-2026-12-10-hover` are still present and silently
corrupt any `grep -r` over `src/`. Exclude them or delete them; the audit
marked them safe to delete.
