# cutscene-script-animation - host animation cues from an armed event script

`--cutscene` also reads the unit's armed event script for animate actions
(`docs/notes/event-binding.md`) and schedules them on the placed host actor.

## Timeline rules
- Walk the VM actions in order on a 60 Hz tick clock from 0. `game 0x31`
  adds `2 * n` (`n >= 0`); `game 0x76` resolves the voice id through the
  runtime voice table (`sr1.dll`) to `<root>/TRACKS/<lang>/<NAME>.OGG`
  (case-insensitive) and blocks `ceil(ogg_duration_ms * 60 / 1000)` ticks;
  other non-animate actions do nothing.
- Animate actions (`Kind::Animate`): `0x65` sets the host descriptor
  (`ObjId::Desc`), `0x1E` the clip index, `0x66` the end frame; each play
  attribute (`0x29`, `0x2A`, `0x6B`) emits a cue at the current clock when a
  clip is known. `0x29`/`0x6B` -> once, `0x2A` -> loop (INFERRED); `0x0E`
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
- `tick=954 clip=3 mode=once end_frame=12` (voice 284 blocks 574 ticks)
- `tick=1154 clip=0 mode=once end_frame=12` (timer 100)
- `tick=1354 clip=1 mode=once end_frame=12` (timer 100)
- `tick=1876 clip=12 mode=loop end_frame=3` (voice 290 and the last timer)

## Applying cues
- Headless prints `script-anim host=<host> tick=<tick> clip=<clip> mode=<once|loop> end_frame=<end_frame>`
  per cue before the tracker lines; the digest is unchanged (presentation only).
- Windowed (`about_to_wait`, after `cutscene.update`): a due cue
  (`tick <= current tick`) builds a `StateClip` (`interp_frames: 0`,
  `leave_frames: 0`, `serial: cue index + 1`, `torso: false`) and calls
  `ActorAnimations::force_clip_by_name(host, tick, clip)`. A miss leaves it
  pending (retried next tick); an applied cue advances the cursor.

## Limits
- Start/end frame are not clamped or applied; the clip plays from frame 0.
- Only the placed host actor animates; camera/voices are unchanged; the G2
  section stepper is not implemented.
