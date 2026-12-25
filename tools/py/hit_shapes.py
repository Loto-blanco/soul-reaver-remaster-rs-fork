"""Print what can be struck of an object and how it breaks.

Usage (inside tools/py, without -I, because it imports another script):
    python -B hit_shapes.py <BIGFILE.DAT> <object> [object...]

For each object: the flags of its header and of its model, its tuning (a physical
record, or the way it breaks), and the shapes of every bone: solid faces, spheres
(id, middle, radius) and boxes (two corners). See docs/notes/struck-things.md.
Read-only.
"""
import struct
import sys

from monster_variants import containers

PHYSICAL = 0xB00B
SPLINTERS = ('speed', 'rise', 'spread', 'scatter', 'life', 'most', 'turn', 'fall')


def tuning(data, word):
    at = word(0x1C)
    if not at:
        return 'none'
    _, family, mark, kind = struct.unpack_from('<4H', data, at)
    if mark == PHYSICAL:
        return f'physical family={family} type={kind:#x}'
    ptr = word(at + 4)
    if not ptr or ptr + 20 > len(data):
        return 'other'
    return 'breaks ' + ' '.join(f'{n}={v}' for n, v in zip(SPLINTERS, struct.unpack_from('<8h', data, ptr + 4)))


def show(name, data):
    word = lambda at: struct.unpack_from('<I', data, at)[0]
    print(f'{name}: header={word(0):#x} model={word(0x2C):#x} tuning: {tuning(data, word)}')
    for index in range(struct.unpack_from('<h', data, 8)[0]):
        model = word(word(0x0C) + 4 * index)
        for bone in range(word(model + 0x18)):
            shapes = word(word(model + 0x1C) + 24 * bone + 0x14)
            if not shapes:
                continue
            faces, _, spheres, sphere_at, boxes, box_at = struct.unpack_from('<6I', data, shapes)
            parts = [f'{faces} faces'] if faces else []
            for at in (sphere_at + 20 * i for i in range(min(spheres, 16))):
                parts.append('sphere id=%d %d,%d,%d r=%d' % ((data[at + 4],) + struct.unpack_from('<4h', data, at + 8)))
            for at in (box_at + 28 * i for i in range(min(boxes, 16))):
                parts.append('box %d,%d,%d..%d,%d,%d' % struct.unpack_from('<6h', data, at + 4))
            print(f'  model {index} bone {bone}: ' + '; '.join(parts))


def main(argv):
    if len(argv) < 3:
        print(__doc__)
        return 2
    wanted = {name.lower() for name in argv[2:]}
    for _, data in containers(argv[1]):
        at = struct.unpack_from('<I', data, 0x24)[0]
        name = data[at:at + 8].split(b'\0')[0].decode('latin1').rstrip('_').lower()
        if name in wanted:
            wanted.discard(name)
            show(name, data)
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
