# cutscene-script-animation - host animation cues from an armed event script

`--cutscene` also reads the unit's armed event script for animate actions
(`docs/notes/event-binding.md`) and schedules them on the placed host actor.

## Timeline rules
- Walk the VM actions on the shared 60 Hz script clock (`script_clock.rs`):
  `game 0x31` adds `2 * n`; `game 0x76` resolves the voice id through the
  runtime voice table (`sr1.dll`) to `<root>/TRACKS/<lang>/<NAME>.OGG`
  (case-insensitive), blocks one tick to confirm playback starts and only waits
  for a previous voice to end. Timers run concurrently with voice playback.
- Animate actions (`Kind::Animate`): `0x65` sets the host descriptor
  (`ObjId::Desc`), `0x1E` the clip index, `0x66` the end frame; each play
  attribute emits a cue at the current clock when a clip is known: `0x29`
  (mode 1) -> once, `0x2A` (mode 2) -> loop. `0x6B` (commit, mode 0) only
  holds the section at its start in the original and emits no cue; `0x0E`
  stop is ignored. The script sets host/clip/frame before the play.
- Host: descriptor table entry -> type-1 instance id at `+8` -> placed slot
  whose `level::authored_instance_id` matches -> record name (`undhost`).
- Token gate: like `script_voice`, the script's voice ids resolve to stems and
  `parse_voice_name` scene tokens; if the script has voices and none matches
  `token` (case-insensitive) -> `None`. A script with cues and no voices is
  accepted. Any parse, table, file or host failure -> `None`.

## MOVIE1 (signal 0, host descriptor 3 -> placed `undhost`)
Headless `--unit movie1 --cutscene ORC --ticks 4000` prints:
- `tick=380 clip=2 mode=once end_frame=12` (timers 90 + 100)
- `tick=581 clip=3 mode=once end_frame=12` (timer 100 after the one-tick voice)
- `tick=781 clip=0 mode=once end_frame=12`
- `tick=981 clip=1 mode=once end_frame=12`
- `tick=1102 clip=12 mode=loop end_frame=3`

## Applying cues
- Headless prints `script-anim host=<host> tick=<tick> clip=<clip> mode=<once|loop> end_frame=<end_frame>`
  per cue before the tracker lines; the digest is unchanged (presentation only).
- Windowed (`about_to_wait`, after `cutscene.update`): a due cue
  (`tick <= current tick`) builds a `StateClip` (`interp_frames = end_frame`,
  the crossfade duration, `leave_frames: 0`, `serial: cue index + 1`,
  `torso: false`) and calls `ActorAnimations::force_clip_by_name(host, tick,
  clip)`. A miss leaves it pending (retried next tick); an applied cue advances
  the cursor.

## Playback semantics (confirmed against the original's G2 path)
- Section time: 3000 units/s (100 per authored 1/30 s frame), so the 60 Hz
  `ActorAnimation` clock (50 units per tick) matches; frame =
  `floor(time / divisor)`; fps = `3000 / divisor`.
- Mode 1 (once) clamps on the last frame and holds; mode 2 (loop) wraps the
  whole clip; that matches `PlaybackLoop::Once`/`Loop` in the engine.
- The script `end` value (`0x66`) is a **crossfade duration**, not a playback
  limit: the original blends from the previous pose into the new clip over
  `end * 100` units (end 12 = 0.4 s, end 3 = 0.1 s), then plays the full clip.
  The windowed cue maps it to the engine's `interp_frames` (`end` frames of
  100 units each).
- The script `start` value (`0x28`) is the start time in frame units
  (`start * keylist[+1]`); every cutscene script sets start 0 and the port
  plays from frame 0.
- Packed playback uses the clip's own frame count for its end, so no end clamp
  is applied. `UNDHOST.SRA` clips: 0 = 101 frames / divisor 150; 1 = 49/150;
  2 = 151/150; 3 = 61/300; 12 = 49/150.

## Limits
- **Known deviation (close-out finding):** in the original these host clips
  play on the **player's (Raziel's) skeleton** through the PuppetShow state
  (`docs/notes/event-binding.md`); the port still forces them on the placed
  host actor (`undhost`). Raziel is also placed at the marker position in the
  original; the port does not move him.
- Only the placed host actor animates; camera/voices are unchanged; the
  section count/range machinery (`host+0x194`/`+0x1B8`) is not ported; a
  nonzero script `start` (none in the cutscene scripts) is not applied.
- Windowed diagnostics print `script-anim applied host=<h> tick=<t> clip=<c>`
  when a cue is forced (the first MOVIE1 cue is at tick 380, about 6.3 s in).
