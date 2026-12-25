"""List the script slots that ask in which other unit Raziel is (`player.97`).

A unit answers that question only while it is loaded, and it hears signal -4 each
time it is. Usage, inside `tools/py`: scripts_by_unit.py <BIGFILE.DAT>
"""
import struct
import sys

from event_attributes import Scripts, units

UNIT_NUMBER = 0xF8
# Operations of a condition that carry one more half word.
WITH_VALUE = (0x01, 0x02, 0x0C, 0x1E)
PUSH_OBJECT, KIND_UNIT = 0x01, 5


def named_unit(scripts, block, table):
    """The number of the last unit the condition at `block` names, or None."""
    at, unit = scripts.word(block + 4), None
    end = at + 2 * (scripts.word(block) & 0xFFFF)
    while at < end:
        op = scripts.half(at)
        at += 2
        if op in WITH_VALUE:
            record = scripts.word(table + 4 * scripts.half(at)) if op == PUSH_OBJECT else 0
            at += 2
            if record and scripts.half(record) == KIND_UNIT:
                unit = scripts.half(record + 4)
    return unit


def main():
    levels = list(units(sys.argv[1]))
    numbers = {name: struct.unpack_from("<h", r, UNIT_NUMBER)[0] for name, r in levels}
    names = {number: name for name, number in numbers.items()}
    for name, r in levels:
        scripts = Scripts(r)
        try:
            for control, _, slots, table in scripts.signals():
                for k, (block, action) in enumerate(slots):
                    unit = named_unit(scripts, block, table) if block else None
                    if unit in (None, numbers[name]):
                        continue
                    asks = [step[4] for step in scripts.run(block, table) if step[4]]
                    if not any("player.97 ==" in text for text in asks):
                        continue
                    does = [step[4] for step in scripts.run(action, table) if step[4]] if action else ["or"]
                    print("%-10s signal %3d slot %d in %-10s if %s do %s" % (
                        name, control, k, names.get(unit, unit), "; ".join(asks), "; ".join(does[:6])))
        except (struct.error, IndexError):
            continue


if __name__ == "__main__":
    main()
