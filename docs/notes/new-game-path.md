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
| `train5` | two sluagh. The way out opens when both are eaten, two high steps up. Advice 8 to 10 is about the fight | works |
| `train6` | a step with a high jump, a pit he walks through in the spectral realm, and a last ledge | works |
| `train7` | a scene, the portal, his first shift to the material realm, and another scene (long: some 6000 ticks) | works |
| `train8` | a jump over the pool, a scene, and the door, which he pushes open | works |
| `train9` | a glide over the water, a scene, and two vampires that claws only stun: thrown into the water or onto the spikes they die. That opens the doorway, 1920 up. The block goes four squares east and six south, under it | works |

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

## The block of `train9`

From the west of the block, with both vampires beaten:

```
-8279/1548:200,-7600/1548:5,wait:5,action+-3000/1548:600,action+-3000/1548:330,wait:120,
-5700/2250:120,-5079/2250:120,-5079/1000:60,wait:5,action:60,action+-5079/-9000:800,wait:60,
-5079/-9000:20,wait:20,crouch:20,crouch+jump:20,wait:60,-5079/-9000:120,wait:20,
crouch:20,crouch+jump:60,wait:50,-5079/-9000:60
```

The first push waits for a scene that shows the block. The fight before it was not
written by hand: `tools/py/win_fight.py` looks for steps that win it, since the
vampires heal, and the other one makes him drop the one he holds.
