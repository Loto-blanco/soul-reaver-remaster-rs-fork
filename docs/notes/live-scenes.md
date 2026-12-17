# live-scenes - the scenes of the levels, played by the simulation

A scene is an event signal with a negative control word. 61 levels have 156 of
them. They are ordinary scripts: they take the player, move him, place the camera
and speak, and give everything back. So the simulation runs them, like any other
script (`event-runtime.md`), and the window only shows and plays what they ask.
They run the same with `--headless`.

## How one starts and goes on

- Another script starts a scene (`event N.1A`). The control word `-1` starts
  nothing: the introduction of `under1` begins because a monitor of
  that level starts it when the level is loaded. Eleven scenes have no script in
  their own level that starts them.
- The exception is the levels that are only a movie (`MOVIE1` to `MOVIE6`): the
  game itself starts their `-1` scene when it loads them.
- The parts of a scene run one after another. A part waits until its condition is
  true; the turn passes to the next as soon as its action starts, not when it
  ends. `pillars9` walks Raziel to a mark in the first part, and the second one
  waits for him to be there.
- To start a scene that still runs does nothing.
- An action waits with `game.31(n)`, 2n ticks. A voice (`game.76`) waits for the
  line before it, and `game.A8` for the end of the last one, so the voices set the
  pace: their length is read from the voice files of the game.
- `0x1F` lets an action run only once.

## What a scene orders

| Order | What it does |
|---|---|
| `player.4E` / `4F` | take the player from the pad / give him back |
| `player.4C` / `4D` | put him at a place / facing an angle, at once |
| `player.50` / `7B` | turn to an angle / toward a place, 256 (of 4096) a frame |
| `player.4B` | walk to a place: clip 123, 16 units a frame |
| `player.72` | go to a place with the clip he plays: 16, 35 or 60 units a frame for clips 123, 124 and 2, none for the rest |
| `player.1D.65` / `1E` / `66` | whose clips / which clip / frames to blend |
| `player.1D.2A` / `29` / `0D` | play it over and over / once |
| `game.42.44` / `45` | the path of the camera / of the place it looks at |
| `game.42.49` | what it looks at without a `45`; the player if nothing is said |
| `game.42.10 = 5` | start the shot, from the start of its paths |
| `game.42.48` | back to the camera before the shots |
| `game.42.68` / `69` | roll at once / in so many ticks |
| `game.42.75` | the shot is at the end of its paths |
| `game.52` / `51` | stop the monsters / let them go |

He has arrived when he is within two frames of the place. The camera looks at a
place that follows the real one by an eighth each tick; without `45` it watches
352 over the feet of the player, or 512 over another object.

## The whole picture

- `game.4A(10, n)` is a fade of |n| frames. With n < 0 the picture goes to black
  and stays black; with n > 0 it comes back from black. The grey level is
  subtracted from the colours as they are shown, not blended with them.
- `game.4A(11, n)` draws nothing in this version: n < 0 hides the health display
  and forbids the pause, n > 0 allows them. It takes the place of a fade that
  runs, so it also ends a black picture.
- `game.42.5D(a, b)` shakes the eye for a frames: b percent of one of 16 random
  offsets (-128 to 127 on each axis), the next one each frame. A second order
  while it shakes keeps the longer time and the larger strength. The original
  draws the offsets when it starts; here they are always the same.
- `game.42.43 = n` is how slowly the camera goes to the next shot. With 0 it cuts.
  Otherwise the eye and the look go a quarter of the way each frame, at most
  4096 / n units, and the paths of the shot start when both are within 8 on each
  axis. The camera behind the player leaves an 8.

Fades and shakes belong to `src/engine/picture.rs`, the way to a shot to
`src/engine/scenes.rs`.

## Checked

Every one of the 156 scenes was started by itself. 155 come to their end;
`train9 -6` waits for that level to be loaded again, in its own script. A few
leave the player held or the camera fixed at the end because another scene
gives them back (`huba4`), or because the level's own scene runs at the same time
(`pillars9`).

## Limits

- Not done: the angle of the camera afterwards (`09`), the first frame of a clip
  (`28`), turning the head (`53`/`54`), sounds, and everything that other
  characters do (`obj.1D`, `4C`, `4D`, `4E`, `4F`).
- A shot that starts from the camera behind Raziel goes from its usual place, not
  from where the mouse turned it. Back from a scene the camera cuts.
- `chrono1 -5` ends in black on purpose: `game.91` then ends that part of the game,
  which is not done, so the picture stays black there.
- The camera behind Raziel does not avoid walls yet. After a scene that leaves
  him next to one (`pillars9`) it can be inside.
- About 84 shots name a path of a neighbouring level; their camera stays at the
  place of the object.
- Subtitles are only shown with `--cutscene <TOKEN>`, which keeps its own player.
- Two scenes (`cathy55`, `nighta4`) stop an action where it counts in a variable of
  a level that is not loaded.
