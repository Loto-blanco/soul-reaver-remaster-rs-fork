# The compass

In the upper left corner of a running game. `src/engine/compass.rs` has what it
shows, `src/engine/display.rs` draws it.

| Fact | Status |
|---|---|
| Its middle is 40 points from the left and 40 from the top. A point is 1/240 of the height | CONFIRMED |
| Its picture is `TEX/34000.DDS`. Left half: a ring with the four letters, over 24 points to each side. Right half, mirrored: an arrow, 16 to each side, that does not turn | CONFIRMED; which file: OBSERVED |
| The upper half of the picture is for the material realm, the lower one for the spectral realm | CONFIRMED |
| Both are drawn at 252/255 | CONFIRMED |
| The ring turns with the angle of the camera, clockwise | CONFIRMED |
| That angle is where the camera looks and a quarter more: north is up when it looks down the second axis. The sides of the sounds use the same angle, and only fit this way | INFERRED |
| Over them, in the spectral realm, a light: (0, 140, 100) in the middle and nothing at its edge. Eight points: 19.2 to each side, 12 up and down, 14.4 and 9 between them | CONFIRMED |
| In a shift the ring changes at 250 of 1000. The light goes to the new one with a curve: each frame keeps `1 - (2t)^3 / 2` of the difference, and over the middle `(2 - 2t)^3 / 2` | CONFIRMED |
| It is hidden with the health ([notes](player-health.md) §5c), in a pause, and when the option is off | CONFIRMED |

It also fades while the weapons and glyphs are chosen. The engine does not have
that menu yet.

That the option begins on is ours.
