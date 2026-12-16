# cinematics-1to1 - what it takes to match the original cutscenes

Goal: an in-game cutscene plays like the original in three parts: the camera
path, the character animation, and the voice lines, all on the same clock.

> Update: the trigger and the scene-to-signal binding were resolved afterwards.
> In-game cutscenes are armed event signals in area units, the camera is camera
> mode 5 over two focus splines, and voices follow the script's voice ids. See
> `event-binding.md`, `event-script.md`, `event-decode.md` and `event-vm.md`.
> The slices below stay the delivery order; the scenes of
> the levels now run live (`live-scenes.md`, with what is still missing).

## Verdict

A 1:1 cutscene is **not reachable in one change**. Today we play the voice lines
and a camera chain built by us. Three things block a faithful version:

1. The command that starts a cinematic is not identified yet.
2. The link from a scene token (`ORC`, `PIL`, ...) to the cinematic record that
   drives its camera is not identified yet.
3. Character animation during a cutscene has no joint binding (no table that
   maps the spline channels to bones), so body and facial performance stay out
   of reach until that binding exists.

The only safe next step is read-only: find and count the cinematic records and
check their headers. No playback changes until the binding is known.

## Before (what the repo does today)

- `--play --cutscene <TOKEN>` plays the shipped voice lines and subtitles on
  their real clock (`docs/notes/cutscene-player.md`).
- The camera is **our own construction**: every placed `campath` record of the
  loaded unit, in placed order, as one continuous move
  (`docs/notes/campath-playback.md`).
- Nothing plays the body or facial animation during a cutscene.
- No code reads the cinematic record of an area unit.

Result: the voices sound right, the camera path is plausible but not the
original shot list, and the characters do not perform.

## Confirmed facts (format level, verified on the owned install)

These are data-file facts, not code. Checked on the read-only install (game 1).

- `BIGFILE.DAT` starts with a little-endian count of 1325 entries, followed by
  16-byte index records.
- Each area unit ships a per-unit container at `AREA\<AREA>\BIN\<NAME>.PCM`.
  There are 89 of them.
- In each area container, a 4-byte magic `0x3C20413B` sits at a fixed offset
  (`+0xF0`) from a base that is 2 KB aligned. The check passes on 89 of 89 files.
- A name pointer at `+0x98` (relative to the same base) resolves to the file
  name stem on 89 of 89 files.
- Spline keys come in two forms: a 32-byte position key and a 10-byte rotation
  key. A flag selects the 10-byte form. This matches `spline-animation.md`
  sections 2.1 and 2.3 and `campath-format.md` section 4.
- Each spline has three transform groups (position, orientation, scale). This
  matches `spline-animation.md` section 1 and its verdict on question 3.
- Time in a spline is 4.12 fixed point, where `0x1000` is one frame. The key
  duration is a `u16` in frames.
- Voice files: 480 OGG files across 26 scene tokens (`cutscene-player.md`).
- Zero of the 480 voice base names appear as plain ASCII inside any area
  container, so the voice-to-record link is not a name match.
- 24 of 89 area containers contain the string `campath`.

## Corrections to existing notes

These statements are too strong or out of date. Each one needs a follow-up edit
in its own change.

- `cutscene-player.md` ("What is ours"), `spline-animation.md` section 6 and
  `event-system.md` say the sequencing is native and "NOT in level data". That is
  too strong. The sequencing runs in native code, but the cinematic records
  (`campath` and related strings) do sit in level data.
- `event-system.md` section 6 says no level script VM was located. A native
  command handler for animate commands does exist. The level script bytecode
  is still unknown.
- `pcm-loader.md` (around line 13) is ahead of the newest findings on the first
  dword of the container. Reconcile the two.
- `spline-animation.md` section 1.1 talks about a "four-slot" set. The newest
  findings show three channel pointers. Unresolved; keep both until measured.
- `campath-playback.md` uses two engine ticks per authored frame. That is still
  inferred, not measured.
- `cutscene-player.md` assumes the ORC camera is the `oracle15` unit. That unit
  is a BIGFILE unit, not one of the 89 area containers. The source of the ORC
  camera is unknown.

## Unknown (blockers, in order)

1. **Trigger.** Which script command starts a cinematic, and what arguments it
   carries. This is the most important unknown.
2. **Scene to record.** How a scene token and a cinematic slot (for example
   `under3`, `warpgate`) select one record inside a unit.
3. **Voice start.** Which event starts a voice line inside a scene, and whether
   the authored `[M:SS:mmm]` subtitle cues are the original timing or a
   remaster artifact.
4. **Joint binding.** Which spline channel moves which bone or facial part. No
   binding table is known. Until it is, body and facial performance cannot be
   played back faithfully.
5. **Time base.** The engine tick rate and the per-tick delta used by the
   cinematic state machine.

## Slice plan (each at most 400 changed lines)

1. **Header census (read-only).** New module for the cinematic header
   (base formula, magic at `+0xF0`, name pointer at `+0x98`, bounds checks), one
   subcommand that prints counts only, one catalog line, and a note with no
   addresses. Tests use synthetic buffers: valid header, wrong magic, pointer
   past the end, zero entries. Playtest: the census command over the install's
   `AREA` folder prints 89 records and no failures.
2. **Channel reader.** Parse the 32-byte and 10-byte keys and the three channel
   groups from a container. Tests: synthetic 32-byte and 10-byte keys, a bad
   pointer, a key count past the block. No playback change.
3. **Evaluator and clock.** Evaluate channels at a given cinematic time, with
   boundary advance and zero-key handling. The determinism digests of the
   current level tests must not change.
4. **Camera from native channels for one scene.** Blocked by unknowns 1 and 2.
5. **Voice plus cinematic start.** Blocked by unknowns 1 and 3.
6. **Body and facial animation.** Blocked by unknown 4.

## How we will check it

- Offline: `cargo test` with synthetic fixtures only. No game bytes in tests.
- Against the game: a live capture of the camera during a cutscene, matched to
  the chain, as already done for the campath match (`tools/py/camera_probe.py`,
  `tools/py/campath_match.py`). Use it as the acceptance test for slice 4.

## Rules kept

- No retail addresses, no function addresses from the debug build, no
  decompiled code, no game bytes in this repo.
- Reverse-engineering findings and the Ghidra project stay outside the repo.
  Only facts about the file format are written down here.
