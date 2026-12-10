# First run of the Makepad UI: four defects `cargo check` could not see (2026-12-09)

The Makepad port existed only as a draft in `examples/makepad-ui-draft/`
that had been `cargo check`ed and never executed. This session promoted
it to a real crate (`crates/matrix-ui`) and ran it. It now opens a
window and renders a working login form.

Every defect below was invisible to the compiler. Makepad's `live_design!`
DSL is *text* at compile time — it is parsed, expanded and applied at
startup — so the entire widget layer is effectively untyped until the
process runs. That is the main lesson for this port: for Makepad code,
"it compiles" carries much less information than it does elsewhere in
this project.

## 1. `#[derive(LiveRegister)]` registers nothing

`app_shell.rs` derived `LiveRegister` on `App`. That derive expands to a
literally empty `impl LiveRegister for App {}` — read
`makepad-derive-live` 1.0.0's `derive_live_register_impl`, which emits
`add("{}")` and nothing else.

So nothing was ever registered: not `makepad_widgets`' own widgets, not
this crate's modules. Replaced with a hand-written impl registering, in
order, `makepad_widgets`, `theme`, `login_screen`, `home_screen`.

Found by reading the macro's source before the first run, not by running.

## 2. `ui: Root { .. }` — instances need angle brackets

```
Error parsing live file app_shell.rs - expected : unexpected token `=`
```

A bare `Root { .. }` is parsed as a property list, so its body expects
`key: value` and chokes on the first child declaration
(`main_window = <Window>`). A widget *instance* is `<Root> { .. }`.
One character class, and the app could not start.

## 3. `link widgets;` is an export, not an import

```
Can't find live definition of View / Button / Label
```

All three DSL blocks opened with `link widgets;`. That statement
*publishes* a file's definitions into the `widgets` link namespace — it
is what makepad's own `button.rs` carries so that `Button` becomes
available to everyone else. Consuming widgets requires the opposite
statement, `use link::widgets::*;`. The draft had the publishing form,
so no widget name was ever in scope.

The two spellings look alike and do opposite things; worth remembering
when writing any new DSL block in this crate.

## 4. `Label` has no `visible` field

```
Apply error: no matching field: visible
```

`Button` carries `#[visible] visible: bool`; `Label` does not (verified
in `label.rs`/`button.rs`). The draft set `visible: false` on the error
label and on all 64 message slots.

The Rust side had the same bug in mirror image: it called
`set_visible(cx, ..)` on label `WidgetRef`s, which silently does nothing
for a widget without the field — so labels were never being hidden
either way, with no error to show for it.

Labels are now hidden by clearing their text, which renders as nothing.
Buttons keep using `visible`. A note at the top of `home_screen.rs`
records the asymmetry.

## Infrastructure: a third devShell

`devShells.default` has no graphics libraries, so Makepad cannot link
against it. `devShells.flutter` does carry `libGL`/X11 — but it exists
only to satisfy `sysprof` and drags a ~60GiB GTK4/GStreamer closure
behind it, the documented cause of two multi-hour out-of-disk incidents.

Added `devShells.makepad` with exactly what makepad-platform 1.0.0
hard-links on Linux desktop — `X11`, `Xcursor`, `GLX`, `asound`,
`pulse`, read off its own `#[link(name = ..)]` attributes rather than
guessed — plus an `LD_LIBRARY_PATH` `shellHook`, without which the
binary links and then dies at startup on `libGLX.so`.

Enter with `nix develop ./nix#makepad`.

## Verified

- `cargo check -p matrix-ui --all-targets`: 0 errors.
- `cargo test -p matrix-ui`: 3 passed — the colour-hash tests, which
  pin the JavaScript `hashCode()` semantics the retired Dart port got
  wrong (`hash |= 0` truncates to int32 in JS and is a no-op on Dart's
  64-bit `int`, so some user IDs got a different avatar colour than the
  mockup).
- `cargo run -p matrix-ui` on niri/Wayland (XWayland, `DISPLAY=:0`):
  window titled "Matrix client" appears, live design loads clean, the
  login form renders, unlocks and accepts input. Confirmed by
  screenshot.

The form unlocking is worth calling out: it starts disabled and is only
enabled by the worker posting `NotLoggedIn` after its startup
session-restore attempt. Seeing it enabled proves `Cx::post_action`
crosses from the Tokio worker thread to the UI thread correctly — the
single riskiest assumption in the whole port design.

## Defect found by running against the real homeserver: room names resolve once and never refresh

On the **first** login every room in the list was titled `Empty Room`.
After killing the app and starting it again — same account, now with a
populated sqlite store — the same rooms showed their real names
(`test room`, `Основной`). That difference is the whole diagnosis.

`MatrixClient::subscribe_rooms` (`crates/matrix-client/src/room.rs`) is
built on `Client::rooms_stream()`, which emits a `VectorDiff` when the
room *list* changes — a room joined, a room left. It does **not** emit
when an already-listed room's state changes. `summarize_rooms` computes
`room.display_name()` at the instant a diff arrives, and that value is
then frozen until the list itself changes again.

On a fresh login the store is empty, so rooms enter the list the moment
sync first reports them — before their `m.room.name`/heroes state has
been processed. `display_name()` therefore returns matrix-sdk's
`Empty` fallback, and nothing ever recomputes it. On a restart the
state is already in the store, so the first snapshot is already
correct, which is why this never showed up before: every test of the
Dart UI ran against a store that a previous session had populated.

**This is a backend defect, not a port regression** — it lives in
`crates/matrix-client`, predates the Makepad work, and would have
behaved identically in the Flutter UI. It is also exactly the class of
bug that only a first-login-on-a-clean-machine test can find.

### Fixed, same day

`room.rs`'s `subscribe_rooms`/`subscribe_direct_rooms` now listen to
**two** trigger sources instead of one, merged in a new
`room_snapshots` helper:

- `Client::rooms_stream()` — the room *list* changed.
- `Client::subscribe_to_all_room_updates()` — a sync response carried
  updates for some room, which is what catches an already-listed
  room's state changing.

Both are treated as bare "something changed" triggers and the snapshot
is re-read from `client.rooms()`, the store being the source of truth,
rather than from a locally diff-applied copy of the list. Two things
fall out of that for free: the diff-apply bookkeeping disappears, and a
*lagged* broadcast receiver stops being an error case — a dropped
update can only ever cost a redundant re-read, never a missed change.
The stream now also ends only when both sources are exhausted, so
either one drying up no longer silently stops updates.

`RoomListService` was reconsidered as the roadmap item suggested and
still not adopted — it remains far more machinery (sorting, paging,
multi-filter) than this flat list needs, and the two-source fix is
about fifteen lines.

The fix turns out to be upstream's own pattern rather than an
invention: `matrix-sdk-ui`'s `SpaceService` spawns an infinite
background task over `subscribe_to_all_room_updates()` for exactly this
reason, which is also why the spaces subscription never had the bug.
That is now recorded in `space.rs` so nobody "fixes" it there too.

**Regression test:** `subscribe_rooms_refreshes_name_without_a_list_change`
syncs a room with no `m.room.name`, subscribes, then syncs the name
event with the room list unchanged, and requires the stream to report
the real name. It was confirmed to **fail** (timeout) against the old
single-source behaviour before being accepted — the bug is otherwise
invisible, since the naive version of this test passes either way.

`cargo test -p matrix-client`: 5 passed.

#### Side effect: `matrix-client` is now clippy-clean

The new code tripped `tail_expr_drop_order` ("will be dropped later as
of Edition 2024") on its `tokio::select!` inside `async_stream::stream!`,
joining two pre-existing hits in `timeline.rs`. The cause was not the
code: the workspace sets `edition = "2024"` *and* enabled the
`rust_2024_compatibility` lint group, which exists to help migrate
**to** 2024. With the migration long done, every lint in it reports
behaviour that is already in effect.

The group was removed from `[workspace.lints.rust]`. Those three were
`matrix-client`'s only warnings, so it now passes
`clippy --all-targets` silently — which matters for 0.1.0's CI item,
since `-D warnings` would have failed on pure noise. The 13 remaining
workspace warnings are all `matrix-ui` dead code for features not yet
wired up.

## Also visible, not yet addressed

Message text is clipped at the right window edge rather than wrapped —
the skeleton's fixed-slot `Label`s have no wrapping or width
constraint. It disappears with the `PortalList` work already scoped in
`ROADMAP.md`'s 0.1.0.

## Not verified

**Sending a message.** Everything up to it now works against the real
homeserver — login, sync, room list, opening a room, and a timeline
showing both a real plain-text message and the "unable to decrypt"
placeholders for encrypted history (expected: E2EE is 0.2.0). Session
restore works too: a restart came back logged in with no login screen.
But the composer has not been exercised, so `SendText` and its
`SendTextAction` round trip are still unproven.

The first login attempt failed with
`failed to build client: error sending request for url (…)` simply
because the test server was not running yet — the expected error for an
unreachable server, not a defect.

---

# Second pass: three-pane layout and `PortalList` (2026-12-09)

The fixed 16-room/64-message slots are gone. `home_screen.rs` was
rewritten around two real `PortalList`s inside a three-pane layout
driven by `theme.rs`'s design tokens, and a new `widgets.rs` module
restyles the stock controls.

The seam the first pass designed for this held exactly as intended:
`set_rooms`/`set_messages` kept their signatures and `app_shell.rs`'s
`handle_signal` call sites were not touched. They now only store data
and request a redraw, because a `PortalList` *pulls* the items it has
decided are visible from inside the parent's `draw_walk`, rather than
being pushed into.

## What the layout is

Rail (`RAIL_WIDTH` 66) | room list (`LOBBY_WIDTH` 290) | room view
(Fill), headers at `HEADER_HEIGHT` 58 — `design/style.css`'s own
`--rail-w`/`--lobby-w`/`--header-h`. Measured off the screenshot the
lobby/rail ratio is 361/82 = 4.40 against the mockup's 290/66 = 4.39,
so the tokens are genuinely driving the layout rather than being
decorative.

The member drawer (`MEMBERS_WIDTH`, the fourth pane) and real rail
navigation are separate roadmap items. The rail's unbuilt tabs are
dimmed, non-interactive labels — "visibly marked, not fake", per the
roadmap's own wording — rather than buttons that would do nothing.

## Four more runtime-only findings

Same lesson as the first pass, four more instances of it.

1. **A `View` emits no input actions unless it has a `cursor` set.**
   `view.rs` guards its entire hit-testing block on
   `self.cursor.is_some() || self.animator.live_ptr.is_some()`. A room
   row without `cursor: Hand` would be silently inert — no click, no
   hover, no error. Found by reading `view.rs` before the run rather
   than by debugging a dead list.
2. **`///` inside `live_design!` breaks the block.** A doc comment
   arrives at the macro as a `#[doc = ".."]` attribute and the live
   parser rejects it with `Unexpected token # in class body`. The
   damage is misleading: the reported error points at the comment, and
   then *every widget defined in that file* is reported missing at its
   use sites. Comments inside the DSL must be `//`.
3. **A live-design `use` is per-file.** Registering `widgets.rs` in
   `live_register` makes its definitions exist, but each `live_design!`
   block still has to `use crate::widgets::*;` for the names to
   resolve. Registration and import are separate steps.
4. **Stock widgets carry their own theme colours as shader
   `uniform`s** (`THEME_COLOR_OUTSET`, `THEME_COLOR_INSET`, the bevel
   palettes), so colouring the surrounding panes leaves every button
   and input looking like stock makepad. `widgets.rs` overrides those
   uniforms — no shader is reimplemented, and the bevel borders are
   flattened to one flat colour per state to match the mockup.

## Fixed in passing

Message text was being clipped at the right window edge. The cause was
not wrapping: `Label` already defaults to `wrap: Word` (verified in
`label.rs`). The fixed-slot labels simply had no width to wrap within.
`width: Fill` on the message labels is the whole fix.

Click handling also got a correctness detail the fixed-slot version
could not have had: a row counts as clicked only on
`finger_up.was_tap() && finger_up.is_over`. A `PortalList` is scrolled
by dragging, which ends in a `FingerUp` over whichever row the pointer
happens to be on, so a bare `FingerUp` would open a random room at the
end of every scroll.

## Verified

- `cargo build -p matrix-ui`, then run on niri/Wayland (XWayland,
  `DISPLAY=:0`): the live design loads with **zero** errors and the
  three panes render in the project's dark theme. Confirmed by
  screenshot.
- No stock-makepad styling remains visible: the composer input, "Send"
  (primary) and "Log out" (standard) all draw from the app palette.
- Workspace warnings are down from 13 to 8, all still `matrix-ui` dead
  code for unwired features.

## Not verified — needs an account with rooms

**The list widgets have never been drawn with data in them.** Row
rendering, the hover and selected templates, scrolling past a
viewport, the timeline, and sending are all still unexercised, because
every run so far has shown an empty room list.

The reason is worth recording: the stored session
(`~/.local/share/matrix-client/session.json`) is for
`@test:voidfun.net`, the owner's own homeserver, so each launch
restored that session and tried to sync against it. The local
loopback test server (`local-server/tuwunel.toml`, 127.0.0.1:6167,
no federation, no TLS) was started during this pass and its stale
`database_path` fixed — it pointed one level above the moved working
tree and would have silently come up on an empty database — but no
account on it has been logged into yet.

Closing this gap needs a local test account with at least one room,
and enough messages in it to scroll — which is also the only way to
actually exercise the `PortalList` swap rather than just compile it.

## Third pass: the room list was never empty

The section above was wrong about the cause, and the way it was wrong
is the useful part.

The app had **no `tracing` subscriber installed at all**. `matrix-sdk`
reports every sync request, response and failure exclusively through
`tracing`, so with no subscriber all of it was discarded before being
formatted, and `RUST_LOG` did nothing — 45 seconds of running produced
zero lines of output. That is why an empty-looking room list could not
be explained: there was no evidence to look at, only the screen, and
the screen was read as "sync returned nothing".

`matrix-ui` now installs a subscriber in `run()` before `app_main`
(`warn` by default, this workspace's own crates at `info`, `RUST_LOG`
overriding wholesale). `tracing-subscriber` was already in
`Cargo.lock` transitively, so this is a new direct dependency, not a
new one in the build closure. Library crates install nothing — only
the binary does.

With logs, the first run answered the question immediately:

```
INFO matrix_ui::matrix_worker: room subscription: 2 room(s) in the initial snapshot
INFO matrix_ui::app_shell: home screen received 2 room(s)
```

Sync worked, the bridge worked, two rooms arrived — and the pane was
blank. The bug was in drawing.

### The defect: `widget_uid()` read while a `RefMut` is held

`HomeScreen::draw_walk` distinguishes its two `PortalList`s by
comparing each draw step's `widget_uid()` against the room list's.
It did so *after* taking `borrow_mut()` on that same step:

```rust
let list_ref = step.as_portal_list();
let Some(mut list) = list_ref.borrow_mut() else { continue };
if step.widget_uid() == room_list_uid {   // always false
```

`widget_uid()` takes a shared borrow of the same `RefCell` to ask the
inner widget for its id. With a live `RefMut` outstanding that borrow
fails — and it returns `WidgetUid(0)` rather than panicking or
returning an `Option`. So the comparison never matched, *both* lists
were drawn as the timeline, and the room list received
`set_item_range(.., messages.len())` — zero rows.

Reading the uid before the borrow fixes it. Two properties made this
expensive: it compiles and runs with no diagnostic of any kind, and
its symptom on screen is identical to "the server returned no rooms".

### What this now verifies

With the fix, the room list renders both of the account's rooms,
including a Cyrillic name — which also confirms the room-name fix from
the first pass against a real server, not just the mock in the test.

Still unverified: hover and selected templates, opening a room, the
timeline, and sending. Clicking could not be synthesised — the app is
an XWayland window under niri, and `xdotool windowactivate` fails with
`XGetWindowProperty[_NET_ACTIVE_WINDOW] failed`, so pointer events
never reach it. Verifying the click paths needs either a real click by
a human or a different approach to input injection; it was not pursued
further here.

### Also fixed

Restoring a saved session discarded its error (`Err(_)`) and wiped the
session from disk. Any failure — including a transient network one —
therefore dropped the user at the login screen with no explanation and
nothing in any log. It now logs the cause. The wipe itself is still
broader than it should be: distinguishing "the homeserver rejected
this session" from "the homeserver was unreachable" needs
`ClientError` to carry that distinction, which it does not yet.

## Fourth pass: the gap above the first room

With rooms finally rendering, two things in the lobby pane were wrong by
inspection.

**A 62px empty band between the "Rooms" header and the first room.** The
cause was `error_label`, a `Label` that is empty whenever there is no
error to show — which is almost always. `height: Fit` on a `Label` fits
the *line box*, not the glyphs, so an empty label is not a zero-height
one; it reserved a full blank line plus its own padding.

The obvious fix, `visible: false` on the label, did nothing at all and
the band did not move by a pixel. Makepad's `Label` has no `visible`
field: `grep visible label.rs` returns zero hits. Both the DSL property
and `WidgetRef::set_visible` through a ref to a `Label` are accepted in
silence and have no effect — the DSL tolerates unknown-to-the-widget
properties, and `set_visible` has a no-op default on the `Widget` trait.
This is the second defect of the same shape as the `widget_uid()` one
from the third pass: an API that answers wrongly instead of refusing.

The label is now wrapped in an `error_row` `View`, which does carry
`visible`, and `set_lobby_error` is the single place that sets the text
and the visibility together so they cannot drift apart.

**Rooms were indistinguishable from each other.** A resting row and the
lobby pane behind it are both `COLOR_SURFACE_CONTAINER`. That is
correct per the design system — a room list is one raised panel, not a
stack of cards — so the rows need a separator rather than a different
fill. Each row now ends in a 1px `COLOR_SURFACE_CONTAINER_LINE` rule.
The row's bottom inset moved from its own `padding` to the label's
`margin` so the rule sits flush against the row's bottom edge; `name`
stays a direct child of the row, because `draw_room_list` reaches it as
`row.label(id!(name))`.

Both verified by screenshot: rows begin directly under the header, and
the two rooms are visibly separate. 21 tests pass.
