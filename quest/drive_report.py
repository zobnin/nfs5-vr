"""Offline analysis of an AI drive. No device access."""
import csv
import math
from collections import defaultdict
from statistics import fmean

import render_trace

START_TICK = 448  # open-unleashed/src/hud.rs
SECTOR = 20


def write_csv(path, rows):
    with path.open("w", newline="", encoding="utf-8") as out:
        writer = csv.DictWriter(out, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)


def metrics(rows):
    times = [r["dt"] for r in rows]
    gpu = [r["sample"]["gpu"] for r in rows if r["sample"]]
    misses = [r["miss"] for r in rows if r["miss"] is not None]

    def p95(values):
        return round(render_trace.percentile(values, .95), 2) if values else None

    return dict(frames=len(rows), seconds=round(sum(times) / 1000, 2),
                fps=round(1000 / fmean(times), 2), p95_ms=p95(times),
                p99_ms=round(render_trace.percentile(times, .99), 2),
                worst_ms=round(max(times), 2), missed=sum(misses) if misses else None,
                xr_deltas=len(misses), gpu_samples=len(gpu), gpu_p95_ms=p95(gpu),
                **{k + "_p95_ms": p95([r[k + "_us"] / 1000 for r in rows])
                   for k in ("update", "scene", "render", "pipeline", "xr_wait")},
                draws_p95=p95([r["draws"] for r in rows]),
                triangles_p95=p95([r["triangles"] for r in rows]))


def candidates(rows):
    # Changes to visible geometry are leads for inspection, not proof of flicker.
    # Raw triangle counts also change when the mirror is refreshed.
    events = []
    prev = None
    for r in rows:
        delta = None
        flags = []
        if (prev and r["frame"] == prev["frame"] + 1 and
                0 <= r["tick"] - prev["tick"] <= 4 and
                r["multiview"] == prev["multiview"] and
                math.dist([r[k] for k in "xyz"], [prev[k] for k in "xyz"]) <= 6):
            delta = r["visible"] - prev["visible"]
            if abs(delta) >= max(40, .25 * prev["visible"]):
                flags.append("visibility")
        if r["draws"] == 0 or r["triangles"] == 0:
            flags.append("empty")
        if r["miss"]:
            flags.append("miss")
        if r["dt"] >= 1.5 * r["period_ns"] / 1e6:
            flags.append("slow")
        prev = r
        if flags:
            events.append(dict(reason="+".join(flags), frame=r["frame"], tick=r["tick"],
                               lap=r["lap"], slice=r["slice"], kph=r["kph"],
                               elapsed_s=round(r["end_us"] / 1e6, 3),
                               wall_ms=r["dt"], missed=r["miss"], visible=r["visible"],
                               delta_visible=delta, draws=r["draws"], triangles=r["triangles"],
                               gpu_ms=r["sample"]["gpu"] if r["sample"] else None,
                               pipeline_ms=r["pipeline_us"] / 1000,
                               **{k: r[k] for k in "xyz"}))
    return events


def select_sites(events, limit):
    visual = sorted((e for e in events if "visibility" in e["reason"] or "empty" in e["reason"]),
                    key=lambda e: ("empty" in e["reason"], abs(e["delta_visible"] or 0)))
    slow = sorted((e for e in events if e["tick"] >= START_TICK and
                   ("slow" in e["reason"] or "miss" in e["reason"])),
                  key=lambda e: (e["missed"] or 0, e["wall_ms"]))
    sites = []
    # Keep separate incidents. A single hitch can span several consecutive frames.
    while (visual or slow) and len(sites) < limit:
        for queue in (visual, slow):
            while queue and len(sites) < limit:
                e = queue.pop()
                if all(abs(s["tick"] - e["tick"]) >= 128 for s in sites):
                    sites.append(e)
                    break
    return sites


def summarize(folder, track, car, opponents, finish_tick, captures):
    recordings = list(render_trace.load(folder.glob("frames-*.csv")))
    if len(recordings) != 1:
        raise ValueError("expected one OpenXR recording")
    session, rows, dropped = recordings[0]
    if not rows or any((r["track"].lower(), r["car"].lower(), r["view"], r["opponents"])
                       != (track, car, 1, opponents) or not r["xr_ns"] for r in rows):
        raise ValueError("missing or mismatched cockpit, car, opponents, track or OpenXR timing")
    if any(a["tick"] > b["tick"] for a, b in zip(rows, rows[1:])):
        raise ValueError("race restarted")
    # On resume the runtime can report predicted times but period=0 for
    # several frames. Keep valid intervals on both sides of the discontinuity.
    rows = [r for r in rows if r["hz"] > 0]
    drive = [r for r in rows if r["tick"] >= START_TICK and
             (finish_tick is None or r["tick"] <= finish_tick)]
    if not drive or not any(abs(r["kph"]) >= 10 for r in drive):
        raise ValueError("no driving recorded")
    groups = defaultdict(list)
    for r in drive:
        groups[r["lap"], r["slice"] // SECTOR].append(r)
    sectors = [dict(lap=lap, first=s * SECTOR, last=s * SECTOR + SECTOR - 1,
                    **metrics(group)) for (lap, s), group in groups.items()]
    write_csv(folder / "sectors.csv", sectors)
    grid = [r for r in rows if r["tick"] < START_TICK]
    events = candidates(drive)
    # Include visual jumps on the standing grid. Exclude loading and shader warmup
    # from the race's timing and slow-frame ranking.
    events[:0] = [e for e in candidates(grid) if "visibility" in e["reason"] or "empty" in e["reason"]]
    if events:
        write_csv(folder / "events.csv", events)
    modes = sorted({(r["width"], r["height"], r["hz"], r["msaa"], r["multiview"]) for r in drive})
    # A truncated trace or missing frames must not look like an uninterrupted run.
    gaps = sum(b["frame"] != a["frame"] + 1 for a, b in zip(drive, drive[1:]))
    partial = (rows[0]["tick"] > START_TICK or finish_tick is None or
               rows[-1]["tick"] + 16 < finish_tick or dropped or gaps or len(modes) != 1)
    worst = sorted((s for s in sectors if s["frames"] >= 20), key=lambda s: s["fps"])[:5]
    return dict(session=session, finish_tick=finish_tick, partial=bool(partial), dropped=dropped, gaps=gaps,
                first_tick=drive[0]["tick"], last_tick=drive[-1]["tick"], modes=modes,
                grid=metrics(grid) if grid else None, overall=metrics(drive),
                slowest=worst, events=len(events),
                sites=select_sites(events, captures))


def screenshot_ticks(sites):
    return sorted({max(1, s["tick"] + dt) for s in sites for dt in (-4, 0, 4)})


def check_positions(folder, sites):
    # The diagnostic --record CSV contains physics positions every other tick.
    # Do not label another trajectory's images as evidence of a measured event.
    with (folder / "positions.csv").open(newline="") as f:
        positions = {int(r["tick"]): r for r in csv.DictReader(f) if r.get("slice")}
    for s in sites:
        pos = positions.get(s["tick"] & ~1)
        if pos:
            s["offset_m"] = round(math.dist([float(pos[k]) for k in "xyz"],
                                            [s[k] for k in "xyz"]), 2)
        s["matched"] = s.get("offset_m", math.inf) <= 5


def markdown(runs):
    lines = ["# Quest AI drives", "",
             "Timing covers the live cockpit race from GO. A slice is a track position.",
             "Visibility changes are inspection hints. Stills use a separate fixed-head run.",
             ""]
    for r in runs:
        name = r["folder"]
        lines += [f"## {name} / {r['car']} / {r['status']}", ""]
        if "overall" not in r:
            lines += [r.get("error", ""), ""]
            continue
        m = r["overall"]
        modes = ", ".join(f"{w}×{h} per eye at {hz} Hz, MSAA {msaa}×, multiview {mv}"
                          for w, h, hz, msaa, mv in r["modes"])
        gpu = f"{m['gpu_p95_ms']} ms" if m["gpu_samples"] else "unavailable"
        lines += [modes + ".", "", f"{m['fps']} FPS, p95 {m['p95_ms']} ms, p99 {m['p99_ms']} ms, "
                  f"worst {m['worst_ms']} ms, missed intervals {m['missed']}, "
                  f"GPU p95 {gpu}.", "",
                  f"Trace gaps {r['gaps']}, dropped rows {r['dropped']}. "
                  f"[Sectors]({name}/sectors.csv) " +
                  (f"[Events]({name}/events.csv)" if r["events"] else ""), ""]
        if r.get("render_errors"):
            lines += [f"Renderer errors in [the live log]({name}/live.log).", ""]
        for a in r["slowest"]:
            lines.append(f"- Lap {a['lap'] + 1}, slices {a['first']}–{a['last']}, "
                         f"{a['fps']} FPS, p95 {a['p95_ms']} ms, missed {a['missed']}")
        lines.append("")
        if r.get("preview"):
            lines.extend([r["preview"], ""])
        for s in r["sites"]:
            lines += [f"Slice {s['slice']}, tick {s['tick']}, {s['reason']}, "
                      f"{s['wall_ms']} ms, visible change {s['delta_visible']}.", ""]
            if s.get("matched"):
                lines += [f"[{tick}]({name}/view.t{tick}.png)" for tick in screenshot_ticks([s])]
                lines.append("")
            elif "matched" in s:
                lines += ["Position mismatch. Check positions.csv before using these images.", ""]
    return "\n".join(lines).rstrip() + "\n"
