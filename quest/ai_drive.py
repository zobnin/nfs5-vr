#!/usr/bin/env python3
"""Drive cockpit races on a Quest development build and collect OpenXR traces."""
import argparse
import csv
import json
import re
import shlex
import subprocess
import sys
import time
import uuid
from pathlib import Path

import drive_report as report

PKG = "io.github.nfs5vr"
TRACKS = ("alps", "autobahn", "canyon", "castle", "coastal", "farmland", "foothills",
          "forest", "industrial", "monaco1", "monaco2", "monaco3", "monaco4", "monaco5")
DEFAULT = ["forest", "foothills", "coastal", "castle", "monaco3"]
PROFILE = "files/.local/share/PorscheUnleashed"
AI_MESSAGE = "NFS_AUTOPILOT=ai: the opponents' driver drives the player's car"
FORWARD = "Quest fixed AI cockpit enabled"
FINISH = re.compile(r"race finished\b[^\n]*\bplayback=false\b[^\n]*\btick=(\d+)\b")
TRACE = re.compile(r"frames-\d+-\d+\.csv")


def arguments(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("tracks", nargs="*", type=str.lower, help="track names or all (default: %(default)s)",
                   default=DEFAULT)
    p.add_argument("--car", type=str.lower, default="993")
    p.add_argument("--opponents", type=int, choices=range(8), default=7)
    p.add_argument("--traffic", type=int, choices=range(4), default=1)
    p.add_argument("--laps", type=int, choices=range(1, 10), default=1)
    p.add_argument("--backwards", action="store_true")
    p.add_argument("--graphics-defaults", action="store_true",
                   help="use the APK's graphics preset, keeping the saved display resolution and refresh rate")
    p.add_argument("--timeout", type=int, default=600, help="wall seconds per race")
    p.add_argument("--captures", type=int, choices=range(7), default=2,
                   help="sites for separate stereo stills per track (0 for timing only)")
    p.add_argument("--out", type=Path, help="new local results directory")
    args = p.parse_args(argv)
    if args.tracks == ["all"]:
        args.tracks = list(TRACKS)
    if not all(t in TRACKS for t in args.tracks):
        p.error("use all or " + ", ".join(TRACKS))
    if not re.fullmatch("[a-z0-9_]+", args.car) or args.timeout <= 0:
        p.error("invalid car model or timeout")
    return args


def launch_options(args, track, path, ticks):
    # No --autotest or --record in the live pass. Both select scripted paths.
    race = [track, args.car, "--follow", "--laps", str(args.laps),
            "--opponents", str(args.opponents), "nointromovies=1"]
    if args.backwards:
        race.append("--backwards")
    env = dict(NFS5_SAVE_DIR=f"{path}/PorscheUnleashed", XDG_DATA_HOME=path,
               NFS_SHADER_CACHE_DIR=f"{path}/../shader-cache", NFS_LOG_FILE=1, RUST_LOG="info",
               NFS_AUTOPILOT="ai", NFS5_AI_FORWARD=int(not ticks), NFS_VIEW=1, NFS_CAMERA=3, NFS_RENDER_THREAD=0,
               NFS_TRAFFIC=args.traffic, NFS_TRAFFIC_SEED=42, NFS_FE_TIME=42,
               NFS5_RENDER_TRACE=int(not ticks), NFS5_VR=int(not ticks),
               NFS5_VR_PREVIEW=int(bool(ticks)))
    if ticks:
        # Run the same driver again with a fixed pose, outside the measured XR session.
        race.extend(["--autotest", str((max(ticks) + 2) / 64), "--record", f"{path}/positions.csv"])
        env.update(NFS_SHOT_WINDOW=1, NFS_SHOT_SIZE="2048x1080",
                   NFS_SHOT_TICKS=f"{path}/view@" + ",".join(map(str, ticks)))
    return ["am", "start", "--user", "0", "-n", PKG + "/.QuestRace", "--ez", "fromLauncher",
            "true", "--es", "args", " ".join(race), "--es", "env",
            " ".join(f"{key}={value}" for key, value in env.items())]


def shell(*command, binary=False):
    result = subprocess.run(["adb", "shell", "-T", "-n", shlex.join(command)],
                            capture_output=True, timeout=60)
    if result.returncode:
        raise RuntimeError((result.stderr or result.stdout).decode(errors="replace").strip()
                           or f"adb failed ({result.returncode})")
    return result.stdout if binary else result.stdout.decode(errors="replace").strip()


def app(script, binary=False):
    return shell("run-as", PKG, "--user", "0", "sh", "-c", "set -e; " + script, binary=binary)


def game_processes(output):
    pairs = [r.split() for r in output.splitlines()]
    if len(pairs) < 2 or pairs[0] != ["PID", "NAME"]:
        raise RuntimeError("Cannot check for an existing game")
    return {fields[0]: fields[1] for fields in pairs[1:] if len(fields) == 2
            and (fields[1] == PKG or fields[1].startswith(PKG + ":"))}


def processes():
    return game_processes(shell("ps", "-A", "-o", "PID,NAME"))


def require_idle():
    if processes():
        raise RuntimeError("Close NFS5 VR and its launcher before starting a new run")


def create_workspace():
    model = shell("getprop", "ro.product.model")
    if model not in ("Quest 3", "Quest 3S", "Quest 2") or shell("am", "get-current-user") != "0":
        raise RuntimeError("Select the primary Quest user and set ANDROID_SERIAL")
    require_idle()
    version = re.search(r"\bversionCode=(\d+)", shell("dumpsys", "package", PKG))
    base = app("pwd")
    if base not in ("/data/user/0/" + PKG, "/data/data/" + PKG):
        raise RuntimeError("Unexpected app directory")
    if not app(f"""game=/sdcard/Android/data/{PKG}/files/game
        if ! test -d "$game/GameData"; then game=files/game; fi
        if test -d "$game/GameData" && test -d "$game/FEData"; then echo ready; fi"""):
        raise RuntimeError("Import game data in the NFS5 VR launcher first")
    root = base + "/cache/ai-drive-" + uuid.uuid4().hex
    app(f"mkdir -p cache; mkdir {root}")
    return root, model, int(version[1]) if version else None


def progress(output):
    """Read the last complete row, even when the next flush has just started."""
    lines = output.splitlines()
    header = next((i for i, line in enumerate(lines) if line.startswith("session,frame,")), None)
    if header is None:
        return None
    rows = [r for r in csv.DictReader(lines[header:]) if r.get("sprites_us") and r["tick"].isdigit()]
    return rows[-1] if rows else None


def poll(path):
    # Read only two rows from the newest rotating part, plus status lines.
    return app(f"""cd {path}
        if test -f open-unleashed.log; then
          grep -E 'NFS_AUTOPILOT=ai:|{FORWARD}|race finished|PANIC in thread' open-unleashed.log || :
        fi
        for part in PorscheUnleashed/render-traces/frames-*.csv; do latest=$part; done
        if test -f "$latest"; then head -n 1 "$latest"; tail -n 2 "$latest"; fi""")


def monitor(path, timeout, preview):
    started = changed = moved = time.monotonic()
    pid = last = position = None
    next_update = started
    try:
        while True:
            time.sleep(2)
            now = time.monotonic()
            active = processes()
            if not active and (pid or now - started > 10):
                return "exited"
            if active:
                if list(active.values()) != [PKG + ":vr"] or (pid and pid not in active):
                    raise RuntimeError("Game process changed, stopping diagnostics")
                pid = next(iter(active))
            if now - started > timeout:
                return "timeout"
            if preview:
                continue  # The scripted run exits by itself, flushing positions.csv.
            output = poll(path)
            if "PANIC in thread" in output:
                return "crash"
            if FINISH.search(output):
                time.sleep(1.2)  # the trace writer flushes every 500 ms
                return "finished"
            row = progress(output)
            if row and row["frame"] != last:
                last, changed = row["frame"], now
                if FORWARD not in output:
                    return "fixed view unavailable"
                if int(row["tick"]) > 128 and AI_MESSAGE not in output:
                    return "AI unconfirmed"
                if int(row["view"]) != 1 or int(row["xr_ns"]) <= 0:
                    return "unexpected camera or no OpenXR"
                if now >= next_update:
                    print(f"  tick {row['tick']}  slice {row['slice']}  {row['kph']} km/h", flush=True)
                    next_update = now + 15
                where = row["lap"], int(row["slice"]) // 5
                if where != position:
                    position, moved = where, now
                if now - moved > 45:
                    return "stalled"
            if now - changed > (45 if last else 90):
                return "no live frames"
    finally:
        # Only close the process that wrote this unique private log. If another
        # session replaced it, leave that session and its profile untouched.
        if pid and processes() == {pid: PKG + ":vr"}:
            if not app(f"if test -f {path}/open-unleashed.log; then echo owned; fi"):
                raise RuntimeError("No private log, refusing to stop an unverified session")
            if processes() == {pid: PKG + ":vr"}:
                shell("am", "force-stop", "--user", "0", PKG)


def profile_files(args):
    # No enhancements file makes the Android entry point choose this APK's
    # first-launch preset. Never change the player's copy.
    if args.graphics_defaults:
        return ("quest-display.json",)
    return ("enhancements.json", "quest-display.json")


def run_pass(args, track, root, folder, ticks=()):
    stage = "preview" if ticks else "live"
    path = f"{root}/{folder.name}-{stage}"
    data = f"{path}/PorscheUnleashed"
    app(f"""mkdir -p {data}
        for file in {' '.join(profile_files(args))}; do
          if test -f {PROFILE}/$file; then cp {PROFILE}/$file {data}/; fi
        done""")
    require_idle()
    print(f"{folder.name} {stage}", flush=True)
    result = shell(*launch_options(args, track, path, ticks))
    if "Error" in result or "Warning:" in result:
        raise RuntimeError(result)
    try:
        status = monitor(path, 240 if ticks else args.timeout, bool(ticks))
    finally:
        log = app(f"if test -f {path}/open-unleashed.log; then cat {path}/open-unleashed.log; fi")
        (folder / (stage + ".log")).write_text(log, encoding="utf-8")
        if not ticks:
            names = app(f"if test -d {data}/render-traces; then ls -1 {data}/render-traces; fi")
            for name in names.splitlines():
                if TRACE.fullmatch(name):
                    (folder / name).write_bytes(app(f"cat {data}/render-traces/{name}", binary=True))
    if ticks:
        if AI_MESSAGE not in log:
            raise ValueError("No confirmed opponent AI in preview.log")
        if status != "exited":
            raise ValueError("preview " + status)
        for name in ["positions.csv", *(f"view.t{t}.png" for t in ticks)]:
            if not app(f"if test -s {path}/{name}; then echo ok; fi"):
                raise ValueError("preview missing " + name)
            (folder / name).write_bytes(app(f"cat {path}/{name}", binary=True))
    app(f"rm -rf {path}")
    return status, log


def save(out, info, runs):
    (out / "summary.json").write_text(json.dumps(dict(info, runs=runs), indent=2) + "\n",
                                     encoding="utf-8")
    (out / "report.md").write_text(report.markdown(runs), encoding="utf-8")


def main():
    args = arguments()
    out = args.out or Path("build/quest/diagnostics") / time.strftime("ai-%Y%m%d-%H%M%S")
    out.mkdir(parents=True, exist_ok=False)
    print(out.resolve(), flush=True)
    root, model, version = create_workspace()
    runs = []
    info = dict(model=model, version_code=version, car=args.car, laps=args.laps, opponents=args.opponents,
                traffic=args.traffic, backwards=args.backwards, captures=args.captures,
                graphics_defaults=args.graphics_defaults)
    try:
        for i, track in enumerate(args.tracks, 1):
            folder = out / f"{i:02}-{track}"
            folder.mkdir()
            run = dict(folder=folder.name, track=track, car=args.car, status="interrupted")
            runs.append(run)
            try:
                status, log = run_pass(args, track, root, folder)
                run["status"] = status
                if FORWARD not in log:
                    raise ValueError("Fixed AI camera unconfirmed. Check APK version and live.log")
                run["fixed_driver"] = True
                if AI_MESSAGE not in log:
                    raise ValueError("No confirmed opponent AI in live.log")
                settings = re.search(r"enhanced game enhancements=(.*?) hard_original=", log)
                run["enhancements"] = settings[1] if settings else None
                run["render_errors"] = [line for line in log.splitlines() if
                                        "render failed" in line or " ERROR nfs_renderer" in line][:10]
                match = FINISH.search(log)
                finish = int(match[1]) if match else None
                run.update(report.summarize(folder, track, args.car, args.opponents, finish, args.captures))
                if run["partial"] and status == "finished":
                    run["status"] = "partial"
                print(f"{track} {run['status']} {run['overall']['fps']} FPS", flush=True)
            except ValueError as e:
                run["error"] = str(e)
                if run["status"] == "finished":
                    run["status"] = "invalid trace"
                print(track, e, file=sys.stderr)
            save(out, info, runs)
            if run["status"] in ("no live frames", "fixed view unavailable"):
                break
        previews = [] if runs[-1]["status"] == "no live frames" else runs
        for run in previews:
            if not run.get("sites") or run["status"] not in ("finished", "partial", "stalled"):
                continue
            folder = out / run["folder"]
            try:
                run_pass(args, run["track"], root, folder, report.screenshot_ticks(run["sites"]))
                report.check_positions(folder, run["sites"])
                run["preview"] = "Fixed-pose stereo preview"
            except ValueError as e:
                run["preview"] = str(e)
            save(out, info, runs)
        app(f"rm -rf {root}")
    except BaseException:
        print(f"Check the partial local results and private device folder {root}", file=sys.stderr)
        save(out, info, runs)
        raise
    return int(any(r["status"] != "finished" or r.get("render_errors") or
                   any(not s.get("matched") for s in r.get("sites", [])) for r in runs))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
        sys.exit(str(error))
