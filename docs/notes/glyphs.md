# The powers of the glyphs

`src/engine/glyphs.rs`, `src/engine/frame/powers.rs`. A glyph gives an ability bit and
room for energy ([player-health](player-health.md) §5b). This is how he uses them and
what they do. Status: read in the binary and in the game's data (CONFIRMED) unless a
line says otherwise. `tools/py/glyph_powers.py` prints the tables.

## 1. The seven powers

| Place | Power | Ability bit | Costs | Wave goes to | A frame |
|---|---|---|---:|---:|---:|
| 1 | force | 18 | 1 | 5120 | 512 |
| 2 | stone | 19 | 2 | 6400 | 320 |
| 3 | sound | 20 | 4 | 5120 | 256 |
| 4 | water | 21 | 6 | 6400 | 256 |
| 5 | fire | 22 | 8 | 5120 | 256 |
| 6 | sunlight | 23 | 10 | 9600 | 256 |
| 7 | the shift between the realms | 24 | 0 | - | - |

The data block of the `glphicon` object has the costs (bytes from `+0x04`), the sizes
(`i16` from `+0x0C`) and colours for the light of a pad (from `+0x1C`).

## 2. The ring

- The button of the glyphs opens a ring over him, and closes it. The world stands
  still meanwhile.
- It opens at place 7. Left and right turn it to the next power that he has:
  `0x249` for each place, `0x40` a frame, and only when it is nearer than `0x40` to
  where it goes.
- Action uses the power if he has it and its energy, and no wave goes on. Otherwise
  a sound says no, and the ring stays.
- In the spectral realm and while he swims only the shift is allowed.
- Sounds: `0x11` opens, `0x0F` closes, `0x12` turns, `0x10` refuses.

## 3. What he does

The table at `+0x20` of Raziel's data block has a list of records for each power,
in the order shift, force, stone, fire, sound, water, sunlight:

| Offset | Meaning |
|---|---|
| `+0x00` | his clips, as in the other tables of gaits |
| `+0x04` | the next record, or 0 |
| `+0x08` `i16` | how it ends: 1 with its clip, 2 after a time |
| `+0x0A` `i16` | that time, in frames |
| `+0x0C` `i16` | speed, `0x1000` is 1. Clip 194 goes at 1.98 and 195 at 1.24 |

| Power | Clips |
|---|---|
| force | 112, 194 (30 frames), **195**, 196 (30 frames) |
| stone | **113** |
| sound | **179** |
| water | 218, 219, **220** (15 frames), 37 |
| fire | 114, 201, **202** (15 frames), 37 |
| sunlight | 111, **206** (15 frames), 208 (20 frames), 37 |
| shift | 181 |

In the bold one an effect of type 8 ([particles](particles.md)) lets the wave go. The
energy goes then, not before. What he holds is not seen until he is done, and nothing
hurts him.

## 4. The wave

It begins at his feet and does its work once on every monster of his realm that it
comes to, if that is less than 7/8 of its whole size above or below him. Walls do not
stop it. The speed falls by half a unit a frame. The wave of stone also shakes the
camera: 60 frames at half strength.

| Message | What a monster does |
|---|---|
| force `0x80001` | it is lifted by 120 and flies away from him as when he throws it (100 across, 70 up), so walls, spikes and fire do their work ([vampire-deaths](vampire-deaths.md)) |
| stone `0x80002` | state 30: it stands as stone for 7000 ms and turns back in the last 1000. Only a blow with a weapon, or the end that the Soul Reaver gives, does anything: it dies |
| sound `0x80003` | with the byte `+0x3C` of its variant: no health left, clip `0x2B`, stunned |
| water `0x80004` | with the byte for water, and not a human: it writhes (clip `0x1B`) as long as it would lie stunned, and gets up |
| fire `0x80005` | with the byte for fire: it burns to death, humans too |
| sunlight `0x80006` | not a human: it burns to death, also the adults that walk in the sun of the world. A human only notices him |

- The byte for sound is 1 in `skinner`, `ronin`, `wallcr` and `aluka`, 2 in
  `morlock`, 0 in the others.
- `aluka` has no byte for water, so water does nothing to it.
- The bosses ignore all of them. Humans feel force, stone and fire.
- Fire also burns the two objects with the flag `0x4000` at `+0x06` of their physical
  record: the eggs `eggsac` and `wcegg`.

## 5. In the engine

- `Ring`, `Rite` (what he does) and `Wave`. The light of the wave is a ring of
  [particles](particles.md) §6 with its own numbers.
- `FrameState::tick_ring` runs before everything else of a tick, and ends the tick
  while the ring is open.
- `MonsterBrain::enchant` is the table of §4. `Shine::stone` makes a body grey.
- `--input-script` has the button `glyphs`.

## Limits

- The clip of the shift comes after the shift has begun, as there. The `shift` button
  of `--input-script` still shifts without it.
- The hum while he uses force and sound, and the light on a monster that water, fire
  or the sun reaches, are missing.
- A pad through XInput has no light, so the colours do nothing.
- The remaster also has a shortcut for each power while the button of the glyphs is
  held. The names of those buttons are not known yet.
- A wave does not go into the next unit.
