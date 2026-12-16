# event-runtime - live monitors and armed-signal cutscene trigger

`src/engine/event_runtime.rs` runs the event scripts of the player's unit and of
the units around him, once per tick, inside the simulation: with a window and
`--headless` alike. It covers the gameplay trigger subset without a full VM.

## Model
- Every positive-control signal (`control > 0`) is a per-tick monitor. For
  each slot in order: a null condition passes; otherwise the condition record
  is decoded and evaluated as ANDed comparisons (`apply` of a false compare
  fails the slot). When the condition passes, the slot's action record runs.
- Supported condition/action values: numeric literals, `Event.attr 3 idx`
  (target signal's saved `i16` variable, written on assignment), `Game.attr
  0x1B` (P1 controller command word derived from the held buttons; the
  original `0x90` mask is applied), `Instance.attr 5` position for the player
  and placed type-1 descriptors (`==`/`!=` on vectors and numbers, `<`, `&`).
  Unsupported attributes or comparisons fail closed (condition false).
- Action `Event.attr 0x1A` on a type-3 Event descriptor arms the target signal
  (`current_stream 0 -> 1`). Targets resolve by the descriptor's control word
  against the unit's signals; held probe vars are read/written at signal
  `+6 .. +0xF`. Monitor   supports timer suspension: a monitor action applying `Game.attr 0x31 <n>`
  pauses that slot for `2 * n` polls and then resumes the remaining bytecode
  (a second timer pauses again).
- Newly armed signals are returned by `poll`; `PlayApp` queues them and starts
  the cutscene of the first one whose per-signal loaders produce a mode-5
  camera. On restore the signal is finished (`current_stream = 0`).

## The engine's own signals

Scripts name room signal blocks by number. Four negative numbers are sent by the
engine, and the level header points at the block of each:

| Signal | Header | When | Units that have it |
|---|---|---|---|
| `-2` | `0xB4` | the world settles in the material realm | 25 |
| `-3` | `0xB8` | the world settles in the spectral realm | 23 |
| `-4` | `0xBC` | the unit was loaded | 286 |
| `-5` | `0xC0` | Raziel entered the unit | 312 |

A signal is true for one evaluation, and so is the one of a trigger face. `-4` is
how a level puts things back as he left them: "a saved variable is 1 and the unit
was just loaded: the door is open".

## Places

`==` between two places is not exact. The left one says how near is enough:

| Attribute | Numbers after it | Same place |
|---|---|---|
| none | | within 160 on each axis |
| `0x17` | radius | in a ball |
| `0x18` | radius, height | in a cylinder |
| `0x19` | x, y, z | in a box, sizes to each side |

Attributes `6`, `7` and `8` of a place are its x, y and z. In the scripts of the
game these are the zones that start nearly everything.

Doors and switches answer scripts and obey them (`physical-objects.md`), and so do
the groups of faces of a level (`terrain-groups.md`) and the objects that move
along a path (`object-paths.md`).

A button word equals a number when it holds all the bits of it. `0x14` and `0x15`
of the player tell whether the world is settled in the spectral or the material
realm. A clause may be a bare attribute, true when it is not 0. Each signal numbers
its objects on its own, so a value belongs to the object's authored id.

## Census

`tools/py/event_attributes.py` counts what all the scripts read and do: 4110
records. With a unit it prints that unit's scripts as text.

In 326 levels walked at random for 20 seconds (`roam_levels.py`), the scripts of
185 acted.

## Per-signal loaders
`script_camera::load_for_signal`, `script_voice::load_for_signal`,
`script_anim::load_for_signal` and `cutscene_auto::for_signal` build the same
cutscene pieces from one explicit signal index instead of the primary
`armed_action` choice, so a monitor-armed `control < 0` signal plays exactly
like the primary scene.

## Limits
- This is the monitor/arm subset, not the full event VM: `block` ends the record and `dupeq` (`0x11`/`0x12`) increments/decrements the top attribute target, but branch steps,
  numeric stack math, attribute kind transforms (`Game 0x42` ? Camera, `Instance 0x0C/0x1D/0x7E` ? Spline/Animate/Sound), a camera state record (`mode/smooth/tilt/roll/distance`, saved-mode stack on mode assign and `0x48` restore) and per-unit numeric Game/Instance/Spline/Signal attribute maps; no-value Instance `apply` actions (`0x4E` enter, `0x4F` leave, other flags) write instance state (Signal attrs such as 0x32 round-trip once written; `Signal 0x32` falls back to the room signal-block flag parsed from `room+0x50` trigger-face offsets (`block[+6]&1`) when not written by script; crossing a trigger face with the player step sets its block flag to 1) (`Spline` keys/flags round-trip through `0x0F/0x28/0x0D/0x0E/0x10/0x2A`, fail closed until written; a spline marked playing advances its key by one per poll; the runtime camera mode drives the window player camera and the effective Player control mode/input for follow modes 2/4/12/13/16, and its tilt feeds the player view) (`assign`/read, e.g. flags `0x4A`/`0xA8` and instance attrs `0x24`/`0x25`/`0x39`/`0x3B` once written by script; never-written instance attrs fail closed) are supported, but player/scene actions and monitor
  conditions on unsupported instance/group attributes are not executed yet.
  Those monitors fail closed and do not arm.
- Runtime-armed signals without a mode-5 camera (gameplay hints/popups)
  play their voice timeline and host animation through `media_for_signal`
  over the gameplay camera (`SceneCamera::None`); a signal with neither voice
  nor cue is finished immediately.
