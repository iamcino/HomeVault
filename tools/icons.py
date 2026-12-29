#!/usr/bin/env python3
"""Draws the icons of the app, once for each material of Cino UI.

    pip install shapely svgelements
    python3 tools/icons.py [picture.svg]

Every icon is written down once, as the path of a pen on a grid of 24. Each
material then makes it the way it would be made: a painter's line with a wash
of cobalt for porcelain, two panes that overlap for glass, straight cuts with a
fold for paper, strokes of a brush for ink, yarn on a
knitted patch for Christmas, crushed eggshell under a cut line for Tết. The results are `crates/app/ui/glyphs.slint` for the app
and `extension/src/glyphs.js`.
"""

import json
import math
import pathlib
import random
import sys

from shapely import affinity
from shapely.geometry import LineString, MultiPoint, MultiPolygon, Point, Polygon
from shapely.ops import unary_union, voronoi_diagram
from svgelements import Path

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "crates" / "app" / "ui" / "glyphs.slint"
WEB = ROOT / "extension" / "src" / "glyphs.js"


def circle(x, y, r):
    return f"M{x + r} {y}a{r} {r} 0 1 1 {-2 * r} 0a{r} {r} 0 1 1 {2 * r} 0z"


def rect(x, y, w, h, r=2):
    return (
        f"M{x + r} {y}h{w - 2 * r}a{r} {r} 0 0 1 {r} {r}v{h - 2 * r}a{r} {r} 0 0 1 {-r} {r}"
        f"h{-(w - 2 * r)}a{r} {r} 0 0 1 {-r} {-r}v{-(h - 2 * r)}a{r} {r} 0 0 1 {r} {-r}z"
    )


# The strokes of each icon, the shapes it is a picture of, and its dots.
ICONS = {
    "search": ([circle(10.3, 10.3, 6.1), "M15 15L20.2 20.2"], [circle(10.3, 10.3, 6.1)], []),
    "add": (["M12 4.8V19.2", "M4.8 12H19.2"], [], []),
    "key": (
        [circle(8, 8, 4.3), "M11.2 11.2L20 20", "M16 16L18.4 13.6"],
        [circle(8, 8, 4.3)],
        [],
    ),
    "agent": (
        [rect(4.5, 8.5, 15, 10.5, 3), "M12 8.5V5"],
        [rect(4.5, 8.5, 15, 10.5, 3)],
        [(9.2, 13.7, 1.15), (14.8, 13.7, 1.15), (12, 4.4, 1.3)],
    ),
    "settings": (
        ["M4 8H6.4", "M11.6 8H20", "M4 16H12.4", "M17.6 16H20", circle(9, 8, 2.6), circle(15, 16, 2.6)],
        [circle(9, 8, 2.6), circle(15, 16, 2.6)],
        [],
    ),
    "lock": (
        ["M8 11V8a4 4 0 0 1 8 0v3", rect(5.2, 11, 13.6, 9, 2.4)],
        [rect(5.2, 11, 13.6, 9, 2.4)],
        [(12, 15.5, 1.35)],
    ),
    "copy": (
        [rect(9, 9, 11, 11, 2.4), "M15 5V5a1.6 1.6 0 0 0-1.6-1.4H6A2.4 2.4 0 0 0 3.6 6v7.4A1.6 1.6 0 0 0 5.2 15"],
        [rect(9, 9, 11, 11, 2.4)],
        [],
    ),
    "eye": (
        ["M2.8 12C5.6 7.4 8.6 5.6 12 5.6S18.4 7.4 21.2 12C18.4 16.6 15.4 18.4 12 18.4S5.6 16.6 2.8 12z", circle(12, 12, 2.7)],
        [circle(12, 12, 2.7)],
        [],
    ),
    "eye-off": (
        ["M3.4 10C6 14 8.8 15.6 12 15.6S18 14 20.6 10", "M12 15.8V19.2", "M6.6 14.4L4.8 17.2", "M17.4 14.4L19.2 17.2"],
        [],
        [],
    ),
    "delete": (
        ["M4.6 7H19.4", "M9.4 6.6V4.4H14.6V6.6", "M6.6 7.4L7.5 19.6H16.5L17.4 7.4", "M10.4 11V16", "M13.6 11V16"],
        ["M6.6 7.4L7.5 19.6H16.5L17.4 7.4z"],
        [],
    ),
    "edit": (
        ["M4.6 19.4L5.6 15.2L16 4.8L19.2 8L8.8 18.4z", "M13.4 7.4L16.6 10.6"],
        ["M4.6 19.4L5.6 15.2L16 4.8L19.2 8L8.8 18.4z"],
        [],
    ),
    "generate": (
        ["M10.5 5C11.3 10 12.5 11.2 17.5 12.5C12.5 13.8 11.3 15 10.5 20C9.7 15 8.5 13.8 3.5 12.5C8.5 11.2 9.7 10 10.5 5z", "M18.6 3.6V8", "M16.4 5.8H20.8"],
        ["M10.5 5C11.3 10 12.5 11.2 17.5 12.5C12.5 13.8 11.3 15 10.5 20C9.7 15 8.5 13.8 3.5 12.5C8.5 11.2 9.7 10 10.5 5z"],
        [],
    ),
    "back": (["M19.4 12H5", "M11 5.8L4.8 12L11 18.2"], [], []),
    "next": (["M4.6 12H19", "M13 5.8L19.2 12L13 18.2"], [], []),
    "user": (
        [circle(12, 8.2, 3.8), "M4.8 19.8C5.4 15.8 8 13.9 12 13.9S18.6 15.8 19.2 19.8"],
        [circle(12, 8.2, 3.8), "M4.8 19.8C5.4 15.8 8 13.9 12 13.9S18.6 15.8 19.2 19.8z"],
        [],
    ),
    "globe": (
        [circle(12, 12, 8), "M12 4C15 6.4 15.8 9 15.8 12S15 17.6 12 20", "M12 4C9 6.4 8.2 9 8.2 12S9 17.6 12 20", "M4.2 12H19.8"],
        [circle(12, 12, 8)],
        [],
    ),
    "clock": ([circle(12, 12, 8), "M12 7V12.2L15.4 14.4"], [circle(12, 12, 8)], []),
    "passkey": (
        [circle(9.4, 7.8, 3.5), "M3 19C3.5 15.3 5.8 13.4 9.4 13.4C10.6 13.4 11.6 13.6 12.5 14", circle(17.6, 12.4, 2.6), "M17.6 15V21", "M17.8 18.4H20.2"],
        [circle(9.4, 7.8, 3.5), circle(17.6, 12.4, 2.6)],
        [],
    ),
    "info": ([circle(12, 12, 8.2), "M12 11.2V16.4"], [circle(12, 12, 8.2)], [(12, 7.9, 1.2)]),
    "card": (
        [rect(3.2, 5.8, 17.6, 12.6, 2.4), "M3.2 10H20.8", "M6.8 14.8H10.6"],
        [rect(3.2, 5.8, 17.6, 12.6, 2.4)],
        [],
    ),
    "note": (
        ["M6 4H14L18.4 8.4V20H6z", "M9.2 12.4H15.2", "M9.2 16H13.2"],
        ["M6 4H14L18.4 8.4V20H6z"],
        [],
    ),
    "cloud": (
        ["M7 18.4H17A3.9 3.9 0 0 0 17.6 10.6A5.8 5.8 0 0 0 6.5 11.2A3.65 3.65 0 0 0 7 18.4z"],
        ["M7 18.4H17A3.9 3.9 0 0 0 17.6 10.6A5.8 5.8 0 0 0 6.5 11.2A3.65 3.65 0 0 0 7 18.4z"],
        [],
    ),
    "browser": ([rect(3.6, 4.8, 16.8, 14.4, 2.4), "M4 9.4H20"], ["M3.8 9.4V7.2A2.4 2.4 0 0 1 6 4.8H18A2.4 2.4 0 0 1 20.2 7.2V9.4z"], []),
    "mail": ([rect(3.6, 5.6, 16.8, 12.8, 2.4), "M4.6 7.4L12 13.2L19.4 7.4"], [rect(3.6, 5.6, 16.8, 12.8, 2.4)], []),
    "shield": (
        ["M12 3.8L19 6.4V11.6C19 15.9 16.1 18.8 12 20.4C7.9 18.8 5 15.9 5 11.6V6.4z", "M8.8 12L11.2 14.4L15.4 9.8"],
        ["M12 3.8L19 6.4V11.6C19 15.9 16.1 18.8 12 20.4C7.9 18.8 5 15.9 5 11.6V6.4z"],
        [],
    ),
    "look": (
        ["M12 3.8C15.6 8 17.8 10.8 17.8 14A5.8 5.8 0 0 1 6.2 14C6.2 10.8 8.4 8 12 3.8z", "M9 14.4A3 3 0 0 0 11.6 17.2"],
        ["M12 3.8C15.6 8 17.8 10.8 17.8 14A5.8 5.8 0 0 1 6.2 14C6.2 10.8 8.4 8 12 3.8z"],
        [],
    ),
    "backup": (["M4.6 14.4V19.4H19.4V14.4", "M12 4V14.4", "M7.8 10.4L12 14.6L16.2 10.4"], ["M4.6 15H19.4V19.4H4.6z"], []),
    "logout": (["M13.4 4.8H5.2V19.2H13.4", "M10 12H20", "M16.2 8L20.2 12L16.2 16"], ["M5.2 4.8H11V19.2H5.2z"], []),
    "check": (["M4.8 12.6L9.8 17.6L19.4 7"], [], []),
    "close": (["M6 6L18 18", "M18 6L6 18"], [], []),
    "down": (["M6 9.4L12 15.4L18 9.4"], [], []),
    "menu": (["M4.4 7H19.6", "M4.4 12H19.6", "M4.4 17H14"], [], []),
    "sun": (
        [circle(12, 12, 3.7), "M12 3.4V5.2", "M12 18.8V20.6", "M3.4 12H5.2", "M18.8 12H20.6", "M5.9 5.9L7.2 7.2", "M16.8 16.8L18.1 18.1", "M5.9 18.1L7.2 16.8", "M16.8 7.2L18.1 5.9"],
        [circle(12, 12, 3.7)],
        [],
    ),
    "moon": (["M19 14.4A7.6 7.6 0 1 1 9.8 5A6 6 0 0 0 19 14.4z"], ["M19 14.4A7.6 7.6 0 1 1 9.8 5A6 6 0 0 0 19 14.4z"], []),
    "screen": ([rect(3.6, 4.6, 16.8, 11.6, 2.2), "M12 16.4V19.6", "M8.4 19.8H15.6"], [rect(3.6, 4.6, 16.8, 11.6, 2.2)], []),
    "phone": ([rect(6.8, 3.2, 10.4, 17.6, 2.4), "M10.8 17.8H13.2"], [rect(6.8, 3.2, 10.4, 17.6, 2.4)], []),
    "warn": (["M12 4.4L20.4 19H3.6z", "M12 9.6V13.6"], ["M12 4.4L20.4 19H3.6z"], [(12, 16.2, 1.05)]),
}

# --- from the pen to points ------------------------------------------------------


def points(path, step=0.35, straight=False):
    """The points along a path. With `straight`, curves become a few cuts."""
    out = []
    for part in Path(path):
        name = type(part).__name__
        if name == "Move":
            out.append((part.end.x, part.end.y))
        elif name in ("Line", "Close"):
            if part.end is not None:
                out.append((part.end.x, part.end.y))
        else:
            length = part.length(error=1e-3)
            turn = getattr(part, "sweep", None)
            if straight:
                # A corner is one cut, a circle is eight.
                count = max(1, round(abs(turn) / (math.pi / 4))) if turn and abs(turn) > 1.7 else 1 if turn else 2
            else:
                count = max(3, math.ceil(length / step))
            for at in range(1, count + 1):
                point = part.point(at / count)
                out.append((point.x, point.y))
    kept = out[:1]
    for one in out[1:]:
        if math.dist(one, kept[-1]) > 1e-3:
            kept.append(one)
    # A ring that ends a hair beside its start would get a thorn there.
    if len(kept) > 2 and 0 < math.dist(kept[0], kept[-1]) < 1e-3:
        kept[-1] = kept[0]
    return kept


def closed(path):
    return path.rstrip().endswith("z")


def shape(path, straight=False):
    return Polygon(points(path, straight=straight)).buffer(0)


def along(line, step=0.3):
    line = LineString(line)
    count = max(2, math.ceil(line.length / step))
    return [line.interpolate(at / count, normalized=True).coords[0] for at in range(count + 1)]


def brush(path, seed):
    """A stroke that is pressed at its start, runs, and leaves the paper thin."""
    line = points(path, step=0.25)
    ring = closed(path)
    # A brush turns at a corner: it leaves the paper there and starts again.
    runs, run = [], [line[0]]
    for at in range(1, len(line)):
        run.append(line[at])
        if at + 1 < len(line):
            a, b, c = line[at - 1], line[at], line[at + 1]
            turn = math.atan2(c[1] - b[1], c[0] - b[0]) - math.atan2(b[1] - a[1], b[0] - a[0])
            turn = abs((turn + math.pi) % (2 * math.pi) - math.pi)
            if turn > 0.7:
                runs.append(run)
                run = [line[at]]
    runs.append(run)
    marks = []
    for number, run in enumerate(runs):
        dots = along(run)
        length = LineString(run).length
        # A ring in one stroke stays a little open, as the brush lifts.
        if ring and len(runs) == 1:
            dots = dots[: max(4, len(dots) - max(2, round(1.5 / 0.3)))]
        last = len(dots) - 1
        for at, (x, y) in enumerate(dots):
            t = at / last
            swell = 0.92 + 0.13 * math.sin(t * math.pi * 1.6 + seed + number)
            press = 1 + 0.14 * math.exp(-t * length / 0.9) * (number == 0)
            lift = min(1, 0.3 + (1 - t) * length / max(2.2, length * 0.42))
            if len(runs) > 1 and number < len(runs) - 1:
                lift = max(lift, 0.8)
            marks.append((x, y, swell * press * lift, at == 0))
    solids = []
    for one, two in zip(marks, marks[1:]):
        ends = [Point(p[0], p[1]).buffer(p[2], 6) for p in (one, two)]
        solids.append(ends[0] if two[3] else unary_union(ends).convex_hull)
    solids.append(Point(*marks[-1][:2]).buffer(marks[-1][2], 6))
    return unary_union(solids)


def line_of(paths, width, straight=False):
    solids = []
    for path in paths:
        dots = points(path, straight=straight)
        style = {"cap_style": "flat", "join_style": "mitre", "mitre_limit": 3} if straight else {}
        if closed(path):
            ring = Polygon(dots).buffer(0)
            solids.append(ring.buffer(width / 2, **style).difference(ring.buffer(-width / 2, **style)))
        else:
            solids.append(LineString(dots).buffer(width / 2, **style))
    return unary_union(solids)


def yarn(path, width=1.95):
    """A thread of two strands: the turns show as slanted cuts."""
    dots = points(path, step=0.25)
    line = LineString(dots)
    solid = Polygon(dots).buffer(0).exterior if closed(path) else line
    thread = solid.buffer(width / 2)
    turns = max(1, round(line.length / 2))
    cuts = []
    for at in range(turns if closed(path) else turns - 1):
        middle = (at + (0.5 if closed(path) else 1)) * line.length / turns
        a, b = line.interpolate(middle - 0.05), line.interpolate(middle + 0.05)
        way = math.atan2(b.y - a.y, b.x - a.x) + math.radians(52)
        x, y = line.interpolate(middle).coords[0]
        reach = (math.cos(way) * width * 0.62, math.sin(way) * width * 0.62)
        cuts.append(LineString([(x - reach[0], y - reach[1]), (x + reach[0], y + reach[1])]).buffer(0.17, cap_style="flat"))
    return thread.difference(unary_union(cuts))


def knit(patch, wide=2.6, tall=2.1):
    """Rows of stitches, each one a V."""
    if patch.is_empty:
        return patch
    stitches = []
    for row in range(-1, 13):
        for column in range(-1, 11):
            x, y = column * wide, row * tall
            legs = [(x + 0.2, y), (x + wide / 2, y + 1.5), (x + wide - 0.2, y)]
            stitches.append(LineString(legs).buffer(0.52))
    return unary_union(stitches).intersection(patch)


def octagon(x, y, r):
    return Polygon([(x + r * math.cos(a), y + r * math.sin(a)) for a in (math.pi / 8 + k * math.pi / 4 for k in range(8))])


def inlay(path, width=1.75):
    """A strip that is cut, not drawn: straight ends, sharp corners."""
    dots = points(path)
    style = {"cap_style": "flat", "join_style": "mitre", "mitre_limit": 2.5}
    if closed(path):
        ring = Polygon(dots).buffer(0)
        return ring.buffer(width / 2, **style).difference(ring.buffer(-width / 2, **style))
    return LineString(dots).buffer(width / 2, **style)


def lozenge(x, y, r):
    return Polygon([(x, y - r), (x + r, y), (x, y + r), (x - r, y)])


def shell(patch, seed):
    """The patch in pieces of eggshell, with the coat between them."""
    if patch.is_empty:
        return patch
    chance = random.Random(seed)
    spots = [Point(x + chance.uniform(-1.3, 1.3), y + chance.uniform(-1.3, 1.3)) for x in range(2, 24, 4) for y in range(2, 24, 4)]
    cells = voronoi_diagram(MultiPoint(spots), envelope=Polygon([(-9, -9), (33, -9), (33, 33), (-9, 33)]))
    return unary_union([cell.buffer(-0.32, join_style="mitre").intersection(patch) for cell in cells.geoms])


def draw(name):
    strokes, bodies, dots = ICONS[name]
    seed = sum(map(ord, name)) % 7
    body = unary_union([shape(one) for one in bodies]) if bodies else Polygon()

    # Cobalt under the glaze: an even round line, and a wash that did not stay
    # quite inside it.
    line = unary_union([line_of(strokes, 1.6)] + [Point(x, y).buffer(r) for x, y, r in dots])
    wash = affinity.translate(body.buffer(-0.5), 0.9, 1.1).intersection(body.buffer(0.35))
    yield line, wash

    # Two panes. Where they overlap there is more glass, so it is darker.
    line = unary_union([line_of(strokes, 1.25)] + [Point(x, y).buffer(r) for x, y, r in dots])
    if bodies:
        x0, y0, x1, y1 = body.bounds
        size = max(4.5, min(x1 - x0, y1 - y0) * 0.66)
        yield line, [body, affinity.translate(body, size * 0.34, size * 0.42).intersection(body)]
    else:
        yield line, Polygon()

    # Cut paper: no curve, no round end. One half lies in the shade of the fold.
    line = unary_union([line_of(strokes, 1.9, True)] + [octagon(x, y, r * 1.15) for x, y, r in dots])
    if bodies:
        flat = unary_union([shape(one, True) for one in bodies])
        x0, y0, x1, y1 = flat.bounds
        fold = flat.intersection(Polygon([(x1 + 1, y0 - 1), (x1 + 1, y1 + 1), (x0 - 1, y1 + 1)]))
        yield line, fold
    else:
        yield line, Polygon()

    marks = [brush(one, seed + at) for at, one in enumerate(strokes)]
    yield unary_union(marks + [Point(x, y).buffer(r * 1.2) for x, y, r in dots]), Polygon()

    # Yarn sewn on a patch of knitting. The dots are buttons.
    buttons = [Point(x, y).buffer(r * 1.15) for x, y, r in dots]
    yield unary_union([yarn(one) for one in strokes] + buttons), knit(body.buffer(-0.7))

    # Inlay in lacquer: strips with cut ends, and eggshell pressed into the coat.
    line = unary_union([inlay(one) for one in strokes] + [lozenge(x, y, r * 1.45) for x, y, r in dots])
    yield line, shell(body.buffer(-0.5), seed)


# --- the mark of the app ------------------------------------------------------------

HOLE = "M12 9.7A2.35 2.35 0 0 1 13.2 14.1L14 17.5H10L10.8 14.1A2.35 2.35 0 0 1 12 9.7z"
HOUSE = "M10.7 3.2A2 2 0 0 1 13.3 3.2L20.2 9A2.4 2.4 0 0 1 21 10.8V18.2A2.8 2.8 0 0 1 18.2 21H5.8A2.8 2.8 0 0 1 3 18.2V10.8A2.4 2.4 0 0 1 3.8 9z"


def mark():
    hole = shape(HOLE)
    house = shape(HOUSE)
    # Glazed: one body, and the pale rim where the glaze runs thin.
    yield house.difference(hole), Polygon()
    # A pane for the house, and one more where the walls are.
    walls = shape("M3 14.2L12 6.6L21 14.2V18.2A2.8 2.8 0 0 1 18.2 21H5.8A2.8 2.8 0 0 1 3 18.2z")
    edge = house.difference(house.buffer(-0.5))
    yield edge, [house.difference(hole), walls.difference(hole)]
    # One strip, folded over the ridge. What faces away from the light is darker.
    sheet = Polygon([(12, 2.4), (21.4, 10.2), (21.4, 21), (2.6, 21), (2.6, 10.2)])
    keyhole = Polygon([(12, 9.6), (14.4, 11.4), (13.3, 14), (14.1, 17.6), (9.9, 17.6), (10.7, 14), (9.6, 11.4)])
    lit = sheet.intersection(Polygon([(12, 0), (0, 0), (0, 24), (12, 24)]))
    yield lit.difference(keyhole), sheet.difference(keyhole)
    # A roof, two walls and a drop, in four strokes.
    roof = brush("M2.4 11.4L12 3.2L21.8 11.8", 2)
    roof = affinity.scale(roof, 1, 1.04)
    walls = brush("M5 11.8V20.4H18.8V12.4", 4)
    drop = unary_union([Point(12, 12.6).buffer(1.9), brush("M12 13V18", 1)])
    yield unary_union([roof, walls, drop]), Polygon()
    # Knitted, with a seam of yarn around it and a button for the lock.
    hole = shape(HOLE).buffer(0.25)
    seam = yarn(HOUSE, 2.2)
    yield seam.union(hole), knit(house.buffer(-1.2)).difference(hole.buffer(0.7))
    # A slip of lacquer with a line of gold inside its edge.
    hole = shape(HOLE)
    ring = house.buffer(-1.1).difference(house.buffer(-1.75))
    yield house.difference(ring).difference(hole), Polygon()


def text(solid, places=2):
    if isinstance(solid, list):
        return " ".join(text(one, places) for one in solid)
    solid = solid.simplify(0.025 if places == 2 else 0.04)
    parts = solid.geoms if isinstance(solid, MultiPolygon) else [solid]
    out = []
    for part in parts:
        if part.is_empty or part.area < 0.05:
            continue
        for ring in [part.exterior, *part.interiors]:
            dots = [f"{x:.{places}f} {y:.{places}f}" for x, y in list(ring.coords)[:-1]]
            out.append("M" + "L".join(dots) + "z")
    return "".join(out)


def stroke():
    """One long line of the brush, on a strip of 240 by 10."""
    run = brush("M3 5.4C40 3.8 80 6.6 120 5C160 3.6 200 6.2 236 4.8", 3)
    dry = [LineString([(x, y), (x + long, y + 0.2)]).buffer(0.16) for x, y, long in ((96, 4.6, 26), (138, 5.6, 34), (182, 4.7, 40), (204, 5.7, 26))]
    return run.difference(unary_union(dry))


HEAD = """// Made by tools/icons.py. Change the icons there.

// The same icon as each material makes it: porcelain, glass, paper, ink,
// wool, lacquer. `line` is drawn in full, `body` and `pane` are lighter.
export struct GlyphData { line: [string], body: [string], pane: string }

export global Glyphs {
"""


def main():
    rows = []
    made = {name: list(draw(name)) for name in ICONS} | {"house": list(mark())}
    for name, four in made.items():
        quote = lambda all: "[" + ", ".join(f'"{one}"' for one in all) + "]"
        bodies = [text(body[0]) if isinstance(body, list) else text(body) for _, body in four]
        pane = next((text(body[1]) for _, body in four if isinstance(body, list)), "")
        rows.append(f'    out property <GlyphData> {name}: {{ line: {quote([text(line) for line, _ in four])}, body: {quote(bodies)}, pane: "{pane}" }};\n')
    rows.append(f'    out property <string> stroke: "{text(affinity.scale(stroke(), 1, 2.2, origin=(0, 5)))}";\n')
    OUT.write_text(HEAD + "".join(rows) + "}\n", "utf-8")
    web = {}
    for name, all in made.items():
        parts = [[line, *(body if isinstance(body, list) else [body])] for line, body in all]
        web[name] = [[text(one, 1) for one in part if text(one, 1)] for part in parts]
    WEB.write_text(
        "// Made by tools/icons.py. Change the icons there.\n"
        "// For each icon: porcelain, glass, paper, ink, wool, lacquer. The line first, then what is lighter.\n"
        f"globalThis.homeVaultGlyphs = {json.dumps(web, separators=(',', ':'))};\n",
        "utf-8",
    )
    if len(sys.argv) > 1:
        picture(made, sys.argv[1])


def picture(made, to):
    """All of them side by side, to look at."""
    inks = [("#1650b8", 0.2), ("#0a58d8", 0.22), ("#a5341d", 0.34), ("#15161a", 0), ("#a3201a", 0.4), ("#a3200f", 0.36)]
    size, names = 64, list(made)
    out = []
    for row, (ink, light) in enumerate(inks):
        for column, name in enumerate(names):
            line, body = made[name][row]
            for scale, dx, dy in ((2, 8, 8 + row * 200), (20 / 24, 22, 70 + row * 200), (16 / 24, 24, 100 + row * 200)):
                at = f'transform="translate({column * size + dx} {dy}) scale({scale})" fill="{ink}" fill-rule="evenodd"'
                for one in body if isinstance(body, list) else [body]:
                    if text(one):
                        out.append(f'<path {at} fill-opacity="{light + (0.24 if name == "house" else 0)}" d="{text(one)}"/>')
                out.append(f'<path {at} d="{text(line)}"/>')
    width, height = size * len(names), 200 * 6
    pathlib.Path(to).write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><rect width="100%" height="100%" fill="#f6f7fa"/>{"".join(out)}</svg>'
    )


if __name__ == "__main__":
    main()
