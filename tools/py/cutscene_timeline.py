"""Build a cutscene timeline from the shipped voice files.

Usage:
    python -I tools/py/cutscene_timeline.py <game data dir> [--lang EN] [--json]

The remaster names every voice line `FFFTTTNN.OGG` under `TRACKS/<lang>`:
`FFF` is the speaker token, `TTT` the scene token and `NN` the line number
inside that scene. The same base name appears as a subtitle under `TEXT/<lang>`
and, for some lines, as a facial animation under `OBJECT`. This script groups
the voices, orders them by line number, reads each file's real duration from its
Ogg Vorbis header, and prints one block per scene.

It also checks the scene token against the level families in the archive, so a
token that has no matching level is reported instead of assumed.

Read-only: the game directory is opened for reading and nothing is written.
Nothing here reproduces dialogue text or game bytes; only names, counts and
durations.
"""
import os
import re
import struct
import sys

NAME = re.compile(r"^([A-Z]{3})([A-Z]{3})(\d{2})$")

# Scene token -> level family prefix. INFERRED from the token spelling and
# verified against the archive unit names by --verify; a token whose level is
# not found stays UNKNOWN rather than being guessed.
TOKEN_LEVEL = {
    "PIL": "pillars",
    "ALU": "aluka",
    "ORC": "chrono",   # the scene text is the Chronoplast monologue
    "SKN": "skinnr",
    "UND": "under",
    "UCT": "undrct",
    "CTY": "city",
    "MOR": "mrlock",
    "TMB": "tomb",
    "KRT": "retreat",
    "CAT": "cathy",
    "TRN": "train",
    "ALE": "aluka",
}


def ogg_duration(path):
    """Duration in seconds from an Ogg Vorbis file, or None when it is not one."""
    try:
        with open(path, "rb") as handle:
            data = handle.read()
    except OSError:
        return None
    if data[:4] != b"OggS":
        return None
    sample_rate = None
    last_granule = 0
    at = 0
    first_packet = True
    while at + 27 <= len(data):
        if data[at:at + 4] != b"OggS":
            break
        granule = struct.unpack_from("<Q", data, at + 6)[0]
        segments = data[at + 26]
        body = at + 27 + segments
        length = sum(data[at + 27:at + 27 + segments])
        if first_packet and body + 16 <= len(data):
            packet = data[body:body + length]
            if packet[:7] == b"\x01vorbis":
                channels = packet[11]
                rate = struct.unpack_from("<I", packet, 12)[0]
                if channels and rate:
                    sample_rate = rate
            first_packet = False
        if granule != 0xFFFFFFFFFFFFFFFF:
            last_granule = granule
        at = body + length
    if not sample_rate:
        return None
    return last_granule / float(sample_rate)


def level_families(archive):
    """Unit name families in the archive, or an empty set when it cannot be read."""
    import struct as st
    try:
        with open(archive, "rb") as handle:
            count = st.unpack("<I", handle.read(4))[0]
            index = handle.read(16 * count)
            families = set()
            for entry in range(count):
                _, length, offset, _ = st.unpack_from("<III4s", index, 16 * entry)
                handle.seek(offset)
                data = handle.read(length)
                if len(data) < 8:
                    continue
                relocations = st.unpack_from("<I", data, 0)[0]
                if relocations > 30000:
                    continue
                base = 4 * ((relocations + 512) & ~511)
                region = data[base:]
                if len(region) < 0x100:
                    continue
                try:
                    name_at = st.unpack_from("<I", region, 0x98)[0]
                    name = region[name_at:name_at + 16].split(b"\0")[0].decode("ascii")
                except (st.error, UnicodeDecodeError):
                    continue
                if name and name.isalnum():
                    families.add(re.sub(r"[0-9]+$", "", name.lower()))
            return families
    except OSError:
        return set()


def main(argv):
    if len(argv) < 2:
        print(__doc__.strip())
        return 2
    root = argv[1]
    language = "EN"
    if "--lang" in argv:
        language = argv[argv.index("--lang") + 1]
    as_json = "--json" in argv

    voice_dir = os.path.join(root, "TRACKS", language)
    text_dir = os.path.join(root, "TEXT", language)
    object_dir = os.path.join(root, "OBJECT")
    if not os.path.isdir(voice_dir):
        print("no voice directory at %s" % voice_dir)
        return 2

    families = level_families(os.path.join(root, "BIGFILE.DAT"))
    scenes = {}
    skipped = []
    for filename in sorted(os.listdir(voice_dir)):
        if not filename.upper().endswith(".OGG"):
            continue
        base = filename[:-4]
        match = NAME.match(base)
        if not match:
            skipped.append(base)
            continue
        speaker, token, number = match.group(1), match.group(2), int(match.group(3))
        duration = ogg_duration(os.path.join(voice_dir, filename))
        entry = {
            "line": number,
            "speaker": speaker,
            "voice": filename,
            "ms": None if duration is None else int(round(duration * 1000)),
            "subtitle": os.path.isfile(os.path.join(text_dir, base + ".TXT")),
            "srl": os.path.isfile(os.path.join(object_dir, base + ".SRL")),
        }
        scenes.setdefault(token, []).append(entry)

    if as_json:
        import json
        print(json.dumps({"lang": language, "scenes": scenes}, indent=1))
        return 0

    print("voice files=%d  parsed=%d  skipped=%d  scenes=%d  lang=%s"
          % (len(os.listdir(voice_dir)), sum(len(v) for v in scenes.values()),
             len(skipped), len(scenes), language))
    print()
    total_ms = 0
    for token in sorted(scenes, key=lambda t: -len(scenes[t])):
        lines = sorted(scenes[token], key=lambda e: e["line"])
        level = TOKEN_LEVEL.get(token)
        if level is None:
            verdict = "UNKNOWN"
        elif any(f.startswith(level) for f in families):
            verdict = "level=" + level
        else:
            verdict = "level=" + level + " NOT-IN-ARCHIVE"
        own = sum(e["ms"] or 0 for e in lines)
        total_ms += own
        print("scene %s  lines=%-3d duration=%5.1fs srl=%-2d subs=%-2d  %s"
              % (token, len(lines), own / 1000.0,
                 sum(1 for e in lines if e["srl"]),
                 sum(1 for e in lines if e["subtitle"]), verdict))
        for entry in lines[:4]:
            print("    %02d %-3s %-12s %6s  sub=%s srl=%s"
                  % (entry["line"], entry["speaker"], entry["voice"],
                     "%dms" % entry["ms"] if entry["ms"] is not None else "?",
                     "y" if entry["subtitle"] else "n",
                     "y" if entry["srl"] else "n"))
        if len(lines) > 4:
            print("    ... %d more" % (len(lines) - 4))
    print("\ntotal dialogue duration across scenes = %.1fs" % (total_ms / 1000.0))
    if skipped:
        print("names not matching FFFTTTNN: %d (e.g. %s)"
              % (len(skipped), ", ".join(sorted(skipped)[:6])))
    unverified = [t for t in scenes if TOKEN_LEVEL.get(t) is None]
    if unverified:
        print("tokens with no level mapping: %s" % ", ".join(sorted(unverified)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
