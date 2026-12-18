"""What sounds in Soul Reaver 1: the banks of BIGFILE.DAT and the sounds that
objects and levels play from them (docs/notes/sounds.md). Reads only.

    python -B sound_census.py <BIGFILE.DAT>                 census of everything
    python -B sound_census.py <BIGFILE.DAT> raziel warpg    sounds of these objects
    python -B sound_census.py <BIGFILE.DAT> --level city2   places with sounds
    python -B sound_census.py <BIGFILE.DAT> --loose         loose .PMF banks beside it

With --loose it reads every AREA\\<area>\\BIN\\*.PMF and OBJECT\\<name>\\*.PMF next to
the archive, says whether the archive has an entry of that path, and for each
sound whether its number is in the archive, and whether this copy matches one
of the archive's (wave, tone, rate, loop and samples).
"""
import collections
import glob
import os
import struct
import sys
import zlib

from level_params import placed, units

PACKED = ['PCM', 'CRM', 'TIM', 'SMP', 'SND', 'SMF', 'SNF']
MARK = b'\xbe\xef'
KINDS = ['always', 'asked', 'destroyed', 'hit', 'thrown']


def u16(d, at):
    return struct.unpack_from('<H', d, at)[0]


def u32(d, at):
    return struct.unpack_from('<I', d, at)[0]


class Archive:
    """Files of the archive by their path: the index only keeps a hash of it."""

    def __init__(self, path):
        self.file = open(path, 'rb')
        raw = self.file.read(16 * u32(self.file.read(4), 0))
        self.entries = [struct.unpack_from('<4I', raw, at) for at in range(0, len(raw), 16)]

    def read(self, entry):
        self.file.seek(entry[2])
        return self.file.read(entry[1])

    def get(self, path):
        key, tail = path_hash(path), path[path.index('.') - 4:path.index('.')].upper().encode()
        for entry in self.entries:
            if entry[0] == key and struct.pack('<I', entry[3]) == tail:
                return self.read(entry)
        return None


def path_hash(path):
    path, kind = path.upper(), 0
    if path.rsplit('.', 1)[-1] in PACKED:
        kind, path = PACKED.index(path[-3:]), path[:-4]
    total = mixed = count = 0
    for letter in reversed(path.replace('\\', '')):
        value = ord(letter) - 0x1a
        total, mixed, count = total + value, mixed ^ value * count, count + 1
    return ((((count << 12 | total) << 12) | mixed) << 3 | kind) & 0xffffffff


def sounds_at(d, at):
    """The sounds written at `at`: what starts them and the numbers they name."""
    if not 0 < at < len(d) - 4 or d[at:at + 2] != MARK:
        return []
    found, count, at = [], d[at + 2], at + 4
    for _ in range(count):
        if d[at] >= len(KINDS):  # three lists count one more than they have
            break
        first = 18 if d[at] == 0 else 14
        size = first + 2 * d[at + 1]
        found.append({
            'kind': KINDS[d[at]], 'when': d[at + 3], 'reach': u16(d, at + 4),
            'pitch': struct.unpack_from('<hH', d, at + 6), 'volume': tuple(d[at + 10:at + 12]),
            'frames': list(d[at + 12:at + first]), 'ids': [u16(d, p) for p in range(at + first, at + size, 2)],
        })
        at += size
    return found


def object_sounds(archive, name):
    d = archive.get(f'\\kain2\\object\\{name}\\{name}.pcm')
    if not d:
        return []
    d = d[4 * ((u32(d, 0) + 512) & ~511):]
    return sounds_at(d, u32(d, 0x28))


def spots(level):
    """The places of a level with sounds of their own."""
    if u32(level, 0xec) + 36 * u32(level, 0xe8) > len(level):  # an entry that is no level
        return
    for at in range(u32(level, 0xec), u32(level, 0xec) + 36 * u32(level, 0xe8), 36):
        yield u32(level, at + 4), struct.unpack_from('<3h', level, at + 20), sounds_at(level, u32(level, at))


def banks(archive):
    """Every copy of every sound: number, wave, tone, rate, loop and a checksum."""
    for entry in archive.entries:
        archive.file.seek(entry[2])
        if archive.file.read(4) != b'FMPa':
            continue
        d, at = archive.read(entry), 16
        for _ in range(u16(d, 8)):
            end = at + 24 + u32(d, at + 20)
            yield u16(d, at), (u16(d, at + 2), d[at + 4:at + 20].hex(), u32(d, at + 24), u32(d, at + 28), u32(d, at + 32), zlib.crc32(d[at + 36:end]))
            at = end


def show(label, sounds):
    for number, sound in enumerate(sounds):
        print(label, number, ' '.join(f'{key}={value}' for key, value in sound.items()))


def loose(archive, game):
    """The loose banks beside the archive against the archive's own sounds."""
    known = collections.defaultdict(set)
    for number, sound in banks(archive):
        known[number].add(sound)
    found = sorted(glob.glob(os.path.join(game, 'AREA', '*', 'BIN', '*.PMF'))
                   + glob.glob(os.path.join(game, 'OBJECT', '*', '*.PMF')))
    totals = collections.Counter()
    for path in found:
        d = open(path, 'rb').read()
        parts = os.path.normpath(path).split(os.sep)
        stem = parts[-1][:-4].lower()
        inner = f'\\kain2\\area\\{parts[-3].lower()}\\bin\\{stem}.pmf' if parts[-2].upper() == 'BIN' else f'\\kain2\\sfx\\object\\{stem}\\{stem}.pmf'
        if d[:4] != b'FMPa':
            print(parts[-1], 'not a bank')
            continue
        at, rows = 16, []
        for _ in range(u16(d, 8)):
            end = at + 24 + u32(d, at + 20)
            number = u16(d, at)
            copy = (u16(d, at + 2), d[at + 4:at + 20].hex(), u32(d, at + 24), u32(d, at + 28), u32(d, at + 32), zlib.crc32(d[at + 36:end]))
            state = 'new' if number not in known else 'same' if copy in known[number] else 'differs'
            totals[state] += 1
            rows.append(f'{number}:{state}' + ('' if state != 'differs' else f'(rate {copy[2]})'))
            at = end
        print(f'{parts[-1]:14} in archive: {archive.get(inner) is not None}  ' + ' '.join(rows))
    print(f'{len(found)} loose banks; sounds:', dict(totals))


def main():
    archive, args = Archive(sys.argv[1]), sys.argv[2:]
    if args[:1] == ['--loose']:
        loose(archive, os.path.dirname(os.path.abspath(sys.argv[1])))
        return
    if args[:1] == ['--level']:
        for name, level in units(sys.argv[1]):
            if name in args[1:]:
                for spot, position, sounds in spots(level):
                    show(f'{name} place {spot} at {position}', sounds)
        return
    if args:
        for name in args:
            show(name, object_sounds(archive, name))
        return
    copies = collections.defaultdict(list)
    for number, sound in banks(archive):
        copies[number].append(sound)
    names, levels, asked, kinds = {'raziel', 'kain'}, 0, set(), collections.Counter()
    everything = []
    for _, level in units(sys.argv[1]):
        names.update(name.lower() for name, _ in placed(level))
        here = [sounds for _, _, sounds in spots(level)]
        levels += bool(here)
        everything += here
    everything += [object_sounds(archive, name) for name in sorted(names)]
    for sound in sum(everything, []):
        kinds[sound['kind']] += 1
        asked.update(sound['ids'])
    print(f'{len(copies)} sounds in {sum(map(len, copies.values()))} copies;',
          'copies that differ:', sorted(number for number, all_of in copies.items() if len(set(all_of)) > 1))
    print('rates:', dict(collections.Counter(all_of[0][2] for all_of in copies.values())))
    print(f'{levels} levels with places that sound; kinds: {dict(kinds)}')
    print('asked for but in no bank:', sorted(asked - copies.keys()))


if __name__ == '__main__':
    main()
