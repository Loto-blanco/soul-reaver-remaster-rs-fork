# follow-camera - the camera that follows Raziel, and his stick

Status: CONFIRMED where nothing else is said. Angles are 4096 per turn, times
are frames of 1/30 s.

## 1. Why it is part of the game's logic

While a direction is held, the angle Raziel turns to is the angle of the stick
**plus the yaw of the camera**. So "up" is always away from the camera. Without
a direction the last target stays. How fast he turns is in
`player-physics.md` §5b.

The camera therefore lives in the simulation (`engine::follow_camera`), it
moves once a tick, and a headless run has it too. A replay gives the same path.

## 2. Where it stands

| | Value |
|---|---|
| Distance to the point it looks at | 2250 |
| Tilt | 57 (5°), from above |
| Point it looks at | 352 over his feet |
| Lens | projects from 320 units onto a picture 240 tall (41° from top to bottom) |

The eye is the focus point moved back by the distance, against the yaw and up by
the tilt. The same lens serves the scenes.

## 3. How it moves

- **It is dragged.** While he moves, it turns to where he is seen from the eye:
  three quarters of the difference. It does not turn to his back. Running
  sideways makes it swing round slowly, and running at it leaves it looking at
  his face.
- **After 10 s without moving or turning** it goes round behind him, 32 per
  frame. When the player has turned it himself it stays where he put it.
- **Yaw** closes half of what is left, at most 160 per frame (a quarter and 32
  while it goes round behind him).
- **The focus point** closes a quarter of the gap. Its speed limit follows the
  gap, with a slack of a hundredth of the distance (20 or more).
- **Height** closes a quarter, limited to a sixth of the gap on the way up. On
  the way down it waits until he lands or falls below where he stood, so a jump
  does not shake it.
- **Walls** shorten the distance at once (half of the difference, at most 512
  per frame) and it grows back slowly (an eighth, at most 64).
- **Looking ahead**: while he runs across the picture (between 35° and 140° from
  the direction of the view) the picture turns up to 80 toward where he goes.
  The stick does not notice it.

- **Scripts** move it, mostly after a scene: `game.42.47` is the distance (512 to
  4096; 1600 and 1200 are the most common), `game.42.46` the degrees it looks
  down, `game.42.09` the degrees of its yaw, `0` along world `+Y`. With
  `game.42.43` at 0 it is there at once, otherwise it goes there little by
  little. It stays so, also in the next levels, until a script changes it.

## 4. In the engine

- `FrameState::follow_player` starts it, for the window and for headless runs.
  A frame without it reads the stick in the axes of the world; tests use that.
- It starts right behind him: when a level opens, after a warp, and when he is
  more than 8000 away. A doorway only shifts its coordinates.
- While a scene has its own camera, the stick is read from that one. Afterwards
  this one goes on from there.
- The mouse and the right stick of a pad ([pad](pad.md) §4) turn it. `--cam-distance` and `--cam-height` choose
  another place.

## 5. Not the same yet

- How it keeps away from walls is ours (INFERRED): three lines from the focus to
  the eye, and 120 units of room. The original also looks for a free view by
  turning to both sides.
- There is no button to put it behind him, and no closer or farther presets.
- The other modes that scripts ask for are only recorded.
- In the water it changes as the original's does (`swimming.md` §5).
