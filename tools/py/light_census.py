"""The lights of every level: its groups for each realm, Raziel's own groups, and
the groups its placed objects name (docs/notes/object-lighting.md).

Usage: python light_census.py <BIGFILE.DAT> [unit ...]
With unit names it prints their groups: three directions and three colours, a
row per light, 4096 for one.
"""
import collections
import math
import struct
import sys

from level_params import units

LISTS = {'material': 0x04, 'spectral': 0x54}
RAZIEL = {'raziel material': 0x180, 'raziel spectral': 0x184}
GROUP = 0x40
PLACED_COUNT, PLACED_AT, PLACED_SIZE = 0x78, 0x7C, 0x4C
GROUP_BYTES = (0x1E, 0x40)


def u32(data, at):
    return struct.unpack_from('<I', data, at)[0]


def pointer(data, at):
    value = u32(data, at)
    return value if 0 < value < len(data) else None


def group(data, at):
    if at is None or at + GROUP > len(data):
        return None
    return struct.unpack_from('<9h', data, at), struct.unpack_from('<9h', data, at + 0x20)


def groups(data, slot):
    """The groups of the list behind a header slot: (ambient bytes, groups)."""
    at = pointer(data, slot)
    if at is None:
        return None, []
    count, first = u32(data, at + 4), pointer(data, at + 8)
    if first is None or count > 256:
        return data[at:at + 4].hex(), []
    return data[at:at + 4].hex(), [group(data, first + GROUP * index) for index in range(count)]


def unit_vectors(found):
    rows = [found[0][3 * row:3 * row + 3] for row in range(3)]
    return all(abs(math.hypot(*row) - 4096) < 40 or not any(row) for row in rows)


def show(name, data):
    for label, slot in LISTS.items():
        ambient, found = groups(data, slot)
        print(f'{name} {label} list (ambient {ambient}): {len(found)} groups')
        for index, (directions, colours) in enumerate(found):
            print(f'  {index}: directions {directions} colours {colours}')
    for label, slot in RAZIEL.items():
        found = group(data, pointer(data, slot))
        print(f'{name} {label}: {found}')


def main():
    wanted = set(sys.argv[2:])
    counts, raziel, placed, outside, vectors = (collections.Counter() for _ in range(5))
    for name, data in units(sys.argv[1]):
        if wanted:
            if name in wanted:
                show(name, data)
            continue
        sizes = {}
        for label, slot in LISTS.items():
            _, found = groups(data, slot)
            sizes[label] = len(found)
            counts[(label, len(found))] += 1
            vectors.update(unit_vectors(each) for each in found)
        for label, slot in RAZIEL.items():
            found = group(data, pointer(data, slot))
            raziel[(label, found is not None and unit_vectors(found))] += 1
        count, first = u32(data, PLACED_COUNT), u32(data, PLACED_AT)
        if not count or first + PLACED_SIZE * count > len(data):
            continue
        for record in range(first, first + PLACED_SIZE * count, PLACED_SIZE):
            numbers = [data[record + offset] for offset in GROUP_BYTES]
            placed[tuple(numbers)] += 1
            outside['material'] += numbers[0] >= max(sizes['material'], 1)
            outside['spectral'] += numbers[1] >= max(sizes['spectral'], 1)
    if wanted:
        return
    print('groups per list:', sorted(counts.items()))
    print('groups whose directions are unit vectors:', dict(vectors))
    print("Raziel's groups (present and unit vectors):", sorted(raziel.items()))
    print('placed objects by (material, spectral) group:', placed.most_common(12))
    print('placed objects past the list:', dict(outside))


if __name__ == '__main__':
    main()
