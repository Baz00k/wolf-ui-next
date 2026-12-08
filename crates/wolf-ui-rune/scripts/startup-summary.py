#!/usr/bin/env python3
"""Launch timing summary for measure-wolf.sh output dirs.

    scripts/startup-summary.py /tmp/wolf-rune-proof/startup/runs/*

For every `logs-<label>-<phase>/` under the given dirs prints, in ms from `docker run`:
container started (entrypoint begins), app `main` (only with WOLF_UI_STARTUP_TRACE), Rune's
`frame.first.presented`, the compositor's first lit frame (any pixel > 5 % grey, the harness'
"first visible content"), and the first UI frame: the first lit-fraction change after launch with
0.01 % < lit < 50 %, which skips a blank light window flash (both UIs are dark). Then medians per
label, also counted from container start to factor out `docker run` overhead.
"""

import datetime
import glob
import json
import os
import re
import statistics
import sys


def started_ns(path):
    try:
        raw = open(path).read().strip()
    except OSError:
        return None
    # 2026-12-08T15:10:55.123456789Z -> ns since epoch
    m = re.match(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(?:\.(\d+))?Z", raw)
    if not m:
        return None
    base = datetime.datetime.strptime(m.group(1), "%Y-%m-%dT%H:%M:%S").replace(
        tzinfo=datetime.timezone.utc
    )
    frac = (m.group(2) or "0").ljust(9, "0")[:9]
    return int(base.timestamp()) * 1_000_000_000 + int(frac)


rows = []
for root in sys.argv[1:]:
    for logs in sorted(glob.glob(os.path.join(root, "logs-*"))):
        m = re.match(r"logs-(.*)-(ids|meter)$", os.path.basename(logs))
        if not m:
            continue
        label, phase = m.groups()
        frames = os.path.join(root, f"frames-{label}-{phase}")
        try:
            t0 = int(open(os.path.join(logs, "app-start-ns")).read())
            final = os.path.join(frames, "final.json")
            stats = json.load(open(final if os.path.exists(final) else os.path.join(frames, "stats.json")))
        except (OSError, ValueError):
            continue
        content = stats.get("first_content_after_start_wall_ns")
        ui = next(
            (e["wall_ns"] for e in stats.get("lit_timeline_after_start", []) if 0.0001 < e["lit"] < 0.5),
            None,
        )
        started = started_ns(os.path.join(logs, "container-started-at"))
        main = presented = None
        try:
            log = open(os.path.join(logs, "app.log"), errors="replace").read()
            mm = re.search(r"main_wall_ns=(\d+)", log)
            if mm:
                main = int(mm.group(1))
                pm = re.search(r"STARTUP_TRACE\s+([\d.]+) ms\s+frame\.first\.presented", log)
                if pm:
                    presented = main + int(float(pm.group(1)) * 1e6)
        except OSError:
            pass
        ms = lambda t: None if t is None else (t - t0) / 1e6  # noqa: E731
        rows.append((label, phase, root, ms(started), ms(main), ms(presented), ms(content), ms(ui)))

fmt = lambda v: "-" if v is None else f"{v:7.0f}"  # noqa: E731
print("| label | phase | run dir | container started | app main | first frame presented | first lit frame | first UI frame | UI − container start |")
print("| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |")
for label, phase, root, s, mn, p, c, ui in rows:
    since = None if ui is None or s is None else ui - s
    print(f"| {label} | {phase} | {os.path.basename(root)} | {fmt(s)} | {fmt(mn)} | {fmt(p)} | {fmt(c)} | {fmt(ui)} | {fmt(since)} |")

print()
groups = {}
for label, phase, _, s, mn, p, c, ui in rows:
    g = groups.setdefault((label, phase), {"first lit": [], "first UI": [], "UI from container start": []})
    if c is not None:
        g["first lit"].append(c)
    if ui is not None:
        g["first UI"].append(ui)
        if s is not None:
            g["UI from container start"].append(ui - s)
for (label, phase), g in sorted(groups.items()):
    for name, vals in g.items():
        if vals:
            vals.sort()
            print(f"{label} {phase} {name}: median {statistics.median(vals):.0f} ms (n={len(vals)}: " + ", ".join(f"{v:.0f}" for v in vals) + ")")
