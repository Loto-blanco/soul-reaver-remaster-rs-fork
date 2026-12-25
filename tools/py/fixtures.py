"""List the objects that Raziel works with what he holds: fires, weapons stuck in
walls, doors of the Soul Reaver (docs/notes/soul-reaver.md).

    python -B fixtures.py <BIGFILE.DAT> [object ...]
"""
import struct
import sys

from monster_variants import containers

PHYSICAL, FIXTURE, USABLE = 0xB00B, 3, 0x80
HOLDS = [(0x1, 'anything'), (0x2, 'spectral reaver'), (0x4, 'material reaver'), (0x40, 'fire reaver'),
         (0x200, 'lit torch'), (0x400, 'unlit torch'), (0x800, 'bare hands')]


def holds(mask):
    known = [name for bit, name in HOLDS if mask & bit]
    rest = mask & ~sum(bit for bit, _ in HOLDS)
    return ' or '.join(known + [f'0x{rest:X}'] * bool(rest)) or 'nothing works'


def fixtures(path):
    for _, data in containers(path):
        name_at, tuning = struct.unpack_from('<I', data, 0x24)[0], struct.unpack_from('<I', data, 0x1C)[0]
        name = data[name_at:name_at + 8].split(b'\0')[0].decode('latin1').rstrip('_').lower()
        if 0 < tuning <= len(data) - 0x28 and struct.unpack_from('<2H', data, tuning + 2) == (FIXTURE, PHYSICAL):
            yield name, data[tuning:tuning + 0x28]


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    wanted, seen = {name.lower() for name in sys.argv[2:]}, set()
    for name, record in fixtures(sys.argv[1]):
        if name in seen or wanted and name not in wanted:
            continue
        seen.add(name)
        flags, *takes = struct.unpack_from('<3H', record, 6)
        does = struct.unpack_from('<2H', record, 0x0C)
        stand, kind, _, squared, reach, below, above = struct.unpack_from('<5H2h', record, 0x16)
        usable = '' if flags & USABLE else ' (he cannot use it)'
        print(f'{name}: flags=0x{flags:X}{usable} frame={record[0x14]} stands={stand} reach={reach} heights={below}..{above}'
              f' cone={record[0x24]},{record[0x25]} lines_up={squared} own_clips={record[0x10]},{record[0x11]} then=0x{kind:X}')
        for way, mask in enumerate(takes):
            if mask:
                clip = record[0x12 + way]
                print(f'    {holds(mask)}: does {does[way]}, clip {"none" if clip == 0xFF else clip}')


if __name__ == '__main__':
    main()
