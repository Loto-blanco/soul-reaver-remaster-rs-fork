# event-system - what was searched for, and what the level logic is not

**Status:** investigation closed with three refutations and one found table.
Evidence class per claim: **CONFIRMED** (a whole-corpus census agrees),
**INFERRED** (one side only), **UNKNOWN**. Counts, offsets and names only: no
addresses, no listings, no game bytes. The probes are committed under
`tools/py/`; they are read-only and write nothing.

The question behind this note is the one `README.md` calls the biggest thing
missing to play from start to end: **what makes a level react to the player?**
Doors open with the action button today without their conditions, and puzzles, scenes and
bosses do not run. Three plausible carriers were decoded enough to test and all
three were rejected. One new table was found on the way.

Corpus: the archive is **375 units**. Only **372** parse a room record, and
**364** carry placed objects (6,142 records). Every count below names the
denominator it uses, because the notes mix those three numbers.

## 1. Refuted: the room signal table

`docs/notes/unit-doorways.md` decodes the signal table that room trigger faces
index (`room + 0x50`): a face with attribute bit `0x40` carries a byte offset,
and signal 18 is a unit change. That is the only level construct already proven
to fire an action when the player crosses geometry, so it was the first
candidate for a general event table.

Census `tools/py/signal_census.py` over the archive:

| Measure | Value |
|---|---|
| units | 375 |
| units with trigger faces | 373 |
| distinct signal-table offsets referenced | 1,257 |
| records read | 1,180 |
| actions in those records | 896 |
| `count` distribution | **0 x284, 1 x896** |
| actions with signal 18 (change unit) | **894** |
| actions with any other signal | **2** (both signal 0, empty name) |
| actions whose `own` matches a placed `+0x14` id | 1 of 895 |

**Verdict: this table is the doorway link table and nothing else.** No record
carries more than one action, and 894 of 896 actions are the unit change the
notes already decoded. It cannot express a puzzle.

Two limits on the probe, stated so it is not over-read:

- Only records that some face references are read. The 284 `count == 0`
  entries, 77 offsets that fall outside the data, and any unreferenced record
  are invisible to it.
- The `8 + 24 * count` record size does not close the gap between consecutive
  referenced offsets (0 of 809 exact; deltas `+8` x534 and `+4` x247). That is
  explained by unreferenced empty records sitting between referenced ones, so
  the size stays UNKNOWN. The verdict above does not depend on it.

**Correction to `unit-doorways.md`:** it reports "1,100 non-18 signals". Reached
from trigger faces, the figure is **2**. The 1,100 must count something else
(signal ids present in the table, not actions reachable from a face).

## 2. Refuted: per-instance parameters selecting a VMO

The second candidate: an object's parameter list (`placed + 0x30`, decoded in
`monster-params.md`, 729 lists over 22 commands) naming a VMO. That would make
an object drive an effect without any script.

Census `tools/py/vmo_params.py`:

| VMO stem | units where a placed object name contains it / units with that VMO |
|---|---|
| `torch` | **3 / 63** |
| `light` | 0 / 39 |
| `water` | 0 / 30 |
| `refl` | 0 / 28 |
| `fire` | 0 / 8 |
| `efx` | 0 / 7 |
| `flame` | 19 / 20 |
| `warp` | 14 / 21 |

Command arguments fall into families that are not table indices: distances
(command 4: 1500..4000, command 5: 1000..4800, command 22: 640..8000), unit or
zone ids (command 14: ~21385), and small enums (command 1: 0..13, command 2:
7/8/11, command 6: 0..2). No command shows values spread across `0..count-1`,
which is what an index into a table of 4..260 entries would look like.

**Verdict: not connected.** The parameter lists are object properties, as
`monster-params.md` already concluded.

One detail kept for later: command 26 carries 4342, 4337, 4332, 4327, a
descending ramp of exactly 5. That looks like successive offsets into a table
with 5-byte entries. Weak, unproven, and only useful as a shape to recognise.

## 3. Refuted: header slots 0x1B..0x32

The last unexplored level-side block. Header slot `k` is byte `4k`
(`docs/level-format.md` section 3), so this covers bytes `0x6C..0xC8`.

| Slot | Content | Units (of 375) |
|---|---|---|
| `0x1B` | sentinel `0xFFFF...` | 372 |
| `0x1F` | placed-object array; first record name readable | 364 |
| **`0x23`** | **one 12-byte name**, not a list | 374 present, 338 readable |
| `0x26` | the unit's own name | 372 |
| `0x27`, `0x28` | sentinels | 372 |
| `0x29` | never an in-range offset: a bitfield or constant | 372 present |
| `0x2C` | zero | 0 present |
| `0x2D`, `0x2E` | in-range pointers | only 25 / 23 |
| `0x2F`, `0x30` | hold 396 / 408 in every sampled unit: constants, not pointers | 286 / 315 present |
| rest | zero | 371..372 |

Slot `0x23` names, most frequent: `waterfx` x64, `otorch` x18, `flameb` x18,
`wrpface` x13, `portal` x13, `human` x10, `morlock` x9, `hndtrch` x9. It is one
label per level, not a table.

**Verdict: no script, and no structure naming or indexing VMOs.** The one block
worth a later look is `0x2D`/`0x2E`, pointers present in only 25 and 23 units.

Method note: an "in range" test is trivially true for any small value, so it
proves nothing about `0x2F`/`0x30`. Their constant 396/408 across the sampled
units is what shows they are not per-level pointers.

## 4. Found: the VMO table at header slot 0x02/0x03

`docs/level-format.md` records slots `0x02`/`0x03` (byte `0x08` count, `0x0C`
pointer) as `0x3C`-byte records with a CONFIRMED shape and an UNKNOWN role; the
geometry note guessed "AI/path/trigger nodes". They are neither.

Census `tools/py/slot3c_census.py`:

| Measure | Value |
|---|---|
| units carrying the table | 216 of 375 |
| records | 735 |
| counts per unit | 0..12, matching the note, plus 3 units whose slot is not a count (65537, 262145) |
| type field (dword 7) | 1 x553, 2 x176, 3 x6 |
| **distinct names** | **206** |

Each record is 15 dwords. Dword 14 points at a **fixed 11-byte name**, which is
why the pointer of consecutive records moves by 11. The vocabulary:

| Prefix | Records | Reads as |
|---|---|---|
| `vmotorch` | 175 | torch |
| `vmowarp` | 91 | warp |
| `vmorefl` | 91 | reflection |
| `vmowater` | 88 | water |
| `vmolight` | 59 | light |
| `vmoflame` | 50 | flame |
| `vmofire` | 17 | fire |
| `vmobeam` | 17 | beam |
| `vmoefx` | 12 | effect |
| `vmounder` | 11 | underwater |
| `vmowal` | 11 | wall |
| `vmowawa` | 10 | waterfall |

Dword 9 points at a **count-prefixed blob**: 735 programs, 26,717 entries.
Dword 8 points at a `u32` array that in `under1` holds pointers back into the
name blob, so it is a name list.

**Verdict: this is the level's VMO table** - the objects the game's VM drives
(torch, warp, reflection, water, light, flame, beam, effect, wall, waterfall).
It is the operand namespace a script would name, not the script.

What is *not* established: the per-entry size of the dword-9 blob. A constant
`4 + 6 * count` fits only 14 of 59 consecutive-program transitions, so it is
almost certainly a function of the type (1/2/3), and that mapping is UNKNOWN.
Reading the blob as three `i16` points was a two-sample coincidence.

## 5. Synthesis: the parameter program's file-side source is placed `+0x30`

`docs/notes/actor-parameter-program.md` reads the applier's machine code and
concludes that the compact opcode stream is in no shipped container: the loader
builds the record list **in memory** from compact file tables, and the note
leaves the file-side table **UNKNOWN** ("the file-side table that seeds the
program list was not located").

That table is the placed record's `+0x30` parameter list. Three independent
matches:

| | applier (machine code) | placed `+0x30` (file) |
|---|---|---|
| record | `u16 opcode`, `u16 count`, `count x u32` | `u16 command`, `u16 count`, `count x i32` |
| step | `4 + 4*count` | `4 + 4*count` |
| terminator | a zero **word** opcode | a zero command |
| dispatch set | 1..0x11, 0x14, 0x16, 0x17, 0x18, 0x19 | 1..17, 20, 22..25 |
| holes | 0x12, 0x13, 0x15 | 18, 19, 26 |

The two sets agree exactly, including the holes. The values 18, 19 and 26 are
the ones `monster-params.md` already assigns to scenery handlers rather than the
monster initialiser, which is the same split seen from the other side.

**Verdict: CONFIRMED by structure and range.** The encoding, the step, the
terminator and the dispatch set all agree, and the three unscoped values are the
three documented as belonging elsewhere. The note's UNKNOWN is closed by a
pointer, not by a new read of the module.

Consequence for the engine: the data is already parsed. `MonsterSetup` applies
11 of the commands and only to monsters; every other placed object with a list
has its program ignored.

## 6. What this note does not establish

- **Whether a level-side script VM exists at all.** `actor-ai.md` says level
  scripts can drive an actor through an event VM and that the mix is per level;
  nothing here located such a program, and three data-side carriers are now
  rejected.
- **What the VMO table's dword-9 blob is.** Points, volumes, paths: UNKNOWN.
- **What the type field 1/2/3 selects.** The engine has no consumer; the module
  scan never found a type-to-behaviour dispatch (`object-types.md`).
- **What the 19 non-state opcodes do beyond their field class.** Flags, 16-bit
  scalars, short-array copies, byte fields and one 32-bit field are known; the
  names of several fields remain UNKNOWN.

## 7. Next probes

1. **Find the consumer, not the data.** Use `tools/ghidra/Refs.java` to locate
   the reader of the VMO table and of the placed type word at `+0x28` high half.
   That is the repository's own step 1, which the censuses above skipped. If the
   dispatch is native, this is the only way to see it.
2. **Slots `0x2D`/`0x2E`.** The only option block still unexplored: in-range
   pointers in 25 and 23 units.
3. **The dword-9 blob.** Decide the entry size per type by checking whether
   `4 + n * size(type)` closes the gap for each type separately.

## Legal

Behaviour notes only: role names, field offsets, unit and asset names, counts
and a few short engine literals. No addresses, no decompiled bodies, no game
bytes, no absolute install paths. The probes are standard library only,
read-only, and their output stays outside the repository.
