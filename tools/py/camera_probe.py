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

  let emitted = 0;
  let matrixHooked = false;
  let resolveTries = 0;
  let lastEye = null;
  let lastMat = null;
  let lastStack = null;
  let lastScan = null;
  let lastDraw = 0;
  let scans = 0;

  function hex(bytes) {
    let out = '';
    for (let i = 0; i < bytes.length; i += 1) {
      out += (i ? ' ' : '') + ('0' + bytes[i].toString(16)).slice(-2);
    }
    return out;
  }

  function patternF32(eye) {
    const buf = new ArrayBuffer(12);
    const dv = new DataView(buf);
    for (let i = 0; i < 3; i += 1) dv.setFloat32(i * 4, eye[i], true);
    return hex(new Uint8Array(buf));
  }

  function patternI16(eye) {
    const buf = new ArrayBuffer(6);
    const dv = new DataView(buf);
    for (let i = 0; i < 3; i += 1) {
      let v = Math.round(eye[i]);
      if (v < -32768) v = -32768;
      if (v > 32767) v = 32767;
      dv.setInt16(i * 2, v, true);
    }
    return hex(new Uint8Array(buf));
  }

  // Find where the engine keeps this camera position: scan the writable ranges
  // for the eye as float32 and as int16. Runs only on the first few cameras so
  // the cost stays bounded.
  function scanEye(eye) {
    if (scans >= 6) return null;
    scans += 1;
    const found = [];
    try {
      const patterns = [['f32', patternF32(eye)], ['i16', patternI16(eye)]];
      const ranges = Process.enumerateRanges('rw-');
      for (let i = 0; i < ranges.length && found.length < 24; i += 1) {
        const r = ranges[i];
        if (r.size > 0x4000000) continue;
        let mod = null;
        try { mod = Process.findModuleByAddress(r.base); } catch (e) { }
        for (let p = 0; p < patterns.length; p += 1) {
          let hits = [];
          try { hits = Memory.scanSync(r.base, r.size, patterns[p][1]); } catch (e) { continue; }
          for (let h = 0; h < hits.length && h < 4; h += 1) {
            const a = hits[h].address;
            found.push(patterns[p][0] + '@' + (mod ? mod.name + '|' + a.sub(mod.base).toString() : a.toString()));
          }
        }
      }
    } catch (e) { found.push('scan error: ' + e); }
    return found;
  }

  // The view matrix is uploaded by a generic renderer wrapper, so the caller
  // just above it is the game code that built the camera. Symbolize the stack
  // to module + offset so it can be decompiled at a known address.
  function describeStack(ctx) {
    try {
      const frames = Thread.backtrace(ctx, Backtracer.ACCURATE);
      const out = [];
      for (let i = 0; i < frames.length && i < 18; i += 1) {
        try {
          const a = frames[i];
          let label = '';
          try { const s = DebugSymbol.fromAddress(a); if (s && s.name) label = s.name; } catch (e) { }
          const mod = Process.findModuleByAddress(a);
          if (mod) {
            out.push(mod.name + '|' + a.sub(mod.base).toString() + '|' + label);
          } else {
            out.push('?' + a.toString());
          }
        } catch (e) { out.push(frames[i].toString()); }
      }
      return out;
    } catch (e) { return ['stack error: ' + e]; }
  }

  function eyeOf(v) {
    const length = (a) => Math.hypot(v[a], v[a + 1], v[a + 2]);
    const dot = (a, b) => v[a] * v[b] + v[a + 1] * v[b + 1] + v[a + 2] * v[b + 2];
    if (Math.abs(length(0) - 1) > 0.01) return null;
    if (Math.abs(length(4) - 1) > 0.01) return null;
    if (Math.abs(length(8) - 1) > 0.01) return null;
    if (Math.abs(dot(0, 4)) > 0.01) return null;
    if (Math.abs(dot(0, 8)) > 0.01) return null;
    if (Math.abs(dot(4, 8)) > 0.01) return null;
    if (Math.abs(v[15] - 1) > 0.001) return null;
    // A camera is never axis-aligned with the identity: the 2D/UI pass is, and
    // it is the one that otherwise dominates the stream.
    const dev = Math.abs(v[0] - 1) + Math.abs(v[5] - 1) + Math.abs(v[10] - 1)
      + Math.abs(v[1]) + Math.abs(v[2]) + Math.abs(v[4]) + Math.abs(v[6])
      + Math.abs(v[8]) + Math.abs(v[9]);
    if (dev < 0.05) return null;
    const tx = v[12], ty = v[13], tz = v[14];
    return [
      -(v[0] * tx + v[1] * ty + v[2] * tz),
      -(v[4] * tx + v[5] * ty + v[6] * tz),
      -(v[8] * tx + v[9] * ty + v[10] * tz),
    ];
  }

  function hookMatrix(addr, source) {
    if (matrixHooked) return;
    matrixHooked = true;
    Interceptor.attach(addr, {
      onEnter(args) {
        try {
          if (args[1].toInt32() !== 1 || args[2].toInt32() !== 0) return;
          const base = args[3];
          if (base.isNull()) return;
          const v = [];
          for (let i = 0; i < 16; i += 1) v.push(base.add(i * 4).readFloat());
          const eye = eyeOf(v);
          if (eye === null) return;
          if (eye[0] === 0 && eye[1] === 0 && eye[2] === 0) return;
          const same = lastEye !== null && eye[0] === lastEye[0] && eye[1] === lastEye[1] && eye[2] === lastEye[2];
          if (same) return;
          if (lastEye !== null) {
            emitted += 1;
            report({ n: emitted, t: Date.now(), eye: lastEye, m: lastMat, life: draws - lastDraw,
                     stack: lastStack, scan: lastScan });
          }
          lastEye = eye;
          lastMat = v;
          lastStack = describeStack(this.context);
          lastScan = scanEye(eye);
          lastDraw = draws;
        } catch (e) { }
      },
    });
    report({ hookedUniform: source, addr: addr.toString() });
  }

  // A shader uniform setter lives in the driver and is reached through
  // wglGetProcAddress, so it has no exported name. The call is made from inside
  // a draw callback, which is the only place with a live GL context.
  const wgl = Module.getGlobalExportByName('wglGetProcAddress');
  const wglFn = new NativeFunction(wgl, 'pointer', ['pointer']);
  const wanted = Memory.allocUtf8String('glUniformMatrix4fv');

  function tryResolve() {
    if (matrixHooked || resolveTries > 8) return;
    resolveTries += 1;
    try {
      const addr = wglFn(wanted);
      const text = addr.toString();
      if (addr.isNull() || text === '0x1' || text === '0x2' || text === '0x3') {
        if (resolveTries === 1) report({ note: 'wglGetProcAddress returned ' + text });
        return;
      }
      hookMatrix(addr, 'wglGetProcAddress');
    } catch (e) {
      if (resolveTries === 1) report({ note: 'wglGetProcAddress call failed: ' + e });
    }
  }

  const draw = Module.getGlobalExportByName('glDrawElements');
  let draws = 0;
  Interceptor.attach(draw, {
    onEnter() {
      draws += 1;
      if (!matrixHooked) tryResolve();
      if (draws === 1 || draws % 3000 === 0) report({ draws: draws });
    },
  });

  report({ heartbeat: 'glDrawElements', addr: draw.toString() });
  report({ ready: true });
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
        if payload.get("hookedUniform"):
            print("hooked glUniformMatrix4fv via %s at %s"
                  % (payload["hookedUniform"], payload["addr"]))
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
        sample = {"n": payload.get("n"), "t": payload.get("t"), "eye": eye, "m": payload.get("m"),
                  "life": payload.get("life", 0), "stack": payload.get("stack"),
                  "scan": payload.get("scan")}
        samples.append(sample)
        print("%5d  %10d  %10.1f %10.1f %10.1f"
              % (sample["n"], sample["t"], eye[0], eye[1], eye[2]))
        if sample["stack"] and len(samples) <= 3:
            for frame in sample["stack"]:
                print("      %s" % frame)
        if sample["scan"]:
            print("      scan: %s" % ", ".join(sample["scan"][:8]))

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
