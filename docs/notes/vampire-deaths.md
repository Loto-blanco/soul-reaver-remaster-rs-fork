# Vampires killed by the world

A vampire with no health is only stunned (`monster-combat.md` §8). It dies when
the world reaches it, usually after Raziel throws it (`vampire-grab.md`). This
note covers what each monster fears, the death that follows, and the water,
which is reproduced. Read from the PC binary; the names are those of KAIN2
(`MON_CheckEnvironment`, `MON_DefaultMessageHandler`, `MON_GeneralDeath`).

## 1. What each monster fears (CONFIRMED)

Each variant has four bytes:

| Offset | Byte |
|---|---|
| `+0x38` | sun |
| `+0x39` | fire |
| `+0x3A` | water |
| `+0x3B` | impaling |

The census prints them (`vulns=sun/fire/water/impale`).

| Monster | Sun | Fire | Water | Impaling |
|---|---|---|---|---|
| `skinner` (variant 0) | 2 | 2 | 3 | 2 |
| `skinner` (variants 1, 2) | 0 | 2 | 3 | 2 |
| `morlock` (variant 0) | 2 | 2 | 3 | 2 |
| `morlock` (variants 1, 2) | 0 | 2 | 3 | 2 |
| `ronin`, `wallcr` | 2 | 2 | 3 | 2 |
| `aluka` | 2 | 2 | 0 | 2 |
| `hunter`, `vlgra`/`b`/`c`, `wrshp` (humans) | 0 | 2 | 2 | 0 |
| `sluagh`, `vwraith`, `soul`, the bosses, `kain` | 0 | 0 | 0 | 0 |

## 2. The message (CONFIRMED)

The world posts `0x100000C` with `0x10` (water), `0x20` (fire) or `0x40` (sun).

- A thrown monster (state 11) carrying a flag ignores it. Here every thrown
  monster ignores it (INFERRED). Fire is also ignored under another flag.
- By the monster's byte for that cause:
  - 0: nothing;
  - 1: state 17, whose entry and state are empty;
  - 2 or 3: state 16, the general death.

## 3. The general death (CONFIRMED)

State 16's entry, for the world's causes:

| Cause | Clip | Falls over after |
|---|---|---|
| water | `AGONY` (`0x1B`) in a loop | 3000 ms |
| fire, sun | `AGONY` in a loop; a human plays `FALLOVER` (`0x24`) at once | 2000 ms |

- When the time has passed, it plays `FALLOVER` once. When that ends it is dead
  (state 23), and the dead state's entry births its soul (`souls.md`).
- A vampire's soul carries the default `0x1000`.
- The entry also does these, which are not reproduced:
  - a sound (35) in water;
  - a glow and five flames when burning;
  - unlinking from Raziel's hand.

## 4. The water (CONFIRMED, the point INFERRED)

The monster's additional-collide function runs `MON_CheckEnvironment` every
frame:
- not in state 29 (impaled on terrain);
- not for a model flagged `4`.

It runs the swim check, with depths 256 and 160:
- The monster is in the water while its bone 1 is at or under the unit's water
  surface.
- In the water it posts `0x100000C` with `0x10`. It is gated by a mask that
  is not read here; it is taken to be the water byte (INFERRED).

The engine reads bone 1's rest height from the model (`MonsterMoves.pelvis`).
It checks material monsters while the world is not morphing, like Raziel's
deep water (`water.md`).

## 5. Sun and fire (CONFIRMED, not reproduced)

Out of the water, the check reads the flags of the terrain group under the
monster:
- `0x80`: water;
- `0x20`: fire;
- `0x40` or `0x10`: sun;
- `8`: shade, no sun.

The sun also needs:
- either the unit's flag `2` (`unitFlags`, file `+0xCC`, set in 47 units) or
  the group's sun bit;
- and a time of day other than night (1900). With a global flag clear, the
  time of day is always 725.

Touching a face of such a group, or an object whose data has fire, sun or
water bits, posts the same message.

This is not reproduced: units such as `nighta1` carry the flag, and the
condition that keeps placed vampires alive in them has not been found.

## 6. Impaling markers (CONFIRMED)

The spikes are `marker` records carrying the flag `0x8000` (108 in the
archive).
- In every shipped unit their tilt is 0: a spike out of a wall, facing along
  its rotation.
- A marker that holds a body loses the flag until the body is gone, so it
  takes no other.

**The aim.** A throw or a drop of a vampire (not a human) first looks for a
free marker. It measures from the monster's widest body sphere, using each
variant's six spike values (file `+0x42`, all monsters alike):

| Value | Shipped |
|---|---|
| nearest and farthest | 640 and 3200 |
| widest turn | 300 |
| slowest and fastest across | 90 and 500 |
| fastest up | 200 |

- The marker must be between the nearest and farthest distance.
- The throw's direction must be within the widest turn of the marker.
- An upright marker (tilt within `0x80` of a quarter turn back) is fallen on
  at the slowest speed.
- Another marker must face the body within the widest turn. Then the fastest
  speed is used, and less for a marker tilted down.
- When falling to the marker needs less speed, the speed drops to that.
- The upward speed is the one that reaches the marker under the throw's
  gravity (-8 a frame). Past the fastest up, the marker is skipped.
- The body flies straight at it. An upright marker turns the body to 0;
  another turns it to face back.
- With no marker found, the throw is the usual one (`vampire-grab.md`).

**The impaling.** Flying, when the body lands, or hits a face of the level,
within three radii of its widest body sphere of a free marker:
- `0x100001C` puts it in state 29.
- Its bone 3 goes to the marker's point, and it turns as the marker is.

**State 29:**
- it plays clip `0x20` on a level marker (tilt within `0x2AA`), else `0x1F`,
  once;
- when the clip ends it is dead and its soul comes out;
- without a soul, the body fades for 4096 ms and the marker is freed.

## 7. In the engine

- `MonsterMoves` reads `Spikes` and the bone 3 rest position (`impaled_at`).
- `grip::aim` is the aim.
- `FrameState::throw_monster` tries the unit's free markers first.
- `FrameState::impale_on_marker` runs when a flying body lands or is blocked.
- `MonsterBrain::impale` is state 29. The body goes 246 ticks after its clip
  ends, and the marker with it.
- `MonsterMoves` reads `Vulns` and the bone 1 height.
- `MonsterBrain::exposed` is the message.
- `DYING` with a cause runs §3.
- `FrameState::tick_monsters` checks the water after each monster's step.
- Tests:
  - `the_water_kills_a_vampire_that_writhes_falls_and_gives_its_soul`;
  - `a_burning_human_falls_over_at_once_and_a_harmless_world_does_nothing`;
  - `in_flight_the_water_does_not_reach_it`.
- Tests (spikes):
  - `a_throw_toward_a_spike_is_aimed_to_fall_on_it`;
  - `a_spike_too_near_far_or_aside_is_not_aimed_at`;
  - `on_a_spike_it_dies_when_its_clip_ends_and_its_body_goes`.
- Headless `chapel4`, with a temporary probe that stunned a `morlock` 1500 from
  a wall marker and threw it at it:
  - the throw was aimed (147 across, 87 up);
  - it hit the wall by the marker and hung there with its bone 3 at the
    marker's point;
  - clip `0x20` played, its soul came out, and its body went after about
    4 s.
- Headless `fill1`, with a temporary probe that put a `morlock` 400 under the
  water:
  - it writhed 3 s, fell over, lay dead after about 6.6 s, and its soul came
    out;
  - no other monster of the unit died.

## Limits

- The sun and fire are not reproduced (§5). Impaling with a held weapon
  (state 7) is in `weapons.md` §6.
- Not reproduced:
  - throws aimed at sun, fire or water objects;
  - a soul that is never born, which fades the body;
  - the marker's tilt on the body (it only turns).
- The monster sinks and floats by its own physics in the original. Here it
  stays where it is.
- Bone 1 is taken at rest, not animated.
