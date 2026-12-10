#!/usr/bin/env python3
"""Rewrite an SVG path into the subset Makepad's parser accepts.

`makepad-draw`'s `parse_svg_path` knows Move, Hor, Vert, Line, Cubic,
CubicSmooth, Arc, Quadratic and Close -- and nothing else. It has no
smooth *quadratic* (`T`), which Material Symbols use constantly, and it
rejects the whole file on the first one: "Unexpected character 84 - T",
after which the icon is simply absent.

So every path is re-emitted as absolute M / L / C / Q / Z, with `T`
and `S` expanded to their explicit forms and `H`/`V` to lines.
"""
import re

NUM = re.compile(r'[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?')
CMD = re.compile(r'([MmZzLlHhVvCcSsQqTtAa])')
ARITY = {'M': 2, 'L': 2, 'H': 1, 'V': 1, 'C': 6, 'S': 4,
         'Q': 4, 'T': 2, 'A': 7, 'Z': 0}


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


def fmt(v):
    s = f'{v:.2f}'.rstrip('0').rstrip('.')
    return '0' if s in ('-0', '') else s


def normalize(d):
    tokens = tokenize(d)
    out = []
    x = y = 0.0
    start = (0.0, 0.0)
    prev_cmd = ''
    prev_ctrl = None       # last cubic control point
    prev_qctrl = None      # last quadratic control point
    i = 0
    cmd = None
    while i < len(tokens):
        if isinstance(tokens[i], str):
            cmd = tokens[i]
            i += 1
            if cmd in 'Zz':
                out.append('Z')
                x, y = start
                prev_cmd, prev_ctrl, prev_qctrl = 'Z', None, None
                continue
        if cmd is None:
            break
        up = cmd.upper()
        rel = cmd.islower()
        n = ARITY[up]
        args = tokens[i:i + n]
        if len(args) < n or any(isinstance(a, str) for a in args):
            break
        i += n

        def abs_pt(dx, dy):
            return (x + dx, y + dy) if rel else (dx, dy)

        if up == 'M':
            x, y = abs_pt(args[0], args[1])
            start = (x, y)
            out.append(f'M{fmt(x)} {fmt(y)}')
            # Extra pairs after a moveto are implicit linetos.
            cmd = 'l' if rel else 'L'
        elif up == 'L':
            x, y = abs_pt(args[0], args[1])
            out.append(f'L{fmt(x)} {fmt(y)}')
        elif up == 'H':
            x = x + args[0] if rel else args[0]
            out.append(f'L{fmt(x)} {fmt(y)}')
        elif up == 'V':
            y = y + args[0] if rel else args[0]
            out.append(f'L{fmt(x)} {fmt(y)}')
        elif up == 'C':
            c1 = abs_pt(args[0], args[1])
            c2 = abs_pt(args[2], args[3])
            x, y = abs_pt(args[4], args[5])
            out.append(f'C{fmt(c1[0])} {fmt(c1[1])} {fmt(c2[0])} {fmt(c2[1])} '
                       f'{fmt(x)} {fmt(y)}')
            prev_ctrl = c2
        elif up == 'S':
            c1 = (2 * x - prev_ctrl[0], 2 * y - prev_ctrl[1]) \
                if prev_cmd in 'CS' and prev_ctrl else (x, y)
            c2 = abs_pt(args[0], args[1])
            x, y = abs_pt(args[2], args[3])
            out.append(f'C{fmt(c1[0])} {fmt(c1[1])} {fmt(c2[0])} {fmt(c2[1])} '
                       f'{fmt(x)} {fmt(y)}')
            prev_ctrl = c2
        elif up == 'Q':
            c = abs_pt(args[0], args[1])
            x, y = abs_pt(args[2], args[3])
            out.append(f'Q{fmt(c[0])} {fmt(c[1])} {fmt(x)} {fmt(y)}')
            prev_qctrl = c
        elif up == 'T':
            # The reflection of the previous quadratic control point --
            # the command Makepad cannot read, written out in full.
            c = (2 * x - prev_qctrl[0], 2 * y - prev_qctrl[1]) \
                if prev_cmd in 'QT' and prev_qctrl else (x, y)
            x, y = abs_pt(args[0], args[1])
            out.append(f'Q{fmt(c[0])} {fmt(c[1])} {fmt(x)} {fmt(y)}')
            prev_qctrl = c
        elif up == 'A':
            rx, ry, rot, large, sweep = args[:5]
            x, y = abs_pt(args[5], args[6])
            out.append(f'A{fmt(rx)} {fmt(ry)} {fmt(rot)} {int(large)} '
                       f'{int(sweep)} {fmt(x)} {fmt(y)}')
        prev_cmd = up
        if up not in 'CS':
            prev_ctrl = None
        if up not in 'QT':
            prev_qctrl = None
    return ''.join(out)
