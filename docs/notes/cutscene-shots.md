# cutscene-shots - shot-list camera and actor animation for a cutscene

`--cutscene <TOKEN>` now has two pieces it did not have before: a camera that
cuts between shots (still or moving) and placed actors that animate with their
own `.SRA` clips.

## The camera is a list of shots

A shot is a window of the cutscene clock with two eyes and one look direction:

| field | meaning |
|---|---|
| `start_ms`, `end_ms` | window on the dialogue clock (60 Hz ticks via `cutscene::elapsed_ms`) |
| `from`, `to` | the eye at the start and at the end; `from == to` is a still shot |
| `look` | the forward direction, constant across the shot |
| `easing` | `Linear` or `Smoothstep` (`3t^2 - 2t^3`) |

The active shot is the last one that has started, so a cut lands on its first
tick and a gap holds the previous shot's end position. The target is always
`eye + look`, also for a still shot. Times are milliseconds of the scene clock,
which is the dialogue clock.

The list is keyed by `(unit, token)` in `engine::shot::ShotCamera::for_scene`.
A scene with no measured list keeps the campath chain it had before.

### `train2` / `UND` - Raziel's "I have no desire for blood" scene

Six shots measured from the original, 0 to 61.3 s (the end of the scene's
dialogue):

| # | window (ms) | kind | eye from -> to | look | easing |
|---|---|---|---|---|---|
| 1 | 0 - 2535 | move | 2457,1153,-117 -> 1663,736,-117 | -0.985,-0.083,0.153 | linear |
| 2 | 2535 - 10799 | still | -672,-72,-449 | 0.453,0.794,0.407 | - |
| 3 | 10799 - 17466 | move | -4020,-1748,-236 -> -3329,-2429,-193 | 0.858,0.505,0.092 | smoothstep |
| 4 | 17466 - 22309 | move | 70,480,-69 -> -80,408,-122 | -0.9,-0.431,-0.069 | smoothstep |
| 5 | 22309 - 33371 | move | -2089,1287,203 -> -827,674,203 | -0.135,-0.991,0.003 | smoothstep |
| 6 | 33371 - 61303 | still | 791,614,310 | -0.919,-0.145,-0.367 | - |

The values are in `train2`'s own world frame, Z-up as stored, with no axis
conversion. `train2`'s floor is at z around -1220 (not 0 as in `under1`), so
every eye above clears it by 600 to 1700 units. The two eyes of shot 3 sit over
a gap in the floor mesh (no walkable triangle under them), at the same height
band as the rest.

Facts about the measurement:

- The look direction is constant through a shot: no shot rotates.
- Shot 1 is linear (progress at 25/50/75 % = 0.23/0.48/0.74). Shot 3 is
  smoothstep to three decimals (0.158/0.501/0.84). Shots 4 and 5 are eased but
  do not match a pure formula (0.112/0.369/0.695 and 0.159/0.462/0.727); the
  endpoints, look direction and timing are measured, the ease is approximated
  with smoothstep.
- Shot 5's eye is not a straight line (the path bows up to ~91 units off the
  chord between its endpoints). The shot list does not model the bow.
- None of the six shots lies on a `campath` of any unit (the tools matched the
  eyes against every unit's tracks: best median 382 units, `under1` 748).

History of one wrong turn, kept so it is not repeated: the capture first went
into `under1` — the scene's token is `UND` and `under1` places `undhost` — and
was then read as the `under1` room, where its eyes landed below the floor
(z -117 and lower against a floor at 0). Negating z made them "fit" `under1`,
but that was the wrong room: the scene plays in `train2`, whose floor is at
-1220, and the captured values fit it as they are.

## The actors animate with their own clips

A placed object that has its own `.SRA` in the actor directory is now loaded as
an animated actor, even when its class is not an actor class. `undhost` in
`under1` is the case that matters: it is a plain placed object with
`UNDHOST.SRA` (19 clips), and it was skipped before because only
`Raziel`/`Monster` or an attached actor block counted as an actor.

An actor with no measured label store entry plays clip 0 as its idle instead of
standing in rest. When a label entry exists (for example `KAIN.SRA` idle=5) the
label wins. Monster animation tables still take precedence over the fallback.

Headless witness (`--play --headless --bigfile <BIGFILE.DAT> --unit under1
--cutscene UND --ticks 60 --sra-dir <1/OBJECT>`):

```text
actors resolved=3 unresolved=0 labelled=3 rest=0
actor name=raziel sra=RAZIEL.SRA clips=230 labels=idle=55,walk=2,jump_up=35,fall=36,land=37
actor name=undhost sra=UNDHOST.SRA clips=19 labels=idle=0,walk=-,jump_up=-,fall=-,land=-
actor name=hint sra=HINT.SRA clips=1 labels=idle=0,walk=-,jump_up=-,fall=-,land=-
```

The production digest is unchanged (`ede39c540a10ee39`, 60 ticks): animation is
presentation only.

## What is still ours

- The shot list is read from a constant measured from the original, not from a
  level record: the level data holds no camera keys for these shots.
- The look direction, the ease approximation and the missing bow on shot 5.
- Only `train2` / `UND` has a measured shot list; every other scene still runs
  the campath chain.
- The actors idle-animate; per-line gestures and facial animation are not read.
