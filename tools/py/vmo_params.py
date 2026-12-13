"""Cross the per-instance parameter lists against the level's VMO table.

Usage:
    python -I tools/py/vmo_params.py <BIGFILE.DAT> [--commands 18,19,26]

Two halves of the level's script surface are already decoded and have never been
read together:

- the VMO table at header slot `0x02/0x03`: 735 records with an 11-byte name
  (`vmotorch01`, `vmowarp07`, `vmorefl01`, ...), a type in 1..3 and a count;
- the per-instance parameter list at placed record `+0x30`
  (`u16 command, u16 count, count x i32`), 729 lists over 22 commands.

This script asks whether they are connected, in three ways:

1. `stem`: does a placed object's name contain a VMO's stem (`vmotorch01` ->
   `torch`)? A per-stem unit count says whether objects and VMOs share a word.
2. `index`: for every command, how often the argument is a position inside the
   unit's VMO table, and whether the per-unit maximum tracks the table size.
3. `type`: how often an argument is one of the VMO types present in that unit.

Read-only: the archive is opened for reading and nothing is written.
"""
import collections
import os
import re
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from level_params import placed, params, units  # noqa: E402

SLOT_COUNT = 0x08
SLOT_POINTER = 0x0C
VMO_RECORD = 0x3C
VMO_TYPE = 7
VMO_NAME = 14
MAX_VMO = 64


def u32(region, at):
    return struct.unpack_from("<I", region, at)[0]


def vmo_table(region):
    """[(name, type)] for this unit, or []."""
    try:
        count, offset = u32(region, SLOT_COUNT), u32(region, SLOT_POINTER)
    except struct.error:
        return []
    if count == 0 or count > MAX_VMO or offset == 0:
        return []
    if offset + VMO_RECORD * count > len(region):
        return []
    out = []
    for index in range(count):
        record = struct.unpack_from("<15I", region, offset + VMO_RECORD * index)
        at = record[VMO_NAME]
        name = ""
        if 0 < at < len(region) - 12:
            name = region[at:at + 12].split(b"\0")[0].decode("latin1").lower()
        out.append((name, record[VMO_TYPE]))
    return out


def stem(name):
    """`vmotorch01` -> `torch`."""
    if name.startswith("vmo"):
        name = name[3:]
    return re.sub(r"[0-9]+$", "", name)


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip())
        return 2
    focus = set()
    if "--commands" in argv:
        focus = {int(v) for v in argv[argv.index("--commands") + 1].split(",")}
    path = [a for a in argv[1:] if not a.startswith("--") and not a.isdigit()][0]

    stems = collections.Counter()
    stems_hit = collections.Counter()
    arg_stats = collections.defaultdict(lambda: {
        "lists": 0, "args": 0, "in_vmo": 0, "eq_type": 0, "small": 0,
        "values": collections.Counter(), "tracks": 0, "count_known": 0,
    })
    seen = collections.Counter()

    for unit, region in units(path):
        seen["units"] += 1
        vm = vmo_table(region)
        if not vm:
            continue
        seen["units with vmo"] += 1
        vmo_stems = {stem(n) for n, _ in vm if n}
        vmo_types = {t for _, t in vm}
        try:
            objects = list(placed(region))
        except struct.error:
            continue
        object_names = [name.lower() for name, _ in objects]
        for word in vmo_stems:
            stems[word] += 1
            if any(word and word in name for name in object_names):
                stems_hit[word] += 1
        count = len(vm)
        per_command_max = {}
        for _, record in objects:
            lists = params(region, record)
            if not lists:
                continue
            for command, args in lists:
                stats = arg_stats[command]
                stats["lists"] += 1
                if count:
                    stats["count_known"] += 1
                for arg in args:
                    stats["args"] += 1
                    if count and 0 <= arg < count:
                        stats["in_vmo"] += 1
                    if count and abs(arg) <= count:
                        per_command_max[command] = max(
                            per_command_max.get(command, 0), abs(arg))
                    if count and arg in vmo_types:
                        stats["eq_type"] += 1
                    if abs(arg) <= 16:
                        stats["small"] += 1
                    stats["values"][arg] += 1
        for command, biggest in per_command_max.items():
            stats = arg_stats[command]
            if count > 2 * biggest:
                stats["tracks"] += 1

    print("units=%d with_vmo=%d" % (seen["units"], seen["units with vmo"]))
    print("\n-- VMO stem found in a placed object name (units / units with that VMO) --")
    for word, total in stems.most_common(14):
        print("  %-10s %d/%d" % (word, stems_hit.get(word, 0), total))

    print("\n-- command arguments vs the VMO table --")
    print("  %-4s %6s %6s %8s %8s %8s %7s  %s"
          % ("cmd", "lists", "args", "in_vmo", "eq_type", "small", "tracks", "top values"))
    for command in sorted(arg_stats):
        stats = arg_stats[command]
        if not stats["args"]:
            continue
        args = stats["args"]
        mark = "*" if command in focus else " "
        top = ", ".join("%d x%d" % (v, n) for v, n in stats["values"].most_common(6))
        print("  %-4d %6d %6d %7.2f %8.2f %8.2f %7d %s %s"
              % (command, stats["lists"], args, stats["in_vmo"] / args,
                 stats["eq_type"] / args, stats["small"] / args,
                 stats["tracks"], mark, top))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
