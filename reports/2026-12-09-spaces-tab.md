# Spaces tab: the rail's third live tab (2026-12-09)

ROADMAP 0.1.0-alpha item: *"Live room/space navigation: rail tabs and
space selection."* The worker half was already written and unused
(`MatrixRequest::FetchSpaceRooms`, `SPACES_QUEUE`,
`drain_spaces()`); this pass wired the UI half onto it, in
`crates/matrix-ui` only.

Verified against:

```
nix develop ./nix#makepad --command cargo clippy -p matrix-ui --all-targets -- -D warnings
nix develop ./nix#makepad --command cargo test -p matrix-ui
```

Both clean (3/3 tests). Not verified on screen — synthesised clicks
don't reach the app's XWayland window, so a human click-through is
still needed: the spaces list, a drill into a space, Back, and the
other space.

## Shape of the feature

- `spaces_tab` is a real `RailTab` now; `settings_tab` stays
  `RailTabPending` (dimmed, non-interactive) per the roadmap's
  "visibly marked, not fake".
- `LobbyTab` gained a `Spaces` variant; the enum doc's "unimplemented
  tab cannot be represented as selected" property now rests on
  `Settings` alone.
- `App::handle_signal` drains `drain_spaces()` into
  `HomeScreen::set_spaces` exactly like rooms and direct rooms (the
  `let _ = drain_spaces();` discard is gone; only
  `drain_back_pagination_status()` is still discarded).
- The Spaces tab is two-level: with no space selected the lobby pane
  lists the account's spaces; tapping one sends `FetchSpaceRooms` and
  the same list re-renders to that space's child rooms (empty list +
  "Loading..." while the hierarchy pages are fetched). Child rooms
  open like any other room row. This matches the mockup's own model
  (`design/script.js`'s `renderLobby`: picking a space retitles the
  lobby header to the space's name and lists its rooms).

## Decisions made here (owner may want to re-shape)

1. **Back button in the lobby header.** Picking a space otherwise
   strands the user in its child rooms. A hidden-until-drilled
   `<MxButton> { text: "Back", visible: false }` sits left of the
   lobby title; it is the only way back to the space list besides
   logout. Button (unlike `Label`) really has `visible`, and a hidden
   button is skipped by `draw_walk` (makepad `button.rs`'s
   `if !self.visible`), so it takes no header space until shown —
   checked in the 1.0.0 source before writing the DSL.
2. **Drill state survives switching tabs.** Leaving to peek at Direct
   and returning to Spaces keeps you in the space; only Back and
   `reset` clear it. Alternative (reset on every entry to the tab)
   was rejected: it makes other spaces unreachable from within the
   tab without also losing your place.
3. **Space rows are stored as `RoomSummary` rows.** The room list
   draws exactly one row shape and every index must go through
   `visible_rooms()`; a space is the same `{room_id, display_name}`
   pair, so the snapshot is converted once at the drain boundary
   (`set_spaces`). The safety property — a space's ID never reaches
   `OpenRoom`, which would try to open a timeline a space doesn't
   have — lives in `activate_row`, the single row-tap dispatch: on
   the space list a tap drills in, everywhere else it opens a chat.
   `selected_space` keeps the honest `SpaceSummary` type.
4. **`space_fetch_pending` flag** so the empty-state line says
   "Loading..." during a fetch (up to ten hierarchy round trips,
   `MAX_HIERARCHY_PAGES`) instead of the misleading "No rooms in
   this space yet."

## Known gap, accepted for the alpha

`SpaceRoomsAction` carries no space ID, so an answer cannot be
matched to its request. The worker answers requests strictly in
submission order (its `while let Some(request) = ...recv()` loop is
sequential), but *Back + into another space before the first fetch
answers* can briefly show the older space's rooms under the newer
space's title until the newer fetch lands and replaces them.
Fixing it properly means tagging the response — a worker-side change,
left out of this pass. Documented on `set_space_rooms`.

## Worker-side touch-ups

- `#[allow(dead_code)]` removed from `SpaceRoomsAction` — its reader
  now exists. The enum-level allow on `MatrixRequest` stays:
  `RestoreSession`, `StopSync`, `FetchAccountDisplayName`,
  `FetchRoomMembers` and `CloseRoom` still have no caller, and that
  allow covers the whole enum. Its comment now records that
  `FetchSpaceRooms` left the list.
- Nothing deleted; no dependencies added; no other crate touched.
