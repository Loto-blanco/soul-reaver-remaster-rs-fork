"""Print the ground that kills: the terrain groups of fire, sun, shade and water,
and what is under each monster of a unit in the sun.

Usage (inside tools/py, without -I, because it imports other scripts):
    python deadly_ground.py <BIGFILE.DAT> [unit]

The flags of a terrain group (record +0x12): 0x20 is fire, 0x10 or 0x40 sun,
0x80 water and 0x8 shade. The unit flag 2 (header +0xCC) puts everything that is
not shade in the sun (docs/notes/vampire-deaths.md section 5). Read-only.
"""
import struct
import sys
from collections import Counter

from level_params import params, placed, units
from terrain_groups import FACE, groups
from unit_portals import u32

# In a placed record, and the command that picks the variant.
POSITION, VARIANT = 0x20, 6
NAMES = {0x8: 'shade', 0x10: 'sun10', 0x20: 'fire', 0x40: 'sun40', 0x80: 'water'}
MONSTERS = {'skinner', 'ronin', 'wallcr', 'morlock', 'aluka', 'hunter', 'vlgra', 'vlgrb', 'vlgrc', 'wrshp'}


def floors(region):
    """[(three points, group flags)] of the faces that look up."""
    room = u32(region, 0)
    points_at, face_at = u32(region, room + 0x1C), u32(region, room + 0x20)
    count = u32(region, room + 0x10)
    found = []
    for _, flags, faces in groups(region):
        for face in faces:
            *corners, kind = struct.unpack_from('<3HB', region, face_at + FACE * face)
            if kind & 0x40 or max(corners) >= count:
                continue
            a, b, c = (struct.unpack_from('<3h', region, points_at + 12 * corner) for corner in corners)
            if (b[0] - a[0]) * (c[1] - a[1]) != (c[0] - a[0]) * (b[1] - a[1]):
                found.append(((a, b, c), flags))
    return found


def under(faces, place):
    """(height, group flags) of the first face below a point, 100 above it."""
    best = None
    for (a, b, c), flags in faces:
        whole = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
        u = ((place[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (place[1] - a[1])) / whole
        v = ((b[0] - a[0]) * (place[1] - a[1]) - (place[0] - a[0]) * (b[1] - a[1])) / whole
        if u < 0 or v < 0 or u + v > 1:
            continue
        z = a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2])
        if z <= place[2] + 100 and (best is None or z > best[0]):
            best = (z, flags)
    return best


def names(flags):
    return '+'.join(name for bit, name in NAMES.items() if flags & bit) or '-'


def main(argv):
    if len(argv) not in (2, 3):
        print(__doc__)
        return 1
    totals = Counter()
    for unit, region in units(argv[1]):
        if len(argv) == 3 and unit != argv[2]:
            continue
        sunny = bool(u32(region, 0xCC) & 2)
        try:
            faces = floors(region)
        except struct.error:
            print(f'{unit} has terrain that cannot be read')
            continue
        kinds = Counter(names(flags) for _, flags, mine in groups(region) for _ in mine)
        kinds.pop('-', None)
        stands = []
        for name, record in placed(region):
            if name.rstrip('_') in MONSTERS:
                place = struct.unpack_from('<3h', region, record + POSITION)
                ground = under(faces, place)
                kind = names(ground[1]) if ground else 'nothing'
                variant = next((args[0] for command, args in params(region, record) or [] if command == VARIANT), '*')
                stands.append(f'{name}/{variant}:{kind}')
                totals[('sunny' if sunny else 'dark', kind)] += 1
        if kinds or sunny:
            print(f'{unit} sunny={int(sunny)} faces={dict(kinds)} {" ".join(stands)}')
    print(dict(totals))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
