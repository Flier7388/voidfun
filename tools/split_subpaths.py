#!/usr/bin/env python3
"""Split an SVG path's disjoint subpaths into separate <path> elements.

Makepad's icon loader drops some disjoint subpaths that share one <path>
(see CLAUDE.md), but renders a counter -- an inner contour inside an
outer one -- correctly. So: every island gets its own element, every
hole stays with the island that contains it.
"""
import re
import sys

NUM = re.compile(r'[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?')
CMD = re.compile(r'([MmZzLlHhVvCcSsQqTtAa])')

# Parameter count per command.
ARITY = {'M': 2, 'L': 2, 'H': 1, 'V': 1, 'C': 6, 'S': 4,
         'Q': 4, 'T': 2, 'A': 7, 'Z': 0}


def subpath_points(tokens):
    """Every point a subpath touches, including control points.

    Control points overestimate a curve's extent, which is exactly the
    safe direction for a containment test: it can only make an island
    look bigger, never make a hole look like an island.
    """
    pts = []
    x = y = 0.0
    start = None
    i = 0
    while i < len(tokens):
        cmd = tokens[i]
        i += 1
        up = cmd.upper()
        rel = cmd.islower()
        n = ARITY[up]
        if n == 0:
            if start is not None:
                x, y = start
            continue
        args = []
        while i < len(tokens) and not isinstance(tokens[i], str):
            args.append(tokens[i])
            i += 1
        for k in range(0, len(args), n):
            chunk = args[k:k + n]
            if len(chunk) < n:
                break
            if up == 'H':
                x = x + chunk[0] if rel else chunk[0]
            elif up == 'V':
                y = y + chunk[0] if rel else chunk[0]
            elif up == 'A':
                nx, ny = chunk[5], chunk[6]
                x, y = (x + nx, y + ny) if rel else (nx, ny)
            else:
                for j in range(0, n, 2):
                    px, py = chunk[j], chunk[j + 1]
                    px, py = (x + px, y + py) if rel else (px, py)
                    pts.append((px, py))
                x, y = pts[-1]
            pts.append((x, y))
            if up == 'M':
                start = (x, y)
    return pts


def winding(pts):
    """Signed area of the polygon through `pts` -- its sign is the
    direction the contour is wound in."""
    total = 0.0
    for i in range(len(pts)):
        x1, y1 = pts[i]
        x2, y2 = pts[(i + 1) % len(pts)]
        total += x1 * y2 - x2 * y1
    return total / 2.0


def tokenize(d):
    out = []
    for part in CMD.split(d):
        part = part.strip()
        if not part:
            continue
        if part in ARITY or part.upper() in ARITY:
            out.append(part)
        else:
            out.extend(float(m.group()) for m in NUM.finditer(part))
    return out


def split(d, marks=None):
    """Return a list of `d` strings, one per island (holes included).

    `marks` is one character per subpath, measured in a browser against
    its own fill rule: `+` a filled island, `-` a hole, `?` a
    degenerate artefact to drop. Without it the split falls back to a
    bounding-box guess, which gets smileys wrong -- their eyes sit
    inside the face box but are islands, not holes.
    """
    tokens = tokenize(d)
    # Cut at every moveto, carrying the pen position forward so a
    # relative subpath keeps its place on the canvas.
    subs = []
    cur = []
    for tok in tokens:
        if isinstance(tok, str) and tok.upper() == 'M' and cur:
            subs.append(cur)
            cur = [tok]
        else:
            cur.append(tok)
    if cur:
        subs.append(cur)

    # Absolute start point of each subpath, so relative ones can be
    # rewritten as standalone paths.
    boxes = []
    pen = (0.0, 0.0)
    for sub in subs:
        head = sub[0]
        args = [t for t in sub[1:3] if not isinstance(t, str)]
        if head == 'm':
            origin = (pen[0] + args[0], pen[1] + args[1])
        else:
            origin = (args[0], args[1])
        tail = sub[3:]
        # Same implicit-lineto inheritance as in the rebuild below: the
        # bounding box is wrong by whole canvas widths without it.
        if tail and not isinstance(tail[0], str):
            tail = [('l' if head == 'm' else 'L')] + tail
        pts = subpath_points([('M' if head in 'Mm' else head)] +
                             [origin[0], origin[1]] + tail)
        pts = pts or [origin]
        xs = [p[0] for p in pts]
        ys = [p[1] for p in pts]
        boxes.append((min(xs), min(ys), max(xs), max(ys), origin,
                      winding(pts)))
        pen = pts[-1]

    def inside(a, b):
        return (b[0] <= a[0] and b[1] <= a[1]
                and a[2] <= b[2] and a[3] <= b[3])

    def is_hole(a, b):
        """A hole sits inside another contour *and* winds against it.

        Containment alone is not enough: a smiley's eyes sit inside the
        face but are islands in their own right, and grouping them with
        it is exactly what makes Makepad drop them.
        """
        return inside(a, b) and a[5] * b[5] < 0

    def area(b):
        return (b[2] - b[0]) * (b[3] - b[1])

    if marks:
        keep = [i for i, m in enumerate(marks) if m in '+-' and i < len(subs)]
        holes = {i for i, m in enumerate(marks) if m == '-'}
    else:
        # Drop the zero-area artefacts Material's paths end with.
        keep = [i for i, b in enumerate(boxes) if area(b) > 1e-6]
        holes = {i for i in keep
                 if any(is_hole(boxes[i], boxes[j]) for j in keep if j != i)}

    # Each hole joins the smallest island that contains it, so it cuts
    # the shape it actually belongs to.
    parent = {}
    for i in holes:
        for j in keep:
            if j in holes or j == i:
                continue
            if inside(boxes[i], boxes[j]):
                if i not in parent or area(boxes[j]) < area(boxes[parent[i]]):
                    parent[i] = j

    groups = {}
    for i in keep:
        root = parent.get(i, i)
        groups.setdefault(root, []).append(i)

    out = []
    for root in sorted(groups, key=lambda r: -area(boxes[r])):
        pieces = []
        for i in sorted(groups[root]):
            sub = subs[i]
            ox, oy = boxes[i][4]
            body = sub[3:]
            text = f'M{fmt(ox)} {fmt(oy)}'
            # A moveto's extra coordinate pairs are implicit linetos,
            # and they inherit the moveto's case: after `m` they are
            # relative, after `M` absolute. The subpath is re-rooted
            # with an absolute `M`, so that inheritance has to be
            # written out or those points get read as absolute.
            if body and not isinstance(body[0], str):
                text += 'l' if sub[0] == 'm' else 'L'
            prev_str = True
            for tok in body:
                if isinstance(tok, str):
                    text += tok
                    prev_str = True
                else:
                    text += ('' if prev_str else ' ') + fmt(tok)
                    prev_str = False
            pieces.append(text)
        out.append(''.join(pieces))
    return out


def fmt(v):
    s = f'{v:.3f}'.rstrip('0').rstrip('.')
    return s if s not in ('-0', '') else '0'


if __name__ == '__main__':
    src = sys.stdin.read()
    d = re.search(r'\sd="([^"]*)"', src).group(1)
    for piece in split(d):
        print(f'  <path d="{piece}"/>')
