# The advice on the screen

The short lines of the tutorial ("hold this to feed"). `engine::hint` has them.

| Fact | Class |
|---|---|
| `game.8E = n` shows advice `n`, over any other. `game.9D` reads the one on the screen, `-1` without one | CONFIRMED |
| `game.9C = n` takes `n` away, but only once it is all in | CONFIRMED |
| It takes 15 frames to come in and 15 to leave | CONFIRMED |
| It also leaves when a scene takes Raziel and when he goes to another unit | CONFIRMED |
| Its text is line `181 + n` (from 0) of `TEXT/<language>/STRINGS.TXT`. There are 55; a number past them gets the last, which says it is wrong | CONFIRMED |
| In a text, `\|` starts a new line and `@ACT` with a letter is the key of an action | CONFIRMED |
| On a screen of 240 lines it slides from line 252 to line 200, centred, over a dark strip with pointed ends | CONFIRMED |
| Its serif letters ([menus](menus.md) §2) have size 0.5, on a base line 9 under that. The strip is 32 + 1.6 times their width, 14 high and 19 longer at each tip, and halves the picture twice | CONFIRMED |

## Keys

The original writes the key that the player chose, between brackets. Here it is the
key of our window.

| Letter | Action | Key |
|---|---|---|
| `0` `1` `2` `3` | the four directions | `W` `D` `S` `A` |
| `4` | jump, glide, swim | `Space` |
| `5` | use, attack | `E` |
| `6` | feed | `V` |
| `7` | grab, throw, aim | `X` |
| `9` | crouch | `C` |
| `C` | shift, cast | `Q` |
| `A` `B` `D` | look around, face an enemy or sneak, turn the camera | none |

`1` and `3` always come together, so which one is right and which one left is
INFERRED.

## Limits

- An advice about an action without a key is not drawn. The scripts still see it.
- `7` also grabs monsters in the original. Here `E` does, so that advice names the
  wrong key.
- The code itself shows three. The one about shifting is there: by a portal, in the
  spectral realm, until he has shifted at one. Casting and going through gates are not.
