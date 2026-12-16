# event-signal-blocks - room signal command blocks (`Signal.attr 0x32`)

Format facts for the next runtime slice (no addresses, no game bytes).

## What `Signal.attr 0x32` reads
- Descriptor type 6 is a room Signal command block reference:
  `{ i16 type=6; i16 word at +2; u32 area id at +4; u32 0 at +8 }`.
  The lookup key is the `word` at `+2`.
- The lookup scans the unit's room signal command blocks in order and selects
  the block whose id (low 16 bits of the header word at `+4`) equals `word`.
- Attribute `0x32` reads bit 0 of the block flag byte at `+6` as `0/1`; it does
  not touch an EVENT signal's `current_stream`.
- Attribute `0x1A` on a Signal tags it and runs the block's command list on the
  player when applied; not part of this slice.

## Block layout (from the lookup loop)
- Block starts with a command count dword at `+0`, then a header dword at `+4`
  whose low 16 bits are the id and whose byte at `+6` carries the flag bit.
- Commands start at `+8`; each command begins with a dword whose low 31 bits are
  the command id (0..0x1A) and a flag in bit 31. Its size is
  `1 + operand_words(command_id, flag)` dwords (operand counts are per-command).
- After the last command one dword advances to the next block; a block with
  count 0 is just the 2-dword header plus the one advancing dword (12 bytes).
- The block array is the unit's runtime room signal table; the file side is the
  room record's `+0x50` signal table referenced by trigger faces
  (`docs/notes/unit-doorways.md`).

## To do in the next slice
- Decode the file-side block array into `SignalBlock { id, flag, commands }` and
  expose `flag & 1` to `EventRuntime` as `Signal.attr 0x32`.
- Wire trigger faces firing the block command list (including change-unit
  signal 18) so the flag/commands update during play.
