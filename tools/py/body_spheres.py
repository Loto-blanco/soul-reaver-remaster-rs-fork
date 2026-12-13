"""Print the collision spheres of every model and the health of the monsters.

Usage (inside tools/py, without -I, because it imports another script):
    python body_spheres.py <BIGFILE.DAT> [model name]

Every 24-byte bone record may point at +0x14 to its shapes; the spheres are the
second pair of that block (+0x08 count, +0x0C list), 20 bytes each
(docs/notes/player-combat.md section 4). Id 8 is a body that gets hit, 9 is what
hits. For a monster it adds the health fields of each variant's combat block
(docs/notes/monster-combat.md section 8). Read-only.
"""
import struct
import sys

from monster_variants import SIGNATURE, containers


def spheres(region):
    """Yield (bone, id, x, y, z, radius) of a model."""
    word = lambda at: struct.unpack_from('<I', region, at)[0]
    model = word(word(0x0C))
    for bone in range(word(model + 0x18)):
        shapes = word(word(model + 0x1C) + 24 * bone + 0x14)
        if not shapes:
            continue
        for index in range(min(word(shapes + 8), 16)):
            at = word(shapes + 12) + 20 * index
            yield (bone, region[at + 4]) + struct.unpack_from('<4h', region, at + 8)


def health(region):
    """Yield (variant, health, stunned ms, weak ms, regained per frame)."""
    word = lambda at: struct.unpack_from('<I', region, at)[0]
    record = word(0x1C)
    if not record or word(record) != SIGNATURE:
        return
    for index in range(region[record + 0x28]):
        combat = word(word(word(record + 0x30) + 4 * index) + 8)
        if combat:
            stun, weak, regain = struct.unpack_from('<3h', region, combat)
            yield index, region[combat + 0x1C] << 8, stun, weak, regain


def main(argv):
    if len(argv) not in (2, 3):
        print(__doc__)
        return 1
    for entry, region in containers(argv[1]):
        try:
            at = struct.unpack_from('<I', region, 0x24)[0]
            name = region[at:at + 8].split(b'\0')[0].decode('ascii').rstrip('_')
            if not name.isprintable() or not name or (len(argv) == 3 and name != argv[2]):
                continue
            found, lives = list(spheres(region)), list(health(region))
        except (struct.error, IndexError, UnicodeDecodeError):
            continue
        if not found and not lives:
            continue
        print('entry %d %s' % (entry, name))
        for sphere in found:
            print('  bone %2d id=%d centre=%d,%d,%d radius=%d' % sphere)
        for life in lives:
            print('  variant %d health=0x%x stun_ms=%d weak_ms=%d regain=%d' % life)
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
