"""Count the faces Raziel can climb in every unit.

Usage (inside tools/py, without -I, because it imports another script):
    python climbable_walls.py <BIGFILE.DAT>

A face's +0x0A word is the byte offset of its texture record in the room's
12-byte texture array (room record +0x34). Bit 0x200 of that record's
attribute word (+0x0A) makes the face climbable (docs/notes/wall-climbing.md).
Trigger faces (byte +6 bit 0x40) are left out: their word is a signal.
Read-only: the archive is opened for reading only and nothing is written.
"""
import struct
import sys

from level_params import units

ROOM_FACE_COUNT, ROOM_FACE_OFFSET, ROOM_TEXTURES = 0x14, 0x20, 0x34
FACE_STRIDE, FACE_TEXTURE = 12, 0x0A
FACE_ATTRIBUTES, TRIGGER = 6, 0x40
TEXTURE_ATTRIBUTES, CLIMBABLE = 0x0A, 0x200


def climbable(region):
    """How many faces of the unit's room are climbable."""
    room = struct.unpack_from('<I', region, 0)[0]
    if room == 0 or room + ROOM_TEXTURES + 4 > len(region):
        return 0
    faces = struct.unpack_from('<I', region, room + ROOM_FACE_COUNT)[0]
    face_at = struct.unpack_from('<I', region, room + ROOM_FACE_OFFSET)[0]
    textures = struct.unpack_from('<I', region, room + ROOM_TEXTURES)[0]
    count = 0
    for index in range(faces):
        at = face_at + FACE_STRIDE * index
        if at + FACE_STRIDE > len(region):
            break
        if region[at + FACE_ATTRIBUTES] & TRIGGER:
            continue  # its +0x0A word is a signal, not a texture
        texture = struct.unpack_from('<H', region, at + FACE_TEXTURE)[0]
        attributes = textures + texture + TEXTURE_ATTRIBUTES
        if texture == 0xFFFF or attributes + 2 > len(region):
            continue
        if struct.unpack_from('<H', region, attributes)[0] & CLIMBABLE:
            count += 1
    return count


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    rows = [(name, climbable(region)) for name, region in units(sys.argv[1])]
    rows = [row for row in rows if row[1]]
    for name, count in sorted(rows, key=lambda row: -row[1]):
        print(f'{name:12} {count}')
    print(f'units with climbable faces: {len(rows)}')


if __name__ == '__main__':
    main()
