# `voice-table` - runtime resolver for the remaster voice-name table

Format and data facts only: no code addresses, no decompiled text, no game bytes.
Follow-up to `docs/notes/event-binding.md` section "Voice id -> OGG".

## Table facts
The remaster executable is a PE image (PE32+ or PE32) shipping a flat table of
479 64-bit absolute pointers; each targets a short NUL-terminated printable
ASCII name (4-8 alnum chars, NUL padded in 8-byte-ish cells). The 479 names
equal the 479 non-intro `TRACKS/<LANG>/*.OGG` stems (all languages share the
same stems; `KAININT.OGG` is the one extra file not in the table). Names in a
run are unique. Rule: `voice id N -> table[N] -> TRACKS/<LANG>/<UPPER>.OGG`
(index equals id, 0..478).

## Runtime scan rule
No offset is recorded here. At runtime the resolver parses the PE section
table, maps every 8-byte-aligned little-endian word through it, accepts a word
whose target is a NUL-terminated ASCII name cell (length 2..16, bytes
`0x21..=0x7E`), and keeps the longest run of unique names (tie: earliest).
A run under 2 entries is `NoTable`; a duplicate name ends the run before it.

## CLI
`--voice-table <SR1_DLL> [--id <N>]` prints `voice table: entries=<n> unique=<u>`;
with `--id N` it adds `voice id <N> = <NAME>` (out of range fails stderr, exit 1).
Read-only. Real check: `entries=479 unique=479`; ids `284` `RAZORC34`,
`290` `ELDORC31`, `92` `RCLASH08`.

## Unknown / limits
- Index equals voice id is INFERRED: supported by stem-set equality and the
  decoded cutscene traces, not a shipped manifest (no manifest exists).
- The heuristic assumes the DLL's longest pointer-to-name run is the voice
  table; `VoiceTable::verify_stems` confirms against a `TRACKS` folder.
- The scan is a heuristic, not a sound parser for a hostile executable.
