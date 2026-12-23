# 2026-12-23: narrow window follow-ups

| # | Change |
|---|---|
| 1 | With the room list left out, `pane_layout` fits the People column afresh: it shrinks to `MEMBERS_MIN_WIDTH` for the timeline's sake. |
| 2 | A composer hint that does not fit falls back to the short one, then to none. |
| 3 | New `MxEllipsisLabel` (`widgets.rs`) for the header's room name and topic. |
| 4 | Labels in settings have no left padding, so they line up with the slider, button and avatar. |

Checked on Linux (Xvfb, local tuwunel) at x2.00 in a 1024x768 window with
People open: items 1-4; typing into the hintless composer; the header at x1.00.
Not checked on Windows.
