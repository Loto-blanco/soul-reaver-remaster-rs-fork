# vmo-table - the room VMO object table

Parser: `src/vmo.rs` (`vmo::parse(unit_data)`), clean-room over the
base-relative unit data slice.

## Layout
- Header slot `0x02` (byte `0x08`) is the record count; slot `0x03`
  (byte `0x0C`) is the record-array offset. Count 0 means no VMO table.
- Records are `0x3C` bytes, contiguous from the offset.
- Per record: dword 7 (`+0x1C`) = kind (1/2/3 in the corpus); dword 9
  (`+0x24`) = program/blob offset; dword 10 (`+0x28`) = parameter/count;
  dword 14 (`+0x38`) = pointer to an 11-byte NUL-terminated VMO name
  (`vmotorch`, `vmowarp`, `vmorefl`, `vmowater`, `vmolight`, `vmoflame`,
  `vmoface*`, `vmounder*`, ...).
- The parser exposes `VmoEntry { name, kind, blob_offset, parameter,
  record_offset }` and typed out-of-range errors; record count is reader-bound
  at 4096.

## Check
`UNDER1` header slots 0x02/0x03 read `13` records at `0x1FDB4`; the first
names are `vmounder04`, `vmounder03`, `vmounder02` (kind 1).

## Not yet
- The dword 9 blob (`4 + 6 * count` fit was only partial) is per-kind and its
  entry size is still UNKNOWN; `vmo_active` (PlayApp) is keyed by the parsed
  names and awaits a renderer that consumes this table.
- Hook: `PlayApp` reloads the unit's `VmoTable` on open/warp/door change, matches each applied `script-vmo` cue name and logs `script-vmo entry object=<name> kind=<k> parameter=<p> blob=0x<off>`; `active_vmo_entries()` returns table entries with `vmo_active` state for the renderer. Geometry placement from the dword 9 blob is still unknown, so nothing is drawn yet.
