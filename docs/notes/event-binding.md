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

## How an armed signal starts

An armed signal (`control < 0`) is not started at unit load in the original:
its `current stream` byte stays 0 (idle) until it becomes 1. Event descriptor
type 3 is an **Event** reference `{ type i16; control value i16 at +2; area id
u32 at +4; signal pointer at +8 }`; at load the pointer is resolved by area id
and the target signal's first `i16` (`control`). On that Event object:

- attribute `0x1A` (executed by the `attr` opcode) arms the target:
  `if signal.current_stream == 0 { current_stream = 1 }`; a following `=` or
  `apply` does nothing;
- attribute `3` with one inline index gives a pointer to the target's five
  saved `i16` variables at signal `+6 .. +0xF`.

Attribute `0x1B` on the game object reads the P1 controller command word (its
bits come from the pad mapping: Triangle `0x10`, Cross `0x80`, Square `0x20`,
Circle `0x40`, Start `0x4000`, ...), and the read strips `0x10|0x80`:
`if (word & 0x90) == 0x90 { word &= ~0x90 }`, so the result can never equal
`0x90` (144). `MOVIE1` `sig1` (`control +1`, id 2) monitors
`game attr 0x1B == 144` AND `Event(control 1).var[0] == 0` and would arm
`sig0` (descriptor type 3, control value -1) with Event attr `0x1A`, then set
`sig1.var[0] = 1`. Because the first clause is always false, this monitor
never arms `sig0` in the original. The original's armer of `sig0` is UNKNOWN.

The remaster (`sr1.dll`) keeps the same Event attr `0x1A` store (`cur 0 -> 1`
when 0, with extra remaster hooks and a guard that requires a word different
from `0xB`) and adds an explicit rule: its movie loader, after loading a
movie unit, sets `current stream = 1` for every signal whose `control` is
exactly `-1`. So in the remaster the `control == -1` signal of `MOVIE1`..`MOVIE6`
starts on load (e.g. `MOVIE1` sig0, `MOVIE2` sig2, `MOVIE3` sig1); the `-2`
and `-3` signals are armed only by a monitor or another trigger.

In the levels themselves a script starts each scene (`live-scenes.md`). With
`--cutscene` the port picks the primary signal first: the first `control == -1` signal with
an action record, for every unit (remaster movie loader rule; `under1`'s `-1`
signal is the game-start intro, `MOVIE*`'s is the cutscene). Without one it
picks the target a monitor arms (`Event attr 0x1A`), falling back to the
first armed signal (`src/event_arm.rs`). An armed signal's non-null action
records run in slot order (one slot per tick), so the port reads all of them as
one action stream. `--cutscene <TOKEN>` starts that signal explicitly; the
monitor script itself is not run.

`under1` (the game start in the Underworld) has 18 signals: 16 armed ones with
`control` -16..-1 (tutorial hint scenes; each requests one voice such as
`ELDHNT10`, `ELDTMB22`, `ELDCAT21`, `ELDRZC20`, `ELDSKN22`), one primary
`control == -1` signal (id 52, 1722 words) and a 16-slot monitor (id 22,
`control 2`) that arms the stages. The `-1` signal is the opening narration:
camera mode 5 on three campath focus pairs, the player PuppetShow with the
`undhost` host, and eight `EGL` lines in order: `ELDEGL01`, `RAZEGL01`,
`ELDEGL02`, `RAZEGL02`, `ELDEGL03`, `RAZEGL07`, `ELDEGL04`, `ELDEGL05`
("I know you, Raziel. You are worthy." ... "You are reborn."). The intro token
is therefore `EGL` (`--unit under1 --cutscene EGL`). `UND` is not the intro:
those voices belong to other scenes (e.g. `train2`'s `-1` signal requests
`ELDUND02`, `RAZUND03`, `ELDUND03`).

## Scene tokens are voice-asset abbreviations

Scene tokens (`ORC`, `PIL`, `UND`, `TMB`, `MOR`, ...) are not unit names: no
`ORC`/`PIL`/`UND` string exists in any area PCM. They are parts of the voice
asset names (`RAZ`/`ELD`/`KAN`/`MCL` + scene + line number). A token therefore
maps to the set of armed signals whose scripts request those voice ids; `ORC`
spans `MOVIE1` sig0 and `MOVIE2`/`MOVIE3`/`MOVIE4`/`MOVIE5`/`MOVIE6` armed
signals. `train2`'s primary signal requests `ELDUND02`, `RAZUND03`,
`ELDUND03`; the `under1` opening narration uses the `EGL` token instead. The
script itself decides the whole shot order through timers and voice waits; how
an armed signal gets started is in "How an armed signal starts" below.

## Voice id -> OGG

`game attr 0x76` takes a numeric voice id and plays it. A voice statement only
blocks the script stream until playback starts (about one tick): timers and
following actions keep running while the voice plays, and a later voice
statement waits until the previous line ends (`IsPlaying()==0`) before it
starts. The remaster ships a 479-entry voice name table inside its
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
(play, mode 2), `0x6B` (commit, mode 0) and `0x0E` (stop).

The animation host is a placed instance of the same unit, not a campath:
`MOVIE1` uses the placed `undhost` (descriptor 3). There the five MOVIE1
animate actions play host animation indices 2, 3, 0, 1 and 12 from frame 12
(start 0) of the host's own animation data. Other units use their own hosts
(`tmbhost`, `pilhost`, `pilhostk`, `prthstr`, `Kain`). This is the G2
animation path (host `.SRA` files such as `UNDHOST.SRA`), not the campath
spline path.

**Who is animated (close-out correction).** The host instance is only the
animation **source**: the original plays its keylist on the **player's
(Raziel's) skeleton**. `P attr 0x1E` (with `0x65` = host) posts `0x40003` to
the player's PuppetShow state, which calls
`G2EmulationInstanceToInstanceSwitchAnimationCharacter(player, host, animIdx,
start, end, mode)`. So the MOVIE1 cues animate Raziel with `UNDHOST.SRA`
clips. The port does the same: the host `.SRA` is loaded on the player's
skeleton slot count (66), the player actor is swapped to that source for the
cues and restored afterwards (`docs/notes/cutscene-script-animation.md`).

The rest of the player's cutscene setup, from the same script:

- `P 0x4C = desc0.pos` / `P 0x4D = desc0.rot`: the marker's (36, 42, -6) and
  rotation `(0, 0, 1026)` are written to the player; the port applies that
  position and facing to Raziel's pose for the PuppetShow window (render-only,
  the simulation digest is unchanged).
- `P 0x4E` / `P 0x4F` (APPLY): enter/leave PuppetShow (`0x4000E true/false`);
  while in it the player's sections loop player clip 0 with a 3-frame blend
  (`0x40014`, `P 0x20 = 3`), then return to the normal idle (clip 55). The port
  forces RAZIEL clip 0 loop with that blend and restores the player's own
  animation at `P 0x4F`.
- `P 0x67 = 0/1` sets/clears instance flag `0x400000`; `P 0x5B = 0` writes
  instance `+0x62`; `P 0x54 = 1` cleans flags; `game 0x4A [0xB, 1..15]` sets
  the game's cutscene state word (`0xB` in one word, value and magnitude in
  two others, clearing the `0x2000000` flag while active).

G2 playback facts confirmed by the follow-up pass:

- The section clock advances 100 units per authored 1/30 s frame = 3000
  units/s; frame index = `floor(time / divisor)`; clip fps = `3000 / divisor`.
  `UNDHOST.SRA` clips used by MOVIE1: clip 0 = 101 frames / divisor 150
  (20 fps), clip 1 = 49/150, clip 2 = 151/150 (7.55 s), clip 3 = 61/300
  (10 fps, 6.10 s), clip 12 = 49/150.
- Mode 1 (`0x29`) plays once and clamps on the last frame; mode 2 (`0x2A`)
  loops the clip; mode 0 (`0x6B` commit) holds at the start and does not play.
- In packed playback the clip's own frame count sets the end; the script's
  start/end frame arguments are stored in the section record but the packed
  path does not clamp to them (exact keyed-path scaling UNKNOWN). The engine's
  clip playback (3000 units/s, Once clamps, Loop wraps) matches this.

## MOVIE1 signal 0 action order (dry run, `--event-run`)

`run: records=1 actions=57 ticks=1824 failed=0`: timers advance 2 ticks per
authored frame unit: `timer 90`, camera snap/focus1/focus2/mode 5, `timer 100`,
animate host `desc3` / index 2 / end frame 12 / start 0 / play, `voice 284`,
`timer 100`, animate index 3, `voice 290`, animate index 0, index 1, index 12
(mode 2), the closing restore/mode 13/tilt sequence. That is the sequence the
engine slice has to execute with the camera and voice pieces above.

## Confirmed by the follow-up reverse-engineering pass

- **Type-1 descriptors at load.** The level init walks the signal descriptor
  tables: a type-1 descriptor's `+0x10` dword is replaced by the placed-record
  pointer found by area id (`+4`) and instance id (`+8`) against the placed
  array's `+0x14` dword (sound-object fallback if no placed record matches);
  `+0xC` is filled with the runtime instance pointer. The Rust resolution
  (instance id -> placed record authored id -> slot) matches the original.
- **Per-tick delta.** The original computes the delta from measured elapsed
  milliseconds as `(elapsed_ms << 12) / 33` (about `0x80D` at 60 Hz, elapsed
  clamped at 66 ms): one authored frame (`0x1000`) is 33 ms, not 1/30 s. Event
  timers use the same delta; timer `n` is `n` authored frames of 33 ms each.
  This confirms `0x800` per 60 Hz tick and the two-ticks-per-unit model.
- **Cutscene units arrive through the level/stream mechanism** (the room
  signal-command block's stream-level action with the target unit name), not
  through a script opcode; the script target `0x11` "signal" is that room
  signal-command block, not an EVENT signal.

## Final close-out facts

- **Voice/timer clock.** The engine delta is `(elapsed_ms << 12) / 33`; a timer
  `n` expires after exactly `2n` 60 Hz ticks. A voice statement blocks only
  until playback starts (about one tick); timers run concurrently during a
  voice, and a later voice waits for the previous line to end.
- **Mode-5 look-focus.** The camera look-focus is filtered: the first active
  tick snaps to `focus2` key 0, then each tick moves 1/8 of the remaining
  distance at 60 Hz. `MOVIE1`'s `focus2` is static, so the target equals its
  key exactly; a moving look spline lags about 7 ticks in the original.
- **Subtitles.** The original install ships no text/subtitle files; the
  remaster `TEXT/<LANG>/*.TXT` cue timelines (`[M:SS:mmm]`) are a remaster
  artifact, used for display only.
- **Secondary armed signals.** Across all signal units, monitors only ever arm
  `control == -1` signals (plus the `MRLOCK6` chain `-1 -> -3 -> -2`).
  `MOVIE2` sig1 (`-2`, TMB) and `MOVIE3` sig0 (`-2`, CLASH/PIL) have no armer
  at all (dead/alternate). Per-area monitors (`ALUKA13`, `CATHY44`, `CITY4`,
  `FORGE6`, `HUBA12`, `MRLOCK6`, `UNDRCT3`) are live but carry gameplay
  conditions (`Player.pos == desc0.pos`, `game attr 0x1B == 32`, saved var 0,
  signal attr `0x32`) the port does not evaluate; `--cutscene` starts the
  chosen signal explicitly.
- **Remaster arming guard.** The remaster's Event attr `0x1A` store is skipped
  while its global GAMELOOP state word is `0xB`; otherwise it is the same
  `cur 0 -> 1`.
- **G2 start/end.** `end` is the crossfade duration (`end * 100` units), not a
  playback limit; `start` is a start time in frame units (0 in every cutscene
  script). Mode 1 once clamps the last frame, mode 2 loops the whole clip.

## Unknown

- The original's armer of movie `-1` signals (the remaster movie-loader rule
  covers the remaster data the port reads); no armer exists for `MOVIE2` sig1
  and `MOVIE3` sig0.
- The gameplay label of the remaster GAMELOOP state `0xB` and the meaning of
  the `cam+0x408` camera flag multiplier (factor 5).
- The gameplay meaning of the game flags words behind attr `0x4A`/`0x86`.
- Remaster parity of the descriptor type-3 load fix-up, the event processor
  armed branch and the G2 functions was not checked; the original stays the
  specification for those.
