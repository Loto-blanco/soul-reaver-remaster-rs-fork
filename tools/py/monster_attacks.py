"""Print how every monster model moves and attacks.

Usage:
    python monster_attacks.py <BIGFILE.DAT>   (inside tools/py)

For each variant: the turn rates, the raw combat block and its attack list. An
attack is a 32-byte record of the model, printed from +4 as signed bytes
(docs/notes/monster-combat.md section 1). The bones it bleeds from come first. Walking speeds are not in these
records: the Rust `--actor-census` derives them from the `.SRA` clips.
Read-only.
"""
import struct
import sys

from monster_variants import SIGNATURE, containers

ATTACKS = 0x38


def main(argv):
    if len(argv) != 2:
        print(__doc__)
        return 1
    for entry, region in containers(argv[1]):
        word = lambda at: struct.unpack_from('<I', region, at)[0]
        half = lambda at: struct.unpack_from('<h', region, at)[0]
        try:
            record = word(0x1C)
            if record == 0 or word(record) != SIGNATURE:
                continue
        except struct.error:
            continue
        name_at = word(0x24)
        name = region[name_at:name_at + 8].split(b'\0')[0].decode('ascii', 'replace').rstrip('_')
        attacks = word(record + ATTACKS)
        flags = word(record + 0x10)
        print(f'entry {entry} {name} flags=0x{flags:x} bleeds_from={region[record + 0x18]} wounds_at={region[record + 0x22]}')
        used = set()
        for index in range(region[record + 0x28]):
            variant = word(word(record + 0x30) + 4 * index)
            combat = word(variant + 8)
            print(f'  variant {index} turn={half(variant + 0x1C)} walk_turn={half(variant + 0x1E)} '
                  f'run_turn={half(variant + 0x20)}')
            if not combat:
                continue
            listed = struct.unpack_from(f'<{region[combat + 0x1D]}b', region, combat + 0x2C)
            used.update(listed)
            print(f'    combat={struct.unpack_from("<14h", region, combat)} missile={region[combat + 0x1E]} '
                  f'attacks={listed} chances={struct.unpack_from("<12b", region, combat + 0x20)}')
        for index in sorted(used):
            at = attacks + 32 * index
            print(f'  attack {index} distance={half(at)} height={half(at + 2)} bytes={struct.unpack_from("<28b", region, at + 4)}')
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
