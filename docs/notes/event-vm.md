# `event-run` - area event-script dry-run evaluator
Read-only slice 4 note: clean-room value/action model only, no addresses, no game bytes, no playback. Input is the decoded `Vec<Step>` of an armed signal's action record (`event_decode::decode` on the `bytes[base..]` unit slice).
## Value and action model
- `ObjId`: `Desc(n)`, `Player`, `Game`, `List(n)` or `None`; `ObjRef` pairs a decoder `Kind` with an `ObjId`.
- `Value`: `Number(i32)`, `Object(ObjRef)` or `AttrRef { target, attr, inline, kind }`. An `AttrRef` is a read or assignment target; `kind` is `event_decode::attr_result_kind`.
- `EventAction`: `tick`, target `ObjRef`, `attr`, `inline` delay words and an optional assigned `value`.
- `TICKS_PER_TIMER_UNIT = 2`.
## Evaluation rules
- `pushobj/pushgame/pushplayer/pushlist/pushconst` push objects or numbers. `pushplayer` is `Instance/Player`; `pushgame` is `Game/Game`.
- `attr` pops the top value (empty stack is `StackUnderflow`). On an object, an object-kind transform replaces the kind and keeps the same id: `Game 0x42` -> `Camera`; `Instance 0x0C/0x1D/0x21/0x7E` -> `Spline/Animate/AnimateTexture/Sound` (from the decoder mapping, not duplicated here). Otherwise it pushes an `AttrRef` for that object. On an `AttrRef` it pushes a chained `AttrRef` keeping the base target; the old attr is dropped. On a `Number` it is `AttrNotOnObject`.
- `assign` pops value then target; target must be `AttrRef` (`AssignTargetNotRef`) and emits an action with `value: Some`. `apply` with a non-empty stack pops it, requires an `AttrRef` (`ApplyNotAction`) and emits `value: None`; an empty `apply` is a checkpoint no-op. `nop` does nothing; `end` sets `ended` and stops.
- `compare ==,<,!=,&` pops two numbers and pushes `1/0` (`&` is bit test `(a & b) != 0`); non-numbers are `CompareNeedsNumbers`.
- Timer `Game 0x31 <inline n>` advances the virtual tick after emitting, by `TICKS_PER_TIMER_UNIT * n`. The action's own tick is before the advance; `n < 0` or missing is `BadTimer`.
- Timer rule CONFIRMED by the follow-up reverse-engineering pass: one authored frame unit is `0x1000` = 33 ms, and the engine's per-tick delta comes from measured elapsed milliseconds as `(elapsed_ms << 12) / 33` (about `0x80D`, i.e. `0x800`, at a 60 Hz tick, elapsed clamped to 66 ms). Timer `n` is `n` authored frames of 33 ms each, so two 60 Hz ticks per unit is the right fixed-step equivalent.
- Voice `Game 0x76` does not advance the tick; the dry run does not simulate voice duration.
- `math` (2 operands) now evaluates the original operation ids: 1 add, 2 sub, 3 mul, 4 div, 5 mod, 6 gt, 7 lt, 8 ge, 9 le, 10 eq, 11 ne, 12 bit-and; numeric operands only. `block` ends the current record (dry-run, condition fails closed, action stops); `dupeq` remains `UnsupportedStep` in the stateless dry-run (the runtime implements its increment/decrement assignment). The decoder now pops two operands (the per-opcode numbers 2,3,4,6,8,7,9,5 are operation ids, not operand counts).
## Action names
`Game 0x76` -> `voice <n>`, `0x31` -> `timer <inline0>`, `0x96` -> `movie <n>`.
`Camera 0x10` mode, `0x43` smooth, `0x44/0x45` focus1/focus2, `0x47` distance, `0x48` restore, `0x09` yaw, `0x46` tilt, `0x68/0x69` roll.
`Animate 0x65` host, `0x1E` index, `0x66` end_frame, `0x0F/0x28` start, `0x29` play, `0x2A` play_mode2, `0x6B` commit, `0x0E` stop.
Fallback: `<kind> 0x<attr> [inline...] [= <value>]`; values render `desc<i>`/`player`/`game`/`list<i>` or `<target>.0x<attr>`.
## CLI and check
```text
cargo run -- --event-run <FILE.PCM>   (or: cargo run -- level event-run <FILE.PCM>)
event run: file=<STEM> signals=<S> armed=<A>
signal=<i> id=<id> ctrl=<ctrl> record=0x<off> words=<len> / tick=<t> <action_line> / error: <message>
run: records=<R> actions=<n> ticks=<t> failed=<f>
```
Read-only check on the shipped `MOVIE1` unit: 2 signals, 1 armed, 1 action record, 57 actions, 1824 ticks, 0 failed (`timer 90` advances 180, then camera, animated, and voice actions interleaved with `timer 100`). Exits 0 only when the file parses and `failed == 0`, even with `armed == 0`.
## UNKNOWN / limits
- Conditions, host attribute reads and signal arm/trigger rules are not evaluated; only armed signals' action records run.
- Chained `AttrRef` reads keep one base target and drop the earlier attr; record flags and stream-slot walking are ignored.
- Real-time gating, voice durations, timer suspension and playback effects are UNKNOWN; no engine/playback path changed.
