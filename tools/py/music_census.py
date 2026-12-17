"""The music tracks: every sequence's events, the meta events the driver knows,
and the instrument zones (docs/notes/music.md).

Usage: python music_census.py <MUSIC dir> [--dll <sr1.dll>] [--dump TRACK SEQUENCE]
                                           [--levels <BIGFILE.DAT>] [--variables]

With --dll it also looks the chip tables up in the executable by their values
(the pitch run 128, 135, 143, ... and the gaussian weights as the emulator
stores them, four a phase) and checks them against src/music.rs and src/spu.rs;
and the reverb's "studio medium" registers and the run of work-area starts
(one a preset, "studio medium" fourth) against src/reverb.rs.
With --dump it prints one sequence's events, a track a line. With --levels it
reads every level's two-letter track (header +0xF4) and checks that both realm
versions of it are in the folder.
"""
import collections
import glob
import os
import re
import struct
import sys

HEADER = 40
META_NAMES = {
    0x00: 'channel', 0x01: 'target slot', 0x02: 'load sequence', 0x05: 'tempo',
    0x06: 'tempo of sequence', 0x07: 'tempo percent', 0x08: 'play', 0x09: 'stop',
    0x0E: 'slot volume', 0x10: 'channel volume', 0x14: 'mute', 0x15: 'unmute',
    0x1A: 'program', 0x1C: 'transpose', 0x24: 'variable = playing',
    0x2E: 'loop start', 0x2F: 'loop end', 0x31: 'mark', 0x32: 'jump',
    0x33: 'set', 0x34: 'copy', 0x35: 'add', 0x36: 'subtract',
    0x39: 'jump if ==', 0x3A: 'jump if !=', 0x3B: 'jump if <', 0x3C: 'jump if >',
    0x3D: 'jump if <=', 0x3E: 'jump if >=', 0x3F: 'jump if any bit',
    0x41: 'byte 0 from variable', 0x42: 'byte 1 from variable',
    0x43: 'byte 2 from variable', 0x44: 'end', 0x49: 'live volume',
    0x4C: 'hold mutes', 0x4D: 'release held mutes',
}
DATA_BYTES = [2, 2, 2, 2, 1, 1, 2, 2]
NEVER = 1_000_000


def u32(data, at):
    return struct.unpack_from('<I', data, at)[0]


def bank(snd):
    """Sequence starts and labels of a .SND."""
    programs, zones, waves, sequences, labels = (u32(snd, at) for at in range(0x0C, 0x20, 4))
    tables = HEADER + programs * 8 + zones * 16 + waves * 4
    labels_at = tables + 4 * sequences
    first = labels_at + 4 * labels
    starts = [first + u32(snd, tables + 4 * index) for index in range(sequences)]
    marks = [u32(snd, labels_at + 4 * index) for index in range(labels)]
    return starts, marks


def zones(snd):
    programs, count = u32(snd, 0x0C), u32(snd, 0x10)
    at = HEADER + programs * 8
    for index in range(count):
        yield snd[at + 16 * index:at + 16 * index + 10]


def tracks(snd, at):
    count = struct.unpack_from('<H', snd, at + 0xC)[0]
    return [at + u32(snd, at + 0x10 + 4 * index) for index in range(count)]


def limits(snd, starts):
    """Each track's start and where the next track or sequence begins."""
    edges = sorted({start for start in starts} | {track for start in starts for track in tracks(snd, start)} | {len(snd)})
    return {track: edges[edges.index(track) + 1] for start in starts for track in tracks(snd, start)}


def events(snd, at, limit=None):
    """(wait, 'meta' or 'channel', kind or status, data) up to an end event or the limit."""
    running = 0
    limit = limit or len(snd)
    while at < limit:
        wait = 0
        while True:
            byte = snd[at]
            at += 1
            wait = wait << 7 | byte & 0x7F
            if byte < 0x80:
                break
        status = snd[at]
        if status == 0xFF:
            kind, length = snd[at + 1], snd[at + 2]
            yield wait, 'meta', kind, snd[at + 3:at + 3 + length]
            at += 3 + length
            if kind == 0x44:
                return
            continue
        if status & 0x80:
            running = status
            at += 1
        length = DATA_BYTES[running >> 4 & 7]
        yield wait, 'channel', running, snd[at:at + length]
        at += length


def census(folder):
    metas = collections.Counter()
    channel = collections.Counter()
    ends = collections.Counter()
    zone_modes = collections.Counter()
    finetune_signs = collections.Counter()
    bends = collections.Counter()
    never = 0
    sequence_total = track_total = 0
    for path in sorted(glob.glob(os.path.join(folder, '*', '*.SND'))):
        snd = open(path, 'rb').read()
        starts, _ = bank(snd)
        ends_at = limits(snd, starts)
        for start in starts:
            assert snd[start:start + 4] == b'QSMa', path
            sequence_total += 1
            for track in tracks(snd, start):
                track_total += 1
                last = None
                for wait, kind, value, data in events(snd, track, ends_at[track]):
                    if wait > NEVER:
                        never += 1
                    if kind == 'meta':
                        metas[value] += 1
                    else:
                        channel[value >> 4] += 1
                    last = value if kind == 'meta' else None
                ends[last] += 1
        for zone in zones(snd):
            zone_modes[zone[8]] += 1
            finetune_signs['negative' if zone[5] >= 0x80 else 'not negative'] += 1
            bends[zone[9]] += 1
    print(f'{sequence_total} sequences, {track_total} tracks')
    print('tracks end on:', {hex(key) if key is not None else None: count for key, count in ends.items()})
    print(f'events waiting more than {NEVER} ticks (never played): {never}')
    print('channel events by kind:', {hex(key << 4): count for key, count in sorted(channel.items())})
    print('meta events:')
    for kind, count in sorted(metas.items()):
        print(f'  {kind:#04x} {META_NAMES.get(kind, "?"):24} {count}')
    print('zone modes (4 = reverb):', dict(zone_modes))
    print('zone fine tuning:', dict(finetune_signs))
    print('zone bend ranges:', dict(sorted(bends.items())))


JUMPS = range(0x39, 0x40)


def variables(folder):
    """The variables each track's conditional jumps test, with the values they
    compare against."""
    for path in sorted(glob.glob(os.path.join(folder, '*', '*.SND'))):
        snd = open(path, 'rb').read()
        starts, _ = bank(snd)
        ends_at = limits(snd, starts)
        tested = collections.defaultdict(set)
        for start in starts:
            for track in tracks(snd, start):
                for _, kind, value, data in events(snd, track, ends_at[track]):
                    if kind == 'meta' and value in JUMPS and len(data) >= 2:
                        tested[data[0]].add(data[1])
        text = ', '.join(f'{variable:#04x} {sorted(values)}' for variable, values in sorted(tested.items()))
        print(f'{os.path.basename(path)[:-4]:6} {text}')


def dump(folder, name, sequence):
    snd = open(os.path.join(folder, name, name + '.SND'), 'rb').read()
    starts, _ = bank(snd)
    ends_at = limits(snd, starts)
    start = starts[sequence]
    tempo, quarter = u32(snd, start + 4), struct.unpack_from('<H', snd, start + 8)[0]
    print(f'{name} sequence {sequence}: {tempo} microseconds a quarter, {quarter} ticks a quarter')
    for index, track in enumerate(tracks(snd, start)):
        words = []
        for wait, kind, value, data in events(snd, track, ends_at[track]):
            text = f'M{value:02X}' if kind == 'meta' else f'{value:02X}'
            words.append(f'{wait}:{text}{data.hex()}')
        print(f' track {index}: ' + ' '.join(words))


def rust_numbers(path, name):
    text = open(path, encoding='utf-8').read()
    body = re.search(r'const ' + name + r': \[[^\]]+\] = \[(.*?)\];', text, re.S).group(1)
    return [int(number) for number in re.findall(r'-?\d+', body)]


def check_tables(dll, repository):
    data = open(dll, 'rb').read()
    pitch = rust_numbers(os.path.join(repository, 'src', 'music.rs'), 'PITCH')
    steps = rust_numbers(os.path.join(repository, 'src', 'music.rs'), 'STEP')
    gauss = rust_numbers(os.path.join(repository, 'src', 'spu.rs'), 'GAUSS')
    found = data.find(struct.pack('<85H', *pitch))
    print('pitch table found in the executable:', found >= 0)
    print('semitone steps found in the executable:', data.find(struct.pack('<85h', *steps)) >= 0)
    arranged = b''.join(struct.pack('<4h', gauss[0xFF - phase], gauss[0x1FF - phase], gauss[0x100 + phase], gauss[phase]) for phase in range(256))
    print('gaussian weights found in the executable:', data.find(arranged) >= 0)
    reverb = open(os.path.join(repository, 'src', 'reverb.rs'), encoding='utf-8').read()
    body = re.search(r'const STUDIO_MEDIUM: \[u16; 32\] = \[(.*?)\];', reverb, re.S).group(1)
    registers = [int(number, 16) for number in re.findall(r'0x[0-9A-Fa-f]+', body)]
    start = int(re.search(r'const STUDIO_MEDIUM_START: i32 = (0x[0-9A-Fa-f]+);', reverb).group(1), 16)
    preset = data.find(struct.pack('<32H', *registers))
    print('studio medium reverb found in the executable:', preset >= 0)
    # The presets are 0x44 bytes apart, "off" first; the starts follow the tenth.
    starts = struct.unpack_from('<10H', data, preset - 3 * 0x44 + 10 * 0x44 + 4) if preset >= 0 else ()
    print('studio medium work area starts at', hex(starts[3]) if starts else None, 'as in src/reverb.rs:', bool(starts) and starts[3] == start)


def levels(folder, bigfile):
    """Every level's track, and the realm versions missing from the folder."""
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from level_params import units
    present = {name.upper() for name in os.listdir(folder)}
    tracks = collections.Counter()
    missing = collections.Counter()
    for _, region in units(bigfile):
        at = u32(region, 0xF4) if len(region) >= 0xF8 else 0
        name = region[at:at + 3] if 0 < at < len(region) - 3 else b''
        if len(name) == 3 and name[2] == 0 and name[:2].isalpha():
            track = name[:2].decode().upper()
            tracks[track] += 1
            missing.update(track + realm for realm in ('MA', 'SP') if track + realm not in present)
        else:
            tracks['(none)'] += 1
    print('levels by track:', ', '.join(f'{name} {count}' for name, count in tracks.most_common()))
    print('realm versions missing:', dict(missing) or 'none')


def main(argv):
    if not argv:
        print(__doc__)
        return 1
    folder = argv[0]
    if '--dump' in argv:
        at = argv.index('--dump')
        dump(folder, argv[at + 1], int(argv[at + 2]))
        return 0
    if '--variables' in argv:
        variables(folder)
        return 0
    if '--levels' in argv:
        levels(folder, argv[argv.index('--levels') + 1])
        return 0
    census(folder)
    if '--dll' in argv:
        repository = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
        check_tables(argv[argv.index('--dll') + 1], repository)
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
