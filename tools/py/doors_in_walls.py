"""Check that doors and switches, turned as their records say, fit their walls.

Usage (inside tools/py, without -I, because it imports other scripts):
    python doors_in_walls.py <BIGFILE.DAT> [name ...]

For every placed object with one of the names it measures the upright walls within
500 units and prints which share of them is aligned with the object, turned by its
record's rotation and not turned. Read-only. See docs/notes/object-rotation-field.md.
"""
import math
import struct
import sys
from collections import Counter

from level_params import placed, units
from room_gaps import solid

NAMES = ['sudoor', 'wrpdoor', 'dblgate', 'sugate', 'catdoor', 'avdoor', 'plswtch', 'valve']
QUARTER, REACH, SLACK = 1024, 500, 40


def walls(region, place):
    """The area of the upright faces near a place by direction, in a quarter turn."""
    found = Counter()
    for face in solid(region):
        if min(math.dist(point, place) for point in face) > REACH:
            continue
        u, v = ([face[k][i] - face[0][i] for i in range(3)] for k in (1, 2))
        x, y, z = u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]
        flat = math.hypot(x, y)
        if flat and abs(z) < flat * 0.2:
            found[round(math.atan2(y, x) / math.tau * 4096) % QUARTER] += flat
    return found


def share(found, angle):
    near = lambda way: min((way - angle) % QUARTER, (angle - way) % QUARTER) < SLACK
    return sum(area for way, area in found.items() if near(way)) / sum(found.values())


def main(argv):
    if len(argv) < 2:
        print(__doc__)
        return 1
    names, total, fit = [name.lower() for name in argv[2:]] or NAMES, 0, 0
    for unit, region in units(argv[1]):
        for name, record in placed(region):
            if name.lower() not in names:
                continue
            facing = struct.unpack_from('<h', region, record + 0x1C)[0]
            found = walls(region, struct.unpack_from('<3h', region, record + 0x20))
            if found:
                turned = share(found, facing)
                total, fit = total + 1, fit + (turned > 0.5)
                print('%-9s %-8s facing=%5d aligned=%.2f unturned=%.2f' % (unit, name, facing, turned, share(found, 0)))
    print('%d of %d fit their walls' % (fit, total))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
