# cutscene-player - one scene's dialogue over the campath chain

`--play --cutscene <TOKEN>` plays one cutscene: the shipped voice lines and
subtitles run on their real clock while the loaded unit's campath chain drives
the camera. The scene is named by its three-letter token (`ORC`, `PIL`, `ALU`,
...). `--lang <CODE>` selects the voice and subtitle language (default `EN`)
and `--mute` keeps the run silent.

All of this is read at runtime from the player's own install, beside
`BIGFILE.DAT`: `TRACKS/<lang>/*.OGG` for the voices and `TEXT/<lang>/*.TXT` for
the subtitles. Nothing is copied into this repository.

## What it plays

The voice files ship in **two naming families**:

- `FFFTTTNN.OGG`, the primary one: `FFF` is the speaker token, `TTT` the scene
  token and `NN` the line number inside that scene. The speaker form needs
  exactly two digits.
- a longer name with no speaker - `ALUKA01.OGG`, `MALEA01.OGG`, `RONIN13.OGG`,
  `KAININT.OGG` - where the whole name is the scene token and `NN` is the line.
  These lines carry no speaker, and the diagnostic reports `speaker=NONE`
  instead of guessing one.

Anything else (a lower-case name, a suffix of three or more digits, a name
longer than eight letters, credits and demo files) belongs to neither family and
is ignored without error.

## The speakers are placed objects

Each line names its speaker, and that speaker is a **placed object of the level**,
not an actor spawned for the scene. The token is *not* a prefix of the object
name, so the mapping is explicit (`SPEAKER_ACTOR` in `engine/cutscene.rs`):

| token | object | where it is placed |
|---|---|---|
| `RAZ` | `raziel` | 326 placements across the archive |
| `KAN` | `Kain` | `chrono`, at `-5456,-2325,-16352` facing `1282` |
| `MOB` | `Moebius` | `chrono`, at `1351,-1492,640` facing `-1535` |
| `ELD` | `undhost` | **`under1` only**, once in the whole archive |
| `SKI` `SLU` `MOR` `WRA` `WAL` `RON` `ARI` | `skinner` `sluagh` `morlock` `vwraith` `wallcr` `ronin` `ariel` | across the archive |

So the staging of a scene is authored: the position and facing of Kain, Moebius
and the Elder God are in the level record, and the diagnostic reports the
resolved `actor=` for every line. Nothing is placed synthetically.

An earlier pass concluded that Kain and the Elder God were "not placed" because it
searched for the speaker token as a name prefix; `KAN` is not a prefix of `Kain`,
and `ELD` is not a prefix of `undhost`. The corpus does place both.

Building the timeline groups the files of one scene token, orders them by line
number (speaker token as the tie-breaker, because two speakers share a line
number on the same beat), and reads each file's real duration from its Ogg
Vorbis page chain. The sample rate comes from the identification packet and the
duration is the last non-sentinel granule divided by it. A file whose name does
not match `FFFTTTNN` belongs to another family (`ALUKA01.OGG`, credits, demos)
and is ignored without error.

The subtitle of a line is the text of the same base name under `TEXT/<lang>`; a
missing file is empty text, never an error. Most shipped `.TXT` files are not a
sentence but an **authored cue track**: each cue is marked `[M:SS:mmm]` and the
text after the marker runs until the next one. 148 of the 386 English files carry
649 cues, and the largest marker is `[3:59:999]`, so the middle field is seconds
and the first is minutes.

The player shows only the **cue active at the current time**, so a monologue that
the file splits into twelve phrases appears as twelve successive subtitles, not
as one block. A file without markers is one cue at zero, and a marker with no
text closes the sentence and clears the subtitle. This is the original's own
timing for the lines that have it: the dialogue order comes from the file names
and the phrase boundaries from these cues, not from us.

The dialogue clock is the cutscene clock. A line owns
`[start, start + duration)`, so the exact boundary millisecond is the next
line's first millisecond. Past the last line the cutscene ends.

A scene with a measured shot list (`docs/notes/cutscene-shots.md`; today
`under1` / `UND`) runs those shots instead of the campath chain, and its
placed actors that have an `.SRA` animate from that file (`undhost` included).

## What is ours

**The mapping of the dialogue clock onto the campath chain is our own
construction.** The scene's camera is exactly the chain `--cinematic` already
plays: every placed `campath` record of the loaded unit, in placed order, as one
continuous camera move (`campath-playback.md`). Nothing in the level data links
a campath to a voice line or to a moment in the scene
(`campath-format.md` section 5); the original sequencing lives in native code
with no level data (`spline-animation.md` section 6, `event-system.md`).

> Update: the original sequencing is the armed event script of the area unit
> (`event-binding.md`), decoded read-only by `--event-decode` and dry-run by
> `--event-run`. The dialogue clock and campath chain described here remain the
> playback stand-in until an engine slice wires the script in.

So the engine advances both clocks from the same 60 Hz engine tick:

- while the dialogue runs, the camera evaluates the chain at that tick;
- if the chain is shorter than the dialogue, the camera holds its last authored
  position for the rest of the scene;
- if the chain is longer, it keeps running until the dialogue ends;
- once the last line ends, the camera freezes where the chain had reached.

No claim is made that this reproduces the original cutscene. It is a
deterministic way to watch the shipped camera against the shipped dialogue.

## What is missing

- **Body performance.** The actors stand still; only the camera and the voices
  move. The original's per-actor choreography is not read.
- **Facial animation.** The install ships 60 `.SRL` files for some lines and
  they are not used (`srl-animation.md`). They are a confirmed voice-line
  animation container, but the channel-to-bone table is still unknown.
- **Scripted sequencing.** Doors, spawns and state changes that the original
  scene engine runs are not executed (`event-system.md`).

## Commands

Headless, which prints the acceptance line and then one `cutscene` line on
every active-line change plus once at the final tick:

```text
soul-reaver-remaster-rs --play --headless --bigfile <BIGFILE.DAT> \
  --unit oracle15 --cutscene ORC --ticks 60
```

The appended lines have this shape:

```text
cutscene token=ORC lang=EN lines=29 total=410025 tick=N line=I speaker=SSS elapsed=E text="..."
```

- `token` is the requested scene and `lang` the voice language;
- `lines` is the number of ordered dialogue lines;
- `total` is the scene duration in milliseconds, the sum of the real Ogg
  durations;
- `tick` is the final tick of that observation and `elapsed` the milliseconds
  inside the scene at that tick;
- `line` is the `NN` line number of the active voice file and `speaker` its
  `FFF` token;
- `text` is the active cue at that moment, with internal whitespace collapsed to
  one space and quotes escaped; it is empty between cues.

Windowed, where the same chain drives the camera and the voice plays through
the system output device:

```text
soul-reaver-remaster-rs --play --bigfile <BIGFILE.DAT> --textures <TEXTURES.BIG> \
  --unit oracle15 --cutscene ORC
```

Add `--mute` to keep the window silent.

## Measured on the shipped corpus

`TRACKS/EN` holds 480 voice files and **every one of them is reachable**: 414
carry the speaker form and form 26 scenes for 3,295.8 s of dialogue, and the
other 66 are the speaker-less family - `MALEA` (20 lines), `MALEB` (20),
`RONIN` (13), `ALUKA` (12) and `KAININT` (1 file, the 210.9 s intro narration) -
for another 362.0 s. `ORC` has 29 lines and a total of 410,025 ms (410.0 s).
`KANORC01.OGG` alone is 58,996 ms.

`oracle15` places 7 campath tracks, a chain of 864 engine ticks (14.4 s). The
dialogue is far longer than the camera, so the camera holds its final position
for most of `ORC`.

```text
--ticks 60    engine ... digest=4b3d297ff71b7275
              cutscene token=ORC lang=EN lines=29 total=410025 tick=0 line=1 speaker=KAN elapsed=0 text="Eternity is relentless, Raziel."
              cutscene token=ORC lang=EN lines=29 total=410025 tick=60 line=1 speaker=KAN elapsed=1000 text="Eternity is relentless, Raziel."
--ticks 900   engine ... digest=...
              cutscene token=ORC lang=EN lines=29 total=410025 tick=900 line=1 speaker=KAN elapsed=15000 text="To know the future, Raziel..."
--ticks 3000  engine ... digest=...
              cutscene token=ORC lang=EN lines=29 total=410025 tick=0 line=1 speaker=KAN elapsed=0 text="Eternity is relentless, Raziel."
              cutscene token=ORC lang=EN lines=29 total=410025 tick=3000 line=1 speaker=KAN elapsed=50000 text=""
```

The `text=` payload is one cue, not the whole track: at 15 s the monologue is on
its fourth phrase, and at 50 s it is between two cues, which is why the payload
is empty there.

The cutscene changes no simulation state: `oracle15 --ticks 60` has the same
digest with and without `--cutscene` (`4b3d297ff71b7275`), and the pinned
`under1` `ede39c540a10ee39` and `skinnr1` `37b012b75f371587` digests are
unchanged without the flag.

## Audio

Voice playback is compiled in: `lewton 0.10.2` decodes Ogg Vorbis and
`cpal 0.18.2` owns the output stream. Both are pure Rust and add no system
libraries on Windows. The device is opened only by the windowed
`--play --cutscene` path; the headless path never constructs the player, so a
headless run never opens an audio device. `--mute` skips the device as well.

On the development machine the default output opened as `f32`, 48,000 Hz,
stereo, and `KANORC01.OGG` decoded to 2,601,714 frames at 44,100 Hz mono. When
the device cannot be opened the player stays silent and one
`cutscene audio unavailable: ...` line names the reason; the run continues.

## Related notes

- `campath-playback.md` - the camera chain this scene uses.
- `spline-animation.md` - section 6 is the authoritative UNKNOWN list for the
  original sequence.
- `event-system.md` - why the scripted scene logic is absent.
- `srl-animation.md` - the unused per-line facial animation container.
