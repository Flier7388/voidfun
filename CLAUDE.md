# Matrix client — orientation

Read this before exploring. It exists so a fresh session does not have
to rediscover the layout, the build commands, or the traps.

## What this is

A Matrix client. Rust backend on `matrix-sdk` 0.20.1, UI in **Makepad**
(`makepad-widgets = "1.0.0"` from crates.io — deliberately *not*
robrix's git fork; `deny.toml` sets `sources.allow-git = []`).

Target is **0.1.0-alpha**. `ROADMAP.md` is the task list and the source
of truth for what is and isn't done; `ROADMAP.ru.md` is its translation
and currently lags behind. Every finished piece of work gets a dated
report in `reports/`.

## Layout

```
crates/matrix-core      domain types shared by everything
crates/matrix-client    matrix-sdk wrapper (login, sync, rooms, timeline)
crates/matrix-storage   matrix-sdk-sqlite store + session persistence
crates/matrix-ui        the Makepad app  <- most UI work happens here
crates/feedback-dto     shared DTOs
                        (the OLD Dart UI lived in `flutter/` until
                        2026-12-10 — deleted, recoverable from git
                        history; Rust comments still cite it as the
                        spec it was)
nix/flake.nix           devShells (see below)
git/                    four reference Matrix clients, read-only prior art
design/                 the visual spec the theme tokens come from
```

`crates/matrix-ui` key files: `app_shell.rs` (root `live_design!`,
login/home switch, the signal drain), `home_screen.rs` (three-pane
layout, both `PortalList`s), `login_screen.rs`, `matrix_worker.rs`
(Tokio↔UI bridge), `theme.rs` (all colour/metric tokens), `widgets.rs`.

The package is `matrix-ui` but the **binary is `matrix-client`** —
`cargo build --bin matrix-ui` fails.

## Building and running

**`--workspace` always needs `./nix#makepad`.** The plain `./nix` shell
lacks the X/audio libs Makepad links against, so anything that *links*
`matrix-ui` fails there — including its test binary, which is why
`cargo test --workspace` in `./nix` dies with `cannot find
-lXcursor/-lX11/-lasound/-lpulse` and not with a test failure:

```
nix develop ./nix#makepad --command cargo test --workspace
nix develop ./nix#makepad --command cargo clippy --workspace --all-targets -- -D warnings
nix develop ./nix#makepad --command cargo build
nix develop ./nix#makepad --command ./target/debug/matrix-client
```

The plain `./nix` shell is fine for the non-UI crates
(`cargo test -p matrix-core -p matrix-client -p matrix-storage`) and for
`cargo clippy -p matrix-ui` — checking doesn't link. CI must use the
makepad shell for the workspace-wide steps.

That shell is needed **at run time too, not just to build** — outside it
the binary panics with `can't load LibEGL`.

`./nix#flutter` still exists but has nothing left to build since the
Dart UI was deleted on 2026-12-10; it was kept out of that change on
purpose, so removing it is a separate, deliberate edit to `flake.nix`.

Don't merge the devShells. `./nix#flutter` is heavy (GTK/GStreamer);
mixing it into everyday use caused repeated disk-full incidents.

## Traps that have already cost real time

**The live DSL is parsed at run time.** "It compiles" tells you almost
nothing about the UI. Verify by running and taking a screenshot.

**Makepad answers wrongly instead of refusing.** Four defects of this
shape have already been found and fixed, and every one of them looked
like deliberate design on screen:

- `WidgetRef::widget_uid()` goes through the same `RefCell` as
  `borrow_mut()`. Call it while holding a `RefMut` and it returns
  `WidgetUid(0)` — no panic, no `Option`. This made the room list draw
  zero rows for days.
- `Label` has no `visible` field at all. `visible: false` in the DSL and
  `set_visible` through a ref to a `Label` are both accepted in silence
  and do nothing. Wrap it in a `View` when it needs hiding.
- **`border_radius` is HALF the visual radius.** `Sdf2d::box()`
  (`makepad-draw/src/shader/std.rs`) computes
  `max(abs(p - size) - (size - 2r), 0)` and then subtracts `2r`, so a
  circle out of an NxN box needs `N/4`, not `N/2`. Passing `N/2` makes
  `size - 2r` negative and the quad degenerates into a **diamond** —
  which is exactly how every letter avatar in the app rendered on
  2026-12-10 until it was caught by screenshot.
- **Several disjoint subpaths inside one `<path>` can silently go
  missing. Give each separate shape its own `<path>` element.**
  Established 2026-12-10 by experiment, after three wrong guesses cost
  real money. What was measured, and nothing beyond it:
  - `hash.svg` as one `<path>` with four closed, disjoint,
    same-wound subpaths (`M…Z M…Z M…Z M…Z`) drew **only two of the
    four**. The crossbars vanished; small diagonal stubs appeared at
    the joins. On screen it reads as a deliberate pair of slashes, not
    as a defect — which is why it survived a whole session.
  - The same four shapes as four separate `<path>` elements draw
    correctly.
  - A ring — outer contour plus a reverse-wound inner contour, two
    subpaths in **one** `<path>` — draws correctly, hole and all. So
    the rule is not "only the last subpath wins", and counters do not
    need splitting.
  The mechanism is unknown and guessing at it is what cost the money.
  Ruled out by test: the path data itself, `H`/`V` shorthand, and
  sub-pixel bar width.
- **`viewBox` is ignored, so an icon is scaled by its own ink.**
  `parse_and_cache_path` takes the bounding box from the path geometry
  and `hull`s it across every `<path>`; nothing ever reads the
  `viewBox`. `icon_walk: {width: 19.0}` therefore means "make this
  icon's *ink* 19px wide", not "draw this 24px icon at 19px". Material
  Symbols fill anywhere from 160 to 800 units of their 960 canvas, so
  dropped in as-is they render at visibly different sizes — the plus
  half again too big beside the compass, and `more_vert` (160 wide,
  640 tall) would come out 76px tall. Every icon in
  `resources/icons/` therefore opens with a zero-area `<path>` across
  the canvas corners, which draws nothing and fixes the bounding box
  to the full canvas. **Any new icon needs that marker**, or it will
  quietly be the wrong size.
- **`parse_svg_path` does *not* handle the full SVG command set.** An
  earlier version of the line above said it did; that was wrong, and
  2026-12-10's Material Symbols import disproved it. The `Cmd` enum in
  `makepad-draw/src/icon_atlas.rs` has Move, Hor, Vert, Line, Cubic,
  CubicSmooth, Arc, Quadratic and Close — **there is no smooth
  quadratic (`T`)**, which Material Symbols use constantly. One `T`
  fails the whole file with `Error in SVG Path Unexpected character 84
  - T`, then `No SVG path tag found`, and the icon is silently absent;
  with enough of them the window comes up blank. Any icon from an
  outside set has to be re-emitted as absolute `M`/`L`/`C`/`Q`/`Z`
  first. The converter that did it is
  `reports/2026-12-10-material-symbols-icon-set.md`'s
  `normalize_path.py`.
- **The room-row icon was transcribed at the wrong size.** `design/
  style.css`'s `.room-avatar .icon` is 15px; the port used 11px. When an
  icon looks wrong, check the mockup's own size rule before touching
  geometry.
- **The icon loader is not resvg.** `resvg`/`usvg` *are* in the
  dependency tree (via `makepad-vector`), but only for fonts — do not
  conclude from `cargo tree` that SVG features are supported.
  `draw_icon`'s `svg_file` goes through makepad's own HTML parser in
  `makepad-draw/src/icon_atlas.rs`, which walks the document and reads
  **only `<path d=...>`**, filling it. `<line>`, `<circle>`, `<rect>`
  and `<polyline>` are skipped in silence, and stroke attributes are
  ignored entirely. An icon authored as a stroked outline therefore
  renders as a filled blob or as nothing at all. Author icons as
  closed, filled `<path>` shapes only.

Assume more of these exist. When a widget change has no visible effect,
suspect the API before suspecting your logic — and verify a library's
behaviour by reading the code path that consumes your input, not by
checking that a capable-looking crate is in the tree.

**`height: Fit` on a `Label` fits the line box, not the glyphs.** An
empty label still occupies a full line.

**Logging.** `matrix-sdk` emits everything through `tracing`. The
subscriber is installed in `matrix-ui/src/lib.rs`'s `init_tracing`;
without it `RUST_LOG` does nothing whatsoever. Default is quiet; set
`RUST_LOG` to override.

## Operational constraints

- **Don't probe the owner's homeserver** (`voidfun.net`) without asking.
  A stored session for `@test:voidfun.net` exists and the owner has
  authorised using it for verification; that does not extend to
  fetching arbitrary endpoints.
- **Local git exists since 2026-12-22** (the project moved to
  `~/ai/code/matrix`; `git/`, `graphify-out/` and Windows builds are
  ignored). Since 2026-12-22 local `main` tracks GitHub `origin/main`
  (`Flier7388/voidfun`): publishing is a plain fast-forward push, done by
  the human (`/push` in the bot, or `git push`); agents never push. QA
  screenshots with a real server's members stay local (`.git/info/exclude`).
  Commits carry `Co-Authored-By: Claude Opus 5 <noreply@anthropic.com>`.
- `/disk/D` is abandoned — a half-broken Windows partition that stopped
  accepting writes. Read-only if at all.
- **Don't run Nix GC preemptively.** Only when actually blocked.
- The owner's desktop is `DISPLAY=:0`, a real session under niri. App
  windows are XWayland. Screenshots work:
  `niri msg action screenshot-window --id N`, output lands in
  `~/Pictures/Screenshots/`.
  **Clicks, hover and the wheel CAN be driven** (established
  2026-12-17; this line used to say they could not): `tools/xev.py`
  sends `XSendEvent` with explicit coordinates straight to the X
  window. Run it as `nix shell --impure --expr 'with import
  (builtins.getFlake "nixpkgs") {}; python3.withPackages (p:
  [p.python-xlib])' --command python3 -I tools/xev.py <xid>
  m:X:Y c:X:Y:BUTTON s:SEC` (button 4 = wheel up, 5 = down). Get
  `<xid>` from `xdotool search --name '^Matrix client$'`. Event
  coordinates are screenshot coordinates minus the 32px niri title
  bar. Plain `xdotool click` / `click --window` do NOT reach: the
  first is XTEST, which niri does not route, the second takes its
  coordinates from a stale `XQueryPointer`. Always confirm a test
  reached the window with a positive control (hover a row, scroll the
  timeline) before trusting an unchanged screenshot. Keyboard input is
  untested.
- Power outages make the owner's Windows machine unavailable at random;
  lean on CI rather than asking for manual verification there.

## Writing tasks for opencode agents

The owner funds these runs out of a student stipend and the balance has
hit zero once already (2026-12-10). **Context size is the entire cost**,
not the model's headline rate: a forty-line change cost 6.9M tokens of
cache reads because the agent was told to "take a screenshot" and spent
the run guessing at `niri msg action screenshot-window` flags before
dying on an empty balance.

So:

- **Never put screenshotting or running the app in an agent's task.**
  Their acceptance criterion ends at clippy + tests + build. Visual
  verification is the orchestrator's job and costs nothing.
- **Name the files to read, and forbid the rest.** An agent that
  explores the repo re-bills the whole context every iteration.
- If a task needs no Rust at all (authoring assets, say), say so
  explicitly — "Rust не трогать, тестов не писать" — or the agent will
  invent work to do.
- Commit (or back the target files up) before every run, and
  **a run that exhausts the balance dies wherever it was**, leaving the
  tree half-edited.

The screenshot incantation, for the orchestrator's own use:
`niri msg action screenshot-window --id N --write-to-disk true`, output
in `~/Pictures/Screenshots/`. The `--path` form is unreliable.

## Division of labour

The owner **does not write Rust**. They own the visual design and the
project direction; implementation is yours. Placeholder "Not
implemented yet" tabs are acceptable for the alpha — don't rush to fill
them. When a visual decision is genuinely theirs (row height, whether a
feature ships in the alpha), ask instead of choosing.

**The app fails to start about half the time**, with
`X Error ... BadAtom ... X_GetProperty ... Atom id 0x0`, before the
window appears. An XWayland race in Makepad's startup, not ours; once
the window is up it is stable. If a launch produces no window, just
launch again — do not go looking for a regression you did not cause.

## State as of 2026-12-16

The **border rule** is in the code and is the thing to keep: a
worker→UI payload whose meaning depends on the open room or the
logged-in account carries a `SESSION_EPOCH` (bumped only in
`install_client`/`shutdown_client`) *and* the room/space it answers
for, and the UI drops a payload that matches neither. Four of the
audit's findings were instances of its absence; all four are closed
(`reports/2026-12-16-border-tags-and-per-room-drafts.md`). Room id
alone is not enough — `reset()` does not drain the static queues, so a
previous account's payload passes a room-only check whenever the next
account opens the same room id. Add the tags to any new response.

Composer drafts are per room (`Drafts` in `home_screen.rs`), kept in
memory, dropped on logout. The logic is a plain struct on purpose: the
composer needs a `Cx`, its rules do not, and that is what made them
testable.

A second pass the same day closed two more: the silently swallowed
send (`SendText` now carries the room the UI meant, and a mismatch with
the worker's own `OPEN_ROOM` is reported instead of being sent to
whatever that was) and the `expect` on the data directory, which now
falls back to a temporary one. A third pass closed the last one, the cancelled
subscription's initial snapshot: the three subscription queues carry
`Tagged { epoch, value }` too. **All eight audit findings are now
closed.**

The epoch filter sits in front of every room-list snapshot and was
seen working on screen on 2026-12-16 (login, two rooms, two spaces, one
DM). If the lobby ever comes up empty after this date, suspect
`sync_session_epoch`/`set_rooms` first. The epoch is adopted from the
worker in `handle_signal`, *not* from `LoginAction::Success` — an
earlier draft did the latter and would have emptied the room list,
because actions and signals have no mutual ordering and these
subscriptions push again only on a change.

The 2026-12-13 session regression (`matrix_worker::session_tests::worker_session_lifecycle`,
a loopback mock homeserver) **has now actually run and passed** — it had
never executed when that report was written, because the editing sandbox
denied a listening socket. Loopback works here, so that test is ordinary
from now on.

The palette is Arctic Mint since 2026-12-15 (`theme.rs`); `login_screen.rs`
was outside that pass, so check it against the mockup before trusting
its colours.

## State as of 2026-12-12

**`reports/2026-12-12-joint-audit-with-codex.md`** is the first review
of this project by a second model (Codex, `gpt-5.6-luna`, read-only).
Eight defects stand, none fixed; one of its findings was refuted and
one it missed was found while refuting it. Read it before touching the
worker/UI boundary — three of the eight live there, and all three are
the same missing tag: a response that does not say which room or which
account it answers for. `RoomMembersAction` is the pattern that gets it
right.

Two of its findings turned out to be 0.2.0 `security` items already
open since 2026-12-09 (unpersisted token rotation, unrevoked logout).
Both items' text was stale — each one's `matrix-client` half is now
written and tested, and only the worker's call is missing — and both
have been corrected in `ROADMAP.md`. The general trap: **an unused
`pub fn` in a library crate is not dead code to rustc**, so a function
can carry a doc comment explaining why you must call it and have no
caller at all.

A sweep for that, worth re-running after any change to the client
crate's surface — and note `.bak` files in `crates/matrix-ui/src/`
silently pollute it:

```
for fn in $(grep -rhoP '^\s*pub (async )?fn \K\w+' crates/matrix-client/src/*.rs | sort -u); do
  n=$(grep -rn --include=*.rs "\b$fn\b" crates/matrix-ui/src/ | grep -v '\.bak' | wc -l)
  [ "$n" = 0 ] && echo "NEVER CALLED: $fn"
done
```

## State as of 2026-12-10

**`reports/2026-12-10-handoff.md` is the handoff before it**, and it maps the four passes of that day, the traps each
one turned up, what is left open and why each open item is stuck.
The next obvious piece of work named there is per-sender avatars in
the timeline.

The rest of this section is the earlier history of the same day, kept
because the handoff summarises rather than repeats it.

`reports/2026-12-10-readability-pass-and-the-icon-subpath-trap.md`
was the handoff before it. The earlier
`2026-12-10-visual-passes-and-session-wipe.md` holds the evidence
screenshot and the defects that report opened; three of its four are now
closed. The section below describes 2026-12-09 and is kept for history.

Four agent runs landed the mockup's rail (icon tabs, spaces as
avatars, user avatar at the bottom opening settings), room topics,
message timestamps and grouping, member group counts, and `initials()`
skipping Matrix sigils. All verified on screen except the room topic,
which no test room has set.

**The session wipe is fixed** and the matching known-open entry in
`ROADMAP.md` is closed: a restore failure now clears the session only
when `ClientError::is_auth_rejection()` is true. It was pulled forward
from 0.2.0 after a transient `502` destroyed a live session on
2026-12-10.

A second run of 2026-12-10 closed three of the four defects that
screenshot showed: the three-pane widths now evict the member drawer and
then shrink the lobby to keep the timeline above a 420px minimum
(`pane_layout()` in `home_screen.rs`), `TimelineMessage` carries the
sender's display name so the timeline no longer shows raw MXIDs, and the
`#` icon had two independent causes — an 11px transcription of a 15px
mockup rule, and the disjoint-subpath trap above. The fourth was not a
defect: the glyph trailing member names is the 💕 tuwunel writes into a
display name at registration. Day separators between message groups
landed after that, pulled forward from 0.4.0 by the owner.

Three more passes landed later on 2026-12-10, each with a report:
hover on the live icon buttons, the rail and lobby brought to the
mockup (ten rail controls, outlined circles, the mockup's active-tab
bar, `Home`/`Direct Messages` titles, the collapsible `ROOMS`
heading), and **the icon set replaced with twenty Material Symbols**
(Apache-2.0, `resources/icons/LICENSE`). Converters live in `tools/`.

Open: nine of the twenty icons (`check`, `chevron-down`,
`chevron-right`, `dots`, `link`, `lock`, `phone`, `pin`, `x`) are not
wired into any DSL and have never been on screen. They parse without
error, which is weaker than having seen them; `dots` carries the
disjoint-subpath split. Wiring them belongs with the widgets that need
them. The owner's own generated set in `svg/` is stroke-based and will
not render as authored.

`BadAtom` is still undiagnosed and is an 0.1.0 blocker in substance.
`ROADMAP.md`'s dated audit of `design/` now carries a tracked list of
what is still not the mockup, and why each item is stuck (needs server
data, needs a pointer, or was never compared because no screenshot had
a room open).

## State as of 2026-12-09

Working and verified against the real server: login, sync, the room
list renders real rooms with correct names, the three-pane layout.

Unverified because clicks can't be synthesised: opening a room, hover
and selected row states, the timeline, scrolling past 64 messages,
sending. These need a human click.

`clippy --workspace --all-targets -- -D warnings` is clean as of
2026-12-09. The `#[allow(dead_code)]`s in `matrix_worker.rs` and
`theme.rs` are not debt-hiding: those request variants and actions are
implemented worker-side and only lack a UI caller (spaces, member list,
profile, avatars — all deferred). Drop each allow when its caller lands;
don't delete the code.

Known open items beyond `ROADMAP.md`: the session wipe on
a failed restore is too broad (needs `ClientError` to distinguish auth
rejection from transport failure); two unexplained `404 M_NOT_FOUND`
errors on every startup; CI yml not yet updated for Makepad;
`nix/flake.nix` uses deprecated `xorg.libX11`/`libXcursor` names.
Avatars in room rows are deferred to after the alpha, by the owner's
decision.

<!-- tgbots:collab:begin -->
## Совместная работа агентов (tgbots)

Эта папка работает в режиме `collab`: Claude Code и Codex делают задачи через
Telegram-бота одновременно, и каждый — в своей ветке. Правила:

1. **Своя ветка, своя рабочая копия.** Агент работает в `tgbots/data/worktrees/<папка>/<агент>`,
   ветка `tg/<агент>`. В основную папку и в ветку `main` агенты не пишут; сливает только бот.
2. **Перед началом прочитать `context` в задаче** — это чужие изменения, уже подтянутые в ветку.
   Изменения интерфейсов, форматов данных и зависимостей из `api_changes` обязательны к учёту.
3. **Чужие занятые файлы не трогать.** Список приходит в задаче; нужно изменить — сообщить
   статусом `blocked` с полем `need`.
4. **Коммитить в своей ветке простыми командами:** `git add <пути>`, затем
   `git commit -m "T12: что сделано"`. Если git недоступен (песочница) — не повторять,
   бот закоммитит оставшиеся правки от имени агента.
5. **Запрещено:** `push`, `reset --hard`, `rebase`, `checkout` других веток, `merge`,
   `--force`, правка истории, удаление чужих веток.
6. **Последняя строка ответа — JSON-результат** одной строкой:
   `{"v":1,"type":"result","id":"T12","from":"<агент>","status":"done|blocked|failed","commit":"<sha или null>","files":[...],"sum":"<до 600 символов>","api_changes":[...],"need":null}`.
   Изменения интерфейсов, форматов данных и зависимостей — обязательно в `api_changes`.
7. **Секреты** (`.env`, токены, ключи) не коммитить и не выводить. Бот копирует `.env`
   в рабочую копию сам; проверка перед слиянием ищет секреты в добавленных строках.
8. Слияние в `main` делает бот после проверок, по одной ветке за раз. При конфликте бот
   останавливается и пишет человеку; ничего не теряется. Свести конфликт — `/resolve <агент>`.
<!-- tgbots:collab:end -->
