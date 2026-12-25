"""Look for an input script with which Raziel beats the vampires of a room.

Usage: python -I win_fight.py <engine exe> <game folder> <unit> <script file> <faces> [kills] [seed]

<script file> holds the steps up to the fight (docs/notes/engine-render.md, "Player
movement diagnostic"). <faces> are the places to throw a stunned vampire toward,
`x/y|x/y`: water or spikes. It tries random blows, keeps those that stun one, and
then grabs and throws it, until fewer are left. It prints the whole script. The same
seed gives the same search. Read-only.
"""
import concurrent.futures
import random
import re
import subprocess
import sys

STUNNED = 9


def number(line, name, default):
    found = re.search(name + r'=(\w+)', line)
    return int(found[1], 0) if found else default


def main(argv):
    if len(argv) < 6:
        print(__doc__)
        return 1
    exe, game, unit, start, faces = argv[1:6]
    kills = int(argv[6]) if len(argv) > 6 else 1
    chance = random.Random(int(argv[7]) if len(argv) > 7 else 1)
    script = open(start).read().strip()

    def run(steps):
        ticks = sum(int(step.rsplit(':', 1)[1]) for step in steps.split(','))
        command = [exe, '--play', '--headless', '--bigfile', game + '/BIGFILE.DAT', '--sra-dir', game + '/OBJECT',
                   '--unit', unit, '--ticks', str(ticks), '--input-script', steps]
        done = subprocess.run(command, capture_output=True, text=True, errors='replace')
        return [line for line in done.stdout.splitlines() if line.startswith('step=')]

    def blows():
        steps = ['enemy:%d' % chance.choice([5, 15, 30, 60])]
        for _ in range(chance.choice([3, 3, 4, 5])):
            steps += ['enemy+action:3', 'enemy:%d' % chance.choice([14, 18, 22, 26])]
        return ','.join(steps)

    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        for _ in range(kills):
            for _ in range(14):
                before = len(script.split(','))
                tries = [script + ',' + blows() for _ in range(12)]
                results = list(pool.map(run, tries))
                stuns = []
                for steps, lines in zip(tries, results):
                    at = [index for index in range(before, len(lines)) if number(lines[index], 'state', -1) == STUNNED]
                    stuns += [','.join(steps.split(',')[:at[0] + 1])] if at else []
                left = number(results[0][before - 1], 'left', 0)
                throws = ['%s,enemy:%d,action:3,wait:%d,%s:20,action:3,wait:150' % (steps, near, hold, face)
                          for steps in stuns[:3] for near in (4, 14) for hold in (40, 75) for face in faces.split('|')]
                won = [steps for steps, lines in zip(throws, pool.map(run, throws)) if number(lines[-1], 'left', 0) < left]
                if won:
                    script = min(won, key=len)
                    break
                script = min(zip(tries, results), key=lambda each: number(each[1][-1], 'health', 1 << 20))[0]
            else:
                print('not found')
                return 1
    print(script)
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
