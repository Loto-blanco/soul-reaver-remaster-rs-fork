# cutscene-script-voice - the dialogue timeline of an armed event script

`--cutscene` builds its voice timeline from the unit's armed event script voices (`docs/notes/event-binding.md`).

## Rules
- Iterate the VM actions in order, clock starting at 0 engine ticks.
- `game 0x31` timer: `clock_ticks += 2 * n` (one authored frame is two ticks).
- `game 0x76` voice id: the line starts at `clock_ticks * 1000 / 60` ms. The id
  resolves through the runtime voice table (`sr1.dll`) to a name such as `Razorc34`;
  the file is the case-insensitive `<NAME>.OGG` match under `TRACKS/<lang>`, its
  duration is the Ogg duration, and it blocks the stream for `ceil(duration_ms * 60 / 1000)` ticks.
- Other actions do not advance the clock. Timers leave gaps; total is `max(start_ms + duration_ms)`.
- Speaker and line come from `parse_voice_name` on the stem when it matches
  `FFFTTTNN`, else the speaker is empty and the line is its 1-based position.
  Subtitles and cues come from `TEXT/<lang>/<stem>.TXT` as in the token timeline.

## Precedence and failures
The script timeline replaces the token-named order when the first armed signal
with an action record yields at least one voice action and at least one resolved
voice's scene token matches the requested token case-insensitively; else it
returns `Ok(None)` (`under1 --cutscene UND` `ELDHNT10`/`HNT` falls back;
`train2 --cutscene UND` `ELDUND20`/`UND` uses it). No armed script, parse/decode/VM
failure or script without voices also returns `Ok(None)` to `Cutscene::load`. A
missing voice table, out-of-range id, missing/unreadable/not-Ogg file or
unreadable directory is a typed error (`script timeline: ...` for the table).

## Verification
MOVIE1 requests ids 284 (`RAZORC34`) and 290 (`ELDORC31`) with timers 90 and 100
before the first voice: 2 lines, total 29265 ms, starts at ticks 380 (6333 ms)
and 1354 (22566 ms). Headless `--unit movie1 --cutscene ORC --ticks N` prints
`lines=2 total=29265` and its digest matches the run without `--cutscene`.
Windowed playtest: `--play --bigfile <BIGFILE.DAT> --textures <TEXTURES.BIG> --unit movie1 --cutscene ORC`.

## Limits
- Camera and animate wiring are unchanged; only the voice timeline is scripted.
- Cue timing inside a line still comes from the shipped `.TXT` file.
- Duration ticks round up, so a line ends within one tick after its real end.
- `token` in diagnostics is the requested token, not derived from the script.
