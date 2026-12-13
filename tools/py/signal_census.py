"""Census the room signal table that trigger faces index.

Usage:
    python -I tools/py/signal_census.py <BIGFILE.DAT> [--verbose]

A room face with attribute bit 0x40 is a trigger face: its last `u16` is a byte
offset into the signal table the room record points at (`room + 0x50`). This
script walks every unit of the archive, collects the distinct offsets its
trigger faces use and reads the record at each one.

The record shape under test (`docs/notes/unit-doorways.md`): a `i32 count`,
then a `i32` that is zero, then `count` actions of 24 bytes
`i32 sid, i32 own, i32 unit, char name[12]`. That makes a record
`8 + 24 * count` bytes, so the next sorted offset must land exactly there.

Reports, per corpus, whether that size closes the gap between consecutive
offsets, the distribution of `count`, the histogram of signal ids, and how many
actions name a placed-object id. Read-only: the archive is opened for reading
and nothing is written. Nothing here is committed as an address or a byte.
"""
import collections
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from level_params import units  # noqa: E402

SIGNALS = 0x50
ROOM_OBJECT_COUNT = 0x08
ROOM_OBJECT_OFFSET = 0x0C
PLACED_SIZE = 0x4C
PLACED_ID = 0x14
CHANGE_UNIT = 18
HEADER = 8
ACTION = 24
MAX_COUNT = 512
MAX_FACES = 200000
MAX_PLACED = 20000


def u32(region, at):
    return struct.unpack_from("<I", region, at)[0]


def i32(region, at):
    return struct.unpack_from("<i", region, at)[0]


def trigger_offsets(region):
    """Sorted distinct signal-table offsets referenced by this unit's faces."""
    room = u32(region, 0)
    verts, faces, va, fa = (u32(region, room + o) for o in (0x10, 0x14, 0x1C, 0x20))
    if faces > MAX_FACES or fa >= len(region):
        return set()
    offsets = set()
    for index in range(faces):
        at = fa + 12 * index
        if at + 12 > len(region):
            break
        a, b, c, attr, _, _, tex = struct.unpack_from("<3HBBHH", region, at)
        if attr & 0x40 and tex != 0xFFFF and max(a, b, c) < verts:
            offsets.add(tex)
    return offsets


def placed_ids(region):
    """Every placed record's authored id (`+0x14`)."""
    out = set()
    room = u32(region, 0)
    count = u32(region, room + ROOM_OBJECT_COUNT)
    array = u32(region, room + ROOM_OBJECT_OFFSET)
    if count > MAX_PLACED or array >= len(region):
        return out
    for index in range(count):
        at = array + PLACED_SIZE * index + PLACED_ID
        if at + 2 > len(region):
            break
        out.add(struct.unpack_from("<H", region, at)[0])
    return out


def read_record(region, table, offset):
    """The record at a table offset, or None when it does not fit."""
    at = table + offset
    if at + HEADER > len(region):
        return None
    count = i32(region, at)
    zero = i32(region, at + 4)
    if count < 0 or count > MAX_COUNT or at + HEADER + ACTION * count > len(region):
        return {"at": at, "count": count, "zero": zero, "actions": None}
    actions = []
    for index in range(count):
        body = at + HEADER + ACTION * index
        sid, own, unit = struct.unpack_from("<3i", region, body)
        raw = region[body + 12:body + 24].split(b"\0")[0]
        name = raw.decode("latin1").lower() if raw else ""
        actions.append((sid, own, unit, name))
    return {"at": at, "count": count, "zero": zero, "actions": actions}


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip())
        return 2
    verbose = "--verbose" in argv
    path = [a for a in argv[1:] if not a.startswith("--")][0]

    seen = collections.Counter()
    counts = collections.Counter()
    gaps = collections.Counter()
    sids = collections.Counter()
    sid_names = collections.defaultdict(collections.Counter)
    own_hits = 0
    own_total = 0
    unit_values = collections.Counter()
    bad = []

    for unit, region in units(path):
        seen["units"] += 1
        try:
            room = u32(region, 0)
            table = u32(region, room + SIGNALS)
            offsets = sorted(trigger_offsets(region))
        except struct.error:
            seen["unit not readable"] += 1
            continue
        if not offsets:
            continue
        seen["units with trigger faces"] += 1
        seen["trigger faces"] += len(offsets)
        if table == 0:
            seen["unit with faces and no signal table"] += 1
            continue
        ids = placed_ids(region)
        for index, offset in enumerate(offsets):
            record = read_record(region, table, offset)
            if record is None:
                seen["record past the data"] += 1
                continue
            if record["actions"] is None:
                seen["count out of range"] += 1
                bad.append((unit, offset, record["count"]))
                continue
            seen["records"] += 1
            counts[record["count"]] += 1
            if index + 1 < len(offsets):
                span = offsets[index + 1] - offset
                gaps[span - (HEADER + ACTION * record["count"])] += 1
            for sid, own, idunit, name in record["actions"]:
                seen["actions"] += 1
                if sid == CHANGE_UNIT:
                    seen["actions: change unit"] += 1
                else:
                    sids[sid] += 1
                    sid_names[sid][name] += 1
                if own:
                    own_total += 1
                    if own in ids:
                        own_hits += 1
                unit_values[idunit] += 1
            if verbose:
                first = record["actions"][0] if record["actions"] else (0, 0, 0, "")
                print("unit=%-10s off=%-6d count=%-3d zero=%d sid=%d own=%d unit=%d name=%s"
                      % (unit, offset, record["count"], record["zero"], first[0],
                         first[1], first[2], first[3]))

    checked = sum(gaps.values())
    exact = gaps.get(0, 0)
    print("units=%d with_faces=%d trigger_offsets=%d records=%d actions=%d"
          % (seen["units"], seen["units with trigger faces"], seen["trigger faces"],
             seen["records"], seen["actions"]))
    if checked:
        print("gap_exact=%d/%d (%.1f%%)  delta=%s"
              % (exact, checked, 100.0 * exact / checked,
                 ", ".join("%+d x%d" % (d, n) for d, n in gaps.most_common(8))))
    print("count_dist=%s" % ", ".join("%d x%d" % (c, n) for c, n in sorted(counts.items())[:12]))
    print("change_unit_actions=%d  other_sid_actions=%d  distinct_other_sids=%d"
          % (seen["actions: change unit"], sum(sids.values()), len(sids)))
    print("own_nonzero=%d own_matches_placed_id=%d" % (own_total, own_hits))
    print("record_unit_field distinct=%d top=%s"
          % (len(unit_values), ", ".join("%d x%d" % (v, n) for v, n in unit_values.most_common(6))))
    for sid, total in sids.most_common(12):
        names = ", ".join("%s x%d" % (n or "<empty>", c) for n, c in sid_names[sid].most_common(3))
        print("sid %-8d actions=%-4d names=%s" % (sid, total, names))
    for key in ("unit not readable", "unit with faces and no signal table",
                "record past the data", "count out of range"):
        if seen[key]:
            print("%s=%d" % (key, seen[key]))
    if bad:
        print("first bad counts=%s" % bad[:6])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
