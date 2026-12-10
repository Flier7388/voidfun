# The space scroll bar, the settings dialog, and a Soon tip

2026-12-10, fourth pass. Three things the owner asked for after seeing
the rail and lobby on screen.

## The space list's scroll bar

Two spaces drew a scroll bar over empty rail. The height arithmetic was
not the cause, and no height would have fixed it:

```rust
// portal_list.rs:312
self.view_window = visible_items.max(4) - 3;
```

With two items visible that is `max(2,4) - 3 == 1`. The list concludes
it is showing one item of two, so `total_views` is 2, so the bar is
visible — **at any height**, unless the list is tall enough for three
phantom rows past its contents.

So the bar is sized from Rust instead: `0.0` while the spaces fit in
what the rail has left, the widget default once they genuinely do not.
The height itself now comes from the window height
(`RAIL_FIXED_HEIGHT` subtracted) rather than a fixed cap, so the list
grows with the window and only scrolls when it must — which is what
the mockup's `overflow-y: auto` means.

Verified on screen: two spaces, no bar.

## Settings is a dialog now

The account avatar opened a pane swap; the mockup has a modal
(`#settingsOverlay`). It is one now: a scrim over the window with a
560x330 panel — section list on the left (Account live, Appearance,
Notifications and Voice & Video drawn inert, Logout below a rule),
account avatar, display name and MXID on the right, and a ✕.

Two layout findings, both cost a build each:

- **A hand-rolled overlay cannot cover the window from inside a
  `Right` flow.** An absolutely positioned `View` with `Fill` sizing
  resolved against the turtle's remainder, not the window: the scrim
  covered the rail and lobby only and clipped the dialog.
- **Makepad's own `Modal` is the right widget** — it draws into an
  overlay draw list, sweep-locks the window so clicks cannot fall
  through, and closes on Escape or a click outside. But it is `Fill`
  by `Fill`, so as a child of the `Right` flow it *took width from the
  panes* and squeezed the room pane.

The root is therefore `flow: Overlay` with two children: `panes`,
holding the three panes in a `Right` flow, and the dialog. Every id
path under the panes gained a `panes.` prefix.

`LobbyTab::Settings` survives as the "dialog is open" state, so the
rail still marks the avatar and opening it still triggers the
display-name fetch. Closing returns to the view it was opened over
(`tab_before_settings`), rather than dropping the user on Home.

## The Soon tip

Every control that is drawn but has no surface behind it — five on the
rail, four in the room header, attach in the composer, three sections
in the dialog — now raises a small `Soon` label on hover, anchored to
the control's own rect (which the hover event carries), flipping to
the control's left near the window edge.

It reads **Soon**, in English, because every other string in this UI is
English. One word to change if that is wrong.

A `View` only reports hover if it has a cursor spec at all, so the
inert controls gained `cursor: Default` — the arrow they already drew,
which changes nothing visually.

## Verification

`clippy --workspace --all-targets -- -D warnings` clean, 47 tests pass,
`cargo build` clean, and the app runs with the panes, rail and lobby
drawing correctly after the root was restructured
(`~/Pictures/Screenshots/Screenshot from 2026-12-10 23-04-19.png`).

**The dialog and the Soon tip are unverified on screen.** Both need a
click or a pointer, which cannot be synthesised against these XWayland
windows. The dialog's *contents* were seen rendering correctly in an
earlier build that mounted them unconditionally; what has not been
seen is the `Modal` version in place.

## Found on the way

**An unreachable homeserver leaves a blank window.** While
`voidfun.net` was refusing connections, the restore failed, the
session was correctly kept — and nothing was mounted at all, because
the login screen is only shown on a `NotLoggedIn` action that this
path never emits. Recorded under Known open in `ROADMAP.md`. The app
has no offline state; it needs one.
