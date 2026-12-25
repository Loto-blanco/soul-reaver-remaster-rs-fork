# The first rooms of a new game

What the engine lets him do from `under1` on, played headless with
`--input-script` in one single run, and what each room asks for. Not played by
hand, and not compared with a recording of the original.

| Room | What happens | Status |
|---|---|---|
| `under1` | the opening scene walks him to the doorway of `under2` | works |
| `under2`, `under4` | he walks through | works |
| `under3` | the entry scene, then the warp gate platform wakes the gate | works |
| `train1` | he walks through | works |
| `train2` | advice 4, the soul, and the way out opens when he is full (`player-health.md` §5b). Before that it stops him | works |
| `train3` | jumping and gliding (advice 5 to 7). The way out is 2560 over the floor below it | works: jumps, high jumps, ledges and two glides (below) |
| `train4` | he walks through, begun in that room | works |
| `train5` | two sluagh. The way out opens when both are eaten. Advice 8 to 10 is about the fight | the way out is shut as it should; the fight is not tried |
| `train6` | a step with a high jump, a pit he walks through in the spectral realm, and a last ledge | works |

## The ways up

Both were shut by the engine, not by the search:

- In `train6` the surface of the water over the pit stopped his head
  (`terrain-groups.md`).
- In `train3` "ahead" on a ledge was a fixed button. The original measures the
  stick from his own facing (`ledges.md`), so with the stick toward the wall he
  now pulls himself up from any side.

They can be run again with places instead of buttons
(`engine-render.md`, "Player movement diagnostic"). `train6`:

```
shift:1,-12500/-15200:300,-11000/-15200:100,crouch:20,crouch+jump:20,wait:60,-9000/-15200:280,jump:3,wait:40,-7000/-15200:300
```

`train3` climbs by floors at -4485, -3830, -2262, -1622, -35 and 1555: every step
is within a high jump and a ledge (1720). At -2259 he glides over a gap. At the top
advice 7 comes with a scene that holds him; then he glides west to the way out at
305, from the edge at `x` 1078.

A room begun with `--unit` puts him in the material realm, except in `under*`.
In a new game he is in the spectral one up to here, so begin those runs with
`shift:1`: some walls are only there in one realm.
