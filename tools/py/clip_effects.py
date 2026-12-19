"""List the effects that animation clips start (docs/notes/particles.md).

Usage (inside tools/py, without -I, because it imports other scripts):
    python -B clip_effects.py <game data dir>            by object and effect
    python -B clip_effects.py <game data dir> <model>    also by clip, decoded

An event of type 1 in the list of a clip (docs/notes/sra-anim-list.md) has a
type and three arguments, as the effects that an object starts with. Clips that
are borrowed from another object are counted there. Read-only.
"""
import collections
import os
import struct
import sys

from effect_census import describe, glow, light
from monster_variants import containers

BORROWED = 0x0FACE0FF


def events(data):
    """Yield (clip, section, kind, key, payload) of every clip of a .SRA file."""
    table = 4 * (struct.unpack_from('<I', data, 0)[0] + 2)
    base = max(0x800, (table + 0x7FF) & ~0x7FF)
    clip = 0
    while True:
        start = struct.unpack_from('<I', data, base + 4 * clip)[0]
        if start == 0xFFFFFFFF:
            return
        head = base + start
        if struct.unpack_from('<I', data, head)[0] != BORROWED:
            at = struct.unpack_from('<I', data, head + 0x10)[0]
            at = at and at + base
            while at and at + 4 <= len(data):
                size, kind = data[at] >> 2 & 0x3C, data[at + 1]
                if kind == 0xFF or size < 4:
                    break
                yield clip, data[at] & 15, kind, struct.unpack_from('<H', data, at + 2)[0], data[at + 4:at + size]
                at += size
        clip += 1


def main(folder, wanted=None):
    common = {}
    for _, data in containers(os.path.join(folder, 'BIGFILE.DAT')):
        name = struct.unpack_from('<I', data, 0x24)[0]
        name = data[name:name + 8].split(b'\0')[0].decode('latin1').strip('_').lower()
        if name in ('particle', (wanted or '').lower()):
            common[name] = data
    for file in sorted(os.listdir(os.path.join(folder, 'OBJECT'))):
        model, kind = os.path.splitext(file)
        if kind.upper() != '.SRA' or wanted and model.lower() != wanted.lower():
            continue
        with open(os.path.join(folder, 'OBJECT', file), 'rb') as source:
            data = source.read()
        try:
            found = [(clip, key, tuple(payload[:4])) for clip, _, kind, key, payload in events(data) if kind == 1]
        except struct.error:
            print(f'{model}: not readable')
            continue
        if not found:
            continue
        counts = collections.Counter(effect for _, _, effect in found)
        print(f'{model:8} {len(found):3} events in {len({clip for clip, _, _ in found})} clips: '
              + ' '.join(f'{effect}x{count}' for effect, count in counts.most_common()))
        for effect in sorted(counts) if wanted else []:
            print(f'  {effect} at ' + ' '.join(f'{clip}:{key}' for clip, key, other in found if other == effect))
            if effect[0] == 5:
                shared = common['particle']
                table = struct.unpack_from('<I', shared, struct.unpack_from('<I', shared, 0x1C)[0])[0]
                print('    ' + describe(shared[table + 0x30 * effect[1]:][:0x30], common.get(wanted.lower(), shared), shared))
            elif effect[0] == 7:
                print('    ' + glow(common['particle'], effect[1]))
            elif effect[0] in (6, 14, 15, 16, 18):
                print('    ' + light(common['particle'], *effect[:2]))


if __name__ == '__main__':
    main(*sys.argv[1:3])
