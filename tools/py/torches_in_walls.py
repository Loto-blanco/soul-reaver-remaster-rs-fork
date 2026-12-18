"""Check in which order a placed object's three angles turn it.

Usage (inside tools/py, without -I, because it imports other scripts):
    python torches_in_walls.py <BIGFILE.DAT> [name]

A torch leans out of its wall. For every placed torch (or other upright object)
turned about two axes or more, it counts in each of the six orders how many lean
through a solid face instead. Read-only. See docs/notes/object-rotation-field.md.
"""
import math
import struct
import sys
from itertools import permutations

from level_params import placed, units
from room_gaps import solid

LENGTH, NEAR = 300, 3000


def turn(order, angles, point):
    point = list(point)
    for axis in order:
        angle, i, j = angles[axis] / 4096 * math.tau, (axis + 1) % 3, (axis + 2) % 3
        sin, cos = math.sin(angle), math.cos(angle)
        point[i], point[j] = point[i] * cos - point[j] * sin, point[i] * sin + point[j] * cos
    return point


def crosses(start, way, face):
    """Whether the segment goes through the triangle."""
    sub = lambda p, q: [p[i] - q[i] for i in range(3)]
    cross = lambda p, q: [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]]
    dot = lambda p, q: sum(a * b for a, b in zip(p, q))
    u, v = sub(face[1], face[0]), sub(face[2], face[0])
    side = cross(way, v)
    size = dot(u, side)
    if abs(size) < 1e-6:
        return False
    away = sub(start, face[0])
    other = cross(away, u)
    a, b, t = dot(away, side) / size, dot(way, other) / size, dot(v, other) / size
    return a >= 0 and b >= 0 and a + b <= 1 and 0 <= t <= 1


def main(path, wanted='hndtrch'):
    total, through = 0, {order: 0 for order in permutations(range(3))}
    for _, region in units(path):
        faces = None
        for name, record in placed(region):
            angles = struct.unpack_from('<3h', region, record + 0x18)
            if name.strip('_').lower() != wanted or sum(angle != 0 for angle in angles) < 2:
                continue
            at = struct.unpack_from('<3h', region, record + 0x20)
            faces = faces or list(solid(region))
            near = [face for face in faces if min(math.dist(point, at) for point in face) < NEAR]
            total += 1
            for order in through:
                through[order] += any(crosses(at, turn(order, angles, (0, 0, LENGTH)), face) for face in near)
    for order, count in through.items():
        print(f'{"".join("xyz"[axis] for axis in order)}: {count} of {total} lean through a wall')


if __name__ == '__main__':
    main(*sys.argv[1:3])
