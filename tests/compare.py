#!/usr/bin/env python3
"""Run the Rust port and ffmpeg-skill's Python tool on the same inputs and compare the results.

The Python version is the reference: a case passes when both versions agree on whether the call
succeeds, on the error's kind when it fails, and on the written file's packets (their hashes), its
measured length and its notes when it succeeds. A difference is a defect in one of them.

    python3 tests/compare.py --py ../ffmpeg-skill --rs target/release

Needs ffmpeg and ffprobe on PATH. The test clip is made here, so no media is committed.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


def make_clip(path: Path) -> None:
    """5 s, 1920x1080 at 30 fps, H.264 with a keyframe every second, AAC: a stream copy that starts
    between keyframes keeps a pre-roll in an MP4 edit list, as a phone clip does."""
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30:duration=5",
                    "-f", "lavfi", "-i", "sine=f=440:duration=5", "-c:v", "libx264", "-preset", "veryfast", "-g", "30",
                    "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", str(path)], check=True)


# (name, arguments after the tool name); IN is the clip, OUT a fresh output path in the case's folder
CASES = [
    ("a span inside the clip", ["IN", "--start", "1", "--end", "3.5", "-o", "OUT.mp4"]),
    ("a span from 0", ["IN", "--start", "0", "--end", "2", "-o", "OUT.mp4"]),
    ("a time as m:s", ["IN", "--start", "0:01", "--end", "0:02.5", "-o", "OUT.mp4"]),
    ("an end past the input", ["IN", "--start", "1", "--end", "999", "-o", "OUT.mp4"]),
    ("an end of 1e308", ["IN", "--start", "0", "--end", "1e308", "-o", "OUT.mp4"]),
    ("into .mkv", ["IN", "--start", "1", "--end", "2", "-o", "OUT.mkv"]),
    ("a negative start", ["IN", "--start", "-1", "--end", "2", "-o", "OUT.mp4"]),
    ("an end before the start", ["IN", "--start", "3", "--end", "2", "-o", "OUT.mp4"]),
    ("a zero-length span", ["IN", "--start", "1", "--end", "1", "-o", "OUT.mp4"]),
    ("a span shorter than a frame", ["IN", "--start", "1", "--end", "1.01", "-o", "OUT.mp4"]),
    ("a start past the input", ["IN", "--start", "50", "--end", "60", "-o", "OUT.mp4"]),
    ("nan", ["IN", "--start", "nan", "--end", "2", "-o", "OUT.mp4"]),
    ("inf", ["IN", "--start", "0", "--end", "inf", "-o", "OUT.mp4"]),
    ("the output is the input", ["IN", "--start", "0", "--end", "2", "-o", "IN"]),
    ("the output is the input through a link", ["IN", "--start", "0", "--end", "2", "-o", "LINK"]),
    ("an output with no extension", ["IN", "--start", "0", "--end", "2", "-o", "OUT"]),
    ("an output that is not a container", ["IN", "--start", "0", "--end", "2", "-o", "OUT.txt"]),
    ("an existing output without --overwrite", ["IN", "--start", "0", "--end", "2", "-o", "EXISTS.mp4", "--no-overwrite"]),
    ("a missing input", ["MISSING.mp4", "--start", "0", "--end", "2", "-o", "OUT.mp4"]),
    ("a misspelt flag", ["IN", "--start", "0", "--end", "2", "--strat", "1", "-o", "OUT.mp4"]),
    ("a dry run", ["IN", "--start", "1", "--end", "3", "-o", "OUT.mp4", "--dry-run"]),
]


def call(cmd, cwd):
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    try:
        doc = json.loads(proc.stdout)
    except ValueError:
        doc = None  # a usage error (exit 2) prints no JSON in either version's contract
    return proc.returncode, doc, proc.stderr


def outcome(rc, doc, stderr, out):
    if doc is None:
        return {"status": "usage_error" if rc else "no_json", "suggests": "did you mean" in stderr}
    err = doc.get("error") or {}
    o = {"status": doc.get("status"), "kind": err.get("kind")}
    if doc.get("status") == "completed" and not doc.get("dry_run"):
        o["verified"] = doc.get("verified")
        o["duration"] = round(float(doc.get("output_duration") or 0), 6)
        o["notes"] = len(doc.get("notes") or [])
        # the packets, not the file's bytes: Matroska writes a random segment ID into every file
        o["packets"] = subprocess.run(["ffmpeg", "-v", "error", "-i", str(out), "-map", "0", "-c", "copy", "-f", "framemd5", "-"],
                                      capture_output=True, text=True).stdout if out and out.is_file() else None
    return o


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--py", required=True, help="an ffmpeg-skill checkout")
    ap.add_argument("--rs", required=True, help="the folder with the built Rust tools")
    ap.add_argument("--tool", default="cut")
    args = ap.parse_args()
    py_tool = Path(args.py).resolve() / "scripts" / f"{args.tool}.py"
    rs_tool = Path(args.rs).resolve() / args.tool
    for p in (py_tool, rs_tool):
        if not p.exists():
            sys.exit(f"not found: {p}")
    work = Path(tempfile.mkdtemp(prefix="ffskill-compare-"))
    clip = work / "clip.mp4"
    make_clip(clip)
    failures = 0
    for i, (name, argv) in enumerate(CASES):
        results = {}
        for side, base in (("py", [sys.executable, str(py_tool)]), ("rs", [str(rs_tool)])):
            d = work / f"{i:02d}_{side}"
            d.mkdir()
            shutil.copy(clip, d / "in.mp4")
            (d / "link.mp4").symlink_to(d / "in.mp4")
            (d / "exists.mp4").write_bytes(b"x")
            out = None
            cmd = list(base)
            overwrite = "--no-overwrite" not in argv
            for a in argv:
                if a == "--no-overwrite":
                    continue
                if a.startswith("OUT"):
                    out = d / ("out" + a[3:])
                    a = str(out)
                a = {"IN": "in.mp4", "LINK": "link.mp4", "EXISTS.mp4": "exists.mp4", "MISSING.mp4": "missing.mp4"}.get(a, a)
                cmd.append(a)
            cmd += ["--json"] + (["--overwrite"] if overwrite else [])
            rc, doc, stderr = call(cmd, d)
            results[side] = outcome(rc, doc, stderr, out)
            if (d / "in.mp4").read_bytes() != clip.read_bytes():
                results[side]["input_changed"] = True
        same = results["py"] == results["rs"]
        failures += not same
        shown = {k: {kk: (f"{len(vv.splitlines())} packet lines" if kk == "packets" and vv else vv) for kk, vv in v.items()} for k, v in results.items()}
        print(f"{'same' if same else 'DIFF'}  {name}" + ("" if same else f"\n      py: {shown['py']}\n      rs: {shown['rs']}"))
    shutil.rmtree(work, ignore_errors=True)
    print(f"\n{len(CASES) - failures} of {len(CASES)} cases agree")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
