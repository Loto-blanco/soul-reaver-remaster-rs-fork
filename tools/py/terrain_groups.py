"""Print the terrain groups of the levels: which faces each one has and its flags.

Usage (inside tools/py, without -I, because it imports other scripts):
    python terrain_groups.py <BIGFILE.DAT> [unit]

A room lists its terrain in groups (room +0x44 count, +0x48 records of 36 bytes).
Each one is a tree whose leaves name runs of faces, and scripts hide it or let
Raziel through it by its id, or move it, or it moves with an object
(docs/notes/terrain-groups.md). Without a unit it
checks all of them: that every face belongs to one group, the flags they start with
and how many closed doors are a group. Read-only.
"""
import math
import struct
import sys
from collections import Counter

from level_params import placed, units
from unit_portals import u32

GROUP, LEAF, FACE = 36, 48, 12
DOORS = {'sudoor', 'wrpdoor', 'sugate', 'sugatea', 'dblgate', 'nitdbld', 'skdoor', 'avdoor', 'catdoor'}


def groups(region):
    """[(id, flags, [face indices])] in the room's order."""
    room = u32(region, 0)
    count, at = u32(region, room + 0x44), u32(region, room + 0x48)
    faces, face_at = u32(region, room + 0x14), u32(region, room + 0x20)
    found = []
    for index in range(count):
        record = at + GROUP * index
        first, last = u32(region, record + 4), u32(region, record + 8)
        flags, ident = struct.unpack_from('<H', region, record + 0x12)[0], struct.unpack_from('<h', region, record + 0x1A)[0]
        mine = []
        for leaf in range(first, last, LEAF):
            start, number = struct.unpack_from('<Ih', region, leaf + 8)
            mine += range((start - face_at) // FACE, (start - face_at) // FACE + number)
        found.append((ident, flags, [face for face in mine if 0 <= face < faces]))
    return found


def in_doorway(region, place, facing):
    """The faces that cross the way through a door, 100 above its sill."""
    room = u32(region, 0)
    count, faces, points_at, face_at = (u32(region, room + at) for at in (0x10, 0x14, 0x1C, 0x20))
    sin, cos = math.sin(facing / 4096 * math.tau), math.cos(facing / 4096 * math.tau)

    def local(index):
        x, y, z = (a - b for a, b in zip(struct.unpack_from('<3h', region, points_at + 12 * index), place))
        return x * cos + y * sin, y * cos - x * sin, z

    for face in range(faces):
        a, b, c, kind = struct.unpack_from('<3HB', region, face_at + FACE * face)
        if kind & 0x40 or max(a, b, c) >= count:
            continue
        (x1, y1, z1), (x2, y2, z2), (x3, y3, z3) = local(a), local(b), local(c)
        whole = (x2 - x1) * (z3 - z1) - (x3 - x1) * (z2 - z1)
        if abs(whole) < 1:
            continue
        u = (-x1 * (z3 - z1) - (x3 - x1) * (100 - z1)) / whole
        v = ((x2 - x1) * (100 - z1) + x1 * (z2 - z1)) / whole
        if u >= 0 and v >= 0 and u + v <= 1 and abs(y1 + u * (y2 - y1) + v * (y3 - y1)) < 120:
            yield face


def main(argv):
    if len(argv) not in (2, 3):
        print(__doc__)
        return 1
    flags, levels, loose, twice, doors = Counter(), 0, 0, 0, Counter()
    for unit, region in units(argv[1]):
        if len(argv) == 3 and unit.lower() != argv[2].lower():
            continue
        try:
            found = groups(region)
        except struct.error:
            continue  # a piece of an archive that is no level
        levels += 1
        owner = {}
        for index, (ident, flag, faces) in enumerate(found):
            flags[flag] += 1
            for face in faces:
                twice += face in owner
                owner[face] = index
            if len(argv) == 3:
                room = u32(region, 0)
                follows = u32(region, u32(region, room + 0x48) + GROUP * index + 0x1C)
                names = [name for name, record in placed(region) if follows and u32(region, record + 0x14) == follows]
                print('group id=%d flags=%d faces=%d%s' % (ident, flag, len(faces), ' with %s %d' % (names[0], follows) if names else ''))
        loose += u32(region, u32(region, 0) + 0x14) - len(owner)
        for name, record in placed(region):
            if name.lower() in DOORS:
                facing = struct.unpack_from('<h', region, record + 0x1C)[0]
                walls = {found[owner[face]][:2] for face in in_doorway(region, struct.unpack_from('<3h', region, record + 0x20), facing) if face in owner}
                doors[tuple(sorted({flag for _, flag in walls}))] += 1
                if len(argv) == 3:
                    print('%s closed by %s' % (name, sorted(walls)))
    print('levels %d, groups by flags: %s' % (levels, dict(flags.most_common())))
    print('faces in no group %d, in two %d' % (loose, twice))
    print('doors by the flags of the group that closes them: %s' % dict(doors))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
