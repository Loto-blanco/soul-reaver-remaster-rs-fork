# `event-script` - area event-script containers and census

Read-only format note for slice 2 of `docs/notes/cinematics-1to1.md`: format facts only, no code addresses, no decompiled text, no game bytes. Input is the base-relative unit slice `bytes[base..]` returned by `cinematic_header::parse`.

## Container layout

Offsets are relative to the unit data base, not code addresses:

- `+0xDC`: little-endian `u32` offset to the signal array; `0` means no events.
- Signal array: `u32 count`, then `count` little-endian `u32` offsets to signal structs.
- Signal struct (`0x1C` bytes): `i16` control at `+0x00` (negative = armed this tick; nothing more claimed), `i16` id at `+0x02`, `u8` slot count at `+0x04`, `u8` current stream at `+0x05`, `u32` condition table at `+0x14`, `u32` action table at `+0x18`.
- Either table: `count` little-endian `u32` offsets to 8-byte records; `0` means NULL/absent. A non-zero count requires a non-zero in-range table pointer.
- Record: `u32` word at `+0x00` = low 16 bits bytecode length in `i16` words, high 16 bits flags (`byte +2` bit0 timer-suspended, bit1 blocked; all zero at rest); `u32` bytecode offset at `+0x04`, non-zero and in range with `offset + 2 * length_words <= data.len()`.

Bytecode words are not decoded; the record only bounds their length.

## Reader and census

`src/event_script.rs` parses the base-relative slice and walks `<AREA_DIR>/<FAMILY>/BIN/*.PCM` sorted, read-only. Offsets and ranges are bounds-checked; malformed input returns a typed error with `exit_code() == 1` and never panics. Signal count is capped at `MAX_SIGNALS` = 4096 (reader bound, not a format fact). Failures print `unit=<NAME> error=<message>` without bytes, once per unit including cinematic-header failures.

```text
cargo run -- --event-census <AREA_DIR>
cargo run -- level event-census <AREA_DIR>
event census: units=<u> with_signals=<w> signals=<s> slots=<t> records=<r> failed=<f>
```

Exits 0 only when `units > 0` and `failed == 0`. Owned install: 50 of 89 units carry signals; 170 signals hold 250 slots and 421 non-null records (233 condition, 188 action). Illustrative names: `ALUKA13`, `CATHY44`.

## Unknown (not read by this slice)

- Opcode and action meaning (deferred to the interpreter slice; see `docs/notes/cinematics-1to1.md` and `docs/notes/event-system.md`).
- Signal runtime rules beyond negative = armed, and the trigger.
