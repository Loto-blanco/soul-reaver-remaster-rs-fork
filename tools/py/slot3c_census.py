"""Census the 0x3C-byte records at header slot 0x02/0x03.

Usage:
    python -I tools/py/slot3c_census.py <BIGFILE.DAT> [--records N]

`docs/level-format.md` section 3: header slot `k` is byte `4k`; slots `0x02`
and `0x03` are the count and the pointer of a table of `0x3C`-byte records
(0..12 per level). The shape is CONFIRMED and the role is UNKNOWN; the notes
candidate them as AI/path/trigger nodes. This script classifies the table
instead of guessing it.

Every record is 15 dwords. For each column, at three granularities (dword,
u16 half, u8 byte), it reports how much of the corpus is zero, how much is a
small closed set, how much resolves inside the data region, and how much equals
a placed-object id or the unit's own id. A column that carries small integers
with a low distinct count is an opcode/type candidate; a column whose values
land inside the region is a pointer candidate.

Read-only: the archive is opened for reading and nothing is written.
"""
import collections
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from level_params import units  # noqa: E402

SLOT_COUNT = 0x08
SLOT_POINTER = 0x0C
SLOT_OWN_ID = 0xF8
ROOM_OBJECT_COUNT = 0x08
ROOM_OBJECT_OFFSET = 0x0C
PLACED_SIZE = 0x4C
PLACED_ID = 0x14
RECORD = 0x3C
DWORDS = RECORD // 4
MAX_RECORDS = 64


def u32(region, at):
    return struct.unpack_from("<I", region, at)[0]


def placed_ids(region):
    out = set()
    room = u32(region, 0)
    count = u32(region, room + ROOM_OBJECT_COUNT)
    array = u32(region, room + ROOM_OBJECT_OFFSET)
    if count > 20000 or array >= len(region):
        return out
    for index in range(count):
        at = array + PLACED_SIZE * index + PLACED_ID
        if at + 2 > len(region):
            break
        out.add(struct.unpack_from("<H", region, at)[0])
    return out


def table(region):
    """The slot 0x02/0x03 records as a list of 15-dword tuples, or None."""
    count = u32(region, SLOT_COUNT)
    offset = u32(region, SLOT_POINTER)
    if count == 0 or count > MAX_RECORDS or offset == 0:
        return count, []
    if offset + RECORD * count > len(region):
        return count, []
    return count, [struct.unpack_from("<15I", region, offset + RECORD * i) for i in range(count)]


class Column:
    def __init__(self):
        self.total = 0
        self.zero = 0
        self.small = 0
        self.in_range = 0
        self.matches_id = 0
        self.values = collections.Counter()

    def add(self, value, size, mats, ids):
        self.total += 1
        if value == 0:
            self.zero += 1
        if value <= 64:
            self.small += 1
        if 1 <= value < size:
            self.in_range += 1
        if value in mats or value in ids:
            self.matches_id += 1
        self.values[value] += 1


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip())
        return 2
    show = 0
    if "--records" in argv:
        show = int(argv[argv.index("--records") + 1])
    path = [a for a in argv[1:] if not a.startswith("--")]
    path = [a for a in path if not a.isdigit()][0]

    dword = [Column() for _ in range(DWORDS)]
    half = [Column() for _ in range(DWORDS * 2)]
    byte = [Column() for _ in range(DWORDS * 4)]
    counts = collections.Counter()
    seen = collections.Counter()
    shown = 0

    for unit, region in units(path):
        seen["units"] += 1
        try:
            count, records = table(region)
            ids = placed_ids(region)
            own = struct.unpack_from("<h", region, SLOT_OWN_ID)[0] & 0xFFFF
        except struct.error:
            seen["unit unreadable"] += 1
            continue
        counts[count] += 1
        if not records:
            continue
        seen["units with records"] += 1
        seen["records"] += len(records)
        mats = {own}
        for record in records:
            for index, word in enumerate(record):
                dword[index].add(word, len(region), mats, ids)
                low = word & 0xFFFF
                high = word >> 16
                half[index * 2].add(low, len(region), mats, ids)
                half[index * 2 + 1].add(high, len(region), mats, ids)
                for slot in range(4):
                    byte[index * 4 + slot].add((word >> (8 * slot)) & 0xFF, len(region), mats, ids)
            if shown < show:
                print("unit=%-10s %s" % (unit, " ".join("%08x" % w for w in record)))
                shown += 1

    print("units=%d with_records=%d records=%d" %
          (seen["units"], seen["units with records"], seen["records"]))
    print("count_dist=%s" % ", ".join("%d x%d" % (c, n) for c, n in sorted(counts.items())))
    if not seen["records"]:
        print("no records: the slot is empty in this corpus")
        return 0

    def report(title, columns, width):
        print("\n-- %s --" % title)
        for index, column in enumerate(columns):
            if not column.total:
                continue
            top = ", ".join("%d x%d" % (v, n) for v, n in column.values.most_common(5))
            print("%0*d zero=%.2f small=%.2f range=%.2f id=%.2f distinct=%-5d top=%s"
                  % (width, index, column.zero / column.total, column.small / column.total,
                     column.in_range / column.total, column.matches_id / column.total,
                     len(column.values), top))

    report("dword columns (offset / 4)", dword, 2)
    report("u16 columns (offset / 2)", half, 2)
    report("u8 columns (offset)", byte, 2)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
