# object-rotation-field - the placed record's rotation is at `+0x18` (2026-12-12)

**Correction.** The 2026-11-12 version of this note concluded that the placed
record carries no rotation and that `+0x18` was a cross-level offset. That was
wrong. The evidence below replaces it.

## Verdict: FOUND (CONFIRMED)

| Offset | Type | Meaning |
|---|---|---|
| `+0x18` | `i16` | rotation about x |
| `+0x1A` | `i16` | rotation about y |
| `+0x1C` | `i16` | rotation about z: the **facing** |
| `+0x1E` | `i16` | copied with the group; 0 in 6025 of 6142 records, else 1..7. UNKNOWN |

Units: 4096 per turn, as in `rotation-model.md`.

## Evidence

1. **Runtime.** When an instance is created from a placed record, the eight
   bytes at `+0x18` are copied into the instance's current and initial rotation
   (instance `+0xCE` and `+0xE8`), right after `+0x20` is copied into its
   position. Instance `+0xD2`, the third component, is the facing that the
   player's turn code and the monsters' perception read.
2. **Range.** Over the 6142 shipped records every component lies in
   `-2048..=2048`, half a turn each way. A translation would have no reason to
   stop there.
3. **Quarter turns.** The non-zero values cluster on multiples of 90 degrees,
   including `±1023` and `±2047`:

   | Component | Non-zero | Within 2 units of a quarter turn |
   |---|---:|---:|
   | x | 515 | 402 |
   | y | 254 | 108 |
   | z | 2944 | 1184 |

4. **Per object.** Characters face many ways: `ronin` has 38 distinct facings
   in 66 records, `raziel` 60 in 325.

Reproduce with `python -I tools/py/placed_rotation.py <BIGFILE.DAT> [name ...]`
or `--level-objects`, which prints `rot=x,y,z` for a rotated record.

## Why the first reading failed

- **It measured x and y as if they were the facing.** They are zero in over 90%
  of the records because most objects only turn about the vertical axis. That
  was taken as proof against angles.
- **It called the z values "arbitrary elevation".** They are free facings.
- **It leaned on another record.** Link records also keep a triple at `+0x18`
  that a level transition uses as an offset (`object-behaviour.md` §2.2). That
  is a different structure.
- **It never read the instance creation routine,** which settles the question.

The door-to-wall test of that version found no alignment. It is not explained:
a door's authored zero direction is UNKNOWN, so the test cannot refute the
runtime copy.

## Not applied yet

The engine decodes the rotation (`ObjectRecord::rotation`,
`PlacedObject::rotation`) but still draws placed models with a translation only. Monsters are the
exception: they are drawn with the facing of their AI, which starts as the
placed one.

## UNKNOWN

1. The meaning of `+0x1E`.
2. Whether the arrival facing of the player at a portal comes from this field.

## Related notes

- `docs/notes/rotation-model.md`: the runtime `Rz(c)·Ry(b)·Rx(a)` model.
- `docs/notes/level-geometry.md`: the record layout.
- `docs/notes/monster-params.md`: the monsters that will read their facing.
