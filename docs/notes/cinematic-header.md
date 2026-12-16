# `cinematic-header` - area container header and census

Read-only format note for slice 1 of `docs/notes/cinematics-1to1.md`: format
facts only, no code addresses, no decompiled text, no game bytes.

## Container base

An area `.PCM` starts with a little-endian `u32` directory count `N`. The data
base is `4 * roundup512(N)`, reusing `level::data_base(N)`
(`roundup512(N) = ((N + 512) & ~511)`). Bounds mirror `level::parse_pcm`:
`N` in `2..=level::MAX_RECORDS`, `4 + 4*N <= bytes.len()`, and the padded data
base inside the file. `N = 0` and huge `N` are refused.

## Header fields

Offsets are relative to the data base, not code addresses:

- `base + 0xF0`: little-endian `u32` magic, must equal `0x3C20413B`.
- `base + 0x98`: little-endian `u32` name pointer, relative to `base`. At
  `base + offset` a NUL-terminated printable ASCII (`0x20..=0x7E`) string
  names the unit. Pointer `0` or out of range, a missing NUL within
  `NAME_MAX` = 64 bytes, an empty name and non-printable bytes are errors.

The parser reads only these fields and the name; record bodies and directory
entries stay unread.

## Reader and census

`src/cinematic_header.rs` exposes `parse(bytes)` (returning `records`, `base`, `name`; errors have clear `Display` messages and `exit_code() == 1`) and `scan(area_dir)` walking `<AREA_DIR>/<FAMILY>/BIN/*.PCM` sorted and read-only. Per unit it counts `units`, `magic_ok`, `names_ok` (header name equals file stem, ASCII case-insensitive) and records failures without bytes: `unit=<NAME> error=<message>` or `unit=<NAME> name_mismatch header=<name>`.

```text
cargo run -- --cine-census <AREA_DIR>
cine census: units=<u> magic_ok=<m> names_ok=<n> failed=<f>
```

Exits 0 only when `units > 0`, `failed == 0` and `names_ok == magic_ok`.

## Verification on the owned install

Read-only run over the game 1 `AREA` folder (89 area containers):

```text
cine census: units=89 magic_ok=89 names_ok=89 failed=0
```

Magic passed 89/89 and the header name matched the file stem 89/89 (illustrative unit names: `ALUKA13`, `CATHY44`).

## Unknown (not read by this slice)

- Record contents beyond the header (channel tables, keys, camera shots).
- The level-id field at `base + 0xF8` is INFERRED, not read or validated here.
- Trigger, scene-to-record link, voice start and joint binding stay unknown
  (`docs/notes/cinematics-1to1.md`); camera and animation stay stand-in.
