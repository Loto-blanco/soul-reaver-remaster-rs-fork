"""List the bolts that Raziel throws (docs/notes/soul-reaver.md section 6).

Usage (inside tools/py, without -I, because it imports other scripts):
    python -B bolt_kinds.py <game data dir>

The object `force` has a table of 14 bolts in its data: the model of each, its
clips and its weapon record. The clips name their effects and sounds. Kind n of
the Soul Reaver is row n + 2, and row 0 is the bolt of his bare hands. The throw
records of Raziel follow. Read-only.
"""
import os
import struct
import sys

from clip_effects import events
from monster_variants import containers

ROWS = {0: 'bare hands', 3: 'Soul Reaver 1, spectral', 4: 'Soul Reaver 2, material', 8: 'Soul Reaver 6, fire'}


def word(data, at):
    return struct.unpack_from('<I', data, at)[0]


def name_of(data):
    at = word(data, 0x24)
    return data[at:at + 8].split(b'\0')[0].decode('latin1').strip('_').lower()


def spheres(data, model):
    """The first sphere of the first bone of a model: its centre and radius."""
    bone = word(data, word(data, word(data, 0x0C) + 4 * model) + 0x1C)
    shapes = word(data, bone + 0x14)
    return struct.unpack_from('<4h', data, word(data, shapes + 12) + 8) if shapes else None


def main(folder):
    found = {}
    for _, data in containers(os.path.join(folder, 'BIGFILE.DAT')):
        try:
            name = name_of(data)
        except struct.error:
            continue
        if name in ('force', 'raziel'):
            found.setdefault(name, data)
    force, raziel = found['force'], found['raziel']
    with open(os.path.join(folder, 'OBJECT', 'FORCE.SRA'), 'rb') as source:
        clips = {}
        for clip, _, kind, _, payload in events(source.read()):
            clips.setdefault(clip, []).append((kind, payload))
    tuning = word(force, 0x1C)
    count, table = word(force, tuning + 8), word(force, tuning + 12)
    for row in range(count):
        model, begins, flies, ends = struct.unpack_from('<B3b', force, table + 12 * row)
        print(f'row {row} model {model} sphere {spheres(force, model)} clips {begins} {flies} {ends}  {ROWS.get(row, "")}')
        for when, clip in (('begins', begins), ('flies', flies), ('ends', ends)):
            for kind, payload in clips.get(clip, []):
                if kind == 1:
                    print(f'    {when}: effect {tuple(payload[:4])}')
                elif kind == 0:
                    print(f'    {when}: sound %d volume %d pitch %d reach %d' % struct.unpack_from('<4h', payload))
    throws = word(raziel, word(raziel, 0x1C) + 0x14)
    for index in range(7):
        record = raziel[word(raziel, throws + 4 * index):][:0x20]
        print(f'throw {index + 1}: aims {record[3]} blend {record[4]}, throws {record[6]} blend {record[7]}, leaves at frame {record[8]}, speed {struct.unpack_from("<h", record, 0x18)[0]}')


if __name__ == '__main__':
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(sys.argv[1])
