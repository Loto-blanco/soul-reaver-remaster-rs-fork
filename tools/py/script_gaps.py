"""List the levels whose event scripts ask or do something, by a pattern.

Usage (inside tools/py, without -I, because it imports another script):
    python script_gaps.py <BIGFILE.DAT> <REGEX> if|do [LINES]

The pattern is looked for in the text that event_attributes.py prints: `if` in
the conditions, `do` in the actions. Prints each different match with the levels
that have it, and up to LINES (20) whole lines with their signal and slot. For
example `"\\.39.*" if` finds the dials that turn when Raziel runs around them.
Read-only.
"""
import collections
import re
import struct
import sys

from event_attributes import Scripts, units


def matches(path, pattern, part):
    found = collections.defaultdict(lambda: collections.defaultdict(list))
    for name, region in units(path):
        scripts = Scripts(region)
        try:
            for _, signal, slots, table in scripts.signals():
                for slot, records in enumerate(slots):
                    record = records[0 if part == "if" else 1]
                    if not record:
                        continue
                    for *_, text in scripts.run(record, table):
                        if text and (match := pattern.search(text)):
                            found[match.group(0)][name].append(f"{signal}.{slot} {text}")
        except (struct.error, IndexError):
            pass
    return found


def main(argv):
    if len(argv) not in (4, 5) or argv[3] not in ("if", "do"):
        print(__doc__)
        return 2
    left = int(argv[4]) if len(argv) == 5 else 20
    found = matches(argv[1], re.compile(argv[2]), argv[3])
    for match in sorted(found, key=lambda match: -len(found[match])):
        levels = found[match]
        print(f"{match}: {len(levels)} levels: {' '.join(levels)}")
        for name, lines in levels.items():
            for line in lines[:max(left, 0)]:
                print(f"    {name} {line}")
            left -= len(lines)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
