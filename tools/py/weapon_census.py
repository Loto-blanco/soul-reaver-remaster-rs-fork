"""List every physical object: weapons and the wall-mounted ones Raziel pulls out.

Usage (inside tools/py, because it imports monster_variants.py):
    python weapon_census.py <BIGFILE.DAT>

Reads the physical-object record behind each container's +0x1C pointer
(marker 0xB00B at +4, family at +2, type bits at +6). For a weapon (family 0)
it prints damage, knock-back, class, the throw and hand spheres and whether it
carries a light; for an interactive object (family 3) the conditions, the
animations and whether it holds a weapon (docs/notes/weapons.md section 1).
"""
import struct
import sys
from collections import Counter

from monster_variants import containers


def main(path):
    seen = set()
    families = Counter()
    for _entry, region in containers(path):
        word = lambda at: struct.unpack_from('<I', region, at)[0]
        name = region[word(0x24):][:8].split(b'\0')[0].decode('latin1')
        if (name, len(region)) in seen:
            continue
        seen.add((name, len(region)))
        record = word(0x1C)
        if record == 0 or record + 0x1C > len(region):
            continue
        _version, family, ident, kind = struct.unpack_from('<4H', region, record)
        if ident != 0xB00B:
            continue
        families[family] += 1
        if family == 0:
            damage, alt, knock = struct.unpack_from('<iih', region, record + 8)
            frames, drop, klass, throw, left, right = struct.unpack_from('<6b', region, record + 18)
            light = 'yes' if word(record + 24) else 'no'
            print(f"{name:8} weapon type=0x{kind:x} damage=0x{damage:x} alt=0x{alt:x} knock={knock}/{frames} "
                  f"drop={drop} class={klass} spheres={throw}/{left}/{right} light={light}")
        elif family == 3:
            condition, _aux, action, _aux_action = struct.unpack_from('<4H', region, record + 8)
            start, end, raziel, raziel_aux = struct.unpack_from('<4B', region, record + 16)
            weapon = 'yes' if record + 44 <= len(region) and word(record + 40) else 'no'
            print(f"{name:8} interactive type=0x{kind:x} condition=0x{condition:x} action=0x{action:x} "
                  f"anims={start}/{end} raziel={raziel}/{raziel_aux} weapon={weapon}")
    print('families', dict(sorted(families.items())))


if __name__ == '__main__':
    main(sys.argv[1])
