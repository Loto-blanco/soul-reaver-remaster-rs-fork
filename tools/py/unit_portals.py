"""Check the doorways between level units: portals, trigger faces and links.

A unit's room record points at a list of portals (one per doorway). A portal
names the unit behind it and the portal on the other side, and carries a box
and two triangles. Room faces with attribute bit 0x40 are trigger faces: their
last u16 is a byte offset into the signal table the room record points at,
where the link record of that doorway starts. This script checks all of that on a set of levels.

Usage: python tools/py/unit_portals.py <game folder> [archive|cut|demo] [UNIT]
"""
import collections
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from level_params import units  # noqa: E402
from loose_levels import files, region_of  # noqa: E402

PORTALS, PORTAL = 0x30, 0x5C
SIGNALS = 0x50
CHANGE_UNIT = 18


def u32(r, at):
    return struct.unpack_from("<I", r, at)[0]


def portals(r):
    """[(target, number there, own number, unit id, 34 shorts)]."""
    at = u32(r, u32(r, 0) + PORTALS)
    out = []
    for k in range(u32(r, at) if at else 0):
        x = at + 4 + k * PORTAL
        if x + PORTAL > len(r):
            break
        name = r[x:x + 16].split(b"\0")[0].decode("latin1").lower()
        target, _, number = name.partition(",")
        own, unit = struct.unpack_from("<2i", r, x + 16)
        out.append((target, int(number) if number.isdigit() else 0, own, unit, struct.unpack_from("<34h", r, x + 24)))
    return out


def triggers(r):
    """[(byte offset in the signal table, the face's three points)]."""
    room = u32(r, 0)
    verts, faces, va, fa = (u32(r, room + o) for o in (0x10, 0x14, 0x1C, 0x20))
    out = []
    for i in range(faces):
        a, b, c, attr, _, _, tex = struct.unpack_from("<3HBBHH", r, fa + 12 * i)
        if attr & 0x40 and tex != 0xFFFF and max(a, b, c) < verts:
            out.append((tex, [struct.unpack_from("<3h", r, va + 12 * v) for v in (a, b, c)]))
    return out


def signal(r, offset):
    """(first signal id, its values, name) of the record at a table offset."""
    at = u32(r, u32(r, 0) + SIGNALS) + offset
    if at + 32 > len(r):
        return 0, -1, 0, 0, ""
    count, _, sid, own, unit = struct.unpack_from("<4Ii", r, at)
    name = r[at + 20:at + 32].split(b"\0")[0].decode("latin1").lower() if sid == CHANGE_UNIT else ""
    return count, sid, own, unit, name


def check(levels):
    seen = collections.Counter()
    for unit, r in levels.items():
        try:
            doors, faces = portals(r), triggers(r)
        except struct.error:
            seen["unit not readable"] += 1
            continue
        fired = collections.defaultdict(list)
        for offset, points in faces:
            _, sid, own, _, name = signal(r, offset)
            seen["trigger faces, " + ("change unit" if sid == CHANGE_UNIT else "other signals")] += 1
            if sid == CHANGE_UNIT:
                fired[own, name.split(",")[0]].append(points)
        for target, number, own, uid, v in doors:
            seen["portals"] += 1
            seen["portal has trigger faces"] += (own, target) in fired
            if target not in levels:
                seen["to a unit outside this set"] += 1
                continue
            other = [p for p in portals(levels[target]) if p[2] == number]
            if len(other) != 1:
                seen["twin missing"] += 1
                continue
            w = other[0][4]
            seen["twin names this portal"] += other[0][0] == unit and other[0][1] == own
            off = max(abs((v[4 + i] - v[i]) - (w[4 + i] - w[i])) for i in range(3))
            seen["boxes of equal size (2 units)" if off <= 2 else "boxes of other size"] += 1
    for key, n in sorted(seen.items()):
        print("%6d  %s" % (n, key))


def main():
    game = sys.argv[1]
    chosen = sys.argv[2] if len(sys.argv) > 2 else "archive"
    if chosen == "archive":
        levels = {n.lower(): r for n, r in units(os.path.join(game, "BIGFILE.DAT"))}
    else:
        folder = os.path.join(game, {"cut": "AREA", "demo": "AREA_E3"}[chosen])
        levels = {}
        for name, path in files(folder):
            with open(path, "rb") as f:
                levels[name.lower()] = region_of(f.read())
    if len(sys.argv) < 4:
        return check(levels)
    r = levels[sys.argv[3].lower()]
    for p in portals(r):
        print("portal %-14s there %3d here %3d unit %6d  box %s %s" % (*p[:4], p[4][0:3], p[4][4:7]))
    for offset, points in triggers(r):
        print("face -> signal %s  %s" % (signal(r, offset), points))


if __name__ == "__main__":
    main()
