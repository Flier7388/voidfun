# The icon set is Material Symbols now

2026-12-10. The twenty hand-drawn icons in
`crates/matrix-ui/resources/icons/` were replaced with Material Symbols
(Outlined) from `fonts.google.com/icons`, Apache-2.0, on the owner's
instruction. The old set is kept in
`crates/matrix-ui/resources/icons.bak-2026-12-10-pre-material/`.

Names, where Material's differs, and the licence are recorded in
`resources/icons/LICENSE`. The converters are in `tools/`.

## What had to be true for this to work

**Makepad ignores `viewBox`.** Checked before fetching anything:
`icon_atlas.rs`'s `parse_and_cache_path` takes the bounds from the path
geometry itself and `hull`s them across every `<path>`. Material's
`0 -960 960 960` coordinate space is therefore a non-issue, and so is
`push_pin` arriving in a 24-unit space while the rest are in 960.

**`parse_svg_path` does not accept `T`.** This is the find worth
keeping. `CLAUDE.md` claimed the parser "handles the full SVG command
set"; it does not. Its `Cmd` enum has Move, Hor, Vert, Line, Cubic,
CubicSmooth, Arc, Quadratic, Close — no smooth quadratic. Material uses
`T` constantly (`q-83 0-156-31.5T197-197`). One occurrence fails the
whole file:

```
Error in SVG Path Unexpected character 84 - T
No SVG path tag found in svg file
```

and the icon is simply absent. With most of the set failing, the window
came up **blank grey** — no panic, no missing-file error, nothing
pointing at icons. `tools/normalize_path.py` re-emits every path as
absolute `M`/`L`/`C`/`Q`/`Z`, expanding `T` and `S` to their explicit
forms and `H`/`V` to lines. After that: zero parse errors.

**Disjoint shapes still need splitting.** The trap from
`2026-12-10-readability-pass-and-the-icon-subpath-trap.md` applies to
the new set too, and `more_vert` (three dots) and `mood` (two eyes and a
mouth) are exactly its shape. Those two are re-expressed as one
`<path>` per shape; every other icon keeps Material's single path.

**Splitting the others would have broken them.** Material draws an
outline as a pair of contours — an outer and an inner — that the
non-zero fill rule turns into a ring. Split into separate `<path>`
elements, each fills independently and the icon goes solid. A rendered
preview caught `star`, `home` and `user` turning into filled blobs
before any of it reached the app. The rule that survives: a contour
that cuts a hole in another stays with it; only genuinely separate
shapes are split.

## How the two were told apart

Three attempts, recorded because the first two look reasonable and are
wrong:

1. **Bounding-box containment.** Groups a smiley's eyes into the face,
   because they do sit inside its box. Wrong.
2. **Containment plus winding direction**, with winding taken from a
   polygon through the path's points. The approximation flips sign on
   small arcs; `mood` collapsed to one path. Wrong.
3. **Ask a browser.** A local page builds each subpath as its own
   `<path>`, samples points inside it, and asks `isPointInFill` whether
   those points are filled in the finished icon. A contour whose own
   interior is unfilled is a hole; one whose interior is filled is an
   island. This is the only one that got both `mood` and `star` right.

A bug of mine sat under all three for a while: a subpath re-rooted from
`m` to an absolute `M` keeps implicit *relative* linetos, and emitting
them after `M` reads them as absolute. It drew a bar across the whole
preview page — visible only because the preview existed.

## Verification

`cargo build` clean; the app runs with **zero** `Error in SVG` lines,
and the screenshot shows all eleven currently-wired icons drawing
correctly, `mood`'s eyes and mouth included
(`~/Pictures/Screenshots/Screenshot from 2026-12-10 21-23-36.png`).

Nine icons are still not wired into any DSL (`check`, `chevron-down`,
`chevron-right`, `dots`, `link`, `lock`, `phone`, `pin`, `x`) and have
never been on screen. `dots` is the one with the known split; the rest
are single paths and parse without error, which is weaker than having
seen them.

## Follow-up: they came out at different sizes

Spotted by the owner once the set was on screen, and the same root
cause as the `viewBox` note above, seen from the other side. Makepad
scales an icon so its **ink** fills the requested box. Measured over
the twenty files, in canvas units out of 960:

```
dots      160 x 640      plus      560 x 560      compass   800 x 800
chevron   296 x 480      user      640 x 640      smile     800 x 800
```

At `width: 19.0` that makes the plus 800/560 = 1.4x too big beside the
compass, and `more_vert` — 160 wide — would have been scaled up until
its 640-unit height came out at 76px.

Fix: every file now opens with a zero-area `<path>` across the canvas
("canvas bounds" in each file, explained in `resources/icons/LICENSE`).
It draws nothing and makes the bounding box the whole canvas, so the
box maps to the icon box and Material's own proportions survive.
Verified on screen — rail, room header and composer all read as one
set now.

## Fetching, for the next time

Google's domains time out from the owner's network; the files came in
through `WebFetch` on the assistant's side instead. That path is
model-mediated, so a path's `d` can come back subtly altered — a
`47.5 71.5` arriving as `47.5-71.5` changes a curve without changing
anything that would error. Render what you fetched before installing
it; the preview page is cheap and catches exactly this.
