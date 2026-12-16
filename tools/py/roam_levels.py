"""Let Raziel wander at random through the levels and report what goes wrong.

Usage (inside tools/py, without -I, because it imports another script):
    python roam_levels.py <engine exe> <BIGFILE.DAT> [seed] [ticks] [unit ...]

It runs `--play --headless` with a random input script in every level that has a
start for him (or in the named ones), eight at a time. The same seed gives the
same walk, so two versions of the engine can be compared. It reports errors,
falls out of a level, doorways crossed, the ticks a wall stopped him and in how
many levels an event script acted.
"""
import concurrent.futures
import random
import re
import subprocess
import sys

from level_params import placed, units


def script(seed, ticks):
    """A random walk with some jumps, `ticks` long."""
    chance, steps = random.Random(seed), []
    while ticks > 0:
        button = chance.choice(['forward', 'back', 'left', 'right'] * 3 + ['jump'])
        held = min(ticks, 20 if button == 'jump' else chance.randint(20, 120))
        steps.append('%s:%d' % (button, held))
        ticks -= held
    return ','.join(steps)


def roam(exe, archive, unit, seed, ticks):
    walk = script('%s%s' % (seed, unit), ticks)
    command = [exe, '--play', '--headless', '--ticks', str(ticks), '--bigfile', archive, '--unit', unit,
               '--input-script', walk]
    try:
        done = subprocess.run(command, capture_output=True, text=True, timeout=300)
    except subprocess.TimeoutExpired:
        return unit, 'timeout', 0, 0, 0, 0
    number = lambda pattern: int((re.search(pattern, done.stdout) or [0, 0])[1])
    error = '' if done.returncode == 0 else (done.stdout + done.stderr).strip()[-200:]
    return unit, error, number(r'fell out=(\d+)'), number(r'blocked_ticks=(\d+)'), done.stdout.count('warp from'), \
        number(r'scripts ran=(\d+)')


def main(argv):
    if len(argv) < 3:
        print(__doc__)
        return 1
    exe, archive = argv[1:3]
    seed = argv[3] if len(argv) > 3 else '1'
    ticks = int(argv[4]) if len(argv) > 4 else 1200
    has_start = lambda region: any(name.lower() == 'raziel' for name, _ in placed(region))
    names = argv[5:] or sorted({name.lower() for name, region in units(archive) if has_start(region)})
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        walks = list(pool.map(lambda unit: roam(exe, archive, unit, seed, ticks), names))
    fell = ['%s %d' % (walk[0], walk[2]) for walk in walks if walk[2]]
    print('%d levels, %d ticks each' % (len(walks), ticks))
    print('doorways crossed: %d' % sum(walk[4] for walk in walks))
    print('ticks against a wall: %d on average' % (sum(walk[3] for walk in walks) / max(len(walks), 1)))
    print('levels whose scripts acted: %d' % sum(walk[5] > 0 for walk in walks))
    print('fell out of %d: %s' % (len(fell), ', '.join(fell)))
    for unit, error, *_ in walks:
        if error:
            print('%s failed: %s' % (unit, error))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
