"""Check Overview C/N₀, L1 profile replay and exports on a copy of the replay QA library."""

import argparse
import csv
import hashlib
import json
import math
import runpy
import shutil
import sqlite3
from array import array
from contextlib import closing
from decimal import Decimal
from pathlib import Path

from qa_common import digest, new_output, save

replay = runpy.run_path(str(Path(__file__).with_name("check-replay-interaction.py")))
capture, elements, tap, wait = (replay[k] for k in ("capture", "elements", "tap", "wait"))
PRNS = (3, 10, 16, 25, 26, 28, 29, 31, 32)


def fingerprint(db):
    with closing(sqlite3.connect(db)) as conn:
        return [
            hashlib.sha256(settings + blob).hexdigest()
            for settings, blob in conn.execute(
                "select cast(settings as blob), cast(snapshot as blob) from analysis_runs order by id"
            )
        ]


def seed(db, language, scheme, index, prn, split=False, *, page="Tracking", run_id=2):
    def pane(p):
        return {"page": page, "prn": p, "single_tracking": False}

    location = {
        "active": "Left",
        "cursor": index,
        "events": False,
        "left": pane(prn),
        "right": pane(28) if split else None,
    }
    with closing(sqlite3.connect(db)) as conn, conn:
        conn.executemany(
            "insert or replace into workbench_preferences(name,value) values(?,?)",
            [
                ("interface", json.dumps({"language": language, "scheme": scheme})),
                ("analysis_workspace", json.dumps({"location": location, "run_id": run_id, "version": 1})),
            ],
        )


def delta_ratio(track):
    # Restore TrackDiag's f32 taps before computing the f64 ratio. The JSON
    # decimals alone can round the last digit of the displayed value differently.
    early, late, i, q = array("f", [track["early"], track["late"], *track["prompt"]])
    return (early - late) / math.hypot(i, q)


def check_readout(screen, epoch, prn):
    assert str(epoch["start_sample"]) in screen["profile-time"]["text"]
    (track,) = [t for t in epoch["telemetry"]["tracks"] if t["prn"] == prn]
    (sat,) = [s for s in epoch["telemetry"]["satellites"] if s["prn"] == prn]
    assert sat["channel"] in ("Healthy", "Suspect")
    weak = sat["channel"] == "Suspect"
    delta = delta_ratio(track)
    assert "profile-delta-ratio" in screen and "correlator-plot" in screen
    assert screen["profile-prn"]["text"] == f"G{prn:02}"
    assert screen["profile-delta-value"]["text"] == ("—" if weak else f"{delta:+.4f}")
    if not weak:
        hint = screen["profile-direction"]["text"]
        if delta == 0:
            assert hint in ("Equal magnitudes", "两侧幅度相同")
        else:
            assert hint in (("Early stronger", "超前支路较强") if delta > 0 else ("Late stronger", "滞后支路较强"))
    x, y, w, h = screen["profile-canvas"]["rect"]
    centers = []
    for name in "EPL":
        mark = screen["profile-tap-" + name]
        left, top, width, height = mark["rect"]
        centers.append(left + width / 2)
        assert mark["text"] == name and abs(y - top) < 0.1 and height < h
    assert x < centers[0] < centers[1] < centers[2] < x + w
    assert abs(centers[1] - (x + w / 2)) < 0.1
    assert abs(centers[1] * 2 - centers[0] - centers[2]) < 0.1
    if "tracking-single-canvas" in screen:
        assert screen["tracking-single-prn-value"]["text"] == f"G{prn:02}"
    elif weak:
        assert "Δ ratio —" in screen["sqm-values"]["text"]
    else:
        assert f"{delta:+.5f}" in screen["sqm-values"]["text"], (delta, screen["sqm-values"]["text"])
    if "inspector-prn" in screen:
        assert screen["inspector-prn"]["text"] == f"G{prn:02}"
        assert int(screen["inspector-sample"]["text"]) == epoch["start_sample"]
        if weak:
            assert screen["inspector-delta-ratio"]["text"] == "—"
        else:
            assert abs(float(screen["inspector-delta-ratio"]["text"]) - delta) <= 5.1e-6
    if "profile" in track:
        assert "21 × 0.10 chip" in screen["profile-legend"]["text"]
    else:
        assert "profile-reason" in screen and "E / P / L" in screen["profile-legend"]["text"]


def interactions(binary, db, epochs, first, scroll):
    seed(db, "English", "Light", 900, 31)
    x, _, width, _ = first["timeline"]["rect"]
    y = first["time-ruler"]["rect"][1] + 7
    drag = [
        {"t": t, "type": kind, "x": x + 7 + f * (width - 14), "y": y}
        for t, kind, f in [(4.5, "down", 0.35), (4.7, "move", 0.62), (4.9, "up", 0.62)]
    ]
    events = [
        wait(0.1, "timeline-annotations"),
        tap(0.7, "tracking-prn-g28"),
        scroll,
        tap(2.0, "play"),
        tap(3.0, "play"),
        *drag,
    ]
    trees, _ = capture(
        binary,
        db,
        "interaction",
        events,
        {"selected": 1.8, "playing": 2.8, "paused": 3.4, "frozen": 4.3, "dragged": 5.5},
        size="1568x900",
    )
    by_sample = {e["start_sample"]: e for e in epochs}
    samples = {}
    for name, tree in trees.items():
        screen = elements(tree)
        sample = samples[name] = int(screen["inspector-sample"]["text"])
        check_readout(screen, by_sample[sample], 28)
    assert samples["selected"] == epochs[900]["start_sample"] < samples["playing"] <= samples["paused"]
    assert samples["paused"] == samples["frozen"] < samples["dragged"]
    assert abs(samples["dragged"] / epochs[-1]["start_sample"] - 0.62) < 0.003
    return samples


def keyboard_navigation(binary, db, epoch):
    """Right used to seek the recording when a page tab had focus."""
    seed(db, "English", "Dark", 900, 31)
    key = replay["key"]
    trees, _ = capture(
        binary, db, "keyboard",
        [wait(0.1, "timeline-annotations"), tap(0.5, "view-tracking"), key(1, "Right"), key(1.6, "Enter"),
         key(2.2, "Left"), key(2.8, "Enter"), tap(3.4, "tracking-metric-0"), key(4, "Right"), key(4.6, "Enter")],
        {"browse": 1.4, "open": 2, "return": 3.2, "metric": 4.4, "confirm": 5},
    )
    for step, selected, focused in [
        ("browse", "view-tracking", "view-navigation"),
        ("open", "view-navigation", "view-navigation"),
        ("return", "view-tracking", "view-tracking"),
        ("metric", "tracking-metric-0", "tracking-metric-1"),
        ("confirm", "tracking-metric-1", "tracking-metric-1"),
    ]:
        screen = elements(trees[step])
        assert screen[focused]["focusVisible"] and screen[selected]["itemSelected"], step
        assert (focused + "-selection" in screen) == (selected == focused), step
        assert int(screen["inspector-sample"]["text"]) == epoch["start_sample"], step
        assert screen["inspector-prn"]["text"] == "G31" and "current-run-2" in screen, step
        if step != "open":
            check_readout(screen, epoch, 31)
    return list(trees)


def continuity(run):
    prns = set(PRNS)
    epochs = run["epochs"]
    assert run["samples"] == 1121845248 and len(epochs) == 1346
    assert epochs[-1]["start_sample"] == 109661 * 10230 and epochs[-1]["samples"] == 10230
    first = next(i for i, e in enumerate(epochs) if prns <= {
        s["prn"] for s in e["telemetry"]["satellites"] if s["channel"] == "Healthy"
    })
    assert epochs[first]["start_sample"] == 2020 * 10230
    weak = 0
    for epoch in epochs[first:]:
        data = epoch["telemetry"]
        sats = {s["prn"]: s for s in data["satellites"]}
        tracks = {t["prn"]: t for t in data["tracks"]}
        for prn in prns:
            sat = sats[prn]
            assert sat["channel"] in ("Healthy", "Suspect"), (prn, epoch["start_sample"])
            weak += sat["channel"] == "Suspect"
            assert sat["cn0"] and math.isfinite(sat["cn0"]) and sat["cn0"] > 0
            assert len(tracks[prn]["profile"]["iq"]) == 21
            assert all(msg.split()[:2] not in (["LOSS", f"G{prn:02}"], ["REACQ", f"G{prn:02}"])
                       for msg in data["events"])
    assert weak == 359
    positions = [e["telemetry"] for e in epochs if e["telemetry"]["position"] is not None]
    fixes = sum(t["pvt_age_ms"] == 0 for t in positions)
    assert len(positions) == 489 and fixes == 63
    return {"first": first, "readings": (len(epochs) - first) * len(prns), "weak": weak, "fixes": fixes}


def weak_tracking(binary, db, epochs):
    index, sat = next((i, s) for i, e in enumerate(epochs) if e["start_sample"] > 5_000 * 10230
                      for s in e["telemetry"]["satellites"] if s["prn"] == 16 and s["channel"] == "Suspect")
    seed(db, "English", "Light", index, 16)
    events = [wait(0.1, "timeline-annotations"), tap(1.2, "tracking-single-toggle"), tap(2.2, "next-epoch")]
    trees, _ = capture(binary, db, "weak", events, {"multi": 0.9, "single": 2.0, "healthy": 2.9}, size="1568x900")
    healthy = elements(trees["healthy"])
    check_readout(healthy, epochs[index + 1], 16)
    assert healthy["inspector-channel"]["text"] == "Locked"
    for name in ("multi", "single"):
        screen = elements(trees[name])
        check_readout(screen, epochs[index], 16)
        assert screen["inspector-channel"]["text"] == "Weak tracking"
        assert "SQM unavailable" in screen["profile-reason"]["text"]
        value = f'{sat["cn0"]:.1f}'
        assert screen["inspector-cn0"]["text"] == value + " dB-Hz"
        if name == "multi":
            assert screen["tracking-prn-value-g16"]["text"] == value + "*"
            assert screen["tracking-selected-value"]["text"] == value and "track-g16" in screen
            count = sum(s["channel"] == "Healthy" for s in epochs[index]["telemetry"]["satellites"])
            assert screen["tracking-lock-summary"]["text"] == f"{count} locked"
        else:
            assert screen["tracking-single-cn0-value"]["text"] == value
            assert screen["tracking-single-nav-value"]["text"] == "Weak tracking"
            for key in ("correlator-plot", "profile-delta-ratio"):
                assert screen[key]["rect"] == healthy[key]["rect"]
    return index


def check_overview(screen, epoch, mode, focus=16):
    """The nine LabSat channels stay in the same lock segment from 2.020 s onwards."""
    assert int(screen["inspector-sample"]["text"]) == epoch["start_sample"]
    sats = {s["prn"]: s for s in epoch["telemetry"]["satellites"]}
    locked = [s["cn0"] for s in sats.values() if s["channel"] == "Healthy"]
    assert screen["locked-satellite-count"]["text"] == f"{len(locked)} tracked"
    valid = [v for v in locked if v is not None]
    mean = f"{sum(valid) / len(valid):.1f}" if valid else "—"
    assert screen["cn0-detail"]["text"] == f"Mean {mean} dB-Hz"
    assert f"cn0-mode-{mode}-selection" in screen
    for prn in PRNS:
        sat = sats[prn]
        assert sat["channel"] in ("Healthy", "Suspect")
        weak = sat["channel"] == "Suspect"
        level = "—" if sat["cn0"] is None else f'{sat["cn0"]:.1f}'
        value = level + ("*" if weak else "")
        assert screen[f"cn0-read-g{prn:02}"]["text"] == (level if mode == "overlay" else value)
        marker = screen.get(f"cn0-weak-g{prn:02}")
        assert (marker is not None) == (mode == "overlay" and weak)
        if marker:
            assert marker["opacity"] == 1 and not marker.get("exiting")
        assert screen[f"sat-cn0-g{prn:02}"]["text"] == value
        if prn == focus:
            assert screen["sky-focus-cn0"]["text"] == value + " dB-Hz"
            assert screen["sky-focus-status"]["text"] == ("Weak tracking" if weak else "Locked")
            if weak:
                assert f"sky-g{prn:02}" not in screen
                assert screen["inspector-delta-ratio"]["text"] == "—"


def overview(binary, db, epochs, index):
    seed(db, "English", "Dark", index, 16, page="Overview")
    events = [wait(0.1, "timeline-annotations"), tap(1.2, "cn0-mode-overlay"), tap(2, "cn0-mode-bars"),
              tap(2.8, "cn0-mode-rows"), tap(3.4, "next-epoch"), tap(4, "last-epoch")]
    trees, _ = capture(binary, db, "overview", events,
                       {"rows": 1, "overlay": 1.8, "bars": 2.6, "locked": 3.9, "last": 4.6})
    for name, tree in trees.items():
        i = {"locked": index + 1, "last": -1}.get(name, index)
        check_overview(elements(tree), epochs[i], name if i == index else "rows")

    # During the first 0.24 s after a step, an ordinary exit animation can
    # leave the preceding epoch's star or sky label over the new reading.
    seed(db, "English", "Dark", 904, 16, page="Overview")
    events = [wait(0.1, "timeline-annotations"), tap(0.4, "cn0-mode-overlay"),
              tap(1, "next-epoch"), tap(1.8, "next-epoch")]
    trees, _ = capture(binary, db, "overview-step", events, {904: 0.95, 905: 1.12, 906: 1.92})
    for i, tree in trees.items():
        screen = elements(tree)
        check_overview(screen, epochs[i], "overlay")
        assert ("sky-g16" in screen) == (i != 905)

    # The old and new recordings differ here during bit synchronization.
    seed(db, "English", "Light", 237, 3, page="Overview")
    trees, _ = capture(binary, db, "overview-sync", [wait(0.1, "timeline-annotations")], {237: 1})
    check_overview(elements(trees[237]), epochs[237], "rows", focus=3)

    # The replay fixture also contains a demo with an explicit loss and reacquisition.
    seed(db, "English", "Light", 51, 16, page="Overview", run_id=1)
    events = [wait(0.1, "timeline-annotations"), tap(1, "next-epoch")]
    events.extend(tap(2 + i * 0.25, "next-epoch") for i in range(12))
    trees, _ = capture(binary, db, "overview-loss", events, {"before": 0.9, "loss": 1.12, "last": 4.7, "back": 5.5})
    for name, value in [("before", "37.4"), ("loss", "LOST"), ("last", "LOST"), ("back", "39.9")]:
        screen = elements(trees[name])
        assert screen["cn0-read-g16"]["text"] == value
        assert screen["sky-focus-cn0"]["text"] == ("—" if value == "LOST" else value) + " dB-Hz"
        assert ("sat-g16" in screen) == (value != "LOST")

    seed(db, "English", "Light", 51, 16, run_id=1)
    trees, _ = capture(binary, db, "profile-loss", events, {51: 0.9, 52: 1.12, 63: 4.7, 64: 4.87})
    for i, tree in trees.items():
        screen = elements(tree)
        assert ("profile-gap" in screen) == (52 <= i < 64)
        for key in ("profile-legend", "correlator-plot", "profile-delta-value"):
            assert (key in screen) == (i in (51, 64)), (i, key)


def every_epoch(binary, db, run):
    """Step the native replay cursor. Bound tree storage to one batch at a time."""
    counts = continuity(run)
    epochs = run["epochs"]
    first = counts["first"]
    for page in ("Overview", "Tracking"):
        layout = None
        for start in range(first, len(epochs), 40):
            seed(db, "English", "Light", start, 16, page=page)
            group = range(start, min(start + 40, len(epochs)))
            events = [wait(0.1, "timeline-annotations")]
            events.extend(tap(round(1 + (i - start) * 0.2, 2), "next-epoch") for i in group[1:])
            times = {i: round(1.12 + (i - start) * 0.2, 2) for i in group}
            name = f"{page}-{start}"
            trees, _ = capture(binary, db, name, events, times)
            for i, tree in trees.items():
                screen = elements(tree)
                if page == "Overview":
                    check_overview(screen, epochs[i], "rows")
                else:
                    check_readout(screen, epochs[i], 16)
                    keys = ("correlator-plot", "profile-delta-ratio", "profile-tap-E", "profile-tap-P", "profile-tap-L")
                    coords = [screen[key]["rect"] for key in keys]
                    layout = layout or coords
                    assert coords == layout, (i, coords, layout)
                    sats = {s["prn"]: s for s in epochs[i]["telemetry"]["satellites"]}
                    count = sum(s["channel"] == "Healthy" for s in sats.values())
                    assert screen["tracking-lock-summary"]["text"] == f"{count} locked"
                    for prn in PRNS:
                        weak = sats[prn]["channel"] == "Suspect"
                        value = f'{sats[prn]["cn0"]:.1f}' + ("*" if weak else "")
                        assert screen[f"tracking-prn-value-g{prn:02}"]["text"] == value, (i, prn)
            for path in (db.parent / name).glob("tree*.json"):
                path.unlink()
    return counts


def live(binary, root):
    db = root / "live.sqlite3"
    events = [
        replay["drop"](0.3),
        tap(1.0, "start-analysis"),
        wait(1.3, "runs-progress"),
        tap(1.6, "view-tracking"),
        wait(2.0, "tracking-prn-g31", 60),
        tap(2.3, "tracking-prn-g31"),
        tap(5.5, "runs-pause"),
        tap(7.1, "view-overview"),
        tap(7.9, "cn0-mode-overlay"),
        tap(8.7, "cn0-mode-bars"),
        tap(9.5, "cn0-mode-rows"),
        tap(10.3, "runs-pause"),
        tap(11.8, "view-tracking"),
        wait(13.0, "record-1", 420),
    ]
    trees, _ = capture(
        binary,
        db,
        "background",
        events,
        {"a": 3.5, "b": 5.0, "paused": 6.0, "frozen": 7.0, "rows": 7.8, "overlay": 8.6,
         "bars": 9.4, "running": 11.7, "resumed": 12.9, "saved": 14.0},
        size="1568x900",
    )
    with closing(sqlite3.connect(db)) as conn:
        run = json.loads(conn.execute("select snapshot from analysis_runs where id=1").fetchone()[0])
    by_sample = {e["start_sample"]: e for e in run["epochs"]}
    samples = {}
    for name, tree in trees.items():
        screen = elements(tree)
        sample = samples[name] = int(screen["inspector-sample"]["text"])
        assert ("runs-progress" in screen) == (name != "saved")
        if name in ("rows", "overlay", "bars", "running"):
            check_overview(screen, by_sample[sample], "rows" if name == "running" else name, focus=31)
            continue
        assert "21 × 0.10 chip" in screen["profile-legend"]["text"]
        check_readout(screen, by_sample[sample], 31)
    assert samples["a"] < samples["b"] <= samples["paused"] < samples["running"] <= samples["resumed"]
    assert all(samples[name] == samples["paused"] for name in ("frozen", "rows", "overlay", "bars"))
    assert samples["saved"] == run["epochs"][-1]["start_sample"]
    saved = elements(trees["saved"])
    for prn in PRNS:
        assert float(saved[f"tracking-prn-value-g{prn:02}"]["text"]) > 0
    return {**samples, **continuity(run)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ("binary", "library", "out"):
        parser.add_argument("--" + flag, type=Path, required=True)
    parser.add_argument(
        "--live", action="store_true", help="also process the real LabSat 4 L1 IQ with pause/resume"
    )
    parser.add_argument("--every-epoch", action="store_true", help="step through all nine-channel epochs of a new recording")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    root = new_output(args.out, replay["signal"]["OUTPUT"])
    db = root / "copy.sqlite3"
    shutil.copyfile(args.library, db)
    before = fingerprint(db)
    with closing(sqlite3.connect(db)) as conn:
        run = json.loads(conn.execute("select snapshot from analysis_runs where id=2").fetchone()[0])
    epochs = run["epochs"]
    assert len(epochs) == 1346
    cases = [
        ("en", "English", "Light", "1568x900", False),
        ("zh", "zh-Hans", "Dark", "1568x900", False),
        ("laptop", "English", "Light", "1280x760", False),
        ("short", "English", "Dark", "1280x759", False),
        ("small", "zh-Hans", "Light", "540x520", False),
        ("split", "English", "Dark", "1568x900", True),
    ]
    evidence = {"binary": digest(binary), "snapshots": before, "cases": {}}
    for case in cases:
        name, _, _, _, split = case

        def render(stage, actions, at, case=case):
            name, language, scheme, size, split = case
            seed(db, language, scheme, 900, 31, split)
            trees, _ = capture(
                binary,
                db,
                name + "-" + stage,
                [wait(0.1, "timeline-annotations"), *actions],
                {"done": at},
                size=size,
            )
            return elements(trees["done"], "left" if split else None)

        first = render("initial", [], 1.0)
        x, y, w, h = first["Tracking"]["rect"]
        if not split:
            switch = tap(1.2, "tracking-single-toggle")
            single = render("single", [switch], 1.9)
            if name == "small":
                top = single["correlator-plot"]["rect"][1]
                reveal = dict(t=2, type="scroll", x=x + 12, y=y + h / 2, dy=y + 10 - top)
                single = render("single-scroll", [switch, reveal], 2.8)
            check_readout(single, epochs[900], 31)
            check_readout(first, epochs[900], 31)
            if name == "en" and "E / P / L" in first["profile-legend"]["text"]:
                assert "Reprocess" in first["profile-reason"]["text"]
            for screen in ([single] if name == "small" else [first, single]):
                for key in ("correlator-plot", "profile-delta-ratio"):
                    replay["workbench"]["visible_in"](screen, key, "Tracking")
            if name == "en":
                changed = render("single-switch", [switch, tap(2.0, "tracking-single-prn-g28"),
                                                    tap(2.5, "next-epoch")], 3.2)
                check_readout(changed, epochs[901], 28)
        top = first["tracking-correlator"]["rect"][1]
        scroll = {"t": 1.25, "type": "scroll", "x": x + 10, "y": y + h / 2, "dy": y + 6 - top}
        frame = render("profile", [scroll], 2.0)
        button = frame["profile-ideal"]["path"] if split else "profile-ideal"
        next_frame = render("next", [scroll, tap(2.1, button), tap(2.8, "next-epoch")], 3.6)
        for index, screen in [(900, frame), (901, next_frame)]:
            check_readout(screen, epochs[index], 31)
            a, b, c, d = screen["correlator-plot"]["rect"]
            assert x <= a and a + c <= x + w + 1 and y <= b and b + d <= y + h + 1, (x, y, w, h, a, b, c, d)
        evidence["cases"][name] = [s["sqm-values"]["text"] for s in (frame, next_frame)]
        assert frame["profile-ideal"]["fill"] != next_frame["profile-ideal"]["fill"]
        if split:
            for stage, index in [("profile", 900), ("next", 901)]:
                tree = json.loads((root / ("split-" + stage) / "tree.json").read_text())
                check_readout(elements(tree, "right"), epochs[index], 28)
        if name == "en":
            evidence["interaction"] = interactions(binary, db, epochs, first, scroll)
            for key in ("correlator-taps", "sqm"):
                top = first[key + "-export"]["rect"][1]
                actions = [dict(scroll, dy=y + 100 - top), tap(2.0, key + "-export")]
                for i, fmt in enumerate(("csv", "json", "svg")):
                    path = root / (key + "." + fmt)
                    actions.extend(
                        [
                            tap(3.0 + i, "paper-" + fmt),
                            {"t": 3.1 + i, "type": "file-dialog", "path": str(path)},
                            wait(3.3 + i, "paper-status"),
                        ]
                    )
                manifest = root / (key + "-batch.json")
                actions.extend(
                    [
                        tap(6.0, "paper-batch"),
                        {"t": 6.1, "type": "file-dialog", "path": str(manifest)},
                        wait(6.3, "paper-status"),
                    ]
                )
                render(key, actions, 7.0)
                batch = json.loads(manifest.read_text(), parse_float=Decimal)
                assert batch["counts"] == {"saved": 5, "conflict": 0, "failed": 0, "cancelled": 0}
                assert batch["scope"] == "current_figure" and not batch["overwrite"]
                (figure,) = batch["figures"]
                report = (root / (key + ".json")).read_text()
                assert figure["report"] == json.loads(report, parse_float=Decimal)
                assert {item["format"] for item in batch["items"]} == {"csv", "json", "svg", "png", "pdf"}
                for item in batch["items"]:
                    fmt = item["format"]
                    assert item["status"] == "saved" and item["file"] == f"{key}-batch-figure.{fmt}"
                    file = root / item["file"]
                    assert file.stat().st_size > 0
                    if fmt in ("csv", "json", "svg"):
                        assert file.read_bytes() == (root / f"{key}.{fmt}").read_bytes()
                meta = json.loads(report)
                assert meta["runs"][0]["id"] == 2
                assert "<svg" in (root / (key + ".svg")).read_text()
                with (root / (key + ".csv")).open() as f:
                    rows = list(csv.DictReader(f))
                epoch = epochs[900]
                (track,) = [t for t in epoch["telemetry"]["tracks"] if t["prn"] == 31]
                current = [r for r in rows if int(r["sample"]) == epoch["start_sample"]]
                assert current and all(int(r["prn"]) == 31 and int(r["run_id"]) == 2 for r in current)
                delta = delta_ratio(track)
                if key == "correlator-taps":
                    assert meta["selection"]["epoch_index"] == 900
                    assert meta["selection"]["confirmed_lock"] and not meta["selection"]["profile_limited"]
                    assert math.isclose(meta["selection"]["sqm"]["delta_ratio"], delta, abs_tol=1e-6)
                    if "profile" in track:
                        for j, field in enumerate(("I", "Q")):
                            data = [r for r in current if r["series"] == field]
                            assert len(data) == len(track["profile"]["iq"]) == 21
                            for n, (point, tap_iq) in enumerate(zip(data, track["profile"]["iq"])):
                                assert point["y_unit"] == "Signed component (receiver units)"
                                assert math.isclose(float(point["x"]), (n - 10) / 10, abs_tol=1e-12)
                                assert math.isclose(float(point["y"]), tap_iq[j], rel_tol=2e-7)
                    else:
                        assert len(current) == 3
                else:
                    assert math.isclose(float(current[0]["y"]), delta, abs_tol=1e-6)
                evidence[key] = len(rows)
    evidence["keyboard"] = keyboard_navigation(binary, db, epochs[900])
    evidence["weak_epoch"] = weak_tracking(binary, db, epochs)
    overview(binary, db, epochs, evidence["weak_epoch"])
    if args.every_epoch:
        evidence["every_epoch"] = every_epoch(binary, db, run)
    assert fingerprint(db) == before
    if args.live:
        evidence["live"] = live(binary, root)
    evidence["passed"] = True
    save(root / "summary.json", evidence)


if __name__ == "__main__":
    main()
