# cutscene-auto-trigger - starting a unit's cutscene without `--cutscene`

Windowed play (`--play` without `--cutscene`) checks the loaded unit for its
primary `control == -1` armed script. The remaster's movie loader auto-arms
`control == -1` signals when a unit loads; the port applies the same rule to
every unit.

## Detection (`src/engine/cutscene_auto.rs`)
- Parse the loaded unit's event script (`event_script::parse`), take
  `event_arm::armed_action` and require `signal.control == -1`.
- Require a mode-5 script camera (`script_camera::load` returns `Some`); this
  separates a cutscene from gameplay camera-mode scripts.
- Dialogue token: if the script has voices (`game 0x76`), resolve the first
  voice name through the runtime voice table and take its scene prefix
  (`ELDEGL01` -> `EGL`). A silent script gets an empty timeline.
- Build the voice timeline (`script_voice::load`), the script camera and the
  host animation timeline (`script_anim::load`) from that same primary script.

## When it runs
- Initial windowed load (`--unit <NAME>`, `--experience`, ...): after the
  windowed app is built and before the event loop starts.
- Unit changes in windowed play: `perform_warp` (G warp-cycle, `--warp-to`/
  `--warp-at`) and `walk_through` (door crossing) clear the old auto cutscene
  and check the new unit.
- An explicit `--cutscene <TOKEN>` keeps its existing behavior and is never
  replaced by unit changes.
- Headless runs never auto-trigger: the headless digest is unchanged.

## Clock and input
- Each installed cutscene gets `cutscene_start_tick = frame.ticks()`; its
  voice timeline, script camera, host cues, placement and VMO cues run on the
  local tick `frame.ticks() - cutscene_start_tick`, so a cutscene started by a
  warp begins at its first line and shot.
- While a cutscene owns the window, the effective control mode is `Player`
  (even when `--camera` defaulted to Fly): keyboard movement and mouse orbit
  use the player camera. Movement/e-use input is suppressed while the script
  camera is active (before its restore tick) and enabled after it; the player
  walks camera-relative from the last placed marker.
- The window logs `cutscene auto token=EGL lang=EN lines=8` when it starts.

## Limits
- Only the primary `control == -1` script is auto-triggered on load. Other
  `control < 0` signals play when the live monitor/arm runtime arms them
  (`docs/notes/event-runtime.md`); that runtime currently covers the monitor
  subset (Event vars, player position, `Game 0x1B`).
- A cutscene without a mode-5 camera (dialogue only or animation only) is not
  auto-played; it still needs `--cutscene`.
- VMO enable/disable cues are recorded and logged (`script-vmo`) but there is
  no VMO renderer yet.
- Camera restore snapshot: the player camera orbit (yaw/pitch) is saved when a cutscene opens, orbit input is ignored while the script camera is active, and the saved orbit is restored once the script camera reaches its restore tick (media-only signals at their end tick).
- At the restore tick of a script cutscene (or the end tick of a media-only signal) the window releases the CutsceneApp, switches the camera mode to Player and restores the saved orbit, handing the view back to normal gameplay; measured-shot/chain cutscenes keep their camera.
