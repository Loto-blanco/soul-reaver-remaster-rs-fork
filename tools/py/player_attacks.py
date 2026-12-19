"""Print the attacks of the player models: every combo of every weapon.

Usage (inside tools/py, without -I, because it imports another script):
    python player_attacks.py <BIGFILE.DAT>

The data block of `raziel__` (object header +0x1C) has at +0x10 a list of
combos. Each combo is a list of 36-byte attack records that ends with 0
(docs/notes/player-combat.md section 1). Read-only.
"""
import struct
import sys

from monster_variants import containers

NAMES = ("raziel__",)
COMBOS = 0x10


def main(argv):
    if len(argv) != 2:
        print(__doc__)
        return 1
    for entry, region in containers(argv[1]):
        word = lambda at: struct.unpack_from('<I', region, at)[0]
        name = region[word(0x24):][:8].decode('latin1')
        if name not in NAMES:
            continue
        data = word(0x1C)
        combos, end = word(data + COMBOS), word(data + COMBOS + 4)
        print('entry %d %s' % (entry, name))
        for index in range((end - combos) // 4):
            combo = word(combos + 4 * index)
            if not combo:
                continue
            step = 0
            while word(combo + 4 * step):
                at = word(combo + 4 * step)
                clip, blend, alpha, leave, follow, accept = region[at:at + 6]
                distance, damage = struct.unpack_from('<hH', region, at + 0x20)
                print('combo %2d step %d: clip=%3d blend=%d,%d leave=%d accept=%d next=%d hands=%d '
                      'knock_back=%d in %d frames damage=0x%x '
                      'trail=%d->%d lasts=%d stays=%d gone=0x%x colours=%s,%s  raw=%s' % (
                          index, step, clip, blend, alpha, leave, accept, follow, region[at + 8],
                          distance, region[at + 15], damage, *region[at + 11:at + 15],
                          *struct.unpack_from('<h', region, at + 18), region[at + 20:at + 23].hex(), region[at + 24:at + 27].hex(), region[at:at + 0x24].hex()))
                step += 1
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
