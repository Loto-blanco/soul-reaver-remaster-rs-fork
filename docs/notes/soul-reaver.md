# The Soul Reaver and what he works with it

How Raziel gets the Soul Reaver, when it is on his arm, what it opens and how it is
drawn. Code: `src/engine/reaver.rs`, `src/switch_data.rs` (`Fixture`),
`src/engine/frame.rs` (`tick_reaver`, `holds`, `work_fixture`).

## 1. Having it (CONFIRMED)

- Ability bit 3 (`0x8`, [abilities](abilities.md)) gives it: the object `sreavr`
  hangs from his bone 41. He also gets bits 10 and 11, its two first kinds, and all
  the health of the realm he is in.
- It has kinds. Kind `n` is ability bit `9 + n`. Level scripts give 1, 2 and 6.

| Kind | Bit | When |
|---:|---|---|
| 1 | `0x400` | in the spectral realm, always |
| 2 | `0x800` | in the material realm |
| 6 | `0x8000` | fire: `aluka47` gives it, and later the fires of the levels. Water, a blow or the spectral realm end it |

- A script that gives a kind (`player.6F = 10` to `17`) also puts it on his arm.

## 2. When it is out (CONFIRMED)

- Nothing else is in his hand, and
- he is in the spectral realm, or his health is full in the material one.

A blow in the material realm takes it away until he is whole again. While he has it,
full health does **not** drain in the material realm; health that is not full does.

## 3. What he works with what he holds (CONFIRMED)

Fires, weapons stuck in a wall, doors of the Soul Reaver and a few mechanisms are
objects of family 3. Their record gives **two ways** to use them, and
`tools/py/fixtures.py` lists them all. [Weapons](weapons.md) §8 and §9 have the rest
of the fields.

| Offset | Meaning |
|---|---|
| `+0x06` u16 | `0x80`: he can use it; `0x8000`: it has clips of its own |
| `+0x08`, `+0x0A` u16 | what he must hold for the first and for the second way |
| `+0x0C`, `+0x0E` u16 | what each does: 1 a weapon comes out, 2 his torch burns, 6 the Soul Reaver takes fire, 0 nothing else |
| `+0x10`, `+0x11` | its own clip before and after |
| `+0x12`, `+0x13` | his clip for each, from its `.SRA`; `FF`: none, he waits `+0x14` and one frame more |
| `+0x14` | the frame of his clip at which it happens |
| `+0x15` | bits `0x30`: `0x10` its clip plays once |
| `+0x18` u16 | what `+0x06` becomes: without `0x80` it works only once |
| `+0x1C` u16 | 1: he stands where its front is; 2: nobody can use it |

What he must hold is a set of bits:

| Bit | He holds |
|---|---|
| `0x1` | anything or nothing |
| `0x2`, `0x4`, `0x40` | the Soul Reaver of kind 1, 2 or 6, by his **abilities** and with full health |
| `0x200` | a torch that burns, or the Soul Reaver on fire |
| `0x400` | a torch that is out |
| `0x800` | his bare hands |

The Soul Reaver counts as bare hands too. The first way goes before the second.

| Object | Takes | Where a script waits for it |
|---|---|---|
| `srdoor` | `0x4` or `0x40` | `skinnr6`, `skinnr18`, `cathy3`, `pillars1` with the door of `pillars2` |
| `flamej` | `0x4`; a torch that is out | `aluka47`: the forge that sets the Soul Reaver on fire |
| `opndoor` | anything | `pillars1` |
| `mobelis` | anything | `out15`: the three obelisks |
| `mcat` | anything | `cathy7` |
| `stake_f`, `stake_l`, `stake_r` | his bare hands | `nightb3` |
| `babar` | a torch that burns | `fire4` |
| `msounda` | a torch that is out | `soundg5` |

**The marks.** When it happens, the object gets mark `object.79` if what it did is
that of the first way, and `object.7A` if it is that of the second; `srdoor` gets
both. Asking for a mark clears it. The script then moves the door.

**From the next room.** The object can stand in the unit behind a doorway. The door of
`pillars2` looks at `pillars1`, and the script that shuts and opens it is there
([other units](event-runtime.md)). He uses it from his side; the mark is left in its
unit. A weapon stuck in a wall is only taken out in its own unit.

## 4. How it looks (CONFIRMED)

The tuning of `sreavr` (`+0x1C`) is three lists of eight colours, one of each kind:
the blade, the narrow light and the wide light.

- **The lights** wind around a line as the bolts of the spells do
  ([particles](particles.md)): along bones 40 (128 long) and 39 (96), in 16 parts, 6
  and 30 to each side; and along the blade (380), in 4 parts, 18 to each side. The
  one of the blade of kind 1 is always `D3 FF FC`.
- **The blade** is 39 squares of the first sprite of `particle`. Half of a side goes
  from 78 down to 2, each lies a quarter of that further, and they wind 32 around the
  line at his hand and less towards the tip.
- All of it turns by 256 to 287 (of 4096) a frame.
- It grows from his hand in 16 frames and disappears at once.
- As it changes, a ring closes from 320 to nothing in 20 frames.

## Limits

- He does not **fight** with it yet: his blows are those of his bare hands, it does
  not kill vampires, and he keeps the idle clips of his hands.
- Its light does not shine on the room, and it makes no sound.
- Eggs (`eggsac`, `wcegg`) cannot be used until something in the game allows it; that
  is not read.
- `babar` and `msounda` follow the same rule but were not tried in their levels.
