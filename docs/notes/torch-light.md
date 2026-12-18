# The light of a torch

Status: CONFIRMED, read in the original's program and data.

Only two objects throw light: the torch `hndtrch` and `walbose`, the egg of the
boss of `cathy55`. Fires and braziers have flames (`particles.md`) but no light.

## 1. The record

A weapon record (`weapons.md`) points to its light at `+0x18`:

| Offset | Type | Meaning |
|---|---|---|
| `+0x00` | u8 | number of keys |
| `+0x01` | u8 | bone the light comes from |
| `+0x02` | i16 | speed |
| `+0x04` | ptr | the keys: `i16` red, green, blue, radius |

Both objects have the same ten keys, bone 0 and speed 676. The radius goes from
1000 to 1200. `tools/py/torch_census.py` prints them.

## 2. The flicker

`t = speed · clock mod (keys · 4096)`. The high part is the key and the low 12
bits how far it is to the next one; the last key goes back to the first. The
clock counts steps of 17 ms, so about ten keys pass in a second.

## 3. Who lights

There is one light at a time.

- A torch takes it when Raziel grabs it burning or lights it in a fire. In its
  holder on the wall it lights nothing.
- It keeps it when he drops or throws it, until another torch takes it.
- Its strength grows from 0 to 4096, `0x88` a frame: 30 frames. When the torch
  goes out, in a vampire for example, it shrinks as fast and the flame goes on
  until it is over. Water puts both out at once.
- The strength scales the radius, not the colour.
- It shines wherever it lies, also in another unit, while that unit is loaded.
  Once the unit is gone, so is the light.

Scripts have two orders for it: object attribute `0x5E` lights the torch, or puts
it out with the value 0, and `0x5F` puts it out. No shipped script uses them on a
torch; the only use is on the boss of `aluka6` (`alukabss`).

## 4. What it adds

`far` is the largest of the distances along x, y and z, so the light fills a
cube. Inside the radius each channel gains `key · (1 − far / radius)`.

- **Rooms:** added to the colour of every vertex, also in the units seen through
  a doorway. The terrain groups with flag `0x40` get none (`terrain-groups.md`).
- **Raziel and the monsters:** added to the back colour they move to
  (`object-lighting.md` §3), from their position.
- The other objects get none, nor does the torch itself.

## 5. In the engine

`engine::torchlight` reads the record (`Light`) and works out the light at a
tick (`Glow`). `Weapon::glow` is the strength and `FrameState::shining` the torch
that has the light. A torch left in a unit keeps shining there:
`Region::shining` finds it, and `Region::tick` lets only one shine and darkens the
units that are no longer near. The window puts it at the torch's animated bone, and
`SceneAssets::set_glow` gives it to rooms and bodies.

## Limits

- A unit is near up to two doorways away. How long the original keeps one loaded
  was not compared.
- A torch in a unit that is not in view lights from its pose at rest.
- Script orders `0x5E` and `0x5F` are not reproduced, as no torch gets them.
- A room drawn without textures ignores the terrain flag.
