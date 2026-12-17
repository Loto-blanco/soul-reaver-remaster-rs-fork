# Swimming

Status: the states, their clips, the physics and the tuning are
**CONFIRMED** from the binary's swim states and Raziel's data block. They
are checked against the KAIN2 decompilation. How his tilt turns his body
is **INFERRED**: see §4.

Raziel swims with the swim ability (`0x10`, `abilities.md`) in the
material realm. Without it, deep water forces the shift (`water.md`).

## 1. The water checks

Each frame his collision step measures the water at bone 1 (the pelvis).
It uses SwimDepth `256`, WadeDepth `416` and TreadDepth `112`.

| Bit | When |
|---|---|
| `0x10` | bone 1 deeper than SwimDepth: deep water |
| `0x40` | bone 1 less than TreadDepth under the surface: at the surface |
| `0x20` | bone 1 above the surface |
| `0x80` | the floor is less than WadeDepth under the surface: he can stand |

While he swims, the floor is found with a line from TreadDepth above bone
1 down to four WadeDepths under it. No floor on that line counts as the
line's end.

## 2. The tuning

These are twelve of the 23 swim words, from `+0x44` of the player data
block. Speeds are units per 1/30 s frame.

| Word | Name | Value |
|---|---|---|
| 0 | fall damping | 320 |
| 3 | under: deceleration | 2 |
| 4, 5 | under: kick velocity, acceleration | 48, 8 |
| 6, 7 | under: swim velocity, its deceleration | 36, 3 |
| 15, 16, 17 | surface: velocity, acceleration in, out | 24, 8, 2 |
| 20, 21 | surface: least and most tilt | 256, 512 |
| 22 | surface: kick deceleration | 3 |

The other words are the water's bobbing, the stealth speed, and the
coil, the shot and the surface kick (the dives).

## 3. The states

**Going in.** The fall into deep water is damped:

- every axis's acceleration becomes `-(velocity * 320) >> 12`;
- each velocity stops when it reaches zero.

When he no longer falls, the swim state starts. His tilt starts at `0`.

**Under water.**

- He floats with clip 63 (the head plays 61), blend 16.
- A jump press is a kick:
  - speed toward 48 at 8 a frame;
  - clip 68 (loop, blend 5).
- At the kick's alarm (time 1500) the speed goes:
  - toward 36 at 3 a frame with the button held;
  - toward 0 at 2 a frame without it.
- A press during the kick queues one more kick, given when the clip loops.
- When the kick's clip loops with no kick queued:
  - with the button held, the stroke follows: clip 60, blend 12;
  - without it, he floats again (clip 63, blend 8) and slows at 2.
- The stroke ends at a loop without the button: he floats and slows.
- He moves along his body at that speed (physics mode 5).
- The stick steers (`SteerSwim`):
  - each 1/30 s frame it turns him 32 by the sine of its angle;
  - it tilts him 48 by the cosine;
  - the tilt stays in `0..0x800`.
  - Forward tilts him head down; right turns him to the right.
- Rising with bone 1 at the surface starts the surface state.
- Bone 1 above the water is the fall state (clip 35).

**At the surface.**

- He treads with clip 61 (blend 9).
- His tilt starts at 128 and stays between 256 and 512.
- Bone 1 is held 96 under the water. His speed carries him only along the
  water (physics mode 6).
- A jump press is a surface kick:
  - speed toward 24 at 8;
  - clip 66 (loop, blend 5).
- At the kick clip's loop:
  - a queued kick repeats it;
  - with the button held, the stroke follows: clip 62, blend 3;
  - without it, he treads and slows at 3.
- The stroke ends at a loop without the button: he treads and slows at 2.
- Where the floor comes within WadeDepth, the idle state takes him: he
  stands.

## 4. His tilt (INFERRED)

The original turns bone 1 with a rotation controller by the tilt. It moves
him along bone 1's z axis. Here the whole body turns about bone 1:

- `0` is upright;
- `0x400` is level, head forward;
- `0x800` is head down.

He moves along that axis.

## 5. In the engine

- `PlayerMoves.swims` holds the tuning and the seven clips.
- `swim::Swim` is the state; `Swim::tick` runs one tick and says whether he
  swims on, falls or stands.
  - Velocities are kept in 1/4096 units, so the half frames of the 60 Hz
    tick add up.
- `FrameState::tick_swim`:
  - takes him in;
  - places his root below his tilted bone 1;
  - turns the model;
  - hands him to the fall or the idle state.
- Tests:
  - `the_water_damps_his_fall_then_he_floats`;
  - `a_kick_takes_him_along_his_body`;
  - `forward_tilts_him_head_down_and_right_turns_him`;
  - `rising_near_the_surface_he_treads_and_over_a_shallow_floor_he_stands`;
  - `with_the_ability_he_swims_up_to_the_surface`.
- Headless:
  - `lost:aluka13`: walking into the pool, he sinks, kicks up, treads and
    swims along the surface.
  - `e3:aluka3`: he starts under water and swims along his tilt.

## Limits

- Not reproduced yet:
  - the dives from the surface (clip 64 and the coil, shot and dive
    states);
  - the surface kick's own speed (54);
  - throwing, glyphs and soul eating in water.
- Not shown: the underwater camera, the bubbles, the splashes and the
  bobbing.
- Under water a face across bone 1's step stops him. The original's body
  collision is not reproduced.
- The kick's alarm is counted from the clip's start, after its blend.
- The swim state does not end when the realm changes in the original (it
  cannot shift there); here leaving material drops him into the fall
  state.
