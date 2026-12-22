# Joint defect audit with Codex — 2026-12-12

First review of this project by a second model. Codex (`gpt-5.6-luna`,
reasoning `medium`, read-only, no cargo) was briefed on the stack, the
architecture, the five Makepad traps and the whole Known-open list, then
asked to find defects **not** already tracked. Every finding below was
re-read against the code by hand before it was written down; one of
Codex's seven was refuted and withdrawn, and one defect it missed was
found while refuting it.

Nothing here was fixed. No code was touched by either model.

## Correction, before the findings

**Findings 1 and 2 below were already scheduled work, and this report
first claimed otherwise.** Both are 0.2.0 `security` items, open since
2026-12-09: "Access-token refresh actually works" and "Logout revokes
the session on the homeserver". Codex was briefed with the Known-open
list but not with the milestone sections, so it could not have known;
the error in presenting them as new was mine.

What the audit did buy there is still worth the run: **both items' text
had gone stale.** Each one's `matrix-client` half has since been written
and tested, so what remains is narrower and differently located than the
roadmap said — in both cases a single missing call in the worker. Both
items have been corrected in place in `ROADMAP.md`. The findings that
are genuinely new to the project are 3 through 8.

## The pattern worth naming first

Two of the three worst findings are the same shape: **a function in
`matrix-client` exists, carries a doc comment explaining exactly why the
caller must use it, and has no caller at all.** The client crate's API is
ahead of the worker that consumes it, and nothing in the build catches
it — an unused `pub fn` in a library crate is not dead code to rustc.

A sweep for it (every `pub fn` in `matrix-client` with no live caller in
`matrix-ui`, `.bak` files excluded) returns exactly one name,
`subscribe_to_session_updates`. `logout` escapes the sweep only because
the bare word appears in comments and in a DSL id (`settings_logout`);
the method itself is never called. Worth re-running after any change to
the client crate's surface.

## 1. Rotated tokens are never persisted — critical

*Already tracked: 0.2.0's "Access-token refresh actually works". This is
the last remaining piece of it, and not the piece that item described.*

The 2026-12-09 text said the builder never calls
`handle_refresh_tokens()` and login never requests a refresh token.
Both are now done — `client.rs:40` and `client.rs:65`, each with a named
regression test — so the SDK does refresh and retry in-process. The gap
is persistence.

`MatrixClient::subscribe_to_session_updates` (`client.rs:116`) has **zero
production callers**. The session file is written once, immediately after
login (`matrix_worker.rs:791`), and never again.

The function's own doc comment (`client.rs:102-115`) states the
consequence: *"the rotated refresh token replaces the old one
permanently — a caller that persists only the session it saw at login
will eventually restore a dead token and log the user out."*

**Why this is worse than it looks.** The failure compounds with the
session-wipe fix of 2026-12-10, and it compounds *correctly*, which is
what makes it hard to see. Restoring a rotated-away refresh token is a
genuine auth rejection, so `ClientError::is_auth_rejection()` is true, so
the wipe logic does precisely what it was fixed to do and deletes the
session file and the SQLite store. The user is silently logged out and
their local store is gone, and every component behaved as designed.

**Trigger:** leave the client running until the homeserver rotates the
token, then restart. How long that takes is the homeserver's policy, so
this may be rare on `voidfun.net` and routine elsewhere — untested
either way.

## 2. Logout never revokes the session server-side — high, security

*Already tracked: 0.2.0's "Logout revokes the session on the
homeserver", open since 2026-12-09. The client-crate half is now
written and tested; the worker's call is what is missing.*

`MatrixRequest::Logout` (`matrix_worker.rs:849-879`) stops sync,
invalidates the open room, shuts down the client's subscriptions and
clears local state. It never calls `MatrixClient::logout()`
(`client.rs:146`), whose doc comment says it exists because *"clearing
local state alone leaves the access token valid on the server until it
expires."*

So "Log out" removes the session from this machine only. The access
token and the device entry stay live on the homeserver until expiry,
and any copy of that token keeps working.

**Why it was missed, and why the fix is not one line.**
`logout(self)` takes `self` **by value** — deliberately, so that "cannot
be used afterwards" is a compile-time guarantee. The worker holds an
`Arc<MatrixClient>` and therefore *cannot call it* without restructuring
the shutdown path to take the last `Arc` out of the slot and unwrap it.
The API's own safety property is what blocked its use. Any fix has to
order the server call before `shutdown_client()`, and has to keep
clearing local state even when the server call fails — which is what the
doc comment asks for and the reason it returns the error rather than
swallowing it.

This belongs to 0.2.0 (`security`), next to the access-token-refresh
item, which touches the same path as finding 1.

## 3. A draft is sent to the wrong room — high

Deterministic, no race, no timing involved.

`message_input`'s text is cleared in exactly two places:
`SendTextAction::Sent` (`home_screen.rs:3343`) and `reset()` on logout
(`home_screen.rs:2804`). `open_room` (`home_screen.rs:2848-2896`) clears
the timeline, the members, the header and the avatar, and changes the
composer's **placeholder** — never its text. The send guard
(`home_screen.rs:3300`) is only `self.open_room_id.is_some()`, which is
true of whatever room is open now.

**Trigger:** type a draft in room A, do not send it, click room B, press
Enter. The words composed for A are sent to B, with no confirmation and
nothing on screen to suggest it happened.

Deliberately not clearing the composer until the send succeeds is
correct and mirrors the Dart original; what is missing is a decision
about the draft when the room changes under it. Either clear it on
`open_room`, or keep drafts per room (the mockup implies nothing either
way).

This replaces a finding Codex ranked critical for a different reason —
see "Refuted" below.

## 4. Stale timeline under a newly opened room's header — medium

`accept_generation` (`home_screen.rs:2093`) accepts `>=`, not `==`, and
its doc comment gives a sound reason: `Event::Signal` (timeline queue)
and `Event::Actions` (`RoomOpenAction::Opened`) have no guaranteed
ordering relative to each other, so insisting on `==` would drop the
first of the two to arrive.

The hole is the interaction with the **optimistic** room switch.
`open_room` swaps the header, avatar and placeholder and clears
`messages` immediately, but deliberately leaves `last_seen_generation`
untouched. So between the click and the arrival of B's generation, a
snapshot still carrying **A's** generation satisfies `generation >=
last_seen_generation` and is applied — A's messages render under B's
header until B's own snapshot lands.

**Trigger:** open A, click B while a timeline update for A is already in
`TIMELINE_MESSAGES_QUEUE`.

Cosmetic and self-correcting, same family as the tracked spaces flicker.
The fix already exists in the codebase as a pattern: `RoomMembersAction`
carries a `room_id` precisely so a late snapshot for the wrong room can
be dropped, and the timeline snapshot carries no such tag.

## 5. A send can be swallowed silently — medium

`matrix_worker.rs:1010`: `let Some(timeline) = timeline else { continue
};`. On that path no action is posted at all — not `Sent`, not `Failed`.
The composer keeps its text (so nothing is lost) but no error appears and
nothing indicates the message did not go out.

**Trigger:** the UI believes a room is open while the worker has no
`OPEN_ROOM`. Codex's sequence, which I accept: click B, `OpenRoom(B)`
fails so `OPEN_ROOM` stays empty, the UI's own `open_room_id` is set
regardless (it is optimistic), Enter is therefore allowed, and the
request finds no timeline. Also reachable with a `SendText` queued behind
`CloseRoom`.

## 6. A display name is applied without checking which account asked — low/medium

`AccountAction::DisplayName` (`matrix_worker.rs:420`) carries only the
name, and `home_screen.rs:3310` applies every response unconditionally.

**Trigger:** open Settings, log out, log into another account before the
first request completes; the previous account's display name lands in
the new account's settings panel. Verified by control flow only — whether
the window is wide enough to hit in practice is untested.

Same missing tag as finding 4, same existing remedy.

## 7. A cancelled subscription still pushes its initial snapshot — low

The three subscription tasks await their first snapshot and push it
without checking cancellation; the `tokio::select!` against `cancel`
guards only subsequent updates (`matrix_worker.rs:887` and the two
alongside it).

**Trigger:** log out while a subscription's initial call is in flight. The
previous account's room snapshot is pushed after cancellation. Because
`shutdown_client().await` waits for the task, the push lands *before*
`NotLoggedIn` is posted — so whether it is ever visible depends on
whether the UI drains the queue before or after `reset()`. If after, the
previous account's rooms sit in the new session's state until a fresh
snapshot replaces them. Unverified; Makepad's signal/action scheduling
decides it.

## 8. `expect` on the data directory, and the lock cascade — low

`matrix_worker.rs:69` resolves the app data directory with
`.expect("no home directory found for this OS user")`. An environment
with no discoverable home kills the worker thread before the login UI
appears. Unverified as reachable in practice; a restricted Windows
service account is the plausible case.

Also noted while checking Codex's panic sweep: every lock in the worker
is `.lock().unwrap()`, so a single panic inside any critical section
poisons that mutex and turns every later access into a panic. Not a
defect on its own — worth knowing when reading a crash report.

## Refuted

**Codex's finding 2, "a queued send can be delivered to the wrong
room", withdrawn.** Its claim was that `SendText` carries no `room_id`
(`home_screen.rs:3299`) and the worker resolves the timeline from the
global `OPEN_ROOM` at processing time (`matrix_worker.rs:997`), so
switching rooms before the worker reaches the request would misdeliver
the message.

It cannot. `submit_async_request` (`matrix_worker.rs:314`) pushes into a
single FIFO `unbounded_channel` (line 306); the loop processes requests
serially and awaits each to completion including the send itself
(line 1011); and **every** mutation of `OPEN_ROOM` happens inside that
same loop (`close_open_room()` at 574, 858, 1001; the write at 597,
inside the awaited `open_room`). A room switch therefore enqueues
`OpenRoom` *behind* the pending `SendText` and cannot change `OPEN_ROOM`
mid-send. Codex accepted this and withdrew the finding.

The untagged request is still a latent trap — it is correct only
because of a property three functions away, and nothing states that
dependency at the call site — but it is not a live defect.

## Categories that came back empty

Reported as clean, and I agree after checking:

- **The trap-1 shape** (`borrow_mut()` held across `widget_uid()` or
  another widget call) appears nowhere else in live sources; the portal
  code reads UIDs before borrowing.
- **Panics from real data** beyond finding 8: none. Every other
  `unwrap`/`expect` in `crates/*/src` is either a mutex lock or inside
  `#[cfg(test)]`.
- **Timeline lifetime in `matrix-client`**: the explicit cancellation
  path is correct; finding 7 is the only gap.
- **The icon pipeline in `tools/`**: nothing actionable beyond the
  parser traps already recorded.

## Notes on running Codex

- It stalled once in a way worth remembering: a session that had just
  finished a small review answered a large new briefing with a single
  word, `Resolved.`, apparently still anchored to the previous task. A
  fresh session with the same briefing worked. **Give a new task a new
  session.**
- The initial audit call exceeded the 120s MCP tool limit and was moved
  to the background, finishing on its own. Expect that for whole-repo
  reads and do not re-issue the call.
- It reports its own identity as "GPT-5" because that is what Codex's
  base instructions say; the real model is in
  `~/.codex/sessions/.../rollout-*.jsonl`. No model is pinned in
  `~/.codex/config.toml`, so the default applies — `gpt-5.6-luna` today,
  and liable to change under you without notice.
- `.bak` files in `crates/matrix-ui/src/` silently pollute any
  `grep`-based sweep: `home_screen.rs.bak-2026-12-10-hover` is 2722
  lines of near-identical code and made a dead function look called.
  They were already marked safe to delete.
