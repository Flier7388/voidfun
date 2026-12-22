# 2026-12-22: four UI bugs and four features

Checked on Linux (Xvfb, a throwaway tuwunel on localhost, XTEST pointer and
keyboard). **Not checked on Windows**: blurry icons (item 4) and the Windows
check stay open until someone runs it there. A cross-built
`x86_64-pc-windows-gnu` exe was tried under Wine as a preview (with one
Wine-only patch to Makepad in a throwaway registry); that is not Windows.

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

## Follow-up after review (2026-12-23)

- Room list: shuts below 110px, held at 220px from 110 to 220px.
- Scale slider: drawn by one shader from its own width; the pixel sizing
  (and its 340px constant) is gone. The knob had left the track at x2.00 in a
  1024x768 window. Checked x1.80 and x2.00 there, before and after restart.
- Ctrl+0 resets the scale from anywhere (checked at x0.20 and x2.00).
- People grab zone starts at its border, clear of the timeline scroll bar.
- `utd.unknown` is "no key available" again; `set_form_busy` got its doc back.
- Test: languages plus System fit `LANGUAGE_SLOTS`.
- Header name/topic and message author/body share a left edge (Label left
  padding zeroed).

Seen, not changed: at x2.00 in 1024x768 with People open the timeline is 200px,
the composer field is too narrow for its hint and the room name is clipped.

## Windows: what was and was not checked

Cross-build of the current code for `x86_64-pc-windows-gnu`: compiles.

Under Wine (not Windows; code as of 2026-12-22, before the follow-up above
except the slider fix): login, People column, jump to own message, dragging
and shutting both panes, settings over the room list, scale x0.60/x2.00 and
reset, language switch and its persistence, icons at 125% with and without the
`MxIcon` snap (visibly sharper with it).

Not checked anywhere but Linux: the resize cursor, and the follow-up changes
(shut threshold, Ctrl+0, People grab zone, text alignment).

**Open:** items 1-9 on a real Windows machine, the blurry icons first.
