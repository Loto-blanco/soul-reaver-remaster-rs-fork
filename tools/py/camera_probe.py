"""Record the game camera while a scene plays.

Usage:
    python -I tools/py/camera_probe.py [--out FILE] [--seconds N] [--pid PID]

Attaches to the running game through Frida and hooks `glUniformMatrix4fv`. Every
uploaded matrix that is an orthonormal view matrix yields a camera position
`-R^T * t`, so neither an engine structure nor an address has to be known. A
position is reported only when it moved, which keeps a static frame silent and
records exactly the camera motion of a scene.

The result is what lets a scene be matched to its authored camera track: run it,
play the scene, then pass the file to `tools/py/campath_match.py`.

The hook lives in this file as a string because the repository whitelist commits
only Python and generic Ghidra Java under `tools/`; a separate `.js` would be
ignored by `.gitignore` and the probe would break for everyone else.

Read-only: nothing is written to the game. The process is found by name
(`SRX.exe`), or taken from `--pid`.
"""
import argparse
import json
import os
import sys
import time

try:
    import frida
except ImportError:
    print("frida is not installed: pip install frida")
    sys.exit(2)

PROBE = r"""
(function () {
  function exportOf(moduleName, symbol) {
    if (typeof Module.getGlobalExportByName === 'function') {
      return Module.getGlobalExportByName(symbol);
    }
    if (typeof Module.getExportByName === 'function') {
      return Module.getExportByName(moduleName, symbol);
    }
    return Process.getModuleByName(moduleName).getExportByName(symbol);
  }
  const imported = exportOf('opengl32.dll', 'glUniformMatrix4fv');
  let last = null;
  let emitted = 0;

  function eyeOf(v) {
    const length = (a) => Math.hypot(v[a], v[a + 1], v[a + 2]);
    const dot = (a, b) => v[a] * v[b] + v[a + 1] * v[b + 1] + v[a + 2] * v[b + 2];
    const unit = (a) => Math.abs(length(a) - 1) < 0.01;
    const orthogonal = (a, b) => Math.abs(dot(a, b)) < 0.01;
    if (!(unit(0) && unit(4) && unit(8))) return null;
    if (!(orthogonal(0, 4) && orthogonal(0, 8) && orthogonal(4, 8))) return null;
    if (Math.abs(v[15] - 1) > 0.001) return null;
    const tx = v[12], ty = v[13], tz = v[14];
    return [
      -(v[0] * tx + v[1] * ty + v[2] * tz),
      -(v[4] * tx + v[5] * ty + v[6] * tz),
      -(v[8] * tx + v[9] * ty + v[10] * tz),
    ];
  }

  Interceptor.attach(imported, {
    onEnter(args) {
      const count = args[1].toInt32();
      const transpose = args[2].toInt32();
      if (count !== 1 || transpose !== 0) return;
      const base = args[3];
      if (base.isNull()) return;
      const v = [];
      for (let i = 0; i < 16; i += 1) v.push(base.add(i * 4).readFloat());
      const eye = eyeOf(v);
      if (eye === null) return;
      if (last !== null) {
        const moved = Math.hypot(eye[0] - last[0], eye[1] - last[1], eye[2] - last[2]);
        if (moved < 0.1) return;
      }
      last = eye;
      emitted += 1;
      send({ n: emitted, t: Date.now(), eye: eye });
    },
  });

  send({ ready: true, hooked: imported.toString() });
})();
"""


def attach(pid):
    device = frida.get_local_device()
    if pid is not None:
        return device.attach(pid)
    for process in device.enumerate_processes():
        if process.name.lower() == "srx.exe":
            return device.attach(process.pid)
    print("SRX.exe is not running; start the game first")
    sys.exit(2)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", help="write the recorded positions here as JSON")
    parser.add_argument("--seconds", type=float, default=0.0, help="stop after this long")
    parser.add_argument("--pid", type=int, help="attach to this process id")
    args = parser.parse_args()

    samples = []
    session = attach(args.pid)

    def on_message(message, data):
        if message.get("type") == "error":
            print("probe error: %s" % message.get("description"))
            return
        payload = message.get("payload") or {}
        if payload.get("ready"):
            print("probe ready on %s: play the scene now" % payload.get("hooked"))
            return
        eye = payload.get("eye")
        if not eye:
            return
        sample = {"n": payload.get("n"), "t": payload.get("t"), "eye": eye}
        samples.append(sample)
        print("%5d  %10d  %10.1f %10.1f %10.1f"
              % (sample["n"], sample["t"], eye[0], eye[1], eye[2]))

    script = session.create_script(PROBE)
    script.on("message", on_message)
    script.load()

    try:
        if args.seconds > 0:
            time.sleep(args.seconds)
        else:
            while True:
                time.sleep(0.5)
    except KeyboardInterrupt:
        pass

    if args.out:
        with open(args.out, "w", encoding="utf-8") as handle:
            json.dump(samples, handle, indent=1)
        print("wrote %d positions to %s" % (len(samples), args.out))
    else:
        print("%d positions recorded" % len(samples))
    return 0


if __name__ == "__main__":
    sys.exit(main())
