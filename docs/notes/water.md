# Water

Status: the water height and the deep-water rule are **CONFIRMED** from the
binary's swim check and its call; the meaning of a zero height and the
ability bits are read from the KAIN2 decompilation (Gh0stBlade/KAIN2,
`STREAM.C`, `PHYSICS.C`, `RAZIEL/RAZLIB.C`, `RAZIEL/SWIM.C`). Swimming itself
is not reproduced.

## 1. The water of a unit

Each unit has a single water surface, one height for the whole unit.

| Where | What |
|---|---|
| unit header `+0x38` (`waterZLevel`) | the height of the surface |
| face byte `+6`, bit `0x08` | a face of the water surface |

- A non-zero header word is the height.
- `0` means the game works the height out when the unit loads:
  - the first water face whose three corners are at one height gives it;
  - the game then adds the z of the first terrain group's global offset,
    which is `0` in every shipped unit;
  - a unit flag (`unitFlags & 1`, not located in the file) makes the whole
    unit water instead (`0x7FFF`).
- With neither, the unit has no water (`-32767`).
- Census (`tools/py/water_levels.py`): 51 of the 375 archive units have
  water. In 12 of them the height is stored; `aluka3` and `out11` store a
  height and have no water faces. In 39 it comes from the faces.
- While the world morphs (`morph_time != 1000`) the water is not reported.
  One instance flag inverts that test; Raziel does not carry it.

## 2. The depth check

Raziel's collision step runs the swim check each frame, while his control
flag `0x100` is set.

- The swim data it passes: **SwimDepth `256`**, **WadeDepth `416`**,
  **TreadDepth `112`**, plus "check depth" while he swims (mode bit 18).
- `Depth` is his **bone 1** (the pelvis, 317 above the root at rest)
  minus the water height. `WaterDepth` is his root minus the water height,
  or a line check down from the surface while he swims.
- The answer bits:
  - `0x80`: wading, `WaterDepth > -416`;
  - `0x40`: treading, `-112 < Depth < 0`;
  - **`0x10`: deep, `Depth < -256`**;
  - `0x20`: above the surface;
  - `0x100`/`0x200`: in or out of the water this frame (with splashes);
  - `0x400`/`0x800`: crossing the surface up, or down past the swim depth.

## 3. Deep water without the swim ability

On the deep bit, in the material realm (plane `1`) and without the swim
ability (ability bit `0x10`), the game sets his health to `100000`: one
bar. The material update then drains it below one bar on the next frame,
which forces the shift to spectral (`player-health.md` §2). That is the
same as the health running out: he comes out in spectral with the
"partial" health.

In the spectral realm the water does nothing to him.

With the ability he enters the swim state: clip `61`, the underwater
camera, and his own physics (damping and the `RazielData` swim fields).
The swim states are not reproduced.

## 4. In the engine

- `level::water_level` reads the height and `World.level.water` keeps it.
- `PlayerMoves.pelvis` is bone 1's height at rest, from the model.
- `FrameState::in_deep_water` runs the rule of §3 before the health update.
  `Health::drown` sets the one bar.
- Tests: `the_water_level_is_stored_or_read_from_a_level_water_face`,
  `deep_water_in_material_forces_the_shift`,
  `shallow_water_and_the_spectral_realm_do_nothing`.

## Limits

- Depth is measured at bone 1's rest height, not the animated bone.
- Swimming, wading and treading are not reproduced. Neither are the
  splashes or the underwater camera.
- The swim ability comes from `aluka6`'s script, or with the Lost Levels
  and the demo (`abilities.md`). With it, deep water does nothing yet,
  because the swim state is not reproduced.
- The unit flag that makes a whole unit water is not read.
- The water of a moving-water event (scripts that raise or lower it) is not
  followed.
