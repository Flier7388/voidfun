# Task: message timeline — sender avatars and density

The timeline rows must match the mockup's `.msg` layout: a 36px avatar
gutter with a round 34×34 letter avatar, then the content column. Today
the rows have no avatar and are roughly twice as tall as the mockup's.

## Rules — read before anything else

- **Do not explore the repository.** Every file and line range you need
  is listed below. Do not open any other file. Do not run `rg`, `grep`
  or `find` to look for more context; if something seems missing, stop
  and say what is missing instead of searching.
- **Never read `~/.cargo/registry`** or any dependency source outside
  this repository. If you need an API you do not have, stop and say so.
- **Never run `cargo clean`.**
- **Ignore `*.bak-*` files.** Never read or edit them.
- **Do not run the app and do not take screenshots.** Visual checking is
  done by someone else after you finish.
- Edit only `crates/matrix-ui/src/home_screen.rs`.
- Do all five numbered items. Do not stop after the first.

## Already verified — take as given, do not re-check

- Makepad `font_size` is in points: CSS px × 0.75. So CSS 14px → `10.5`,
  13px → `9.75`, 11px → `8.25`.
- **`border_radius` on a `RoundedView` is HALF the visual radius.** A
  circle from an N×N box needs `N/4`. A 34×34 circle is
  `border_radius: 8.5`. `N/2` renders a diamond.
- `Label` has no `visible` field; an empty `Label` still takes a full
  line. Do not try to hide labels.
- `row.label(id!(a.b))` and `row.widget(id!(a))` find descendants at any
  depth, so nesting the existing `header`/`body` deeper does not break
  the lookups in `draw_timeline`.
- `<THEME_FONT_BOLD>` is the bold text style; usage example:
  `text_style: <THEME_FONT_BOLD> { font_size: 9.0 }` (line ~322).
- `crate::theme::initials(&str) -> String`,
  `crate::theme::avatar_color(&str) -> Vec4`,
  `crate::theme::sender_name(Option<&str>, &str) -> String` exist.
- How to colour a per-user avatar from Rust: see `draw_members`,
  lines 2290-2306 (`row.label(id!(avatar.initial)).set_text(...)` and
  `row.widget(id!(avatar)).apply_over(cx, live!{ draw_bg: { color: (...) } })`).
  The `MemberRow` avatar template is lines 329-361.

## Line ranges to read — and only these

`crates/matrix-ui/src/home_screen.rs`
- `181-308` — `MessageRow`, `MessageRowContinuation`, `MessageRowDayHeader`
- `318-361` — `MemberGroupHeader`, `MemberRow` (bold style, avatar pattern)
- `1083-1099` — the `timeline` `PortalList`
- `2234-2264` — `draw_timeline`
- `2274-2310` — `draw_members` (pattern only)
- `3873-3895` — `set_message_header`

## What to do

### 1. `MessageRow`: avatar gutter + content column

Restructure into:

```
MessageRow = <View> {
    width: Fill, height: Fit
    flow: Right, spacing: 12.0
    padding: {left: 18.0, right: 18.0, top: 3.0, bottom: 3.0}

    gutter = <View> {
        width: 36.0, height: Fit
        align: {x: 0.5, y: 0.0}
        avatar = <RoundedView> {
            width: 34.0, height: 34.0
            align: {x: 0.5, y: 0.5}
            draw_bg: { border_radius: 8.5, color: (COLOR_SURFACE_CONTAINER_ACTIVE) }
            initial = <Label> {
                draw_text: {
                    color: (COLOR_BG_CONTAINER)
                    text_style: <THEME_FONT_BOLD> { font_size: 9.75 }
                }
            }
        }
    }
    content = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 1.0
        header = <View> { ...existing header, see item 4 for sizes... }
        body = <Label> { ...see item 4... }
    }
}
```

Keep the existing comments above `MessageRow`, updated where they no
longer match.

### 2. `MessageRowContinuation`

Same outer `View` (flow Right, spacing 12, left/right padding 18) but
`top: 1.0, bottom: 1.0`. Instead of the avatar, an empty spacer
`gutter = <View> { width: 36.0, height: 1.0 }`, then
`content = <View> { width: Fill, height: Fit, flow: Down, body = <Label> {...} }`.
The body must start at exactly the same x as `MessageRow`'s body.

### 3. `MessageRowDayHeader`

Outer `View` `flow: Down`, `width: Fill, height: Fit`, padding
`{left: 18.0, right: 18.0, top: 3.0, bottom: 3.0}`. First child is the
existing `day_header` divider, unchanged except its padding becomes
`{top: 10.0, bottom: 10.0}`. Second child is
`msg = <View> { width: Fill, height: Fit, flow: Right, spacing: 12.0, gutter..., content... }`
with the same `gutter`/`content` structure as item 1 (no extra padding
on `msg`, the outer view already has it).

### 4. Text styles (all three templates)

- `sender`: `text_style: <THEME_FONT_BOLD> { font_size: 10.5, line_spacing: 1.0 }`
- `time`: colour unchanged, `text_style: { font_size: 8.25, line_spacing: 1.0 }`
- `body`: colour unchanged, `text_style: { font_size: 10.5, line_spacing: 1.2 }`
- `header`: keep `flow: Right, spacing: 8.0`, change `align` to
  `{y: 1.0}` (baseline-ish, like CSS `align-items: baseline`).

### 5. Rust: fill the avatar

In `set_message_header` (it is only called for `MessageRow` and
`MessageRowDayHeader`, both of which now have an avatar):

- compute the name once with `sender_name(...)` and reuse it for the
  sender label;
- `row.label(id!(avatar.initial)).set_text(cx, &crate::theme::initials(&name));`
- `row.widget(id!(avatar)).apply_over(cx, live!{ draw_bg: { color: (crate::theme::avatar_color(&message.sender)) } });`

Both must run on **every** call: `PortalList` has `reuse_items: true`,
so a skipped set leaks the previous sender's initial or colour into a
reused row. Update the function's doc comment.

Do not change `draw_timeline`'s logic, the `continued`/`starts_new_day`
flags, or anything outside these templates and `set_message_header`.

## Acceptance — run these yourself, all must pass

```
nix develop ./nix#makepad --command cargo fmt --all --check
nix develop ./nix#makepad --command cargo clippy -p matrix-ui --all-targets -- -D warnings
nix develop ./nix#makepad --command cargo test -p matrix-ui --lib
nix develop ./nix#makepad --command cargo build
```

Report: the diff summary, and the exact output tail of each command.
