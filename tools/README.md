# tools/ — the icon pipeline

Everything here exists because Makepad's icon loader is picky in ways
that are invisible until an icon is on screen. Read `CLAUDE.md`'s icon
traps first; this is the machinery that works around them.

Nothing here runs as part of the build. It is used by hand when the
icon set changes, and then its output is committed under
`crates/matrix-ui/resources/icons/`.

## The three limits being worked around

1. **`viewBox` is ignored.** An icon is scaled so its *ink* fills the
   requested box, so icons with different ink-to-canvas ratios come
   out at different sizes. Fixed by a zero-area `<path>` across the
   canvas in every file.
2. **No smooth quadratic (`T`).** One `T` voids the whole file with
   `Unexpected character 84 - T`, and the icon silently disappears.
   `normalize_path.py` re-emits every path as absolute `M/L/C/Q/Z`.
3. **Disjoint subpaths in one `<path>` can be dropped.** Each separate
   shape needs its own `<path>` — but a contour that cuts a hole in
   another must stay with it, or the hole fills in.

## The files

```
normalize_path.py   T/S/H/V -> absolute M/L/C/Q/Z. Always needed.
split_subpaths.py   splits islands into separate <path>s, keeps holes
                    with their island. Driven by measured marks.
build_icons.py      the set itself: Material's path data per icon,
                    the marks, and the writer.
hole-detect/        a page that measures which subpaths are holes,
                    using the browser's own fill rule.
```

## Deciding what to split: use the page, not your judgement

Three rules were tried before one worked, and the two wrong ones look
right on paper:

- *bounding-box containment* groups a smiley's eyes into its face;
- *containment plus winding direction* (winding approximated from the
  path's points) flips sign on small arcs and collapses `mood` to one
  shape;
- what works: **ask a browser whether each subpath's own interior is
  filled in the finished icon.** Unfilled means it is a hole; filled
  means it is an island in its own right. `hole-detect/index.html`
  does this and prints one mark per subpath — `+` island, `-` hole,
  `?` degenerate artefact to drop. Those strings are the `MARKS` table
  in `build_icons.py`.

Serve it over http (the extension will not open `file://`):

```
python3 -m http.server 8779 --bind 127.0.0.1
```

It needs a `pieces.js` next to it holding `{icon: {full, parts}}`;
`build_icons.py`'s data plus `split_subpaths.pieces_of` generates it.

## Always render before installing

The icon sources were fetched through a model-mediated tool, which can
alter a path's `d` without any error — a `47.5 71.5` arriving as
`47.5-71.5` bends a curve and nothing complains. A preview page of all
twenty, side by side, catches that and catches a bad split. It also
caught a bug in the splitter itself: a subpath re-rooted from `m` to
`M` keeps implicit *relative* linetos, and emitting them after `M`
reads them as absolute.
