"""List the effects that objects start with, and the emitters they name.

Usage (inside tools/py, because it imports the other scripts):
    python effect_census.py <BIGFILE.DAT>            every object and its effects
    python effect_census.py <BIGFILE.DAT> <object>   also decoded: emitters, glows, rings, bolts, flashes, trails

An object header has a count at +0x36 and a pointer at +0x38 to 4-byte effects:
a type and three arguments. Types 5, 6, 7, 14, 15, 16 and 18 are entries of the
tables in the `particle` object (docs/notes/particles.md). Read-only.
"""
import struct
import sys
from collections import Counter

from level_params import placed, units
from monster_variants import containers

SOURCES = {0: 'free', 1: 'goes along', 2: 'towards the end bone', 3: 'streak'}


def sprite(data, model, index):
    """The page, the square and the blend of a sprite of a model."""
    word = lambda at: struct.unpack_from('<I', data, at)[0]
    head = word(word(0x0C) + 4 * model)
    at = word(word(head + 0x14) + 12 + 8) + 16 * (index + 1)
    u, v = (data[at + side::4][:3] for side in (0, 1))
    page = struct.unpack_from('<H', data, at + 2)[0] & 0x7FF
    blend = ('half', 'add', 'subtract', 'add a quarter')[data[at + 6] >> 5 & 3]
    return f'page {page} {min(u)},{min(v)}..{max(u)},{max(v)} {blend}'


def describe(record, data, common):
    half = lambda at: struct.unpack_from('<h', record, at)[0]
    signed = lambda at: struct.unpack_from('<b', record, at)[0]
    size, spread, life, scale, shrink = half(0), half(4), record[0x1E], half(0x2E), half(0x26)
    look = 'none' if signed(0x1B) < 0 else sprite(data if record[0x13] else common, record[0x17], record[0x1B])
    return (f'{SOURCES.get(record[3], record[3])} at_start={record[2]} bone={record[6]}->{signed(7)} size={size} spread={spread} '
            f'speed={[half(8), half(10), half(12)]}{" exact" if record[0x0F] else ""} gain={[signed(0x10 + i) for i in range(3)]} '
            f'colour={record[0x14:0x17].hex()}->{record[0x18:0x1B].hex()} spectral={record[0x0E]} lasts={half(0x1C)} life={life} '
            f'count={signed(0x24)} wave={record[0x25]} scale={scale} shrink={shrink} offset={[half(0x28 + 2 * i) for i in range(3)]}\n'
            f'      sprite: {look}')


def glow(common, index):
    tables = struct.unpack_from('<8I', common, struct.unpack_from('<I', common, 0x1C)[0])
    record = common[tables[2] + 0x18 * index:][:0x18]
    half = lambda at: struct.unpack_from('<h', record, at)[0]
    colours = [common[tables[6] + 4 * (record[4] + i):][:3].hex() for i in range(record[6])]
    return (f'glow at_start={record[0]} bone={record[1]}->{record[2]} bones={record[3]} held={record[5]} half={half(0x0C)},{half(0x0E)} '
            f'colours={",".join(colours)} cycle={half(0x08)} lasts={half(0x10)} fades={half(0x14)},{half(0x16)}')


def light(common, kind, index):
    """A ring, a bolt, a flash or a trail."""
    tables = struct.unpack_from('<8I', common, struct.unpack_from('<I', common, 0x1C)[0])
    table, size = {6: (1, 0x14), 14: (3, 0x28), 15: (4, 0x30), 18: (4, 0x30), 16: (5, 0x0C)}[kind]
    record = common[tables[table] + size * index:][:size]
    halves = lambda at, count=3: list(struct.unpack_from(f'<{count}h', record, at))
    colour = lambda at: record[at:at + 3].hex()
    if kind == 6:
        return (f'trail at_start={record[1]} bones={record[2]}->{record[3]} held={record[5]} lasts={halves(6, 1)[0]} '
                f'stays={halves(8, 1)[0]} gone={halves(10, 1)[0]} colours={colour(12)},{colour(16)}')
    if kind == 16:
        return f'flash comes={halves(2, 1)[0]} stays={halves(8, 1)[0]} goes={halves(10, 1)[0]} colour={colour(4)} strong={record[7]}'
    if kind == 14:
        winds = struct.unpack_from('<b', record, 0x16)[0]
        return (f'bolt bone={record[0x0E]}->{record[0x0F]} held={record[1]} winds={winds} lasts={halves(2, 1)[0]} steps={record[0x17]} '
                f'from={halves(8)} to={halves(0x10)} phase={halves(4, 1)[0]}+{halves(6, 1)[0]} sway={halves(0x1C, 1)[0]} '
                f'jitter={halves(0x1E, 1)[0]} half={halves(0x18, 1)[0]},{halves(0x1A, 1)[0]} colours={colour(0x24)},{colour(0x20)}')
    speed, gain = struct.unpack_from('<2i', record, 0x18)
    return (f'ring bone={record[0x0C]} follows={halves(0x0A, 1)[0]} held={record[1]} lasts={halves(2, 1)[0]} offset={halves(4)} '
            f'radius={halves(0x0E, 1)[0]}->{halves(0x14, 1)[0]} speed={speed} gain={gain / 4096:g} widths={halves(0x10, 2)} '
            f'heights={halves(0x20)} colours={colour(0x28)},{colour(0x2C)} from={halves(0x16, 1)[0]} flickers={record[0x26]}')


def main(path, wanted=None):
    objects, common = {}, None
    for _, data in containers(path):
        name_at = struct.unpack_from('<I', data, 0x24)[0]
        name = data[name_at:name_at + 8].split(b'\0')[0].decode('latin1').strip('_').lower()
        if name == 'particle':
            common = data
        count, at = struct.unpack_from('<HI', data, 0x36)
        if 0 < count < 64 and at + 4 * count <= len(data):
            objects.setdefault(name, (data, [tuple(data[at + 4 * i:at + 4 * i + 4]) for i in range(count)]))
    seen = Counter(name.strip('_').lower() for _, region in units(path) for name, _ in placed(region))
    for name, (data, effects) in sorted(objects.items(), key=lambda item: -seen[item[0]]):
        if wanted and name != wanted.lower():
            continue
        print(f'{name:8} placed={seen[name]:3} {" ".join(str(effect) for effect in effects)}')
        for effect in effects if wanted else []:
            if effect[0] == 5:
                table = struct.unpack_from('<I', common, struct.unpack_from('<I', common, 0x1C)[0])[0]
                print(f'  {effect[1]:3} {describe(common[table + 0x30 * effect[1]:][:0x30], data, common)}')
            elif effect[0] == 7:
                print(f'  {effect[1]:3} {glow(common, effect[1])}')
            elif effect[0] in (6, 14, 15, 16, 18):
                print(f'  {effect[1]:3} {light(common, *effect[:2])}')


if __name__ == '__main__':
    main(*sys.argv[1:3])
