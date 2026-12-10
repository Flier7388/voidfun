# 2026-12-10 — visual passes, the session-wipe fix, and what the first real screenshot showed

Session handoff. Everything below is verified unless marked otherwise.
Evidence screenshot: `reports/2026-12-10-ui-after-visual-passes.png`
(window 930px wide, logged in as `@test:voidfun.net`).

## What landed

Five agent runs, all on `deepseek-v4.1-flash`, all reviewed by diff
against backups and re-verified with clippy + tests locally (agents
report cached sub-second clippy runs; those prove nothing).

| run | what | cost |
|---|---|---|
| rail-rebuild | rail restructured to the mockup: icon tabs, spaces as avatars, user avatar bottom | 4.58 ₽ |
| room-summary-topic | `RoomSummary.topic`, DMs excluded from the plain room list | 0.84 ₽ |
| topic-hash-initials | compile fix, topic in header, `#` icon, `initials()` sigil skip | 2.00 ₽ |
| session-wipe-narrow | the wipe narrowed to real auth rejections | 0.72 ₽ |

`matrix-client` 17 tests, `matrix-ui` 6 tests, clippy clean in both.

### The session wipe is fixed

`matrix_worker.rs` now wipes the session only when
`ClientError::is_auth_rejection()` — `UnknownToken` or `Forbidden`.
Any other restore failure keeps the session on disk and reports the
reason through `LoginAction::Failure`.

**This was not theoretical.** On 2026-12-10 at 01:41 the owner's
homeserver returned a transient `502` on `.well-known`; the old code
deleted the session file *and* the SQLite store, and the live session
was lost mid-verification. `error.rs` has a regression test named for
that incident.

The "session wipe is too broad" entry in ROADMAP's known-open list is
now closed. It was pulled forward from 0.2.0 by the owner's explicit
decision ("закрой её как исключение сейчас") — the roadmap order
otherwise stands.

## What the screenshot shows working

Confirmed on screen, first time: timestamps (`22:02`), member group
counts (`ADMINS — 1`, `MEMBERS — 5`), the selected room as a rounded
inset block with no divider lines, letter avatars as **circles** (the
`border_radius` halving fix holds), rail icon tabs, spaces as rail
avatars, and `initials()` — the account avatar reads `T`, not `@`.

## Open defects, in the order they should be looked at

Four were observed in the screenshot; the fourth turned out not to be a
defect and is struck through below. The remaining three are
observations plus the most likely cause, and the cause is a guess.

1. **The `#` icon renders as a garbled glyph.** Reported by the owner
   ("странные знаки вместо решёток") and visible beside "Основной" —
   it is not a hash, it looks like a few vertical strokes. The icon is
   drawn at `icon_walk: { width: 11.0 }` from `hash.svg`, which is four
   filled rectangles expressed as one `<path>`. Suspicion: at 11px the
   1.9-unit-wide bars of a 24-unit viewBox fall below a pixel and the
   fill rasterises to noise. Try a larger `width`, or thicker bars,
   before assuming the path is wrong. **The same doubt applies to
   `home.svg`**, which also looks off in the rail.

2. **The timeline pane is unusably narrow at 930px.** Sender MXIDs wrap
   to five lines, the composer placeholder reads vertically
   (`M/es/sa/ge`). The member drawer is *wider* than the timeline. The
   three-pane widths need to be weighted so the timeline is the one
   that `Fill`s, and the drawer should probably collapse below some
   width. Not a cosmetic nit — at this width the app is unreadable.

3. **Senders render as raw MXIDs, not display names.** The timeline
   shows `@lor1kos:voidfun.net` where the member drawer, from the same
   server, correctly shows `lor1kos`. `TimelineMessage.sender` is a raw
   user ID; the display name is available and not being used.

4. ~~**An unidentified pink glyph trails most member names.**~~
   **Not a defect — closed 2026-12-10.** The glyph is a 💕 that
   **tuwunel puts into the display name when it creates an account**.
   It is genuine server-side string content, present on every account
   registered that way and absent on `Ada Wong`, which was not. The
   app is rendering exactly what the server sent. `MemberRow`
   (`home_screen.rs:256`) draws only an avatar and a name and has
   nothing else to contribute. Don't go looking for a drawing bug.

## Startup crash: `BadAtom`, roughly every other launch

```
X Error of failed request:  BadAtom (invalid Atom parameter)
  Major opcode of failed request:  20 (X_GetProperty)
  Atom id in failed request:  0x0
```

Four consecutive launches, no screenshots taken, nothing else running:
crash, ok, crash, ok. It happens *before* the window appears; once the
window is up the app is stable. The atom id is `0x0`, i.e. a property
is requested on an atom that was never interned — an XWayland
initialisation race inside Makepad, not in this project's code.

An earlier guess in-session that the screenshot tool caused it was
**wrong**, and is recorded here so it isn't repeated.

Not investigated. For 0.1.0 this means "fails to start about half the
time", which is a release blocker, but diagnosing it is a real
investigation (is it our call or upstream's?), not a small patch.

## Remaining 0.1.0 work, none of it code

- CI must go green — needs the owner to push; the workflow now has a
  `makepad-linux-build` job.
- Windows desktop build, and the Windows half of logout → login.
- Scrolling past 64 messages — needs a room with that much history.
  `local-server/` (tuwunel) is configured but was never started.

## Costs

≈35 ₽ spent this session on polza, ≈138 ₽ left of the 173 ₽ balance.
Model choice is driven by **cache-read price**, not headline rates: one
early run on GLM Flash cost 16.80 ₽, 88% of it cache reads at 3.6 ₽/1M.
DeepSeek flash reads cache at 0.118 ₽/1M and every estimate since has
held.
