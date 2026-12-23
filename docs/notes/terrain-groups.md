# Terrain groups

A room divides its faces in groups. Level scripts hide, show and open them, which
is how a doorway stops Raziel until its door is used, how a wall breaks and how a
room changes after a scene.

## Records

The room record has the count at `+0x44` and the place of the records at `+0x48`.
A record has 36 bytes:

| Offset | Meaning |
|---|---|
| `+0x00` | root of the group's tree |
| `+0x04`, `+0x08` | its leaves and where they end; a leaf has 48 bytes |
| `+0x12` | flags, `u16` |
| `+0x1A` | id, `i16`; scripts name the group by it |

A leaf has the place of its first face (`u32`, `+0x08`) and how many follow it
(`i16`, `+0x0C`). In the 372 levels of the archive every face is in exactly one
leaf. Group `-1` has the trigger faces (`unit-doorways.md`).

The lowest place that the leaves name is face 0. The engine counts from there,
because an edited level may have moved its faces. Faces that the editor added are
in no group: they are drawn and they block.

## Flags

| Bit | Meaning | Class |
|---|---|---|
| `1` | not drawn | CONFIRMED |
| `2` | open: nothing collides with it | CONFIRMED |
| `0x40` | the light of a torch does not reach it (`torch-light.md`); some bodies treat it in another way (partly read, not used) | CONFIRMED |
| others | | UNKNOWN |

All four combinations occur when a level starts: 1 alone is an invisible wall, 2
alone a curtain, and 3 is something that is not there yet. Each of the 63 doors
that stand in a doorway has an invisible wall in it.

## What scripts do

| Attribute | True when | Doing it |
|---|---|---|
| `0x0A` | hidden and open | sets both bits; `= 0` clears them |
| `0x0B` | the opposite | clears both bits; `= 0` sets them |
| `0x34` | not drawn | sets or clears bit 1 |
| `0x35` | open | sets or clears bit 2 |

`src/level.rs` reads the groups with the faces, `event_runtime.rs` changes their
flags, and the frame rebuilds the collision when one opens or closes. The window
leaves hidden faces out, in the levels around too.

## Tool

`tools/py/terrain_groups.py <BIGFILE.DAT> [unit]` checks the numbers above, or
lists the groups of one level and which one closes each door.

## Limits

- Groups that move with a spline (`0x2C` to `0x2F`) stay in place.
- Showing an object together with a group (`0x0B` with an object) also changes the
  shade of its corners in the original. Here it does not.
- `player.2B` is the group of the floor Raziel stands on. The original also gives
  the object he stands on, if it is one. Here it is always the level's floor.
- The editor shows and picks the faces of every group, hidden or not.
- When Raziel leaves a level and it is dropped, its groups start again.
