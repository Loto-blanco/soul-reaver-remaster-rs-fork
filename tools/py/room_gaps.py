"""Find the openings a room was built with: holes in its mesh and unused exits.

A cut link can leave its opening behind. Two traces are printed for a level:
trigger faces whose signal record is empty, which are exits that lost their
link, and holes: closed chains of edges that only one solid face uses.

Usage: python tools/py/room_gaps.py <game folder> <archive|cut|demo> <UNIT> [min size]

Holes are listed with their box, their width over the ground, their height and
the direction of that width in degrees (0..180), to compare with the doorway on
the other side (unit_portals.py). Holes smaller than `min size` (default 400)
are left out. Read-only.
"""
import collections
import math
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from level_params import units  # noqa: E402
from loose_levels import files, region_of  # noqa: E402
from unit_portals import portals, signal, triggers, u32  # noqa: E402


def level(game, chosen, unit):
    if chosen == "archive":
        found = units(os.path.join(game, "BIGFILE.DAT"))
        return next(r for n, r in found if n.lower() == unit)
    folder = os.path.join(game, {"cut": "AREA", "demo": "AREA_E3"}[chosen])
    path = next(p for n, p in files(folder) if n.lower() == unit)
    with open(path, "rb") as f:
        return region_of(f.read())


def solid(r):
    room = u32(r, 0)
    verts, faces, va, fa = (u32(r, room + o) for o in (0x10, 0x14, 0x1C, 0x20))
    points = [struct.unpack_from("<3h", r, va + 12 * v) for v in range(verts)]
    for i in range(faces):
        a, b, c, attr = struct.unpack_from("<3HB", r, fa + 12 * i)
        if not attr & 0x40 and max(a, b, c) < verts:
            yield points[a], points[b], points[c]


def holes(r):
    used = collections.Counter()
    for face in solid(r):
        for i in range(3):
            used[frozenset((face[i], face[(i + 1) % 3]))] += 1
    near = collections.defaultdict(set)
    for edge, count in used.items():
        if count == 1 and len(edge) == 2:
            a, b = edge
            near[a].add(b)
            near[b].add(a)
    while near:
        todo, loop = [next(iter(near))], set()
        while todo:
            point = todo.pop()
            if point not in loop:
                loop.add(point)
                todo.extend(near.pop(point, ()))
        yield sorted(loop)


def shape(points):
    low = [min(p[i] for p in points) for i in range(3)]
    high = [max(p[i] for p in points) for i in range(3)]
    a, b = max(((a, b) for a in points for b in points), key=lambda e: math.dist(e[0][:2], e[1][:2]))
    angle = math.degrees(math.atan2(b[1] - a[1], b[0] - a[0])) % 180
    return low, high, math.dist(a[:2], b[:2]), high[2] - low[2], angle


def show(kind, points):
    low, high, width, height, angle = shape(points)
    print("%-9s %s %s  width %5d height %5d direction %5.1f  points %d" % (kind, low, high, width, height, angle, len(points)))


def main():
    game, chosen, unit = sys.argv[1], sys.argv[2], sys.argv[3].lower()
    least = int(sys.argv[4]) if len(sys.argv) > 4 else 400
    r = level(game, chosen, unit)
    for p in portals(r):
        v = p[4]
        show("to " + p[0], [v[10 + 4 * i:13 + 4 * i] for i in range(6)])
    lost = collections.defaultdict(set)
    for offset, points in triggers(r):
        if signal(r, offset)[0] == 0:
            lost[offset].update(points)
    for points in lost.values():
        show("lost exit", sorted(points))
    for points in sorted(holes(r), key=lambda p: -shape(p)[2]):
        if shape(points)[2] >= least:
            show("hole", points)


if __name__ == "__main__":
    main()
