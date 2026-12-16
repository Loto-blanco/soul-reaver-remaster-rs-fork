# `event-decode` - area event-script bytecode decoder

Read-only slice 3 note: format facts only, no code addresses, no decompiled text, no game bytes. Input is `bytes[base..]` from `cinematic_header::parse`; `event_script::parse` supplies the `+0x10` descriptor-table offset and each record's bytecode offset and word length.
## Opcodes
Words are little-endian `i16`: opcode first, inline args after. The decoder keeps a stack of `Kind` values and stops at the first END.
| opcode | mnemonic | effect |
| --- | --- | --- |
| `1`, `0xC`, `0x1E` | `pushobj <idx>`, `pushconst <i16>`, `pushlist <idx>` | resolve descriptor/push kind; push Number; push List (one inline word each) |
| `2` | `attr <attr> [inline]` | requires stack top; consumes `cc` inline words; transforms or pops top |
| `3` | `assign` | pop value then target (needs 2) |
| `4`, `0x17`, `0x20` | `compare ==`, `!=`, `&` | pop 2, push Number |
| `5`, `6`, `8`, `0xB`, `0x19`, `0x1A`, `0x1B` | `apply`, `nop <op>` | apply pops top if any; nop has no args or effect |
| `7`, `9`, `0xA` | `end` | stop |
| `0xD`, `0xE`, `0xF`, `0x10`, `0x13`, `0x14`, `0x15`, `0x16`, `0x18` | `math <op>` | pop 2; push Number; op id = 1,2,3,4,6,8,7,9,5 (add,sub,mul,div,gt,ge,lt,le,mod) |
| `0x11`, `0x12` | `dupeq <op>` | pop the target and set it to itself plus one, minus one |
| `0x1C`, `0x1D`, `0x1F` | `pushgame`, `pushplayer`, `block` | push Game, push Instance; `block` lets an action run only once (no effect in a condition) |
## Inline args (`cc`) and kind transforms
Inline-arg counts: Instance `0x7E` 1; Game `0x31` 1, `0x4A`/`0x5A` 2, `0xA2` 4; Spline `0x1F` 2; Camera `0x5D` 2, `0x69` 1; Event/SavedEvent `3` 1; TGroup `0x2C`/`0x2E` 2, `0x2D`/`0x2F` 1; Sound `0x7F`/`0x80` 2 (to a volume, to a pitch, in so many ticks); Vec3 `0x17` 1, `0x18` 2, `0x19` 3 (how near counts as there, `event-runtime.md`); all others 0.
Transforms: Game `0x42`->Camera, `0x91`->ShortPtr, `0x4A`/`0x51`/`0x52` pop, numeric reads -> Number (`0x1B`, `0x31`, `0x02`, `0x14`, `0x15`, `0x3D`, `0x5A`, `0x78`, `0x86`, `0x9A`, `0x9B`, `0x9D`, `0x9E`). Instance `0x0C`->Spline, `0x1D`->Animate, `0x21`->AnimateTexture, `0x7E`->Sound, `5`->Vec3, `9`->Rot3d, numeric reads -> Number (`0x12`, `0x13`, `0x2B`, `0x38`, `0x3C`, `0x3F`, `0x6A`, `0x79`, `0x7A`, `0x7D`, `0x89`, `0x8B`, `0x92`, `0x97`, `0x99`, `0x9F`, `0xA0`, `0xA1`, `0xA6`, `0xA7`, `0xA9`, `0xAA`). Event/SavedEvent attr `3`->ShortPtr; Event attr `0x1A` arms the target signal. Unlisted attrs keep the top kind.
## Descriptor type -> kind
Table entry = `u32` at `table + 4 * index`, pointing to a descriptor whose first `i16` is its type: `1` Instance, `2` SubList, `3` Event (signal reference: control value `i16` at `+2`, area id `u32` at `+4`; attrs `0x1A` arm, `3` saved var), `4` TGroup, `5` Ins1, `6` Signal, `7` VmObject. Zero table, zero entry, out-of-range entry, truncated descriptor or type outside `1..=7` is a typed error.
## CLI and output
```text
cargo run -- --event-decode <FILE.PCM>  (or: cargo run -- level event-decode <FILE.PCM>)
event decode: file=<STEM> signals=<s> / signal=<i> id=<id> ctrl=<control> slots=<n>
slot=<k> source=<condition|action> record=0x<off> words=<len> /   [<word>] <mnemonic> <args> /   error: <message>
```
Exits 0 only when header and script parsed and no record failed; a failed record prints its error line and increments the failure count. Read-only manual check (counts only): `MOVIE1` 2 signals, 3 records decoded, 0 failed; `MOVIE2` 4 signals, 7 records decoded, 0 failed.
## UNKNOWN / limits
- Runtime instruction semantics and playback effects are UNKNOWN; only stack kinds are simulated.
- Numeric/read attr ids are grouped as producing Number; individual names are not claimed.
- Descriptor pointers resolve at load; this slice resolves them statically in the unit slice and never writes.
- Empty-stack attr, inline args past `length_words`, unknown opcode or missing END is a typed error.
