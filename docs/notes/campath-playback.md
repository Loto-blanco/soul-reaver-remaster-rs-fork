# campath-playback - following a placed campath with the engine camera

A placed object named `campath` carries an authored camera spline. This slice
lets the `--play` camera follow one of those splines. The data itself is
described, decoded and validated in `campath-format.md` section 4; this note
covers only what the engine does with it.

## What playback does

`--cam-path <N>` selects the N-th `campath` placed record of the loaded unit,
in placed order (0 is the first). The record's `+0x38` block is decoded into
ordered position keys and the camera is evaluated at the current engine tick:

- the camera sits at `position_at(tick)`;
- it looks toward `position_at(tick + 1)`, the next sample;
- when the spline has stopped, the two samples coincide and the shared
  third-person MVP builder keeps a stable basis.

The orbit, fly and player cameras are unchanged when the flag is absent. A
`--group` load and a warp schedule are refused with a typed error: a camera
path belongs to one loaded unit, not to a family or to a unit that is about to
be swapped.

## Evaluation

Position keys are cubic Hermite:

- the segment that contains `tick` starts at its key's cumulative time;
- the segment duration is that key's frame delta;
- the start key's outgoing tangent and the next key's incoming tangent are the
  Hermite tangents.

The first key is returned at time zero and the last key at or past the summed
duration. Time before the first key cannot occur with the unsigned tick type
and time at zero therefore clamps to the first key. Empty blocks hold the
placed `+0x20` position and report zero keys.

## The time base: one authored frame is two engine ticks

The deltas accumulate in **authored frames**, and the engine's authored frame is
**1/30 s**: the spline sampler advances `timeMult = 0x1000` per authored frame
(`docs/notes/monster-animation.md`, `docs/notes/realm-morph.md`,
`docs/notes/player-physics.md`), while this engine ticks at 60 Hz. Playback
therefore advances one authored frame every **two** ticks
(`TICKS_PER_AUTHORED_FRAME` in `engine/play.rs`).

The campath-specific step is INFERRED, not confirmed: `campath-consumer.md`
measured **zero per-frame reads** of the `+0x38` blocks over 60 s at steady
state, so the block is expanded at load and played by the **generic** spline
sampler, the one whose clock is above. A capture of a scene is the only way to
confirm the step, and a step of one would halve the camera speed.

The tangent scale is settled separately, in "Tangent scale" below: the tangent is
the change across the whole segment and is not multiplied by the delta.

## What it does not do

- actor motion: the spline moves the camera only;
- audio, dialogue or event cues;
- scene sequencing or state changes;
- orientation from the record: a campath carries no facing, so the camera
  looks at the next sample;
- the original's chaining: no link field exists between records
  (`campath-format.md` section 5). `--cinematic` chains them by placed order,
  which is our own choice, not the original sequence (see the section below).

## Commands

Headless, which prints the acceptance line and then one campath line:

```text
soul-reaver-remaster-rs --play --bigfile <BIGFILE.DAT> --textures <TEXTURES.BIG> \
  --unit under1 --headless --ticks 30 --cam-path 0
```

The appended line is:

```text
campath index=N keys=K frames=F ticks=T tick=N pos=x,y,z
```

`index` is the flag value, `keys` the decoded key count, `frames` the summed
authored frame deltas, `ticks` that same duration in engine ticks (two per
frame), `tick` the final tick of the run and `pos` the integer camera position
at that tick. Without `--cam-path` the headless output and both 60-tick digests
are unchanged.

Windowed, where the same spline drives the camera:

```text
soul-reaver-remaster-rs --play --bigfile <BIGFILE.DAT> --textures <TEXTURES.BIG> \
  --unit under1 --cam-path 0
```

## Chaining every track: our own order, INFERRED (not the original sequence)

`--cinematic` plays **every** placed `campath` of the loaded unit, in placed
order, as one continuous camera move. Each track keeps its own geometry: within
a track the camera still uses that record's own `position_at`, and the next
track starts exactly where the previous one ended, after
`duration_in_frames * TICKS_PER_AUTHORED_FRAME` ticks. Past the last track the
camera holds its final position, and a track with zero keys is skipped rather
than holding the camera on a dead path.

**The order is our own choice and is INFERRED, not the original sequence.** The
level data carries no link or sequencing between campath records
(`campath-format.md` section 5), so which track belongs to which moment, and
what the actor does during a scene, live in native code with no level data
(`spline-animation.md` section 6, `event-system.md`). Placed order is simply the
order in which the unit stores the records. The actor performance and the audio
are **not** part of this: only the camera moves.

`--cinematic` is mutually exclusive with `--cam-path` (one camera source), and
is refused with `--group` and a warp schedule for the same reason `--cam-path`
is: a chain belongs to one loaded unit.

Headless, which prints the acceptance line and then one cinematic line:

```text
soul-reaver-remaster-rs --play --bigfile <BIGFILE.DAT> --textures <TEXTURES.BIG> \
  --unit under1 --headless --cinematic --ticks 200
```

The appended line is:

```text
cinematic tracks=N index=I frames=F ticks=T tick=N pos=x,y,z
```

`tracks` is the number of playable tracks, `index` the track active at the
final tick, `frames` that track's authored duration, `ticks` the chain's total
duration in engine ticks, `tick` the final tick and `pos` the integer camera
position at that tick.

Measured on `under1` (66 placed campaths, chain of 17,406 ticks):

```text
--ticks 200   cinematic tracks=66 index=0 frames=300 ticks=17406 tick=200 pos=-154,297,168
--ticks 2000  cinematic tracks=66 index=7 frames=200 ticks=17406 tick=2000 pos=0,23,352
```

Windowed, where the same chain drives the camera:

```text
soul-reaver-remaster-rs --play --bigfile <BIGFILE.DAT> --textures <TEXTURES.BIG> \
  --unit under1 --cinematic
```

## Observed on the shipped corpus

- `under1` places 66 campath records; `pillars1` places 131.
- `--cam-path 0 --ticks 30` on `under1` prints
  `campath index=0 keys=2 frames=300 ticks=600 tick=30 pos=-154,297,119`.
- `--play --headless` without the flag keeps `under1`
  `ede39c540a10ee39` and `skinnr1` `37b012b75f371587`.

## Tangent scale (CONFIRMED: normalized, no delta factor)

The cubic is not decorative. Over the shipped corpus (1,973 paths, 5,394 keys):

| Measure | Value |
|---|---|
| keys with a non-zero **outgoing** tangent | 1,410 |
| keys with a non-zero **incoming** tangent | 1,421 |
| largest tangent component magnitude | 13,306 |
| paths with more than two keys | 323 |
| units with at least one non-zero tangent | 142 |

So roughly a quarter of the keys actually bend the curve. The first paths of
`under1` are not representative: their blocks are two-key and zero-tangent, so
they degenerate to a straight line and the endpoint check passes without
exercising the cubic.

**The tangent is used in normalized parameter units: it is NOT multiplied by the
segment delta.** Three independent findings:

1. **Magnitude.** In `aluka44` path 6, key 8's outgoing tangent is
   `(-443, 569, -244)` while the whole segment moves `(-266, 795, -252)` across
   145 frames. The tangent is the same order as the entire displacement, so
   multiplying it by the delta would move the point by about 64,000 units.
2. **The delta form leaves the map.** At tick 200 of that path it yields
   `(-3375, 13934, -1516)`; every key of the path sits inside a 5,000-unit box.
3. **Playback matches the normalized form.** An independent 12-bit fixed-point
   evaluation gives `(5325, 6669, 1978)`, `(5231, 6833, 1919)` and
   `(5125, 7131, 1829)` at ticks 166, 200 and 250, against the engine's
   `(5326, 6670, 1979)`, `(5231, 6834, 1919)` and `(5126, 7131, 1829)`. The
   difference of one unit is fixed-point truncation.

So the authored tangent is the **change across the whole segment**, and
`spline-animation.md` section 2.1 is consistent with it: its `4096 = 1.0` is the
fraction resolution, not a tangent divisor.

This also explains the census that preceded it. Comparing the authored tangent
against a per-tick central difference produces a ratio that scales with the
segment length, which is why it clustered at 45, 65, 75 and 175 instead of near
1.0. That spread was the measurement saying the tangent is per-segment, not
per-tick.

## Related notes

- `campath-format.md` - the confirmed `+0x38` block, key shape and corpus
  validation.
- `spline-animation.md` - the shared `0x20` position-key shape and the
  delta-accumulating sampler.
- `object-rotation-field.md` - a campath has no orientation field.
