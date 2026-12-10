# Draft: Makepad UI port

A **draft**, not a build target. It is not a Cargo workspace member and
nothing in CI compiles it. Recovered 2026-12-09 and parked here so it stops
living in a temporary directory; see "How this got here" at the bottom.

## What it is

A sketch of replacing the Flutter/Dart UI with [Makepad](https://makepad.dev)
(pure Rust, GPU-rendered via wgpu, targets Windows/Linux/Android — the
toolkit [`project-robius/robrix`](https://github.com/project-robius/robrix)
is built on, which is already cloned under `git/robrix` for reference).

The owner's decision, 2026-12-03. Note that `ROADMAP.md` has **not** been
updated for it and is still written entirely against Flutter — 0.1.0 still
requires `flutter build windows` and Flutter in CI, 1.0.0 still requires ARB
localization. That conflict is unresolved.

| File | Lines | Replaces |
| --- | --- | --- |
| `matrix_worker.rs` | 879 | `flutter/rust/src/api/matrix.rs` + `flutter/lib/active_room_controller.dart` |
| `home_screen.rs` | 440 | `flutter/lib/screens/home_screen.dart` + the `widgets/` tree |
| `login_screen.rs` | 200 | `flutter/lib/screens/login_screen.dart` |
| `app_shell.rs` | 166 | `flutter/lib/main.dart` + `theme.dart` |
| `worker-check/` | 131 | nothing — a throwaway crate used to typecheck the above |

## What the draft commits to

- **`crates/matrix-client` survives unchanged.** What gets deleted is
  `flutter_rust_bridge` (`flutter/rust`) and all of `flutter/lib`. The draft
  depends on `matrix-client` directly, with no bridge layer and no mirror
  structs — the mirror structs in `flutter/rust/src/api/matrix.rs` turned out
  to be exact duplicates of `matrix-client`'s own types, not conversions from
  richer ones, so there is nothing for them to convert.
- **Robrix's Tokio↔UI pattern** (`src/sliding_sync.rs`, `src/app.rs`,
  `src/home/rooms_list.rs`), not a hand-rolled one: discrete calls become
  `MatrixRequest` variants answered with `Cx::post_action`; the five `*_stream`
  bridge functions become lock-free queues drained in `handle_signal` and woken
  with `SignalToUI::set_ui_signal()`.
- **`ActiveRoomController`'s race logic moves into the worker task** nearly
  unchanged — the generation ticket ("latest open wins"), the load-bearing
  stop-before-cancel ordering, and the bounded backfill. That is where the race
  actually lives, so it belongs in the worker rather than the UI. Read
  `reports/2026-11-15-active-room-controller.md` before touching it; three
  separate hangs were traced to getting this wrong.

## Status of verification

Signatures were checked against the real
`crates/matrix-client/src/{client,room,space,member,timeline,session,error}.rs`
on 2026-12-03, and `cargo check` was run via the `worker-check/` crate (which
carries its own `[workspace]` table, so it stays out of the root workspace).
One real mismatch was caught that way: `RoomTimeline` is not `Clone` —
`flutter_rust_bridge` had been silently `Arc`-wrapping it for every opaque-type
argument — so the draft shares it as `Arc<RoomTimeline>` throughout.

Nothing here has ever been run. No window has been opened, no widget rendered,
no `live_design!` layout checked against `design/`.

Before any of this becomes real code:

- `worker-check/Cargo.toml` pins `makepad-widgets = "*"`. `deny.toml` sets
  `bans.wildcards = "deny"` workspace-wide; this crate escapes that only
  because its own `[workspace]` table hides it from a root `cargo deny` run.
  Pin it properly.
- The three `matrix-client`-level findings from the 2026-12-09 review are
  framework-independent and still apply after the port: logout never revokes
  the token server-side, `sqlite_store(path, None)` leaves the crypto store
  unencrypted, and the plumbed `refresh_token` is dead because
  `handle_refresh_tokens()` is never called.

## How this got here

The work was done in one session on 2026-12-03 whose scratchpad lived under
`/tmp`, and was lost when `/tmp` cleared. It was reconstructed on 2026-12-09 by
replaying that session transcript's `Write`/`Edit` tool calls in order — 7
files, no skipped or unmatched operations, so the reconstruction is exact
rather than approximate. The only edit since is this README and the path
dependency in `worker-check/Cargo.toml`, which still hardcoded the tree's old
`/disk/D/Новая папка/matrix/...` location and is now relative.
