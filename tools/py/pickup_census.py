"""List what Raziel takes by walking up to it, and the levels that place it.

Usage (inside tools/py, because it imports monster_variants.py):
    python -B pickup_census.py <BIGFILE.DAT>

Reads the physical record behind each container's +0x1C pointer (marker 0xB00B
at +4, family 5 at +2): the kind at +8, the amount at +0xA and the reach at +0xC
(docs/notes/player-health.md section 5b).
"""
import collections
import struct
import sys

from level_params import placed, units
from monster_variants import containers

KINDS = {1: 'piece of health', 2: 'glyph energy', 3: 'glyph or reaver', 4: 'nothing', 5: 'room for energy',
         6: 'full health', 7: 'full energy'}


def main(path):
    levels = collections.defaultdict(collections.Counter)
    for unit, region in units(path):
        try:
            for name, _ in placed(region):
                levels[name.lower().rstrip('_')][unit] += 1
        except (struct.error, IndexError):
            continue
    seen = set()
    for _entry, region in containers(path):
        word = lambda at: struct.unpack_from('<I', region, at)[0]
        name = region[word(0x24):][:8].split(b'\0')[0].decode('latin1').lower().rstrip('_')
        record = word(0x1C)
        if name in seen or record == 0 or record + 16 > len(region):
            continue
        _version, family, marker, _kind = struct.unpack_from('<4H', region, record)
        if marker != 0xB00B or family != 5:
            continue
        seen.add(name)
        kind, amount, reach = struct.unpack_from('<HHI', region, record + 8)
        where = levels[name]
        print(f"{name:8} kind={kind} ({KINDS.get(kind, '?')}) amount=0x{amount:x} reach={reach} "
              f"placed={sum(where.values())} in {', '.join(sorted(where)) or 'no level'}")


if __name__ == '__main__':
    main(sys.argv[1])
