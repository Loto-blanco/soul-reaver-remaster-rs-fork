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

## Blob dword 9 observations (UNDER1)
- Records `vmounder04/03/02` (kind 1) share `blob_offset=0x225DC` and dword10 `21/20/10`.

- At `0x225DC`: dword `75`, dword `0`, then a 3-byte pattern growing with a constant step (`00 08 04 | 00 10 08 | 00 18 0c | 00 20 10 ...`; as u24 little-endian the step is `0x040800`).

- Dword 8 (`+0x20`) points to a pointer list of names (`0x200C0`), not geometry.

- The consumer of this blob has not been located in the original; the per-kind stride/entries remain UNKNOWN. Do not guess positions from it yet.

- Confirmed in original: the relocation walker iterates the header slot 0x02/0x03 array with stride 0x3c (its struct pointer is data_base - 8, so +0x10/+0x14 map to header bytes +0x08/+0x0C). Per VMO record it relocates pointers at +0x20 (type-indexed name list), +0x24 (companion blob), +0x2c, +0x34 and +0x38 (name); no 0x3c -> 0x58 copy exists, records stay 0x3c in the raw block.
- Resolver confirmed in original: the EVENT descriptor-table setup handles type-7 descriptors by matching the descriptor area id and comparing the descriptor name against each 0x3c record name at +0x38 (case helper) over the level VMO table (count at +0x08, records at +0x0c) and stores the raw record pointer; the failure string is 'Can not find vertex morph object'. So VMO = Vertex Morph Object and VmObject 0xD/0xE toggles flags bit 0x2 in record dword 0.
- Type-7 descriptor layout confirmed: i16 type=7, i16 word (+2), u32 area id (+4), inline NUL name at +0x08, resolved VMO record pointer stored at +0x14 (short*+10); FUN_0049b1d0 fills +0x14 with the matching 0x3c table record.
