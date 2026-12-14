"""Record the game camera while a scene plays.

Usage:
    python -I tools/py/camera_probe.py [--out FILE] [--seconds N] [--pid PID]

Attaches to the running game through Frida, loads `tools/frida/camera_probe.js`,
and prints one line per camera position the game reports. The hook reads
`glUniformMatrix4fv` uploads and keeps the matrices that are orthonormal view
matrices, so no engine structure and no address is needed.

The result is what lets a scene be matched to its authored camera track: run it,
play the scene, then compare the recorded positions against the level's campath
splines with `tools/py/campath_match.py`.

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

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PROBE = os.path.join(ROOT, "tools", "frida", "camera_probe.js")


def attach(pid):
    if pid is not None:
        return frida.attach(pid)
    sessions = frida.enumerate_processes()
    for process in sessions:
        if process.name.lower() == "srx.exe":
            return frida.attach(process.pid)
    print("SRX.exe is not running; start the game first")
    sys.exit(2)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", help="write the recorded positions here as JSON")
    parser.add_argument("--seconds", type=float, default=0.0, help="stop after this long")
    parser.add_argument("--pid", type=int, help="attach to this process id")
    args = parser.parse_args()

    with open(PROBE, encoding="utf-8") as handle:
        source = handle.read()

    samples = []
    session = attach(args.pid)

    def on_message(message, data):
        if message.get("type") == "error":
            print("probe error: %s" % message.get("description"))
            return
        payload = message.get("payload") or {}
        if payload.get("ready"):
            print("probe ready: play the scene now")
            return
        eye = payload.get("eye")
        if not eye:
            return
        sample = {"n": payload.get("n"), "t": payload.get("t"), "eye": eye}
        samples.append(sample)
        print("%5d  %10d  %10.1f %10.1f %10.1f" % (sample["n"], sample["t"], eye[0], eye[1], eye[2]))

    script = session.create_script(source)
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
