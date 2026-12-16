"""Print the record that makes an object a block, a switch or a door.

Usage (inside tools/py, without -I, because it imports another script):
    python physical_objects.py <BIGFILE.DAT> [class]

A physical object's tuning pointer (header +0x1C) leads to a record marked
0xB00B at +4 (docs/notes/physical-objects.md): class at +2, flags at +6 and then
the fields of its class. Class 2 is a switch, class 3 an object with states,
such as a door, and class 0 a thing Raziel carries or pushes. Read-only.
"""
import struct
import sys

from monster_variants import containers

MARK = 0xB00B


def records(path):
    """Yield (archive entry, name, region, record offset) for every physical object."""
    for entry, region in containers(path):
        try:
            record = struct.unpack_from('<I', region, 0x1C)[0]
            if record == 0 or struct.unpack_from('<H', region, record + 4)[0] != MARK:
                continue
            name_at = struct.unpack_from('<I', region, 0x24)[0]
        except struct.error:
            continue
        yield entry, region[name_at:name_at + 8].split(b'\0')[0].decode('ascii', 'replace').rstrip('_'), region, record


def main(argv):
    if len(argv) not in (2, 3):
        print(__doc__)
        return 1
    for entry, name, region, record in records(argv[1]):
        kind, _, flags = struct.unpack_from('<HHH', region, record + 2)
        if len(argv) == 3 and kind != int(argv[2]):
            continue
        fields = region[record + 8:record + 0x2C]
        print('%-9s entry=%d class=%d flags=%04x  %s' % (name, entry, kind, flags, fields.hex(' ', 2)))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
