# cutscene-script-camera - the mode-5 camera of an armed event script

`--cutscene` reads the camera that a unit's armed event script sets up in
camera mode 5 (`docs/notes/event-binding.md`). Headless mode prints one
`script-camera` line; the windowed camera uses the same splines.

## The mode-5 rule
- `focus1` is the eye spline and `focus2` the look-at spline.
- **Every `camera mode 5` event starts a new shot** at its scheduled tick from
  the current `focus1`/`focus2` pair: the camera cuts to it and its spline
  clocks restart at 0. `MOVIE1` has one shot; the `under1` intro cuts between
  many focus pairs (about 17 shots over its ~100 s) and freezes at `restore`.
- Within a shot the frame clock starts at that shot's mode-5 tick; frames
  advance at two engine ticks per authored frame (`(tick - shot_start) / 2`).
  Key advance clamps at the last key.
- Before the first `mode 5` tick the script camera is not active: the window
  keeps its normal camera (the player camera), and headless prints no
  `script-camera` line. The original's pre-cutscene view is the gameplay camera.
- `eye = focus1.position_at(frame)`. The look-at point uses the original's
  mode-5 look-focus filter: the first active tick snaps to `focus2`'s first
  sample, then each 60 Hz tick moves 1/8 of the remaining distance toward the
  sample (`(T-L)>>2` scaled by `f60 = 0x800`). A static look spline (`MOVIE1`)
  equals its key exactly; a moving one lags about 7 ticks in the original.
- `restore` or a later camera mode other than 5 freezes the camera at that tick
  and the script camera is no longer active: the window hands the view back to
  the player camera (the script camera runs on the real tick, not clamped at
  the dialogue end). `under1` restores at tick 6007 on the voice-aware schedule
  and frees the player camera there; the sim player keeps the last placed
  marker, so the closing gameplay is camera-relative.
- Positions stay in raw level coordinates.
- Camera roll (`0x68`/`0x69`) is applied to the view up vector in degrees:
  `0x68` snaps directly; `0x69` slews from the current angle to its value over
  the inline duration in ticks (the original `_CAMERA_Adjust_roll` slew, 1
  tick per 60 Hz frame). `under1` sets 20 at 450 then slews to 0 over 100
  ticks, slews 0->90 over 143 ticks at 1772, snaps 0 at 2044, 335 at 2214, 7 at
  2274 and 0 at 4774.
- The yaw (`0x09`) and the tilt (`0x46`), both negated mod 360, are read by the follow
  camera, not by the mode-5 eye/look splines (the original's mode-5 math does
  not read it). The windowed player camera after the restore applies the
  recorded tilt (`under1` sets 75 at the restore tick 5954).

## Descriptor resolution
A focus is a type-1 object descriptor: entry `+8` gives the instance id, which
matches the placed record's `+0x14` dword (`level::authored_instance_id`), not
`ObjectRecord::instance_id`. The matching slot must be a `world.campaths`
placement whose `+0x38` block reads through `Campath` (position channel only).
Any failure falls back, as does a unit with no armed mode-5 action.

## Precedence
A scene's measured shot list stays first (`train2`/`UND`,
`docs/notes/cutscene-shots.md`), then an armed script camera, then the campath
chain. In the shipped archive `train2` and `under1` both carry armed mode-5
signals absent from the loose-area census table; `train2` keeps its shots,
`under1` takes its script camera.

## MOVIE1 check
`cargo run -- --play --headless --bigfile <BIGFILE.DAT> --unit movie1 --cutscene ORC --ticks <N>`:

```text
tick 181  eye=5933,2201,5457 target=-99,355,-17
tick 200  eye=5929,2198,5450 target=-99,355,-17
tick 600  eye=4628,1392,3381 target=-99,355,-17
tick 2000 eye=230,-678,325  target=-99,355,-17
```

Mode 5 starts at tick 180 and `restore` is at tick 1806; tick 181 is frame 0
(the eye spline's first key) and tick 2000 holds the frozen restore value.
The game-start intro (`--unit under1 --cutscene EGL`) exercises the shot
list:
```text
tick 60   focus1=1  focus2=2  eye=-20,-435,403   target=-52,-10,287
tick 500  focus1=7  focus2=8  eye=313,-328,164   target=57,26,295
tick 1500 focus1=19 focus2=20 eye=3215,1372,169  target=79,409,842
tick 3000 focus1=34 focus2=35 eye=-581,1261,355  target=-86,33,163
tick 6000 focus1=48 focus2=49 eye=4860,1931,39   target=-1697,989,1509
```
At tick 6010 there is no `script-camera` line: the restore handed the view
back to the gameplay camera.
Windowed playtest: add `--textures <TEXTURES.BIG>`, drop `--headless --ticks`.

## Limits
- Only mode 5 is implemented; smooth (`0x43`, 0 in the cutscene scripts) is
  ignored. The look-focus filter period adaptation and `cam+0x408` multiplier
  are not modelled; the period clamp never binds on the 1/8 per-tick motion,
  so the simple 1/8 filter matches the moving look.
- The script camera is active only from its `mode 5` tick; voices and animate
  cues use the same script clock (`cutscene-script-voice.md`,
  `cutscene-script-animation.md`).
