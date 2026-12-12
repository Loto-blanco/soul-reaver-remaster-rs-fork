"""Census the placed record's rotation (+0x18, 3 x i16, 4096 units per turn).

Usage:
    python -I placed_rotation.py <BIGFILE.DAT> [name ...]

Prints the value range, the share of quarter turns and the most common values
per axis; with object names, also the facing (third component) values of each.
Read-only: the archive is opened for reading only and nothing is written.
Used for docs/notes/object-rotation-field.md.
"""
import collections
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from level_params import placed, units  # noqa: E402

ROTATION = 0x18


def near_quarter(value):
    """Within 2 units (0.18 degrees) of a non-zero multiple of 90 degrees."""
    return value != 0 and min(value % 1024, -value % 1024) <= 2 and abs(value) > 2


def main(argv):
    if len(argv) < 2:
        print(__doc__)
        return 1
    axes = [collections.Counter() for _ in range(3)]
    facing = collections.defaultdict(collections.Counter)
    for _, region in units(argv[1]):
        for name, at in placed(region):
            values = struct.unpack_from('<3h', region, at + ROTATION)
            for axis, value in zip(axes, values):
                axis[value] += 1
            facing[name][values[2]] += 1
    for label, axis in zip('xyz', axes):
        nonzero = sum(n for value, n in axis.items() if value)
        quarters = sum(n for value, n in axis.items() if near_quarter(value))
        print('%s records=%d min=%d max=%d nonzero=%d quarter_turns=%d common=%s' % (
            label, sum(axis.values()), min(axis), max(axis), nonzero, quarters,
            axis.most_common(8)))
    for name in argv[2:]:
        values = facing[name]
        print('%s records=%d distinct=%d facing=%s' % (
            name, sum(values.values()), len(values), values.most_common(10)))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
