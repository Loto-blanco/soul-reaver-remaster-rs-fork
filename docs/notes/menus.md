# The title and the main menu

What the original shows before a game, and how the engine does it. Everything
is read from the user's own install: `PIX\*.DDS`, `TEX\FONT*.DDS`,
`TEXT\<language>\STRINGS.TXT` and `COMMON.TXT`, and the letter tables inside `sr1.dll`. Nothing of
them is in this repository.

Code: `src/engine/title.rs` (pages, keys, fades, faces),
`src/engine/title_view.rs` (drawing), `src/engine/letters.rs` (letters).

## 1. The screen

| Fact | Status |
|---|---|
| The menus are laid out on 512 by 240 points, with the point (256, 120) in the middle of the window | CONFIRMED |
| There are two widths of a point. For the words with serifs and the faces it is as wide as high: a 16:9 window shows 427 across. For the items of a menu it is 292/512 of that | CONFIRMED (the menu falls in the frame of the picture, the faces on the sculpture's) |
| Three pictures fill the window: the title, the one with the sculpture (main menu and most pages) and a framed one (keys, music) | CONFIRMED |
| Each picture has a new version and the old one (`_HD`, `_OG`). The engine draws the new one | CONFIRMED |

A window that is not 16:9 gets black bars: the pictures are 16:9.

## 2. The letters

**Gothic letters** (items of a menu), on `FONT0`. A table has 99 cuts of the
sheet: x, y, width, height and drop, 16 bits each, on a sheet 256 wide; a
negative size is mirrored. After it, three signed bytes for each letter: its cut,
one for a mark on it and one for a mark over it, or -1. A letter takes the widest
of its cuts and 1 more; a space and an unknown letter take 8. Capitals are the
small letters. The first unit of a cut, to the right and down, is left out: it
belongs to its neighbour. Cyrillic is there; Japanese and Chinese are not.

**Serif letters** (keys, advice), on `FONT1` to `FONT4`. A table of 36-byte
records in the order of the characters: character, width, number of pieces (0 to
2) and for each piece its cut and where it goes. After it the cuts, 28 bytes each:
sheet, x, y, width, height, and where it goes from the pen on the base line. From
character `0x120000` on they are the buttons of the pads.

Both are found by their shape when the menu opens (`Letters::of`). No address is
stored. The module has other serif tables: the right one has the pads.

A text that these letters cannot write uses the window's own font.

## 3. The title

- Two lines around x = 325, on the base lines 153 and 165, at size 0.48 (0.35
  in one language): the word of line `0x22` and the key.
- Their colour goes from grey (192, 210, 210) to yellow (192, 192, 64) and back in
  60 frames: 10 still, 20 to change, 10 still, 20 to go back.
- The key takes 20 frames to go to black. The menu takes 20 to come from it.

## 4. The menus

| Fact | Status |
|---|---|
| Main menu: around x = 121 from y = 30, 190 wide, 14 for each line and 2 between items; one language begins 2 higher (which one: not known) | CONFIRMED |
| Items: start `0x2E`, load `0x16`, options `0x1F`, launcher `0x199`, quit `0x26` | CONFIRMED |
| Up and down go round and pass over what cannot be chosen. Back leaves every page but the first | CONFIRMED |
| Chosen (128, 128, 128), plain (64, 64, 64), heading (88, 88, 104), not ready (16, 16, 24), where 128 is the letter as it is | CONFIRMED |
| At most 10 lines show. A longer menu rolls with the chosen one in the middle, under its heading | CONFIRMED |
| Loading a game: 32 slots, `N: --:--:--` when empty, and `done` | CONFIRMED |
| The foot names the keys with `CONFIRM` and `BACK` of `COMMON.TXT`; the first page has no back | CONFIRMED |
| It is at (256, 224), at size 0.45, on a dark strip that fades out in 5 points | CONFIRMED |
| Every key of the menu plays sound 5, at volume `0x5A` | CONFIRMED |
| No track is started for the menu; its sound bank has only effects | OBSERVED |

**The faces.** The sculpture has 8 faces with 7 more pictures each. One that rests
waits 6 seconds. Then it has one chance in 1500 on each frame to change: it goes
through its pictures, two frames each, and stays with eyes open until the same
chance takes it back.

## 5. What the engine does not have yet

- Saved games: every slot is empty, and choosing one does nothing.
- The options: the item shows as not ready.
- There is no launcher, so both ways out close the window.
- The version of the game in the corner, the company logos and the intro film.
- The keys cannot be changed, and the pad is not read.
