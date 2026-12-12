# The cut levels and the 1998 demo

The remaster ships two sets of levels that `BIGFILE.DAT` does not hold. They are
the museum's "Lost Levels" and they lie beside the archive as plain files. The
original levels, the cut ones and the demo's share one format, so a level
editor can read all of them and mix their assets.

Tool: `tools/py/loose_levels.py <game data dir> [--units]` prints everything
below. Status words: CONFIRMED (read from the module or counted over all
files), UNKNOWN.

## 1. Files (CONFIRMED)

| Set | Levels | Models | Content |
|---|---|---|---|
| archive | 375 units in `BIGFILE.DAT` | in the archive | the released game |
| cut | `AREA/<FAMILY>/BIN/<UNIT>.PCM`, 89 | `OBJECT/<NAME>/<NAME>.PCM`, 29 | below |
| demo | `AREA_E3/...`, 74 | `OBJECT_E3/...`, 22 | the E3 1998 demo |

`<FAMILY>` is the unit name without its digits. The files are ordinary units
and object containers: the parsers need no change.

The cut set:

| Units | Place (INFERRED from the unit names and the museum's texts) |
|---|---|
| `undrct1..26` (20) | the Undercity |
| `lair1..35` (31), `mrlock1..14` (13) | Turel's fortress and the Smokestack |
| `retreat1..9`, `treat10..14` (14) | Kain's Retreat |
| `forge6`, `cathy44`, `huba12`, `aluka13`, `city4` (5) | elemental forges |
| `movie1..6` (6) | cutscene sets, not in the menu |

The museum menu offers 17 starting units, in this order: `undrct17`,
`mrlock13`, `treat10`, `undrct17`, `undrct23`, `retreat1`, `mrlock2`, `mrlock6`,
`retreat2`, `retreat6`, `treat14`, `aluka13`, `cathy44`, `forge6`, `huba12`,
`nightb7`, `city4`. `nightb7` is in the archive.

**Names repeat between sets.** Five cut units (`city4`, `mrlock1`, `mrlock2`,
`mrlock7`, `mrlock14`) and 57 demo units also exist in the archive with
different data. The two sets share `aluka13` and `forge6`. No loose model
repeats an archived name, and the two model sets do not repeat each other.

## 2. Texture pages are global (CONFIRMED)

A texture word's page (`& 0x7FF`) is one number over four archives. Each archive
continues the previous one and reserves its first two slots:

| Archive | Slots | Global pages | Slot of page `p` |
|---|---|---|---|
| `TEXTURES.BIG` | 1287 | `0..1286` | `p` |
| `MOVIES.BIG` | 29 | `1287..1313` | `p - 1285` |
| `BONUS.BIG` | 268 | `1314..1579` | `p - 1312` |
| `E3.BIG` | 178 | `1580..1755` | `p - 1578` |

The rule the module applies: while the number is not below the archive's slot
count, subtract `count - 2` and take the next archive. The rooms agree with it:
`movie*` use 1287..1313, the other cut units 1314..1579, the demo 1580..1743.

**For an editor:** any level can use any page of the four archives. A face only
stores the global number, so a released level can take a cut level's material
(and the reverse) without copying a texture.

## 3. How the game chooses (CONFIRMED)

The module keeps a content mode: `0` the game, `1` the Lost Levels, `2` the
demo. In mode 2 unit paths go to `AREA_E3`, and the 22 demo models to
`OBJECT_E3`. Modes 1 and 2 also give Raziel a fixed set of abilities, do not
save, and leave to the museum menu where the game would end.

Nine cut units get changes in code when they load in mode 1 (`aluka13`,
`cathy44`, `forge6`, `huba12`, `city4`, `undrct3`, `undrct5`, `undrct11`,
`treat14`). What they are is UNKNOWN.

## 4. In the engine

- `--play --unit <NAME>` tries the archive, then the cut set, then the demo.
- `lost:<NAME>` and `e3:<NAME>` pick a set when a name repeats:
  `--unit lost:lair9`, `--unit e3:tower1`.
- Missing models come from `OBJECT` and `OBJECT_E3`. A loose model goes by its
  file name: the demo's `cptrcha` calls itself `torchd` inside.
- Opening `TEXTURES.BIG` also opens the three archives beside it.
- All 163 loose units load and run 60 ticks. Four demo units (`fill1`,
  `intvaly2`, `stone9`, `stone10`) place a model that no file holds (`dflame`
  in `stone10`).

**Not yet:** warping by a plain name does not stay inside a set; the abilities
of modes 1 and 2; the nine units' changes in code.
