"""List the loose levels and objects shipped beside BIGFILE.DAT.

Usage:
    python -I loose_levels.py <game data dir> [--units]

`AREA/` holds the cut ("lost") levels and `AREA_E3/` the 1998 demo levels, one
`.PCM` per unit (docs/notes/loose-levels.md). For every file this prints the
texture pages its room uses, its placed objects, and which of those objects have
no archived or loose model. `--units` prints one line per unit; without it only
the totals. Read-only: nothing is written.
"""
import os
import struct
import sys

from level_params import placed, units


def region_of(data):
    """The data region of a .PCM container, after its relocation table."""
    relocations = struct.unpack_from('<I', data, 0)[0]
    return data[4 * ((relocations + 512) & ~511):]


def room_pages(region):
    """Texture pages the room's 12-byte texture records name."""
    room = struct.unpack_from('<I', region, 0)[0]
    start, end = struct.unpack_from('<II', region, room + 0x34)
    if not start < end <= len(region):
        return set()
    return {struct.unpack_from('<H', region, at + 2)[0] & 0x7FF for at in range(start, end - 11, 12)}


def files(root):
    """Yield (lower-case stem, path) of every .PCM under `root`."""
    for folder, _, names in os.walk(root):
        for name in names:
            if name.upper().endswith('.PCM'):
                yield name[:-4].lower(), os.path.join(folder, name)


def span(pages):
    return f'{min(pages)}..{max(pages)} ({len(pages)})' if pages else '-'


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    root = sys.argv[1]
    archived = {name.lower() for name, _ in units(os.path.join(root, 'BIGFILE.DAT'))}
    for area, objects in (('AREA', 'OBJECT'), ('AREA_E3', 'OBJECT_E3')):
        loose_objects = {name for name, _ in files(os.path.join(root, objects))}
        pages, shared, names = set(), [], set()
        total = 0
        for unit, path in sorted(files(os.path.join(root, area))):
            with open(path, 'rb') as level:
                region = region_of(level.read())
            own = room_pages(region)
            records = [str(name).rstrip('_').lower() for name, _ in placed(region)]
            pages |= own
            names |= set(records)
            total += 1
            if unit in archived:
                shared.append(unit)
            if '--units' in sys.argv:
                print(f'{area} {unit} pages={span(own)} objects={len(records)} player={"raziel" in records}')
        print(f'{area}: {total} units, pages {span(pages)}, {len(shared)} also in the archive: {" ".join(shared)}')
        print(f'{objects}: {len(loose_objects)} loose models: {" ".join(sorted(loose_objects))}')
        print(f'  placed names that are loose models: {" ".join(sorted(names & loose_objects))}')


if __name__ == '__main__':
    main()
