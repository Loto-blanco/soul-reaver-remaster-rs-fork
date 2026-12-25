"""List the powers of the glyphs (docs/notes/glyphs.md).

Usage (inside tools/py, without -I, because it imports other scripts):
    python -B glyph_powers.py <game data dir>

The costs, sizes and colours are in the data block of the `glphicon` object, and
the clips of Raziel in the table at +0x20 of his block. An effect of type 8 in a
clip lets the wave go. Read-only.
"""
import os
import struct
import sys

from clip_effects import events
from monster_variants import containers

POWERS = ('force', 'stone', 'sound', 'water', 'fire', 'sunlight', 'shift')


def main(folder):
    blocks = {}
    for _, data in containers(os.path.join(folder, 'BIGFILE.DAT')):
        name = struct.unpack_from('<I', data, 0x24)[0]
        name = data[name:name + 8].split(b'\0')[0].decode('latin1').strip('_').lower()
        if name in ('glphicon', 'raziel') and name not in blocks:
            blocks[name] = data, struct.unpack_from('<I', data, 0x1C)[0]
    data, block = blocks['glphicon']
    for index, power in enumerate(POWERS):
        cost = struct.unpack_from('<b', data, block + 4 + index)[0]
        size = struct.unpack_from('<h', data, block + 0x0C + 2 * index)[0]
        print(f'{power:9} costs {cost:2}, wave {size}')
    first = block + 0x1C
    print('colours:', *(data[first + 4 * index:first + 4 * index + 4].hex() for index in range(26)))
    with open(os.path.join(folder, 'OBJECT', 'RAZIEL.SRA'), 'rb') as source:
        waves = [(clip, key) for clip, _, kind, key, payload in events(source.read()) if kind == 1 and payload[0] == 8]
    data, block = blocks['raziel']
    table = struct.unpack_from('<I', data, block + 0x20)[0]
    for index in range(7):
        record = struct.unpack_from('<I', data, table + 4 * index)[0]
        while record:
            clips, following, until, frames, speed = struct.unpack_from('<IIhhh', data, record)
            clip = data[clips:clips + 8]
            print(f'entry {index}: clips {tuple(clip[:3])} blend {clip[3]} then {clip[4:].hex()}, ends by {until} ({frames}), speed {speed},',
                  'wave at', [key for wave, key in waves if wave == clip[0]])
            record = following


if __name__ == '__main__':
    main(sys.argv[1])
