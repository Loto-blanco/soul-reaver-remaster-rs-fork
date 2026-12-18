# Weapons Raziel picks up

Staffs, spears, torches and heavy urns or boulders lie in the world. Raziel
picks one up with the action button, carries it, fights with it, and puts it
down by crouching. Throwing, impaling and burning come later.

## 1. The record

A weapon is a physical object. The pointer at `+0x1C` of its object data
leads to the physical-object record:

| Offset | Size | Field |
|---|---|---|
| `+0x00` | u16 | version |
| `+0x02` | u16 | family: `0` weapon, `1` block, `2` switch, `3` interactive, `5` collectible, `6` animated |
| `+0x04` | u16 | `0xB00B`, the marker of a physical object |
| `+0x06` | u16 | type bits; bit `1` means Raziel can pick it up |
| `+0x08` | i32 | damage |
| `+0x0C` | i32 | other damage |
| `+0x10` | i16 | knock-back distance |
| `+0x12` | i8 | knock-back frames |
| `+0x13` | i8 | drop sound |
| `+0x14` | i8 | class: `1` staff or spear, `2` torch or other one-hand weapon, `3` heavy |
| `+0x15` | i8 | throw sphere |
| `+0x16` | i8 | left-hand sphere |
| `+0x17` | i8 | right-hand sphere |
| `+0x18` | ptr | light (a torch has one) |
| `+0x1C` | ptr | splinter data |

An interactive object (family `3`) keeps a weapon record pointer at `+0x28`:
the staffs and pipes in walls (`lstaff`, `cstaff`, `catpipe`, `pipestk`) and
the stakes of `nightb3`. Raziel pulls those out with his own animation; that
is not done yet.

`tools/py/weapon_census.py` prints every record. All weapons knock back
200 units over 4 frames.

| Class | Type | Damage | Weapons |
|---|---|---|---|
| 1 | `0x201` | `0x2000` | `staff`, `hubstaff`, `stdaluk`, `stdcath`, `stdorac`, `stdskin`, `stdtomb`, `lukpoon`, `prong`, `stnaff` |
| 1 | `0` | `0x1000` | `stick` (not liftable) |
| 2 | `0x21` | `0x2000` | `hndtrch` (with a light), `gong`, `matsrevr` |
| 2 | `0` | `0x1000` | `knife`, `xbow`, `fthrow`: what humans hold (not liftable) |
| 3 | `0x1001` | `0x4000` | `urnx`, `urny`, `urnz`, `boldasc`–`boldasf` |
| 3 | `0x8021` | | `walbose` (with a light) |

The most placed are `hndtrch` (54), `boldasd` (37), `urnz` (19), `urnx` (14)
and `prong` (10).

## 2. Reaching one

Raziel's senses look at every instance near him each frame. A liftable
weapon (type bit `1`) is engaged when:

- it is nearer than `0x200` across;
- it is from `0xFF` below his feet to `0x280` above them;
- no one else holds it.

There is no angle check. With several in reach we take the nearest.

Eight weapons are placed on a monster whose initial behaviour is 13, placed
dead: a corpse run through by it (`skinnr4`, `skinnr7`, `oracle5`, `oracle8`,
`oracle14`, `nighta2`, `nightb9`, `tompil3`). We take such a weapon as held by
the corpse, so he cannot pick it up. INFERRED: the original lets go of a
holder that answers a certain query, and what a corpse answers was not read.

## 3. Picking up

The action button picks up the engaged weapon if:

- he holds nothing;
- he is in the material plane;
- he is not already picking one up.

Switches, blocks and grabbing a stunned monster come first. Otherwise the
same press would start an attack.

The weapon is attached to his hand at once. The torso plays the pick-up clip
of the weapon's class, with blend 3, while the legs go on walking. The clips
come from a table in the game code:

| Class | Pick up | Put down |
|---|---|---|
| 1 | 11 | `0x53` |
| 2 | 11 | `0x69` |
| 3 | 97 | 99 |
| 4 | 16 | |

A held weapon hangs from bone 49 of his model. The original starts a linked
object's transform from the matrix of its holder's bone, so the weapon takes
the bone's place and turn. Its own angles do not count while it is held.

## 4. Putting it down

The original enters the put-down state from the crouch: crouching while
holding a weapon plays the class's put-down clip on the torso. When that clip
ends the weapon leaves his hand and falls.

## 5. Fighting with it

- **Combo.** The bare-hand combo (`player-combat.md` §1: `0` standing, `10` on
  the run) plus 1, 2 or 4 for class 1, 2 or 3.
- **What strikes.** The weapon's spheres (id `9`) instead of his hands. The
  clip's hand events turn on a segment of the weapon model: bit `1` the
  right-hand one (`+0x17`), bit `2` the left-hand one (`+0x16`), bit `4` the
  throw one (`+0x15`). Every sphere of that segment strikes.
- **Damage.** The weapon's damage times the attack record's, `0x1000` = 1. A
  weapon with type bit `0x20` strikes with its other damage while it does not
  burn.
- **Push.** The attack record's, not the weapon's.

A staff (`0x2000`) deals `0x7D0`, `0x1388` and `0x2000` in its standing combo
(clips 48, 136, 49).

The heavy class names segment 2, which an urn's model gives no sphere, so its
swing touches nothing.

## 6. In the engine

- `src/engine/weapons.rs`:
  - `Weapon` and `weapon_of` read the record;
  - `Lift` is a pick-up or put-down clip;
  - `in_hand` places a held weapon;
  - `Weapon::with_edges`, `combo` and `damage` are what it does in a fight.
- `PlayerMoves.lifts`, `.drops` and `.hand` hold the clips and bone 49's rest
  position.
- `FrameState::tick_lift` runs after switches and blocks and before attacks:
  - an action press picks up the nearest liftable weapon;
  - a crouch press puts the held one down;
  - each tick the held weapon follows his hand.
- `AttackClip.held` is bone 49 at every key of an attack clip, and
  `Swing::edges` puts the weapon's spheres on it.
- `FrameState::pinned` is the corpse rule.
- `PlayApp::hold_weapon` draws the weapon at the animated bone 49 through
  `weapons::grasped`, after his clip and his head are posed.

## Check

`add7` from `-2324,-5400,930`, beside an `stdtomb` and 600 units from a
`ronin`: he picks the spear up, its combo plays clips 48, 136 and 49, and on
three of nine scripted walks a swing hits a monster.

Before the corpse rule, picking up was checked in `skinnr4` with the script
`devour:10,action:2,forward:60,crouch:2,forward:60`. That staff is in a corpse
and now stays there:

- Raziel starts 414 units from an `stdskin`.
- At tick 10 he picks it up and clip 11 plays on his torso.
- He walks 900 units with it in his hand.
- The crouch press at tick 72 plays clip `0x53`. Before tick 80 his hand is
  empty and the staff lies on the floor.

## Limits

- The game state keeps a held weapon at his hand's rest position turned with
  him; that is where it falls from. Only its drawing and its spheres follow the
  animated bone, and without `OBJECT/RAZIEL.SRA` the drawing does not either.
- The original puts the weapon down when the crouch is released during the
  crouch-down clip. We drop it on the press and he does not crouch.
- Not done yet:
  - throwing it;
  - impaling a vampire with a spear;
  - burning one with a torch, and lighting it;
  - pulling a staff or stake out of a wall;
  - the drop sound.
