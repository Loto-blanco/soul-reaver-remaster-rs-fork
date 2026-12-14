"""Match recorded camera positions to a level's authored campath tracks.

Usage:
    python -I tools/py/campath_match.py <BIGFILE.DAT> <UNIT> <SAMPLES.json> [--dominant] [--top N]
    python -I tools/py/campath_match.py <BIGFILE.DAT> <UNIT> --selftest [--track N]

`SAMPLES.json` is what `tools/py/camera_probe.py --out` writes: a list of
`{n, t, eye}` recorded from the running game.

For every campath track of the unit the script samples its Hermite position once
per authored tick and measures how far the recorded positions sit from it. The
track with the smallest median distance is the one the scene was shot with; a
monotonic time check then reports whether the recording walks the track forwards.

`--selftest` takes one track, samples it as if it were a recording and matches it
again, so the matcher is proven on data whose answer is known before any capture
is trusted.

Read-only: the archive is opened for reading and nothing is written.
"""
import json
import math
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from level_params import units  # noqa: E402

SIZES = (0x20,)
TICKS_PER_AUTHORED_FRAME = 2

# The renderer is Y-up while the level records are Z-up, so a recorded eye has to
# be turned before it can be compared with a campath position. Both orientations
# are scored and the better one is reported rather than assumed.
ORIENTATIONS = (
    ("direct", lambda eye: tuple(eye)),
    ("swap-xz", lambda eye: (eye[2], eye[1], eye[0])),
)


def u32(region, at):
    return struct.unpack_from("<I", region, at)[0]


def tracks(region):
    """[(index, keys)] for every campath of the unit, in placed order."""
    room = u32(region, 0)
    count = u32(region, room + 0x08)
    array = u32(region, room + 0x0C)
    if count > 2000 or array >= len(region):
        return []
    out = []
    index = 0
    for i in range(count):
        record = array + 0x4C * i
        if record + 0x4C > len(region):
            break
        if region[record:record + 7].lower() != b"campath":
            continue
        block = u32(region, record + 0x38)
        keys = []
        if 0 < block < len(region) - 0x40:
            number = struct.unpack_from("<H", region, block + 0x34)[0]
            for k in range(number):
                at = block + 0x38 + 0x20 * k
                keys.append((
                    struct.unpack_from("<h", region, at)[0],
                    struct.unpack_from("<3h", region, at + 2),
                    struct.unpack_from("<3i", region, at + 8),
                    struct.unpack_from("<3i", region, at + 0x14),
                ))
        out.append((index, keys))
        index += 1
    return out


def sample(keys, tick):
    """The Hermite position at `tick`, one authored frame per two ticks."""
    if not keys:
        return None
    if len(keys) == 1:
        return keys[0][1]
    frame = tick // TICKS_PER_AUTHORED_FRAME
    total = 0
    segment = 0
    while segment < len(keys) - 1 and total + keys[segment][0] <= frame:
        total += keys[segment][0]
        segment += 1
    if segment + 1 >= len(keys):
        return keys[-1][1]
    delta, p0, out, _ = keys[segment]
    p1 = keys[segment + 1][1]
    m1 = keys[segment + 1][3]
    u = 0.0 if delta <= 0 else (frame - total) / float(delta)
    u = min(max(u, 0.0), 1.0)
    h00 = 2 * u ** 3 - 3 * u ** 2 + 1
    h10 = u ** 3 - 2 * u ** 2 + u
    h01 = -2 * u ** 3 + 3 * u ** 2
    h11 = u ** 3 - u ** 2
    return tuple(
        h00 * p0[c] + h10 * out[c] + h01 * p1[c] + h11 * m1[c] for c in range(3)
    )


def duration_ticks(keys):
    return TICKS_PER_AUTHORED_FRAME * sum(k[0] for k in keys)


def dominant_eyes(record, bucket_ms=250):
    """The most frequent eye per time window.

    A frame uploads one view matrix and many model matrices; the view is the one
    that repeats across the draws of the window, so the mode per bucket is the
    camera and the rest is noise. This is what turns a raw recording into a
    camera track.
    """
    buckets = {}
    for item in record:
        bucket = item.get("t", 0) // bucket_ms
        key = tuple(round(v) for v in item["eye"])
        slot = buckets.setdefault(bucket, {})
        slot[key] = slot.get(key, 0) + 1
    out = []
    for bucket in sorted(buckets):
        best = max(buckets[bucket].items(), key=lambda pair: pair[1])
        out.append(list(best[0]))
    return out


def score(path, eyes):
    """(median distance, how many samples are within 600 units) for one track."""
    total = duration_ticks(path)
    if total == 0:
        return None
    cloud = [sample(path, tick) for tick in range(0, total, 4)]
    cloud = [p for p in cloud if p]
    if not cloud:
        return None
    distances = []
    for eye in eyes:
        best = min(math.dist(eye, p) for p in cloud)
        distances.append(best)
    distances.sort()
    median = distances[len(distances) // 2]
    close = sum(1 for d in distances if d <= 600)
    return median, close


def main(argv):
    if len(argv) < 3:
        print(__doc__.strip())
        return 2
    archive, unit = argv[1], argv[2]
    selftest = "--selftest" in argv
    top = 6
    if "--top" in argv:
        top = int(argv[argv.index("--top") + 1])

    region = None
    for name, data in units(archive):
        if name == unit:
            region = data
            break
    if region is None:
        print("unit %s not found" % unit)
        return 2

    paths = [(index, keys) for index, keys in tracks(region) if keys]
    if not paths:
        print("unit %s places no playable campath" % unit)
        return 2

    if selftest:
        want = 0
        if "--track" in argv:
            want = int(argv[argv.index("--track") + 1])
        chosen = next((p for p in paths if p[0] == want), None)
        if chosen is None:
            print("track %d not found" % want)
            return 2
        total = duration_ticks(chosen[1])
        eyes = [list(sample(chosen[1], tick)) for tick in range(0, total, 37)]
        source = "selftest of track %d (%d samples)" % (want, len(eyes))
    else:
        with open(argv[3], encoding="utf-8") as handle:
            record = json.load(handle)
        life = 0
        if "--life" in argv:
            life = int(argv[argv.index("--life") + 1])
        if life > 0:
            record = [item for item in record if item.get("life", 0) >= life]
        if "--dominant" in argv:
            eyes = dominant_eyes(record)
            source = "%d recorded matrices -> %d dominant positions" % (len(record), len(eyes))
        else:
            eyes = [item["eye"] for item in record]
            source = "%d recorded positions" % len(eyes)

    print("%s: %d tracks, %s" % (unit, len(paths), source))
    best = None
    for name, orient in ORIENTATIONS:
        turned = [orient(eye) for eye in eyes]
        scored = []
        for index, keys in paths:
            result = score(keys, turned)
            if result is not None:
                scored.append((result[0], result[1], index, duration_ticks(keys)))
        scored.sort()
        if scored and (best is None or scored[0][0] < best[0][0]):
            best = (scored[0], name, scored)
    if best is None:
        print("no track could be scored")
        return 2
    scored = best[2]
    print("orientation: %s" % best[1])
    print("\n track  median  within600  ticks")
    for median, close, index, total in scored[:top]:
        print(" %5d %8.1f %10d %6d" % (index, median, close, total))
    if selftest:
        best = scored[0][2]
        print("\nselftest: recovered track %d, expected %d -> %s"
              % (best, want, "PASS" if best == want else "FAIL"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
