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
| `train3` | jumping and gliding (advice 5 to 7). The way out is 2560 over the floor below it | his way up not found yet |
| `train4` | he walks through, begun in that room | works |
| `train5` | two sluagh. The way out opens when both are eaten. Advice 8 to 10 is about the fight | the way out is shut as it should; the fight is not tried |
| `train6` | the way out is a level over the floor he gets to | his way up not found yet |

"Not found" is about the search (`tools/py/find_way.py`): it may be the search
or the engine.

A room begun with `--unit` puts him in the material realm, except in `under*`.
In a new game he is in the spectral one up to here, so begin those runs with
`shift:1`: some walls are only there in one realm.
