# The rail and the lobby, brought to the mockup

2026-12-10, third pass of the day. Closes the visible gap between
`design/` and the port on the two panes that are on screen with no room
open. Verified by screenshot:
`~/Pictures/Screenshots/Screenshot from 2026-12-10 21-41-22.png`.

## The rail

It had five of the mockup's ten controls. It now has all ten: home,
direct, the space circles, a separator, Explore and Add Space, the
spring that pins the rest to the foot, a second separator, feedback,
global search, the inbox, and the account avatar.

- **Icons sit in circles now.** `.rail-avatar--outlined` is a 42px
  circle with a 1px rule and no fill. Without it the rail's icons were
  bare glyphs next to filled avatar discs; the mockup draws one shape
  down the whole rail.
- **The active marker is the mockup's bar**, `.rail-item::before`: 4x24
  against the rail's left edge, with the circle filled
  `--bg-container-hover` and its icon `--primary-main`. It replaces the
  2px underline the port used. The bar is always mounted and merely
  transparent when idle — hiding it would take its 4px out of the row
  and shift the circle sideways whenever the active tab changed.
- **The space list is sized to its contents** (`sync_rail_spaces_height`),
  because the mockup puts Explore and Add Space directly under the last
  space. A `PortalList` that filled the rail pushed both to its foot.
  Past `RAIL_SPACES_MAX_VISIBLE` the list scrolls inside itself rather
  than growing until the bottom group falls off the rail.
- Space and account circles are 42px with 12px bold initials, the
  account's at 15px (`.rail-avatar--user`), and the rail's item spacing
  is the mockup's 8px.

Five of the new controls — Explore, Add Space, feedback, search, inbox
— are **inert on purpose**: faint icon, arrow cursor, no handler. Their
surfaces do not exist (0.6.0 and, for three of them, nowhere in the
roadmap at all). That is the marking language the room header already
uses. Each becomes live with the surface it opens.

## The lobby

- **The title is the mockup's.** `Home`, not `Rooms`; `Direct Messages`,
  not `Direct`. "Rooms" is the *category* inside Home, which is where
  the confusion came from.
- **Rooms sit under a collapsible `ROOMS` heading** (`.lobby-cat-btn`),
  chevron-down when open and chevron-right when shut, hidden on the
  Direct tab — which the mockup lists without a heading — and on
  Settings. Collapsing unmounts the list wrapper, so no row can be
  hovered or clicked while it is shut.

## A trap worth the next reader's time

Both lobby changes landed, built clean, and **did not appear**. The
title still read "Rooms" and the category was absent, because
`sync_lobby_header` and `sync_lobby_category` only run on a *change* of
tab, and the screen opens on Home without one. Whatever the DSL
declares is what a fresh window shows.

The fix is the convention this file already used for the rail marker:
**the opening state is written into the DSL**, and the sync functions
take over from the first change. If a new piece of lobby or rail
furniture ever fails to show up on launch but works after clicking
around, this is why.

## Still not the mockup

Needs data this client does not fetch yet:

- **Unread pills** on room rows and the inbox badge — 0.5.0.
- **The lock icon** on a room row. In the mockup it marks an *invite*
  (`room.kind === 'invite'`), not encryption, and invites are 0.3.0 —
  and currently invisible entirely (`RoomFilter::accepts`).

Needs a pointer, which cannot be synthesised against these XWayland
windows:

- **Hover states** everywhere: the mockup shifts a rail item 2px and
  shows its marker, lightens a room row, and fills an icon button. The
  icon-button hover landed earlier today and is still unverified on
  screen for the same reason.

Not looked at yet, because no room was open in any screenshot: the room
header, the timeline, the composer and the member drawer. Opening a
room needs a click. That is the next comparison to make.

## Verification

`clippy --workspace --all-targets -- -D warnings` clean, 47 tests pass,
`cargo build` clean, the app runs with zero `Error in SVG` lines, and
the screenshot above shows the rail and lobby as described.
