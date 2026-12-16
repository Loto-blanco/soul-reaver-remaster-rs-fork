# cutscene-script-camera - the mode-5 camera of an armed event script

`--cutscene` reads the camera that a unit's armed event script sets up in
camera mode 5 (`docs/notes/event-binding.md`). Headless mode prints one
`script-camera` line; the windowed camera uses the same splines.

## The mode-5 rule
- `focus1` is the eye spline and `focus2` the look-at spline.
- The frame clock starts at the `camera mode 5` action tick (scheduled on the
  shared script clock, so voice waits are included); frames advance at two
  engine ticks per authored frame (`(tick - start) / 2`). Key advance clamps at
  the last key.
- Before the `mode 5` tick the script camera is not active: the window keeps
  its normal camera (the player camera), and headless prints no `script-camera`
  line. The original's pre-cutscene view is the gameplay camera.
- `eye = focus1.position_at(frame)`. The look-at point uses the original's
  mode-5 look-focus filter: the first active tick snaps to `focus2`'s first
  sample, then each 60 Hz tick moves 1/8 of the remaining distance toward the
  sample (`(T-L)>>2` scaled by `f60 = 0x800`). A static look spline (`MOVIE1`)
  equals its key exactly; a moving one lags about 7 ticks in the original.
- `restore` or a later camera mode other than 5 freezes the camera at that tick.
- Positions stay in raw level coordinates.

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
The game-start intro, `--unit under1 --cutscene EGL --ticks 60`, gives
`script-camera mode=5 start=0 focus1=1 focus2=2 tick=60 eye=-20,-435,403
target=-52,-10,287` (mode 5 at tick 0 from under1's primary `-1` signal).
Windowed playtest: add `--textures <TEXTURES.BIG>`, drop `--headless --ticks`.

## Limits
- Only mode 5 is implemented; smooth, roll and tilt are ignored (`smooth` is 0
  in the cutscene scripts). The period adaptation of the look-focus filter and
  the `cam+0x408` factor multiplier are not modelled.
- The script camera is active only from its `mode 5` tick; voices and animate
  cues use the same script clock (`cutscene-script-voice.md`,
  `cutscene-script-animation.md`).
