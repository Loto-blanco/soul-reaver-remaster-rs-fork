# particles - flames, smoke and souls (2026-12-18)

Objects throw particles: small squares that face the camera and add their
light to the picture. Fires, torches, souls, dust and the health pick-ups all
work this way. Read from the PC game and its data.

## 1. What an object starts with

| Object header | Meaning |
|---|---|
| `+0x36` u16 | how many effects it has |
| `+0x38` u32 | pointer to them, 4 bytes each: a type and three arguments |

| Type | Effect | Arguments |
|---:|---|---|
| 1 | a torch (§4) | bone |
| 5 | an emitter of the shared table (§2) | entry, bone if not 0, frames it works if not 0 |

The other types, read only as far as how they start:

| Type | Effect |
|---:|---|
| 2, 3, 7 | glows |
| 6, 14, 15, 16, 18 | entries of the other tables of `particle`; what they draw was not read |
| 12 | an emitter of the table, its box taken from the object's placement |
| 17 | the object breaks into pieces (`weapons.md` §10) |
| 4, 9 | nothing |

Types 8, 10, 11, 13 and 19–21 were not followed.

A weapon that burns starts its effects when it is lit and ends them when it
goes out. `tools/py/effect_census.py` lists the effects of every object, and with
an object's name it decodes its emitters.

## 1b. Effects that start later (CONFIRMED)

- **Clips.** An event of type 1 in the list of a clip (`sra-anim-list.md` §6b)
  holds the same four bytes as an effect of the object. Raziel has 207 of them in
  28 clips, mostly for his glyph spells and the Soul Reaver. `tools/py/clip_effects.py`
  lists them all.
- **Scripts.** Object attribute `0x37` starts the effect with that number in the
  object's own list, or all of them without a value. 17 units set it, 235 times:
  explosions (`comblst`), the burning beams of `skinnr1` (`skplank`), the blood of
  the mashers of `skinnr9`.

Started this way, an emitter also works when `+0x02` of its entry is 0. It ends
after its time, or with its object. While the object is hidden it throws
nothing, but its time goes on.

## 2. The shared table

The object `particle` of `BIGFILE.DAT` holds it. Its object data (`+0x1C`)
starts with eight pointers. The first is the table of emitters, `0x30` bytes
each:

| Offset | Type | Meaning |
|---|---|---|
| `+0x00` | i16 | size: half of the side is size + 1 |
| `+0x02` | i8 | 1: it works from the start; 0: something has to start it |
| `+0x03` | i8 | 0 free, 1 repeats the moves of its bone, 2 appears between two bones, 3 a streak |
| `+0x04` | i16 | spread about the bone, on each axis |
| `+0x06`, `+0x07` | i8 | bone, and the other end for 2 |
| `+0x08` | i16×3 | speed a frame |
| `+0x0E` | i8 | 1: red and blue change places in the spectral realm |
| `+0x0F` | i8 | not 0: the speed is exact; otherwise each axis takes from −1 to 1 of it by chance |
| `+0x10` | i8×3 | added to the speed every frame |
| `+0x13` | i8 | 0: the sprite is of `particle`; otherwise of the object itself |
| `+0x14`, `+0x18` | u8×3 | first and last colour; 128 leaves the sprite as it is |
| `+0x17`, `+0x1B` | i8 | model and sprite (§3); sprite −1 is none |
| `+0x1C` | i16 | frames the emitter works, −1 for ever |
| `+0x1E` | u8 | frames a particle lives |
| `+0x1F` | i8 | not 0: it hangs from the object that holds this one |
| `+0x24` | i8 | particles a frame; −n is one every n frames on average |
| `+0x25` | u8 | sway of the height where they start, 0 to 4 |
| `+0x26` | i16 | taken from the scale every frame |
| `+0x28` | i16×3 | offset from the bone |
| `+0x2E` | i16 | first scale, 4096 is 1.0 |

A frame is 1/30 s. A particle dies at the end of its life or when its scale
reaches 0. Its colour goes evenly from the first to the last. `+0x20` and `+0x22`
are copied to the emitter but do not reach its particles.

## 3. Sprites

A sprite is a 16-byte face record (`object-textures.md`). The second face of
the model points at its own record, and sprite `n` is `n + 1` records after that
one. Only the corners of its square count.

Every particle adds its light. With bit `0x40` of its attribute word (`+0x06`)
it adds a quarter, with `0x20` alone all of it. Nearly all flames have the second.

## 4. The torch

It has no entry. Two emitters use sprites 0 and 1 of the torch's own model 1:
size 48, life 16, shrink 100, orange (`F0 40 00`) to black, rising by 1.

| | Spread | Speed | Count |
|---|---:|---|---|
| flame | 16 | 48, 32, 56 | one every 5 frames |
| core | 8 | 24, 16, 16 | one a frame |

A third throws a spark a frame with sprite 1 of `particle`: size 10, spread 20,
speed 128, life 15.

The flame repeats 110/128 of the moves of the torch, so it lags. When that is
41 or more in a frame, it stops rising and loses 3/2 of the way in scale: a
swing makes the flame smaller.

## In the engine

`engine::flames` reads the effects and moves the particles, `scene::Sprite` is
one in the picture, and the renderer draws them after everything else: hidden by
what is nearer, hiding nothing, added in the values that are shown. Only the
window has them, so the simulation and its digests do not change. The units seen
through doorways have theirs. A unit that comes into sight starts with a second of
fire already done.

The events of the clips come with the poses (`ActorPose::events`), and the orders
of the scripts as `CastOrder::Effect`. `Burning::started` keeps what they started,
also while its unit is out of sight.

## Check

Rendered without a window: the fires of `stone10` and `tomb1`, the campfire of
`out1` with its smoke and the souls of `oracle10`.

## Limits

- Streaks (`+0x03` = 3), effects that a blow starts and the types other than 1, 5
  and 17 are missing. 17 only works for weapons.
- The original's fog on particles was not read. Here they fade with it.
- A sprite without `0x20` and `0x40` is solid in the original. None was looked
  for.
