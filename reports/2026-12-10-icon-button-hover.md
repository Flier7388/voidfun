# Icon-button hover, and four agent runs that produced nothing

2026-12-10. Closes the `.icon-btn:hover` gap between `design/` and the
Makepad port. Written by the orchestrator, not by an agent — see the
second half for why.

## What changed

The mockup's `.icon-btn` takes a fill and a brighter icon on hover:

```css
.icon-btn        { border-radius: 8px; color: var(--on-container-dim); }
.icon-btn:hover  { background: var(--bg-container-hover); color: var(--on-container); }
```

The port drew these buttons as flat `View`s with no `show_bg`, so the
three that respond to a click gave no feedback at all — which reads as
"this button is dead", exactly the wrong signal for the three that are
alive.

`members_btn`, `emoji_btn` and `send_btn` are now `RoundedView`s with
`show_bg: true` and a resting fill equal to their pane's surface, so
nothing looks different until the pointer arrives.
`HomeScreen::hover_icon_btn` swaps fill and icon colour on
`finger_hover_in`/`finger_hover_out`, and `handle_actions` calls it for
all three before any tap handler runs — those return early once they
claim a frame, and a swallowed pointer-enter would leave a button
stuck with its hover fill.

The inert controls (search, pins, call, room menu, attach) were left
alone deliberately: a faint icon and no reaction is what marks them as
not-yet-live, and each should become live with the surface it opens.

Two details that are easy to get wrong here:

- **The token is `COLOR_SURFACE_CONTAINER_HOVER`, not
  `COLOR_BG_CONTAINER_HOVER`.** The mockup applies `--bg-container-hover`
  (#262626) to a button that sits on `--surface-container` — also
  #262626. Transcribed literally, the hover fill is invisible on this
  pane. The surface-family token (#333333) is what the mockup's own
  layering means.
- **`border_radius: 2.0` for the mockup's 8px.** Half the visual
  radius, per `CLAUDE.md`. 8.0 would have degenerated the quad into a
  diamond.

`theme.rs` gained Rust mirrors of the four colours, since the hover
colour is chosen per event and Makepad cannot read a DSL constant from
Rust. Same hand-keeping the metrics mirrors already carry.

## Verification

`clippy --workspace --all-targets -- -D warnings` clean, 44 tests pass,
`cargo build` clean, and the app runs: the live DSL parses, login and
sync work, and the composer's three buttons draw at rest exactly as
before.

**The hover state itself is unverified on screen.** It needs a pointer
over the button, and synthesised input does not reach these XWayland
windows. What a screenshot can prove — that the DSL is valid, that the
resting fill is invisible, that the radius is a rounded square and not
a diamond — is proven. The colour swap on enter/leave is not.

## The agent runs

Four runs across three models produced **zero edits** before this was
written by hand. Recorded because the failure modes are reusable
knowledge, and because the task spec was rewritten twice in response:

| Model | Outcome | Tokens |
|---|---|---|
| qwen4-35b (int4) | provider 429 on step 5 | 170 710 |
| glm-5.3-flash (fp4) | read correctly, then an empty step | ~58k + 536k cache |
| glm-5.3-flash, nudged | eleven `rg` calls into `~/.cargo/registry` | ~62k + 650k cache |
| deepseek-v4-pro (fp8) | read correctly, then an empty step | ~21k + 19k cache |

Total cost: roughly 3₽. The cost was never the problem here; the
runs simply did not reach the edit.

Three things were learned and folded into
`docs/tasks-2026-12-10-icon-btn-hover.md`:

1. **Name line ranges, not files.** "Read `home_screen.rs`" let qwen4
   read all 2722 lines in three chunks, and with no prompt caching on
   that provider the request grew 19k → 21k → 25k → 43k → 61k before
   the 429. The same task with `660-940` and `2290-2420` held steps at
   18.5k and 2.2k. This fix worked: every later run read exactly those
   ranges.
2. **A repo-only prohibition is a fence with a hole.** glm obeyed "do
   not search the repository" and then searched makepad's sources in
   the cargo registry instead.
3. **Both cheap models stalled at the same place** — the step straight
   after the reads, with a zero-token assistant message, no tool call
   and no error. glm had `reasoning.mandatory: true` and
   `default_effort: "max"`, and spent 25k reasoning tokens producing
   nothing. deepseek-v4-pro, a much stronger model, stalled identically,
   which points at the driving loop rather than the model: each HTTP
   prompt yielded one or two steps and then stopped, while a fresh
   prompt into the same session immediately produced work. Driving
   opencode over HTTP with no client attached to the event stream is
   the untested variable; it was not chased further.

`home_screen.rs` is now 2769 lines, and that is the real tax: with no
caching, every agent iteration re-bills whatever of it the agent read.
Splitting it per pane would cut the price of every future UI run.
