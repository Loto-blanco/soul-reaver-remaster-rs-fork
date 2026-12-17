# Push blocks

Raziel pushes, pulls and flips blocks. They are physical objects
(`physical-objects.md`). This is how the original moves them, from its
library and the shipped data. `tools/py/block_census.py` prints the census
below.

## 1. The record

The object header points at its tuning (`+0x1C`), 12 bytes:

| Offset | Meaning |
|---|---|
| `+0x00` `u16` | version, `0x2FE3` |
| `+0x02` `u16` | family: 1 for every block |
| `+0x04` `u16` | `0xB00B` |
| `+0x06` `u16` | type bits: `0x8` it can be pushed, `0x2` it can be flipped, `0x4` on all of them |
| `+0x08`, `+0x0A` `u16` | 3 and 1 (`gasblk`: 3 and 2), not read yet |

- **Census.** 37 objects have the push bit. The retail levels place 89 of
  them, in 35 levels.
- **Push only** (type `0x0C`): `chpblk`, `firblk`, `gasblk` and `pshuba`.
- **Push and flip** (type `0x0E`): all the others, such as `pshblk`,
  `stnblk`, `orblka`–`d`, `pshsca`–`g`, `tubsca`–`c` and `nigblk`.

## 2. The clips

- **Where they are.** Every block's `.SRA` has 15 entries. Entry 0 is its
  own: one key, its rest pose. Entries 1 to 14 refer to the same entries of
  `paths` (`sra-anim-list.md`). So all blocks move with the 14 clips of
  `PATHS.SRA`.
- **Keys.** The time per key is 50 in all of them.

| Path | Keys | Used for |
|---|---|---|
| 1 | 104 | flip |
| 2, 3 | 102 | sideways, one each way |
| 4 | 82 | pull |
| 5 | 92 | push |
| 6 | 62 | pushed over an edge |
| 7 | 104 | tipped down a drop |
| 8–13 | 1–2 | rests |
| 14 | 80 | flipped off an edge, falling (it starts with a fall speed of −50) |

A block moves with its clip: the clip carries it one square, and it does not
slide by itself.

## 3. A push

**Raziel's side.** In his push state, the direction pressed asks the block
for a path:

| Direction | Path | His clip |
|---|---|---|
| Forward | 5 | `0x2E` on both halves |
| Forward, but the block goes over an edge | 5, then 6 | `0x17` |
| Back | 4 | `0x1F` on both halves |
| Left / right | 2 / 3 | `0x1E` / `0x2D` |

Before a sideways or backward move, a probe looks at the floor beside or
behind him, and he moves only if that answer allows it. He enters the
state with clip 21 when he grabs a block.

**The block's side.** A block takes the push message (direction, path,
who):
1. It refuses if it is not a block (`0xB00B` and type `0x8`), if it is busy
   (mode `0x214A`) or if any block is moving.
2. The direction is reduced to an axis: each part is −1, 0 or 1, cut at
   ±1024 of 4096.
3. It checks the move:
   - Blocks stacked on it must be free to go too.
   - A probe of 640 by 640, 160 down, looks 704 ahead (`0x2C0` a square of
     the axis) for a floor.
   - The probe sorts the result. Normals are compared ± 6:
     - A face ahead that is neither floor (`0xFFD`) nor slope (`0xE4C`) is
       a wall. A block in the flip mode may then tip over it (path 7). The
       answer is `0xB`.
     - No floor there: a second probe looks 2560 down. When it finds none
       either, the block in the flip mode goes over the edge (path 14).
       Otherwise it is refused.
     - A floor: the move goes on.
   - Some objects can stand in the square ahead, ±320 around: those with
     the object flag `0x80000`, not hidden, and whose query 0 lacks bit
     30. A probe 1344 (`0x540`) ahead then refuses the move if it hits.
   - The flat case with a block on a slope probes its own corners first.
   - Which of these branches each retail puzzle takes is not checked.
4. A good move:
   - keeps where it started (`+0x12`..`+0x16` of its state);
   - sets mode `0x1000` and the instance's "moving" flag;
   - answers with bits `0x1` (accepted), `0x2` (moving) and `0x4` (a plain
     move) or `0x8` (over an edge).
5. While it moves, the clip runs. When its section pauses, the block is put
   back on the grid and is free again (mode `0x1`).

## 4. Scripts

- The scripts read the blocks only through where they are: `Instance.09` on
  `stnblk` and `marker` objects, and `Place.19` on markers.
- The physical-object query `47` tells whether a block is moving or on.

## Limits

- Nothing of this runs in the engine yet: this note and the census are the
  first step.
- **Raziel's grab is not followed yet:** the distance and the angle at which
  he takes hold of a block.
- **Not read yet:** the record's two words, and the exact probe of the
  stacked blocks.
