"""Print the paths along which placed objects move.

Usage (inside tools/py, without -I, because it imports other scripts):
    python object_paths.py <BIGFILE.DAT> [object name]

A placed record's +0x38, or else the +0x2C of the object's first model, leads to
four pointers: position, rotation, scale and extra keys (docs/notes/object-paths.md).
Columns: level, object, where the path comes from, number of keys of each
kind, frames, how it repeats, whether it moves by itself, and how far the first
key lies from the place of the object. Read-only.
"""
import struct
import sys

from level_params import placed, units
from monster_variants import containers

STANDS_STILL = 0x1000800
CAMERA_PATH = 0x10000


def path(data, at):
    """The channels at `at`: (stride flag, behaviour, keys) or None for each."""
    channels = []
    for slot in range(4):
        channel = struct.unpack_from('<I', data, at + 4 * slot)[0]
        if channel == 0:
            channels.append(None)
            continue
        keys_at, count, turns, behaviour = struct.unpack_from('<IHBB', data, channel)
        keys = []
        for index in range(count):
            key = keys_at + index * (10 if turns == 1 else 32)
            keys.append(struct.unpack_from('<5h' if turns == 1 else '<4h', data, key))
        channels.append((turns, behaviour, keys))
    return channels


def frames(channels):
    """The length of the first channel there is, in 1/30 s."""
    first = next((channel for channel in channels[:3] if channel), None)
    return sum(key[0] for key in first[2]) if first else 0


def object_paths(path_to):
    """name -> (header flags, path of the first model or None)."""
    found = {}
    for _, region in containers(path_to):
        try:
            flags = struct.unpack_from('<I', region, 0)[0]
            name_at, models_at = struct.unpack_from('<I', region, 0x24)[0], struct.unpack_from('<I', region, 0x0C)[0]
            name = region[name_at:name_at + 8].split(b'\0')[0].decode('ascii', 'replace').rstrip('_')
            model = struct.unpack_from('<I', region, models_at)[0]
            own = struct.unpack_from('<I', region, model + 0x2C)[0]
            found[name] = (flags, path(region, own) if own else None)
        except struct.error:
            continue
    return found


def main(argv):
    if len(argv) not in (2, 3):
        print(__doc__)
        return 1
    objects = object_paths(argv[1])
    for unit, region in units(argv[1]):
        for name, at in placed(region):
            if len(argv) == 3 and name.lower() != argv[2].lower():
                continue
            flags, own = objects.get(name.rstrip('_'), (0, None))
            if struct.unpack_from('<I', region, at + 0x2C)[0] & CAMERA_PATH:
                continue
            spline = struct.unpack_from('<I', region, at + 0x38)[0]
            channels = path(region, spline) if spline else own
            if channels is None:
                continue
            place, turned = struct.unpack_from('<3h', region, at + 0x20), struct.unpack_from('<3h', region, at + 0x18)
            first = channels[0][2][0][1:] if channels[0] and channels[0][2] else None
            print('%-9s %-8s %-6s keys=%s frames=%d ends=%s header=%08x %s turned=%s offset=%s' % (
                unit, name, 'level' if spline else 'object',
                '/'.join(str(len(channel[2])) if channel else '-' for channel in channels),
                frames(channels), '/'.join(str(channel[1]) if channel else '-' for channel in channels[:3]), flags,
                'waits' if flags & STANDS_STILL else 'moves', turned,
                tuple(a - b for a, b in zip(first, place)) if first and spline else first))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
