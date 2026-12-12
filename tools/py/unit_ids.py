"""Print every unit's own id and check the monsters' allowed-zone lists.

Usage:
    python -I unit_ids.py <BIGFILE.DAT> [unit ...]

A unit's id is the dword in header slot 0x3E. Parameter command 14 of a placed
monster lists the ids of the units it may chase in. Without unit names this
prints only the totals; with names, also each unit's id and the ids its
monsters list (docs/notes/monster-perception.md section 5). Read-only.
"""
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from level_params import PARAMS_POINTER, placed, units  # noqa: E402

UNIT_ID = 4 * 0x3E
ALLOWED_ZONES = 14


def zone_lists(region):
    """The ids named by every command-14 list of the unit, as i16."""
    zones = set()
    for _, record in placed(region):
        at = struct.unpack_from('<I', region, record + PARAMS_POINTER)[0]
        while at:
            command, count = struct.unpack_from('<HH', region, at)
            if command == 0:
                break
            if command == ALLOWED_ZONES:
                zones.update(struct.unpack_from('<%di' % count, region, at + 4))
            at += 4 + 4 * count
    return zones


def main(argv):
    if len(argv) < 2:
        print(__doc__)
        return 1
    ids, with_lists, matching = [], 0, 0
    for name, region in units(argv[1]):
        unit_id = struct.unpack_from('<h', region, UNIT_ID)[0]
        zones = zone_lists(region)
        ids.append(unit_id)
        with_lists += bool(zones)
        matching += unit_id in zones
        if name in argv[2:]:
            print('%s id=%d zones=%s' % (name, unit_id, sorted(zones)))
    print('units=%d distinct_ids=%d with_zone_lists=%d listing_their_own_id=%d' % (
        len(ids), len(set(ids)), with_lists, matching))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
