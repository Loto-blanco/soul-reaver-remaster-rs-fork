# The level editor

The goal is Soul Reaver 1 as it was first planned: the cut levels back in the
game, with their design faults repaired. `docs/level-format.md` is the
reference for the files. This document is the plan and the state of the tools.

## 1. Two experiences

| Experience | Content |
|---|---|
| **Original** | the released game plus the cut levels, repaired |
| **Plus** | the Original one plus longer and new levels |

Both run on the same engine. The plain game stays as released: nothing here
changes it unless an experience is chosen.

## 2. Rules

- **The game's files are never changed or copied.** An experience stores only
  what this project wrote: the changes to a level, not the level. The player's
  own installation provides the rest.
- **Every material is available.** A texture page is one global number over the
  released game, the cut levels and the 1998 demo (`notes/loose-levels.md` §2).
  Models are found by name in all three. So a repaired cut level can use a
  released level's materials and the other way round.

## 3. The checker

```text
cargo run -- --level-check --bigfile <BIGFILE.DAT> [--set <cut|demo|archive>]
```

It lists the faults of every unit in a set, `cut` by default, then the groups
of units that links join.

| Line | Meaning |
|---|---|
| `unreadable` | the unit does not decode |
| `dead-link` | the link's target exists nowhere |
| `link-out` | the target is a released unit: a place where the cut level joined the game |
| `one-way` | the target has no link back |
| `isolated` | no link in or out |
| `no-start` | no `raziel` record, so the player has no place to appear |
| `start-without-floor` | nothing under that record |
| `missing-model` | an object without a model file |
| `bad-page` | a texture page beyond the last archive |

A fault is not always a mistake. 45 released units have no start either: the
player walks into them. `campath`, `marker`, `splob` and `eye` have no model in
the released game and are not listed.

## 4. What the cut levels need (CONFIRMED by the checker)

66 of the 89 units have no fault. All decode, and no model or page is missing.

| Group | Units | What is wrong |
|---|---|---|
| Turel's fortress and the Smokestack | `lair1..33`, `mrlock3..13` (39) | No link to the released game. `lair32` and `lair33` have no start; `lair31`'s start has no floor; `mrlock3` links to `lair9`, which does not link back |
| the Undercity | `undrct*` (20) | `undrct25` links to the released `city9`, which has no link back. `undrct11`, `24`, `25` and `26` have no start |
| Kain's Retreat | `retreat*`, `treat*`, `lair35` (15) | No link to the released game. `lair35` has no start, links to `lair34`, which does not exist, and twice to `retreat6` without a link back |
| the way to the Smokestack | `mrlock1`, `2`, `14` (3) and `mrlock7` | Nothing. They link to `hubb3`, `oracle2`, `city20` and `mrlock8`, and those link back |
| the forges | `aluka13`, `cathy44`, `forge6`, `huba12`, `city4` | No links at all |
| the cutscene sets | `movie1..6` | No links. They are not places to visit |

The four units of the fourth group also exist in the released game with the same
links, so the cut versions should be able to take their place (INFERRED).

**Where the first three groups joined the game** is known only for the
Undercity (`city9`). For the others it is UNKNOWN. The released `mrlock8` has a
single link, back to `mrlock7`, so the Smokestack may have gone on from there
(INFERRED).

## 5. Next steps

1. Changes to a unit stored as a text file and applied when the unit loads:
   objects, links, materials, vertices.
2. Choosing an experience: `--play --experience <name>`.
3. The Original experience: repair the list above, then join the groups to the
   released game.
4. An editing window.
5. The Plus experience.
