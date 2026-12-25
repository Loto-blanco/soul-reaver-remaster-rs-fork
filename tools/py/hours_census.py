"""The levels whose light, back colour and fog change with the time of day
(docs/notes/daytime.md).

Usage: python hours_census.py <BIGFILE.DAT>
Prints each unit with a table: the light, the back colour and the fog of night,
dawn, day and dusk, and whether the day differs from the unit's own colours. Then
the units where the clock stands still. Read-only.
"""
import struct
import sys

from level_params import units

FLAGS, HAS_HOURS, HOLDS_TIME = 0xCC, 2, 0x2000
LIGHT, BACK, FOG = 0x13C, 0x154, 0x160
OWN_BACK, OWN_FOG = 0x3C, 0x44
HOURS = ('night', 'dawn', 'day', 'dusk')


def main():
    still, count = [], 0
    for name, region in units(sys.argv[1]):
        flags = struct.unpack_from('<I', region, FLAGS)[0]
        if flags & HOLDS_TIME:
            still.append(name)
        if not flags & HAS_HOURS:
            continue
        count += 1
        far, near = struct.unpack_from('<2H', region, OWN_FOG)
        print(f'{name}: back {tuple(region[OWN_BACK:OWN_BACK + 3])}, fog {near} to {far}')
        for index, hour in enumerate(HOURS):
            light = struct.unpack_from('<3H', region, LIGHT + 6 * index)
            back = tuple(region[BACK + 3 * index:][:3])
            fog = struct.unpack_from('<2H', region, FOG + 4 * index)
            own = back == tuple(region[OWN_BACK:OWN_BACK + 3]) and fog == (near, far)
            print(f'  {hour:5} light {light}, back {back}, fog {fog[0]} to {fog[1]}'
                  + ('' if hour != 'day' or own else ' (not its own)'))
    print(f'{count} units with a table')
    print('the clock stands still in:', *still)


if __name__ == '__main__':
    main()
