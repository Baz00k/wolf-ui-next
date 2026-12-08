#!/usr/bin/env python3
"""Launch timing summary for measure-wolf.sh output dirs.

    scripts/startup-summary.py /tmp/wolf-rune-proof/startup/runs/*

For every `logs-<label>-<phase>/` under the given dirs prints, in ms from `docker run`:
container started (entrypoint begins), app `main` (only with WOLF_UI_STARTUP_TRACE), Rune's
`frame.first.presented`, and the compositor's first visible-content frame. Then the median of
first visible content per label.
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
            stats = json.load(open(os.path.join(frames, "stats.json")))
        except (OSError, ValueError):
            continue
        content = stats.get("first_content_after_start_wall_ns")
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
        rows.append((label, phase, root, ms(started), ms(main), ms(presented), ms(content)))

fmt = lambda v: "-" if v is None else f"{v:7.0f}"  # noqa: E731
print("| label | phase | run dir | container started | app main | first frame presented | first visible content |")
print("| --- | --- | --- | ---: | ---: | ---: | ---: |")
for label, phase, root, s, mn, p, c in rows:
    print(f"| {label} | {phase} | {os.path.basename(root)} | {fmt(s)} | {fmt(mn)} | {fmt(p)} | {fmt(c)} |")

print()
by = {}
for label, phase, _, s, mn, p, c in rows:
    if c is not None:
        by.setdefault((label, phase), []).append(c)
for (label, phase), vals in sorted(by.items()):
    vals.sort()
    print(f"{label} {phase}: median {statistics.median(vals):.0f} ms, n={len(vals)}, runs " + ", ".join(f"{v:.0f}" for v in vals))
