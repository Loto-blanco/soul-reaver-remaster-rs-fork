"""List every monster placed dead: how it died, its soul and what lies near it.

Usage (inside tools/py, because it imports level_params.py):
    python corpse_census.py <BIGFILE.DAT>

A monster whose parameter list sets the initial behaviour 13 (command 1) is a
corpse. Command 15 is the id of the placed soul that belongs to it and command
16 how it died, 0 being run through (docs/notes/weapons.md section 6).
Read-only.
"""
import struct
import sys

from level_params import params, placed, units

PLACED_DEAD = 13
NEAR = 1000


def main(path):
    for unit, region in units(path):
        objects = [(name, record, struct.unpack_from('<3h', region, record + 0x20)) for name, record in placed(region)]
        for name, record, at in objects:
            commands = dict(params(region, record) or [])
            if commands.get(1, (None,))[0] != PLACED_DEAD:
                continue
            soul = commands.get(15, ('-',))[0]
            death = commands.get(16, ('-',))[0]
            near = []
            for other, its_record, there in objects:
                gap = sum((a - b) ** 2 for a, b in zip(at, there)) ** 0.5
                if its_record != record and gap < NEAR:
                    near.append((round(gap), other))
            around = ' '.join(f'{other}:{gap}' for gap, other in sorted(near))
            print(f'{unit:8} {name:8} at={at} death={death} soul={soul} near={around}')


if __name__ == '__main__':
    main(sys.argv[1])
