"""Tell which animation every character plays for every action.

Usage (inside tools/py, without -I, because it imports another script):
    python character_animations.py <game data dir> [model ...] [--markdown]

`<game data dir>` holds BIGFILE.DAT and OBJECT/. For each monster model it reads
the tables that the original plays from (docs/notes/monster-animation.md): the
action map of its first variant gives a record, and the record gives one clip
for each part of the body. Clip N is record N of OBJECT/<MODEL>.SRA, or of the
file that record borrows from (docs/notes/sra-anim-list.md).

A row is `action: record -> clips`. `--markdown` prints one table with a line
for each character instead. Raziel has no such table: his clips are in the code
(docs/notes/raziel-animation.md) and his attacks in player_attacks.py.
Read-only.
"""
import collections
import os
import struct
import sys

from monster_variants import SIGNATURE, containers

BORROWED = 0x0FACE0FF
# The actions that were identified in the state machine.
ACTIONS = [(2, 'walk'), (3, 'run'), (0x1D, 'alert'), (6, 'step ahead'), (7, 'step back'), (8, 'step left'),
           (9, 'step right'), (0, 'hit in front'), (1, 'hit from behind'), (5, 'stunned'), (0x0C, 'recover'),
           (0x24, 'fall dead')]


def animation_list(path):
    """One entry per clip: None for its own, (model, clip) for a borrowed one."""
    with open(path, 'rb') as source:
        data = source.read()
    # A table of offsets, then the records from the next 2 KiB boundary on.
    table = 4 * (struct.unpack_from('<I', data, 0)[0] + 2)
    base = max(0x800, (table + 0x7FF) & ~0x7FF)
    starts = []
    while True:
        start = struct.unpack_from('<I', data, base + 4 * len(starts))[0]
        if start == 0xFFFFFFFF:
            break
        starts.append(base + start)
    clips = []
    for start in starts:
        if struct.unpack_from('<I', data, start)[0] != BORROWED:
            clips.append(None)
            continue
        name = data[start + 6:start + 22].split(b'\0')[0].decode('latin1')
        clips.append((name, struct.unpack_from('<H', data, start + 4)[0]))
    return clips


class Character:
    def __init__(self, region, record):
        word = lambda at: struct.unpack_from('<I', region, at)[0]
        name = word(0x24)
        self.name = region[name:name + 8].split(b'\0')[0].decode('latin1').rstrip('_')
        self.count = struct.unpack_from('<H', region, 0x0A)[0]
        records, idles, variant = word(record + 0x40), word(record + 0x44), word(word(record + 0x30))
        self.records = []
        for index in range(region[record + 0x18 + 20]):
            at = records + 16 * index
            clips = struct.unpack_from('<3b', region, at + 12)
            first = clips[0] if 0 <= clips[0] < self.count else 0
            self.records.append([first if clip == -1 else clip for clip in clips])
        self.idles = [(region[idles + 4 * index], region[idles + 4 * index + 2]) for index in range(region[record + 0x18 + 21])]
        self.map = struct.unpack_from('<48b', region, word(variant))
        ends = region[variant + 0x2B:variant + 0x2B + min(region[variant + 0x2A], 3)]
        self.sections, start = [], 0
        for end in ends:
            self.sections.append((start, end or None))
            start = end + 1
        attacks, combat = word(record + 0x38), word(variant + 8)
        self.attacks = []
        if combat:
            for attack in struct.unpack_from('<%db' % region[combat + 0x1D], region, combat + 0x2C):
                at = attacks + 32 * attack
                chain = struct.unpack_from('<5b', region, at + 0x1B)[:region[at + 0x0E]]
                self.attacks.append([step for step in chain if step >= 0])

    def clips(self, record):
        """The clips of a record, one for each section."""
        if not 0 <= record < len(self.records):
            return '-'
        clips = self.records[record][:max(len(self.sections), 1)]
        return '/'.join(str(clip) for clip in (clips[:1] if len(set(clips)) == 1 else clips))


def characters(archive):
    for _, region in containers(archive):
        try:
            record = struct.unpack_from('<I', region, 0x1C)[0]
            if record and struct.unpack_from('<I', region, record)[0] == SIGNATURE:
                yield Character(region, record)
        except (struct.error, IndexError):
            continue


def borrowed(folder, name):
    """The models whose clips `name` uses, with how many, and its own count."""
    path = os.path.join(folder, 'OBJECT', name.upper() + '.SRA')
    if not os.path.isfile(path):
        return None
    clips = animation_list(path)
    return len(clips), collections.Counter(clip[0] for clip in clips if clip)


def main(argv):
    markdown = '--markdown' in argv
    argv = [argument for argument in argv if argument != '--markdown']
    if len(argv) < 2:
        print(__doc__)
        return 1
    if markdown:
        print('| Character | Clips | Borrowed from | Idle | Walk | Run | Hit | Stunned | Dead | Attacks |')
        print('|---|---|---|---|---|---|---|---|---|---|')
    for one in sorted(characters(os.path.join(argv[1], 'BIGFILE.DAT')), key=lambda one: one.name):
        if argv[2:] and one.name not in argv[2:]:
            continue
        source = borrowed(argv[1], one.name)
        loans = ', '.join('`%s` %d' % loan for loan in source[1].most_common()) if source else 'no file'
        play = lambda action: one.clips(one.map[action])
        idle = one.clips(one.idles[0][0]) if one.idles else '-'
        chains = ['+'.join(one.clips(step) for step in chain) for chain in one.attacks]
        if markdown:
            row = [one.count, loans or '-', idle, play(2), play(3), play(0), play(5), play(0x24), ', '.join(chains) or '-']
            print('| `%s` | %s |' % (one.name, ' | '.join(str(cell) for cell in row)))
            continue
        parts = ', '.join('%d..%s' % (start, 'last' if end is None else end) for start, end in one.sections)
        print('%s: %d clips, %d records, parts of the body (bones) %s' % (one.name, one.count, len(one.records), parts))
        print('  borrowed clips: %s' % (loans or 'none'))
        for record, weight in one.idles:
            print('  idle (%d%%): record %d -> clip %s' % (weight, record, one.clips(record)))
        for action, label in ACTIONS:
            print('  %s: record %d -> clip %s' % (label, one.map[action], play(action)))
        for chain, clips in zip(one.attacks, chains):
            print('  attack: records %s -> clips %s' % ('+'.join(map(str, chain)), clips))
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
