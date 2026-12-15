# `event-binding` - how a cutscene is selected, staged and voiced

Format and data facts only: no code addresses, no decompiled text, no game bytes.
Follow-up to `docs/notes/event-script.md`, `docs/notes/event-decode.md`,
`docs/notes/event-vm.md` and `docs/notes/cinematics-1to1.md`.

## Correction to the earlier cinematic search

The function treated as a "cinematic state machine" is the **warp-gate**
transition (fade + unit swap). Its name ring (`under3`, `warpgate`, ...) is the
warp destination list, not a scene list. In-game cutscenes are **armed event
signals** (signal `control < 0`) in area units, run by the EVENT VM. No script
in the corpus uses the movie attribute (`0x96`); `CHRONO*.RPL` is not the
in-game cutscene path.

## What an armed signal is

A signal with a negative control word is the armed path: its `current stream`
counter walks the slots one per tick if a script is running; positive-control
signals are per-tick condition/action monitors. The 17 armed signals of the
owned install are the cutscenes (all have one slot):

| unit | signal | ctrl | voices (id -> file stem) | scene token |
|---|---|---|---|---|
| `MOVIE1` | 0 | -1 | 284 `RAZORC34`, 290 `ELDORC31` | `ORC` |
| `MOVIE2` | 1 | -2 | 375 `RAZTMB02`, 344 `RAZTMB20`, 448 `RAZTMB03` | `TMB` |
| `MOVIE2` | 2 | -1 | 235 `RAZORC35` | `ORC` |
| `MOVIE3` | 0 | -2 | 92 `RCLASH08`, 351 `KANPIL09`, 178 `KANPIL10` | `CLASH` / `PIL` |
| `MOVIE3` | 1 | -1 | 262 `RAZORC36` | `ORC` |
| `MOVIE4` | 0 | -1 | 346 `RAZORC37` | `ORC` |
| `MOVIE5` | 0 | -1 | 299 `RAZORC38` | `ORC` |
| `MOVIE6` | 0 | -1 | 357 `RAZORC39` | `ORC` |
| `MRLOCK6` | 0 | -2 | 309 `RAZMOR01`, 322 `MCLMOR01`, 415 `RAZMOR02`, 266 `MCLMOR02`, 280 `RAZMOR03` | `MOR` |
| `ALUKA13`, `CATHY44`, `CITY4`, `FORGE6`, `HUBA12` | 0 | -1 | none | - |
| `MRLOCK6` | 1, 2 | -3, -1 | none | - |
| `UNDRCT3` | 2 | -1 | none | - |

`MOVIE1..6` are dedicated cutscene units (`AREA/MOVIE/BIN/MOVIEx.PCM`); the
per-area units carry a no-voice camera/animate scene of their own.

## Scene tokens are voice-asset abbreviations

Scene tokens (`ORC`, `PIL`, `UND`, `TMB`, `MOR`, ...) are not unit names: no
`ORC`/`PIL`/`UND` string exists in any area PCM. They are parts of the voice
asset names (`RAZ`/`ELD`/`KAN`/`MCL` + scene + line number). A token therefore
maps to the set of armed signals whose scripts request those voice ids; `ORC`
spans `MOVIE1` sig0 and `MOVIE2`/`MOVIE3`/`MOVIE4`/`MOVIE5`/`MOVIE6` armed
signals. The `UND` voice assets are not requested by any shipped cutscene
script. The exact code that flips a signal to armed (`control < 0`, `current
stream = 1`) is still UNKNOWN; the script itself decides the whole shot order
through timers and voice waits.

## Voice id -> OGG

`game attr 0x76` takes a numeric voice id and plays it; while the line plays
the script stream is halted, and the stream resumes at the last checkpoint when
the line ends. The remaster ships a 479-entry voice name table inside its
executable; the 479 names equal the 479 non-intro `TRACKS/<LANG>/*.OGG` stems.
The rule is `voice id N -> names[N] -> TRACKS/<LANG>/<NAME>.OGG` (index equals
the id, checked against the original per-language voice table order and the
line sequence). The table has to be resolved at runtime from the install; no
offset is recorded here and no mapping is committed. `RAZORC34.OGG` etc. are
the files at those ids.

## How the cutscene camera works (mode 5)

`game 0x42` gives the camera object. The script sets, in order: `smooth` (0x43,
0 = snap), `focus1` (0x44), `focus2` (0x45), `mode` (0x10 = 5), then timers,
animation and voice actions, and at the end `restore` (0x48), `mode` 13,
`smooth`, `tilt` (0x09).

In mode 5:

- `focus1` is the **eye path**, `focus2` the **look-at path**.
- Each focus value is the instance's spline (the same campath-style block the
  repo already reads: position keys, 0x20-byte form, `0x1000` per authored
  frame). Only the position channel is evaluated.
- `eye` = focus1 position at the cutscene time; `target` = focus2 position.
  The view direction comes from `eye -> target`, roll from the roll attribute
  (`0x68`, 0 in the scripts). In mode 5 there is no distance/tilt boom; those
  belong to the follow modes.
- `smooth = 0` snaps; the key advance uses the per-tick delta (half an authored
  frame at 60 Hz, the same 2 ticks per frame already used by campath playback).
  The camera is not gated by script timers: the script paces shots by
  re-issuing camera attributes after each timer.
- `restore` pops a saved camera mode; mode 13 is the normal follow camera.

`MOVIE1` sig0 resolves its focus instances inside `MOVIE1.PCM`: focus1 is a
placed `campath` with 3 keys / 700 frames (the camera move), focus2 a placed
`campath` with 2 keys / 1 frame (a static look-at target). Both use the
repo's campath format unchanged.

## How the cutscene actors animate

`pushplayer; attr instance 0x1D` turns the player instance into its animate
object; `0x65 = instance` sets the animation host, followed by `0x1E` (anim
index), `0x66` (end frame), `0x0F/0x28` (start), `0x29` (play, mode 1), `0x2A`
(play, mode 2), `0x6B` (commit) and `0x0E` (stop).

The animation host is a placed instance of the same unit, not a campath:
`MOVIE1` uses the placed `undhost` (descriptor 3). There the five MOVIE1
animate actions play host animation indices 2, 3, 0, 1 and 12 from frame 12
(start 0) of the host's own animation data. Other units use their own hosts
(`tmbhost`, `pilhost`, `pilhostk`, `prthstr`, `Kain`). This is the G2
animation path (host `.SRA` files such as `UNDHOST.SRA`), not the campath
spline path; the `.SRA` section stepper and queue are still UNKNOWN.

## MOVIE1 signal 0 action order (dry run, `--event-run`)

`run: records=1 actions=57 ticks=1824 failed=0`: timers advance 2 ticks per
authored frame unit: `timer 90`, camera snap/focus1/focus2/mode 5, `timer 100`,
animate host `desc3` / index 2 / end frame 12 / start 0 / play, `voice 284`,
`timer 100`, animate index 3, `voice 290`, animate index 0, index 1, index 12
(mode 2), the closing restore/mode 13/tilt sequence. That is the sequence the
engine slice has to execute with the camera and voice pieces above.

## Unknown

- The trigger that arms a signal (`control < 0`, `current stream = 1`).
- Runtime resolution of type-1 descriptors (instance id lookup at load).
- G2 host `.SRA` layout and section stepping for the animate actions.
- The runtime voice name table lookup (algorithm accepted, code not written).
- Exact per-tick delta (half an authored frame is INFERRED from the 2-tick
  convention and the 4.12 time unit).
