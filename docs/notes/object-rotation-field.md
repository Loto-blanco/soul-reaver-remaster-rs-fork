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

**Order (2026-12-18): z first, then y, then x**, so the matrix is
`Rx(x) · Ry(y) · Rz(z)`. The bones of a clip turn the other way round
(`rotation-model.md`). It only matters for objects turned about two axes or more.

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

## The doors prove it

`tools/py/doors_in_walls.py` compares doors and switches with the walls around
them: turned by the z angle, 60 of 67 are aligned with most of those walls. The
free angles leave no doubt: `sudoor` of `huba3` (1669) and of `train12` (-745),
`dblgate` of `cathy5` (-318) and `sudoor` of `cathy49` (113 and -108) are aligned
with every wall near them, and with none when they are not turned.

## The torches prove the order

A torch leans out of its wall. 27 of the 54 placed ones (`hndtrch`) are turned
about two axes or more. `tools/py/torches_in_walls.py` counts how many lean
through a wall in each order:

| First to last | Through a wall |
|---|---:|
| **z, y, x** | **0** |
| z, x, y | 0 |
| y, z, x | 3 |
| x, z, y | 12 |
| x, y, z | 15 |
| y, x, z | 15 |

The routine of the PC game that turns an object turns it about z, then y, then x,
which settles the tie. Until 2026-12-18 the engine used x, y, z here: 15 torches
stood inside their wall.

## In the engine

Every placed model is drawn turned, in the levels, in the units around, in the
viewers and in the editor (`pose::turn_placed`). Closed doors block where they are
drawn. Monsters start with the z angle as their facing and then turn by themselves,
and so does Raziel: where he starts, and where a scene places him, he looks the way
the record says.

## UNKNOWN

1. The meaning of `+0x1E`.
2. Whether the arrival facing of the player at a portal comes from this field.

## Related notes

- `docs/notes/rotation-model.md`: the `Rz(c)·Ry(b)·Rx(a)` model of the bones.
- `docs/notes/level-geometry.md`: the record layout.
- `docs/notes/monster-params.md`: the monsters that will read their facing.
