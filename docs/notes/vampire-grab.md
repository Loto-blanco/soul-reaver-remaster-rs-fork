# Grabbing and throwing a stunned monster

Bare hands only stun a vampire (`monster-combat.md` §8). To finish it,
Raziel takes it while it is stunned and throws it.
- Into water, sunlight, fire or onto spikes, it dies. That part is the next
  step.

KAIN2 has `MON_GrabbedEntry`, `MON_Thrown*`, `MON_Impact*`,
`MON_LandOnFeet*` and `StateHandlerGrab` only as stubs. This is read from
the PC binary. The monster states are the KAIN2 `MonsterState` numbers.

## 1. Taking it (CONFIRMED, the arc INFERRED)

- The attack button goes through `StateHandlerDecodeHold`. With an engaged
  grab target and nothing in his hand, the button posts `0x1000002` instead
  of an attack.
  - The data is 1 when the target's query 0 is negative, that is when it is
    stunned. With 0, the monster only notes it.
- The target is taken when it is:
  - within 640 across;
  - within 256 in height;
  - in front of him. His senses test an arc of `0x555`; we read it as a third
    of a turn centred on his facing (INFERRED).
- `MON_DefaultMessageHandler` on `0x1000002` with data:
  - the player becomes its enemy;
  - it goes to state 10.

## 2. His grab state (CONFIRMED)

- His data block's pointer at file `+0x14` is a table of throw records. The
  seventh is a held monster's: `57, 6, …, 10`.
  - He plays clip 57 with blend 6 (section 2 stands, clip 0 with blend 3).
  - When it ends, clip 55 loops with blend 3: he holds it.
  - Byte 9 (10) is the blend back to the idle state.
- A blow that lands on him makes him let go: it falls at power 10.
- The attack button while he holds it throws it at power 100 (the binding is
  INFERRED; the original posts the throw from its pad decoder).
- The stick turns him while he holds it (INFERRED).

## 3. The monster

**State 10, in his grip:**
- action 4, then action 14 (struggling) in a loop;
- it faces him;
- it breaks free when its combat block's `+0x08` ms have passed (state 14,
  action 15, then it fights on).

| Monster | Grip (variant 0 / others), ms |
|---|---|
| `skinner` | 6000 / 5500 |
| `ronin` | 7000 / 6500 |
| `wallcr` | 4000 / 3500 |
| `morlock` | 3000 / 2500 |
| `aluka` | 5000 / 4500 |
| `hunter`, `wrshp` | 6500 |
| `vlgra`, `vlgrc` / `vlgrb` | 7000 / 8000 |
| bosses | 4000 |
| `sluagh`, `vwraith`, `kain` | 0: never taken |

**`0x1000003`, the throw:**
- across at the power along his facing, up at 50;
- falling by 8 a frame;
- it turns back toward him;
- state 11, action 16 in a loop.

**State 12, against a wall:** action 17, `0x3000` damage, then it falls.

**State 15, landing:**
- action 21 after a throw, otherwise action 18;
- a hard landing hurts by its fall speed (per frame):

| Fall speed | Damage |
|---|---|
| -101 or slower | 0 |
| -102 to -246 | `0x1000` |
| -247 to -349 | `0x2000` |
| faster | `0x3000` |

- Without health afterwards it is stunned again; otherwise it fights on (13).

## 4. In the engine

- `grip::Grip` is his state, and `PlayerMoves.grips` reads the record.
- `grip::Flight` is the throw.
- `MonsterBrain::grab`, `throw`, `hit_wall`, `land` run states 10, 11, 12,
  14 and 15.
- `FrameState::tick_grip`:
  - takes a stunned monster on the attack button, before the attack;
  - holds it 200 in front of him.
- `FrameState::tick_flights` moves the thrown body:
  - a wall stops it and it drops;
  - the floor lands it.
- Tests:
  - `a_stunned_vampire_in_his_grip_breaks_free_after_its_time`;
  - `thrown_against_a_wall_it_is_hurt_and_lands`;
  - `a_throw_flies_about_twelve_hundred_across`.
- Headless `skinnr1`, with a temporary probe that stunned a `skinner` in
  front of him:
  - he took it; clip 57 then 55;
  - the button threw it 1250 across, up to 136 above the floor;
  - it landed, rolled with its clip, and was stunned again.
- Headless `fill1`: a blow landed on him while he held a stunned `morlock`, and it fell at power 10 (the drop).

## Limits

- Not reproduced:
  - deaths by sun and fire (the water and spikes kill: `vampire-deaths.md`);
  - impaling with a held weapon;
  - throwing objects.
- Before the throw, the original aims at a nearby impaling marker (reproduced,
  `vampire-deaths.md` §6) or a sun, fire or water object (not reproduced).
- He holds it 200 in front of him (INFERRED), not from his hand. The hold
  clip plays on two sections; the original keeps section 1 on the grab's
  last frame.
- The flight's travel is truncated to whole units each tick.
