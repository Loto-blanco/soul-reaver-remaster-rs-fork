"""Print the monsters placed in the air: more than 400 above the floor, or with
no floor under them. The game starts them in state 4, and they fall
(docs/notes/vampire-grab.md section 3).

Usage (inside tools/py, without -I, because it imports other scripts):
    python airborne_monsters.py <BIGFILE.DAT>

One line for each: unit, name, place, height over the floor and the ground it
lands on. The first behaviour is not read here: one that waits, poses or is dead
(4, 16, 13) stays, and so does an aluka in the water. Read-only.
"""
import struct
import sys

from deadly_ground import MONSTERS, POSITION, floors, names, under
from level_params import placed, units

PROBE = 400
# Without the souls and the bosses: they start in state 2 wherever they are.
MORE = {'sluagh', 'vwraith', 'kain'}


def main(argv):
    if len(argv) != 2:
        print(__doc__)
        return 1
    for unit, region in units(argv[1]):
        try:
            faces = floors(region)
        except struct.error:
            print(f'{unit} has terrain that cannot be read')
            continue
        for name, record in placed(region):
            if name.rstrip('_') not in MONSTERS | MORE:
                continue
            place = struct.unpack_from('<3h', region, record + POSITION)
            # The probe also takes a floor up to its reach above the feet.
            ground = under(faces, (place[0], place[1], place[2] + PROBE - 100))
            if ground is None:
                print(f'{unit} {name} {place} no floor')
            elif place[2] - ground[0] > PROBE:
                print(f'{unit} {name} {place} {place[2] - ground[0]:.0f} over {names(ground[1])}')
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
