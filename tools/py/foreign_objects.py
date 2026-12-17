"""Find the objects that a level's scripts name and another level holds.

Usage (inside tools/py, without -I, because it imports other scripts):
    python foreign_objects.py <BIGFILE.DAT> [all]

A script names an object by its id. The object can stand in a neighbouring level:
the game looks for it in every loaded level. For each shot of a camera (or, with
"all", for each use) whose object is not in the script's own level, it prints
where the object is and how many doorways away that level is. Read-only.
"""
import collections
import struct
import sys

from event_attributes import Scripts
from level_params import placed, units
from unit_portals import portals


def main(argv):
    if len(argv) not in (2, 3):
        print(__doc__)
        return 1
    levels = {}
    for name, region in units(argv[1]):
        levels.setdefault(name.lower(), region)
    homes, doors = collections.defaultdict(list), {}
    for name, region in levels.items():
        try:
            for what, record in placed(region):
                homes[struct.unpack_from('<I', region, record + 0x14)[0]].append((name, what))
            doors[name] = {door[0] for door in portals(region)}
        except struct.error:
            doors.setdefault(name, set())

    def away(start, goals):
        near, seen = {start}, {start}
        for steps in range(1, 4):
            near = {door for unit in near for door in doors.get(unit, ())} - seen
            seen |= near
            if near & goals:
                return steps
        return None

    seen = collections.Counter()
    for name, region in levels.items():
        scripts = Scripts(region)
        found = collections.Counter()
        try:
            for _, number, slots, table in scripts.signals():
                for _, action in slots:
                    for _, kind, _, _, text in scripts.run(action, table) if action else ():
                        if not text or 'object ' not in text:
                            continue
                        if len(argv) == 3 or '.42.44' in text or '.42.45' in text:
                            found[number, text] += 1
        except (struct.error, IndexError):
            continue
        for (number, text), count in sorted(found.items()):
            ident = int(text.split('object ')[1].split('.')[0].split(' ')[0].rstrip(')'))
            places = homes.get(ident, [])
            steps = away(name, {unit for unit, _ in places})
            seen['%s doorways away' % steps if places else 'nowhere'] += count
            print('%-9s signal %4d  %-34s %s' % (name, number, text, ', '.join('%s:%s' % place for place in places) or 'nowhere'),
                  '' if steps is None else '(%d away)' % steps)
    print(dict(seen))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
