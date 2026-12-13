"""Tell which level units can be reached from one through the doorways.

Usage (inside tools/py, without -I, because it imports other scripts):
    python unit_reach.py <BIGFILE.DAT> [first unit, default under1]

It follows the doorway list of every unit (docs/notes/unit-doorways.md), not the
walls, closed doors or jumps on the way. Warp gates are listed, not followed.
Read-only.
"""
import collections
import struct
import sys

from level_params import units
from unit_portals import portals


def main(argv):
    if len(argv) not in (2, 3):
        print(__doc__)
        return 1
    ways = {}
    for name, region in units(argv[1]):
        try:
            ways[name.lower()] = [portal[0] for portal in portals(region)]
        except struct.error:
            continue
    first = (argv[2] if len(argv) == 3 else 'under1').lower()
    away, queue = {first: 0}, collections.deque([first])
    while queue:
        unit = queue.popleft()
        for target in ways[unit]:
            if target in ways and target not in away:
                away[target] = away[unit] + 1
                queue.append(target)
    print('%d of %d units from %s' % (len(away), len(ways), first))
    print('not reached: %s' % ', '.join(sorted(set(ways) - set(away))))
    print('farthest: %s' % ', '.join(sorted(away, key=away.get)[-5:]))
    print('warp gates: %s' % ', '.join(sorted(unit for unit in ways if 'warpgate' in ways[unit])))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
