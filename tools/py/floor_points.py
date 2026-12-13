"""Suggest places to stand in a level: the middle of its largest floors.

Usage:
    python -I floor_points.py <UNIT.PCM> [count]

Reads the room's triangles, keeps those flat enough to walk on, joins the ones
that share an edge and prints, for each of the largest floors, its area, its
middle (a point on one of its triangles) and the free height above it. Used to
choose the missing starts of the cut levels (docs/level-editor.md section 6).
Read-only.
"""
import math
import struct
import sys
from collections import defaultdict

WALKABLE = 0.75


def room(path):
    """The room's vertices and triangles."""
    with open(path, 'rb') as level:
        data = level.read()
    relocations = struct.unpack_from('<I', data, 0)[0]
    region = data[4 * ((relocations + 512) & ~511):]
    at = struct.unpack_from('<I', region, 0)[0]
    vertices, faces = struct.unpack_from('<II', region, at + 0x10)
    vertex_at, face_at = struct.unpack_from('<II', region, at + 0x1C)
    points = [struct.unpack_from('<3h', region, vertex_at + 12 * i) for i in range(vertices)]
    corners = [struct.unpack_from('<3HB', region, face_at + 12 * i) for i in range(faces)]
    # Trigger faces (bit 0x40) are exits: neither drawn nor solid.
    return points, [face[:3] for face in corners if not face[3] & 0x40]


def normal(a, b, c):
    u, v = [b[i] - a[i] for i in range(3)], [c[i] - a[i] for i in range(3)]
    return (u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0])


def height_at(triangle, x, y):
    """The triangle's height over (x, y), or None outside it."""
    (ax, ay, az), (bx, by, bz), (cx, cy, cz) = triangle
    whole = (bx - ax) * (cy - ay) - (cx - ax) * (by - ay)
    if whole == 0:
        return None
    u = ((x - ax) * (cy - ay) - (cx - ax) * (y - ay)) / whole
    v = ((bx - ax) * (y - ay) - (x - ax) * (by - ay)) / whole
    return az + u * (bz - az) + v * (cz - az) if u >= 0 and v >= 0 and u + v <= 1 else None


def floors(points, faces):
    """Groups of joined walkable triangles as (area, face indices), largest first."""
    area, edges = {}, defaultdict(list)
    for index, face in enumerate(faces):
        n = normal(*(points[i] for i in face))
        length = math.sqrt(sum(part * part for part in n))
        if length and n[2] / length > WALKABLE:
            area[index] = length / 2
            for k in range(3):
                # Rooms repeat vertices, so edges are matched by position.
                edges[frozenset((points[face[k]], points[face[k - 1]]))].append(index)
    left, groups = set(area), []
    while left:
        group, queue = [], [left.pop()]
        while queue:
            index = queue.pop()
            group.append(index)
            for k in range(3):
                for other in edges[frozenset((points[faces[index][k]], points[faces[index][k - 1]]))]:
                    if other in left:
                        left.remove(other)
                        queue.append(other)
        groups.append((sum(area[i] for i in group), group))
    return sorted(groups, reverse=True)


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    points, faces = room(sys.argv[1])
    triangles = [[points[i] for i in face] for face in faces]
    for area, group in floors(points, faces)[:int(sys.argv[2]) if len(sys.argv) > 2 else 3]:
        middles = [[sum(p[i] for p in triangles[f]) / 3 for i in range(3)] for f in group]
        centre = [sum(m[i] for m in middles) / len(middles) for i in range(2)]
        x, y, z = min(middles, key=lambda m: math.dist(m[:2], centre))
        above = [h for h in (height_at(t, x, y) for t in triangles) if h is not None and h > z + 1]
        print(f'area={area / 1e6:.2f}M faces={len(group)} middle={x:.0f},{y:.0f},{z:.0f} free={min(above) - z if above else -1:.0f}')


if __name__ == '__main__':
    main()
