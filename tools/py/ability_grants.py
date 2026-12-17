"""List the event scripts that give Raziel an ability.

Usage (inside tools/py, without -I, because it imports another script):
    python ability_grants.py <BIGFILE.DAT>

A script action `player.6F = n` gives the ability bit `1 << n`
(docs/notes/abilities.md). Prints each unit, the bit and the value set.
Read-only: the archive is opened for reading only and nothing is written.
"""
import struct
import sys

from event_attributes import Scripts, units

ABILITY = 0x6F


def main(argv):
    if len(argv) != 2:
        print(__doc__)
        return 1
    for name, region in units(argv[1]):
        scripts = Scripts(region)
        try:
            for _, _, slots, table in scripts.signals():
                for _, action in slots:
                    if not action:
                        continue
                    for what, kind, thing, attribute, text in scripts.run(action, table):
                        if what == 'set' and kind == 'Instance' and thing == 'player' and attribute == ABILITY:
                            bit = int(text.rsplit('=', 1)[1])
                            print('%-10s %-18s bit 0x%x' % (name, text, 1 << bit))
        except (struct.error, IndexError, ValueError):
            continue
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
