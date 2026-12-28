"""Summarise the Quest race trace. Python 3.10+, standard library only."""
import argparse
import csv
from collections import defaultdict
from pathlib import Path
from statistics import fmean


def load(files):
    sessions = defaultdict(dict)
    gpu = {}
    for path in files:
        with path.open(newline="", encoding="utf8") as stream:
            for row in csv.DictReader(stream):
                if not row.get("sprites_us"):  # partial tail of an active recording
                    continue
                session = int(row["session"])
                f = {k: v if k in ("track", "car") else float(v) if k in
                     ("kph", "x", "y", "z") else int(v) for k, v in row.items()}
                # Timing arrives at a later poll. Never carry a reading forward
                # into frames for which no query was recorded.
                sample = {key: f.pop(key + "_us") / 1000 for key in
                          ("gpu", "main", "mirror", "env", "sprites")}
                if f["gpu_frame"]:
                    gpu[session, f["gpu_frame"]] = sample
                sessions[session][f["frame"]] = f
    for session, frames in sorted(sessions.items()):
        prev = None
        rows = []
        for i, f in sorted(frames.items()):
            f["sample"] = gpu.get((session, i))
            # OpenXR period fluctuates by nanoseconds even at fixed Hz.
            f["hz"] = round(1e9/f["period_ns"]) if f["period_ns"] else 0
            playing = not (f["paused"] or f["replay"] or f["results"])
            if f["xr_ns"] and not (f["focused"] and f["presented"]):
                playing = False
            if (prev and playing and i == prev["frame"] + 1 and
                    all(f[k] == prev[k] for k in ("track", "car", "hz", "width", "height"))
                    and f["tick"] >= prev["tick"]):
                dt = f["end_us"] - prev["end_us"]
                gap = f["xr_ns"] - prev["xr_ns"]
                period = f["period_ns"]
                # OpenXR resets its frame clock at discontinuities >250 ms.
                # Keep long wall times, even when no display interval is known.
                if dt > 0:
                    f["dt"] = dt / 1000
                    f["miss"] = (max(0, (gap + period // 2) // period - 1)
                                 if period and 0 < gap <= 250_000_000 else None)
                    rows.append(f)
            prev = f if playing else None
        yield session, rows, max(f["dropped"] for f in frames.values())


def percentile(times, q):
    return sorted(times)[round((len(times) - 1) * q)]


def stats(rows):
    dt = [r["dt"] for r in rows]
    gpu = [r["sample"] for r in rows if r["sample"]]
    misses = [r["miss"] for r in rows if r["miss"] is not None]
    print(f'{len(dt)} frames, {sum(dt)/1000:.2f} s, {1000/fmean(dt):.2f} FPS, '
          f'p50/p95/p99/max ms {percentile(dt,.50):.2f}/{percentile(dt,.95):.2f}/'
          f'{percentile(dt,.99):.2f}/{max(dt):.2f}, '
          f'missed intervals {sum(misses) if misses else "n/a"} ({len(misses)} XR deltas)')
    if gpu:
        print(f'  GPU {len(gpu)} samples, mean ms', " ".join(
            f'{k}={fmean(g[k] for g in gpu):.2f}' for k in gpu[0]))
    else:
        print("  GPU samples unavailable")
    print("  CPU p95 ms", " ".join(
        f'{k}={percentile([r[k + "_us"] for r in rows], .95)/1000:.2f}'
        for k in ("update", "scene", "mirror_cpu", "env_cpu", "render",
                  "xr_wait", "acquire", "end_xr", "submit", "pipeline")))


def report(session, rows, dropped):
    print(f"Session {session}, {dropped} rows dropped by writer")
    groups = defaultdict(list)
    for f in rows:
        key = tuple(f[k] for k in ("track", "car", "width", "height", "hz", "msaa", "multiview"))
        groups[key].append(f)
    for (track, car, w, h, rate, msaa, mv), group in groups.items():
        hz = f"{rate} Hz" if rate else "preview"
        print(f"{track} {car} {w}x{h}/eye {hz}, MSAA {msaa}x, multiview={mv}")
        stats(group)
        moving = [r for r in group if abs(r["kph"]) >= 10]
        if moving:
            print("Moving (>=10 km/h)")
            stats(moving)
        sectors = defaultdict(list)
        for r in moving:
            if r["slice"] >= 0:
                sectors[r["slice"] // 20].append(r)
        sectors = [(fmean(r["dt"] for r in s), k, s) for k, s in sectors.items() if len(s) >= 20]
        for _, k, sector in sorted(sectors, reverse=True)[:5]:
            print(f"  Slices {k*20}..{k*20+19}")
            stats(sector)
        print("Longest intervals (ms)")
        for f in sorted(moving or group, key=lambda f: -f["dt"])[:6]:
            gpu = f["sample"]
            print(f'  #{f["frame"]} tick {f["tick"]} lap {f["lap"]} slice {f["slice"]} '
                  f'{f["kph"]} km/h wall={f["dt"]:.2f} '
                  f'gpu={gpu["gpu"] if gpu else "n/a"} pipeline={f["pipeline_us"]/1000:.2f} '
                  f'XRwait={f["xr_wait_us"]/1000:.2f} draws={f["draws"]} tris={f["triangles"]}')


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", type=Path, nargs="+", help="trace files or directories")
    args = parser.parse_args()
    paths = [p for src in args.paths for p in (src.glob("frames-*.csv") if src.is_dir() else [src])]
    if not paths:
        parser.error("no frames-*.csv found")
    for recording in load(paths):
        report(*recording)
