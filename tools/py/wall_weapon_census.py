"""List the weapons that Raziel pulls out of a wall or a floor, and their levels.

Usage (inside tools/py, because it imports the other scripts):
    python wall_weapon_census.py <BIGFILE.DAT>

They are fixtures (family 3) that bare hands work (docs/notes/weapons.md section 9).
Read-only.
"""
import struct
import sys

from level_params import params, placed, units
from monster_variants import containers

PHYSICAL = 0xB00B


def is_pulled(data, at):
    """His bare hands (+0x08 bit 0x800) pull it out (use 1 at +0x0C)."""
    mask, _, use = struct.unpack_from('<3H', data, at + 8)
    return mask & 0x800 and use == 1


def main(path):
    found = {}
    for _, data in containers(path):
        name_at, tuning = (struct.unpack_from('<I', data, at)[0] for at in (0x24, 0x1C))
        name = data[name_at:name_at + 8].split(b'\0')[0].decode('latin1').strip('_').lower()
        if not tuning or tuning + 0x28 > len(data):
            continue
        family, magic, kind = struct.unpack_from('<3H', data, tuning + 2)
        if magic != PHYSICAL or family != 3 or not is_pulled(data, tuning):
            continue
        found[name] = data[tuning:tuning + 0x40].hex(' ', 2)
    for name, text in sorted(found.items()):
        print(f'{name:8} {text}')
    for unit, region in units(path):
        here = []
        for name, record in placed(region):
            name = name.strip('_').lower()
            if name in found:
                at = struct.unpack_from('<3h', region, record + 0x20)
                turn = struct.unpack_from('<3h', region, record + 0x18)
                here.append(f'{name}{at} turn {turn} {params(region, record) or ""}')
        if here:
            print(f'{unit:8} {"; ".join(here)}')


if __name__ == '__main__':
    main(sys.argv[1])
