"""The blocks Raziel pushes, pulls and flips (docs/notes/push-blocks.md).

Usage (inside tools/py, without -I, because it imports other scripts):
    python -B block_census.py <BIGFILE.DAT>

The game folder is the one that holds the archive; its OBJECT folder has the
.SRA files. For every physical object of the archive whose record has the push
bit, it prints the record, each entry of its animation list (its own keylist
with key count and time per key, or a reference to another object's entry), and
the levels that place it. Then it prints the entries of the objects the blocks
borrow from. Reads only.
"""
import collections
import os
import struct
import sys

import sound_census as sc
from level_params import placed, units

B00B = 0xB00B
PUSH, FLIP = 0x8, 0x2
REFERENCE = 0x0FACE0FF
PAYLOAD = 0x800


def tuning(archive, name):
    """The physical-object record of an object: (version, family, type, rest)."""
    d = archive.get(f'\\kain2\\object\\{name}\\{name}.pcm')
    if not d:
        return None
    d = d[4 * ((sc.u32(d, 0) + 512) & ~511):]
    at = sc.u32(d, 0x1C)
    if not at or at + 12 > len(d):
        return None
    version, family, ident, kind, first, second = struct.unpack_from('<6H', d, at)
    return (version, family, kind, (first, second)) if ident == B00B else None


def entries(path):
    """Each record of an .SRA: ('own', keys, time per key) or ('ref', object, index)."""
    data = open(path, 'rb').read()
    out, at = [], PAYLOAD
    while at + 4 <= len(data):
        offset = sc.u32(data, at)
        if offset == 0xFFFFFFFF:
            break
        at += 4
        record = PAYLOAD + offset
        if sc.u32(data, record) == REFERENCE:
            index = struct.unpack_from('<H', data, record + 4)[0]
            name = data[record + 6:data.index(b'\0', record + 6)].decode('ascii', 'replace')
            out.append(('ref', name.lower(), index))
        else:
            keys, per_key = struct.unpack_from('<HH', data, record + 4)
            out.append(('own', keys, per_key))
    return out


def show(entry):
    return f'{entry[1]}:{entry[2]}' if entry[0] == 'ref' else f'own {entry[1]}x{entry[2]}'


def main(argv):
    if len(argv) != 2:
        print(__doc__)
        return 1
    archive = sc.Archive(argv[1])
    objects = os.path.join(os.path.dirname(os.path.abspath(argv[1])), 'OBJECT')
    files = {name.lower(): os.path.join(objects, name) for name in os.listdir(objects)}
    where = collections.defaultdict(list)
    for level, region in units(argv[1]):
        for name, _ in placed(region):
            where[name.lower()].append(level)
    borrowed = set()
    blocks = 0
    for name in sorted(where):
        record = tuning(archive, name)
        if not record or not record[2] & PUSH:
            continue
        blocks += 1
        version, family, kind, words = record
        sra = files.get(f'{name}.sra')
        listing = entries(sra) if sra else []
        borrowed.update(entry[1] for entry in listing if entry[0] == 'ref')
        levels = sorted(set(where[name]))
        print(f'{name:9} family {family} type {kind:#06x} ({"push" if kind & PUSH else ""}'
              f'{" flip" if kind & FLIP else ""}) words {words} placed {len(where[name])} in {len(levels)}: {" ".join(levels[:8])}')
        print('    ' + ', '.join(f'{index} {show(entry)}' for index, entry in enumerate(listing)))
    print(f'{blocks} push blocks')
    for name in sorted(borrowed):
        sra = files.get(f'{name}.sra')
        if sra:
            print(f'{name}: ' + ', '.join(f'{index} {show(entry)}' for index, entry in enumerate(entries(sra))))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
