"""Find buttons that take Raziel from a level's start through its doorways.

Usage (inside tools/py, without -I, because it imports other scripts):
    python -B find_way.py <engine exe> <BIGFILE.DAT> <SRA folder> <seconds> <begin> <goal> [goal ...]

<begin> is a unit and the --input-script to start with, as `under4=throw:300`.
A goal is `unit` (go through the doorway to it), `x,y,z` in the unit he is in,
or a step to add as it is, as `throw:600` to wait. The engine gives the same walk
for the same buttons, so the search keeps every place he got to and goes on from
the nearest to the goal, the highest and one at random (always the same ones):
it walks, jumps, glides and jumps high. It prints the
script that got there, or the nearest places after <seconds> for one goal.

Every try plays from the start, so look for each room's way on its own unit and
only join them at the end. Finding no way does not prove that there is none.
"""
import concurrent.futures
import math
import random
import re
import subprocess
import sys
import time

from level_params import units
from unit_portals import portals

WAYS = ('forward', 'back', 'left', 'right')
MOVES = ([f'{way}:60' for way in WAYS] + [f'{way}:20' for way in WAYS]
         + [f'{way}:20,{way}+jump:12,{way}+jump:110' for way in WAYS]
         + [f'crouch:20,crouch+jump:20,{way}:70' for way in WAYS])
WORKERS, CELL = 3, 150


def run(command, start, buttons):
    ticks = sum(int(step.split(':')[1]) for step in buttons.split(','))
    done = subprocess.run(command + ['--ticks', str(ticks), '--input-script', buttons], capture_output=True, text=True)
    unit = ([start] + re.findall(r'^warp from=\S+ to=(\S+)', done.stdout, re.M))[-1].lower()
    end = re.search(r'^movement .* end=(-?\d+),(-?\d+),(-?\d+)', done.stdout, re.M)
    if not end:
        raise SystemExit(done.stdout[-500:] + done.stderr[-500:])
    return unit, tuple(int(part) for part in end.groups())


def middle(region, target):
    for name, _number, _own, _uid, box in portals(region):
        if name == target:
            return tuple((box[axis] + box[axis + 4]) // 2 for axis in range(2)) + (box[2],)
    return None


def seek(pool, command, start, levels, buttons, goal, seconds):
    unit, at = run(command, start, buttons)
    point = tuple(int(part) for part in goal.split(',')) if ',' in goal else middle(levels[unit], goal)
    if point is None:
        raise SystemExit(f'{unit} has no doorway to {goal}')
    cell = lambda place: tuple(part // CELL for part in place)
    places, seen, reached, runs = [(math.dist(at, point), buttons, at)], {cell(at)}, [], 0
    chance = random.Random(1)
    until = time.monotonic() + seconds
    while places and time.monotonic() < until:
        picked = []
        for choice in (min, lambda all_: max(all_, key=lambda place: place[2][2]), chance.choice):
            if places:
                picked.append(choice(places))
                places.remove(picked[-1])
        reached += picked
        tries = [f'{place[1]},{move}' for place in picked for move in MOVES]
        runs += len(tries)
        for script, (now, place) in zip(tries, pool.map(lambda script: run(command, start, script), tries)):
            if now == goal or (now == unit and ',' in goal and math.dist(place, point) < CELL):
                return script
            if now == unit and cell(place) not in seen:
                seen.add(cell(place))
                places.append((math.dist(place, point), script, place))
    print(f'NOT FOUND in {unit}: {goal} is at {point}; {len(seen)} places in {runs} tries, the nearest and the highest:')
    everywhere = sorted(reached + places)
    for far, script, place in everywhere[:2] + [max(everywhere, key=lambda place: place[2][2])]:
        print(f'  {place} {far:.0f} away: {script}')
    return None


def main(argv):
    exe, archive, objects, seconds, begin, *goals = argv
    start, _, buttons = begin.partition('=')
    start = start.lower()
    levels = {name.lower(): region for name, region in units(archive)}
    command = [exe, '--play', '--headless', '--bigfile', archive, '--sra-dir', objects, '--unit', start]
    with concurrent.futures.ThreadPoolExecutor(WORKERS) as pool:
        for goal in goals:
            buttons = (f'{buttons},{goal}' if ':' in goal
                       else seek(pool, command, start, levels, buttons, goal, float(seconds)))
            if buttons is None:
                return
            unit, at = run(command, start, buttons)
            print(f'{goal}: in {unit} at {at} after {buttons}', flush=True)


if __name__ == '__main__':
    main(sys.argv[1:])
