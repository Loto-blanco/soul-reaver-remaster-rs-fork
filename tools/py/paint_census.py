"""Count how faces are drawn: solid, with holes, half or added as light.

Usage (inside tools/py, without -I, because it imports other scripts):
    python paint_census.py <BIGFILE.DAT> [<TEXTURES.BIG>]

The three highest bits of a texture word say it (docs/notes/transparent-faces.md).
With the texture bank it also samples the faces of the rooms and counts those that
show a texel without alpha, which proves the bit of the holes. Read-only.
"""
import random
import struct
import sys
from collections import Counter, defaultdict

from level_params import units
from monster_variants import containers

PAGE, FIRST_PAGE, SAMPLES = 0x20000, 0x1000, 12


def room_words(region):
    """The texture records of a room."""
    word = lambda at: struct.unpack_from('<I', region, at)[0]
    return range(word(word(0) + 0x34), word(word(0) + 0x38), 12)


def object_words(data):
    """The texture word and the last byte of every textured face of an object."""
    word = lambda at: struct.unpack_from('<I', data, at)[0]
    for model in range(struct.unpack_from('<H', data, 8)[0]):
        head = word(word(0x0C) + 4 * model)
        for face in range(word(head + 0x10)):
            at = word(head + 0x14) + 12 * face
            if data[at + 7] & 2:
                yield struct.unpack_from('<H', data, word(at + 8) + 2)[0], data[word(at + 8) + 15]


def holed(region, at, page):
    """Whether a random texel of the face has no alpha."""
    corners = [(region[at + side], region[at + side + 1]) for side in (0, 4, 8)]
    for _ in range(SAMPLES):
        x, y = random.random(), random.random()
        x, y = (1 - x, 1 - y) if x + y > 1 else (x, y)
        u, v = (int(a + x * (b - a) + y * (c - a)) for a, b, c in zip(*corners))
        if not page[2 * (u + 256 * v) + 1] & 0x80:
            return True
    return False


def show(title, count, where, holes=None):
    print(title)
    for key, total in sorted(count.items()):
        names = ', '.join(name for name, _ in where[key].most_common(5))
        seen = f' with holes seen {holes[key]:5}' if holes is not None else ''
        print(f'  bits {key[0]:04X} low bits {key[1]} faces {total:6}{seen}  {names}')


def main(archive, bank=None):
    random.seed(1)
    bank, pages = bank and open(bank, 'rb'), {}
    count, where, holes = Counter(), defaultdict(Counter), Counter()
    for unit, region in units(archive):
        try:
            for at in room_words(region):
                word = struct.unpack_from('<H', region, at + 2)[0]
                key = word & 0xE000, 0
                count[key] += 1
                where[key][unit] += 1
                if bank:
                    number = word & 0x7FF
                    if number not in pages:
                        bank.seek(FIRST_PAGE + number * PAGE)
                        pages[number] = bank.read(PAGE)
                    holes[key] += holed(region, at, pages[number])
        except (struct.error, IndexError):
            continue
    show('rooms', count, where, holes if bank else None)
    count, where = Counter(), defaultdict(Counter)
    for _, data in containers(archive):
        try:
            name_at = struct.unpack_from('<I', data, 0x24)[0]
            name = data[name_at:name_at + 8].split(b'\0')[0].decode('latin1').strip('_').lower()
            for word, last in object_words(data):
                key = word & 0xE000, last & 3
                count[key] += 1
                where[key][name] += 1
        except (struct.error, IndexError):
            continue
    show('objects', count, where)


if __name__ == '__main__':
    main(*sys.argv[1:3])
