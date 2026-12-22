# 2026-12-22: four UI bugs and four features

Checked on Linux (Xvfb, a throwaway tuwunel on localhost, XTEST pointer and
keyboard). **Not checked on Windows.**

| # | Cause | Change | Checked |
|---|---|---|---|
| 1 People overlaps | the drawer was `abs_pos` at window y=0, over the timeline | an ordinary column of the panes row; `pane_layout` fits all widths into the window | 1280x800, 760x500, x0.60, x2.00 |
| 2 no scroll on own send | following relied on `tail_range`, cleared by any press or scroll | submit jumps to the end; the echo is followed wherever the reader is | sent while scrolled up |
| 3 follows only at the very bottom | same | `set_messages` follows within `FOLLOW_ZONE` (64px), else keeps the anchor message | one wheel notch follows, two do not |
| 4 blurry icons | `DrawIcon` snaps to pixels before `align` shifts the quad, leaving half-pixel offsets | `MxIcon` snaps again in the vertex shader | before/after crops at x1.00 |
| 5 scale | | `scale.rs` rewrites window DPI/size and divides pointer events | x0.60, x1.00, x2.00, restart |
| 6 resizable panes | | splitters in `home_screen.rs`, widths in `ui.json` | drag, shut, reopen, restart |
| 7 language | | `i18n/*.json`, `i18n.rs`; System/Russian/English | live switch, restart, login error |
| 8 empty pane behind settings | Settings was a lobby tab | a `settings_open` flag; the tab is untouched | screenshot |

Traps met:

- `PortalList`'s `after_apply` re-arms `tail_range` whenever `auto_tail` is
  set, so any `apply_over` (the scroll-bar sizing) dragged a reader back down.
- `dpi_override` takes effect only on resize, and the X11/Windows backends do
  not remap the pointer for it.

Behaviour to know about: in a window too small for every pane (x2.00 on a
small window) the room list is left out until People is closed or the window
grows, and a narrow timeline drops the four not-yet-built header buttons.

Error messages are translated; the SDK's own detail stays in English inside
brackets. Text candidates are not positioned at the scale (IME window).
