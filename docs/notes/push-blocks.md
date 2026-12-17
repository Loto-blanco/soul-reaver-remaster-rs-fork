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
| Across: path 2 along (−t₁, t₀), path 3 along (t₁, −t₀) | 2 / 3 | `0x1E` / `0x2D` |

t is the axis from the block to Raziel; the push goes along −t and the pull
along t. Looking at the block, (−t₁, t₀) is his right, so path 2 goes right
and path 3 left. Which button sends which message is not read; the engine
goes by the axis.

Before a sideways or backward move, a probe looks at the floor beside or
behind him, and he moves only if that answer allows it.

**Over an edge.** A push answered with bit `0x2` but not `0x4` is an edge:
he plays clip 23 (`0x17`) and asks the block for path 6. When clip 23 ends
he leaves the push state. He enters the
state with clip 21 when he grabs a block.

**The block's side.** A block takes the push message (direction, path,
who):
1. It refuses if it is not a block (`0xB00B` and type `0x8`), if it is busy
   (mode `0x214A`) or if any block is moving.
2. The direction is reduced to an axis: each part is −1, 0 or 1, cut at
   ±1024 of 4096.
3. It checks the move:
   - The push message clears the flip mode (bit `0x8` of its state); only a
    flip sets it.
  - Blocks stacked on it must be free to go too.
   - A probe of 640 by 640, 160 down, looks 704 ahead (`0x2C0` a square of
     the axis) for a floor.
   - The probe sorts the result. Normals are compared ± 6:
     - A face ahead that is neither floor (`0xFFD`) nor slope (`0xE4C`) is
       a wall. A block in the flip mode may then tip over it (path 7). The
       answer is `0xB`.
     - No floor there: a second probe looks 2560 down. With no floor
       there either, or with a flat one (normal up above `0xF3C`):
       - a push (path 5) is answered `0x2`, an edge;
       - a side move (paths 2, 3) is refused;
       - in the flip mode the block goes over the edge with path 14;
       - any other path starts as asked.
       A steeper floor below refuses the move.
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

## 5. In the engine

`src/engine/blocks.rs` and the player's step in `src/engine/frame.rs`:

- An object is a block when its record says family 1, `0xB00B` and type bit
  `0x8`. It spawns with its solid triangles, or a 640 cube without them, and
  Raziel and the other blocks collide with it.
- Taking hold: the button, with a block nearer than 525, at most 255 above or
  below, and within `0x3C7` of his facing. He stands 461 from its centre on
  the nearest side, faces it, plays clip 21 (blend 6), then holds clip 22.
  Letting go of the button lets go of the block.
- Forward pushes it (clip 46), back pulls it (clip 31). Right and left
  move it across with paths 2 and 3 (clips 30 and 45). It goes one square
  of 640 in its clip's keys as ticks (92, 82, 102), and he goes with it. A
  move starts when:
  - the level, or the top of another block, has a floor 704 ahead of the
    block's base, at most 160 below;
  - three lines at half height through the next square meet no wall and no
    other block;
  - no block is moving;
  - unless he pushes, the same holds for his own square along the move.
- A push where that floor is between 160 and 2560 down goes over the edge:
  he plays clip 23 and stays, and the block goes one square in 62 ticks
  (path 6), then falls to the floor. He lets go once it lands.
- `stone1` has one block (`frcblk`) and `nighta5` has six. With the level's
  own geometry each of them has at least one free side.

## Limits

- **The block's move is ours:** the clips of paths 2–6 do not decode yet,
  so the block slides evenly instead of following its clip. Its fall is
  ours too: Raziel's gravity and top speed.
- **Edges:** with no floor at all within 2560 the original lets the block
  go; ours refuses. The slope of the floor below is not checked. Raziel lets
  go when the block lands, not when clip 23 ends.
- **The wall check is ours:** three lines instead of the original's probes,
  and the line 320 ahead of Raziel before he takes hold is not checked.
- **Not done yet:** flips and tips (paths 1, 7, 14). The scripts already
  read where a block is (`Instance.05`, live), but not how it is turned
  (`Instance.09`), which `cathy13` compares with its markers.
- **Not read yet:** the record's two words, and the exact probe of the
  stacked blocks.
