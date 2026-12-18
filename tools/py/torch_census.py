"""List the weapons that burn, the fires that light them and their levels.

Usage (inside tools/py, because it imports the other scripts):
    python torch_census.py <BIGFILE.DAT>

A weapon (family 0) with type bit 0x20 burns. A fixture (family 3) whose second
mask (+0x0A) has 0x400 takes an unlit torch, and use 2 (+0x0E) lights it
(docs/notes/weapons.md section 8). Read-only.
"""
import struct
import sys

from level_params import params, placed, units
from monster_variants import containers

PHYSICAL = 0xB00B
STARTS_UNLIT = 0x15


def light_of(data, at):
    """The keys of a light: red, green, blue, radius (torch-light.md)."""
    if not at:
        return 'no'
    count, bone, speed, keys = struct.unpack_from('<2BhI', data, at)
    return f'bone {bone} speed {speed} keys {[struct.unpack_from("<4h", data, keys + 8 * key) for key in range(count)]}'


def main(path):
    burning, fires = {}, {}
    for _, data in containers(path):
        name_at, tuning = (struct.unpack_from('<I', data, at)[0] for at in (0x24, 0x1C))
        name = data[name_at:name_at + 8].split(b'\0')[0].decode('latin1').strip('_').lower()
        if not tuning or tuning + 8 > len(data):
            continue
        family, magic, kind = struct.unpack_from('<3H', data, tuning + 2)
        if magic != PHYSICAL:
            continue
        if family == 0 and kind & 0x20 and tuning + 0x1C <= len(data):
            light = struct.unpack_from('<I', data, tuning + 0x18)[0]
            burning[name] = f'type={kind:#x} class={data[tuning + 0x14]} light={light_of(data, light)}'
        elif family == 3 and tuning + 0x26 <= len(data):
            mask, _, use = struct.unpack_from('<3H', data, tuning + 0x0A)
            if mask & 0x400 and use == 2:
                stand, reach = (struct.unpack_from('<H', data, tuning + at)[0] for at in (0x16, 0x1E))
                fires[name] = f'clip={data[tuning + 0x13]} lights={data[tuning + 0x14] * 100} stand={stand} reach={reach}'
    for title, found in (('weapons that burn', burning), ('fires that light them', fires)):
        print(title)
        for name, text in sorted(found.items()):
            print(f'  {name:8} {text}')
    for unit, region in units(path):
        here = []
        for name, record in placed(region):
            name = name.strip('_').lower()
            if name in burning or name in fires:
                unlit = dict(params(region, record) or []).get(STARTS_UNLIT, (0,))[0] & 1
                at = struct.unpack_from('<3h', region, record + 0x20)
                here.append(f'{name}{at}{" unlit" if unlit else ""}')
        if here:
            print(f'{unit:8} {" ".join(here)}')


if __name__ == '__main__':
    main(sys.argv[1])
