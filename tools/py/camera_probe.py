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
  function report(payload) { send(payload); }

  function findInModules(symbol) {
    const hits = [];
    for (const m of Process.enumerateModules()) {
      try {
        const addr = m.getExportByName(symbol);
        if (addr) hits.push({ module: m.name, addr: addr.toString() });
      } catch (e) { }
    }
    return hits;
  }

  const hits = findInModules('glUniformMatrix4fv');
  if (hits.length === 0) {
    const modules = Process.enumerateModules().map((m) => m.name);
    report({ modules: modules.filter((n) => /gl|opengl|nv|ati|amd|intel|mesa|igd/i.test(n)) });
    report({ note: 'glUniformMatrix4fv not exported by any loaded module' });
  }

  let emitted = 0;
  let hooked = 0;

  function hookMatrix(addr, label) {
    Interceptor.attach(addr, {
      onEnter(args) {
        try {
          const count = args[1].toInt32();
          const transpose = args[2].toInt32();
          if (count !== 1 || transpose !== 0) return;
          const base = args[3];
          if (base.isNull()) return;
          const v = [];
          for (let i = 0; i < 16; i += 1) v.push(base.add(i * 4).readFloat());
          const length = (a) => Math.hypot(v[a], v[a + 1], v[a + 2]);
          const dot = (a, b) => v[a] * v[b] + v[a + 1] * v[b + 1] + v[a + 2] * v[b + 2];
          if (Math.abs(length(0) - 1) > 0.01) return;
          if (Math.abs(length(4) - 1) > 0.01) return;
          if (Math.abs(length(8) - 1) > 0.01) return;
          if (Math.abs(dot(0, 4)) > 0.01) return;
          if (Math.abs(dot(0, 8)) > 0.01) return;
          if (Math.abs(dot(4, 8)) > 0.01) return;
          if (Math.abs(v[15] - 1) > 0.001) return;
          const tx = v[12], ty = v[13], tz = v[14];
          emitted += 1;
          report({
            n: emitted,
            t: Date.now(),
            eye: [
              -(v[0] * tx + v[1] * ty + v[2] * tz),
              -(v[4] * tx + v[5] * ty + v[6] * tz),
              -(v[8] * tx + v[9] * ty + v[10] * tz),
            ],
          });
        } catch (e) { }
      },
    });
    hooked += 1;
    report({ hookedExport: label, addr: addr.toString() });
  }

  for (const hit of hits) hookMatrix(ptr(hit.addr), hit.module);

  // A GL 1.1 export that is always present, used as a heartbeat so an empty
  // result can be told apart from "the game never drew".
  try {
    const draw = Module.getGlobalExportByName('glDrawElements');
    let draws = 0;
    Interceptor.attach(draw, {
      onEnter() { draws += 1; if (draws === 1 || draws % 3000 === 0) report({ draws: draws }); },
    });
    report({ heartbeat: 'glDrawElements', addr: draw.toString() });
  } catch (e) {
    report({ note: 'no glDrawElements heartbeat: ' + e });
  }

  report({ ready: true, hooked: hooked });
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
        if payload.get("modules") is not None:
            print("gl modules: %s" % ", ".join(payload["modules"]))
            return
        if payload.get("note"):
            print("note: %s" % payload["note"])
            return
        if payload.get("heartbeat"):
            print("heartbeat on %s at %s" % (payload["heartbeat"], payload["addr"]))
            return
        if payload.get("hookedExport"):
            print("hooked glUniformMatrix4fv in %s at %s"
                  % (payload["hookedExport"], payload["addr"]))
            return
        if payload.get("draws") is not None:
            print("draws: %d" % payload["draws"])
            return
        if payload.get("ready"):
            print("probe ready (%d hook(s)): play the scene now" % payload.get("hooked", 0))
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
