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
import re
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


# probe reads only, so both versions read the same files; each is made here by ffmpeg
PROBE_FIXTURES = [
    ("h264_aac.mp4", "-f lavfi -i testsrc2=s=1280x720:r=30:d=3 -f lavfi -i sine=d=3 -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -shortest"),
    ("tagged.mkv", "-i h264_aac.mp4 -c copy -metadata title=Demo -metadata comment=c"),
    ("stream.ts", "-i h264_aac.mp4 -c copy -f mpegts"),
    ("still.png", "-f lavfi -i testsrc2=s=320x240:d=1 -frames:v 1"),
    ("tone.wav", "-f lavfi -i sine=d=2 -c:a pcm_s16le"),
    ("rotated.mp4", "-display_rotation:v:0 90 -i h264_aac.mp4 -c copy"),
    ("sar.mp4", "-f lavfi -i testsrc2=s=720x480:r=30000/1001:d=2 -vf setsar=8/9 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("chapters.mp4", "-i h264_aac.mp4 -i meta.txt -map_metadata 1 -map_chapters 1 -c copy"),
    ("subs.mp4", "-i h264_aac.mp4 -i s.srt -map 0 -map 1 -c copy -c:s mov_text -metadata:s:s:0 language=eng"),
    ("timecode.mov", "-i h264_aac.mp4 -c copy -timecode 10:00:00:00"),
    ("twoaudio.mp4", "-i h264_aac.mp4 -f lavfi -i sine=f=880:d=3 -map 0:v -map 0:a -map 1:a -c:v copy -c:a aac "
                     "-metadata:s:a:0 language=jpn -metadata:s:a:1 language=eng -shortest"),
    ("hdr10.mp4", "-f lavfi -i testsrc2=s=640x360:r=25:d=2 -c:v libx265 -preset ultrafast -pix_fmt yuv420p10le -x265-params "
                  "colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)"
                  "WP(15635,16450)L(10000000,1):max-cll=1000,400:log-level=error"),
    ("flv.flv", "-i h264_aac.mp4 -c copy"),
    ("vfr.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -vf \"setpts='if(lt(N,30),N/30,1+(N-30)/15)/TB'\" -fps_mode vfr "
                "-c:v libx264 -preset veryfast"),
]

PROBE_CASES = [[f] for f, _ in PROBE_FIXTURES] + [
    ["h264_aac.mp4", "--json"], ["h264_aac.mp4", "tone.wav"], ["h264_aac.mp4", "tone.wav", "still.png", "hdr10.mp4", "sar.mp4", "--compact"],
    ["stream.ts", "flv.flv", "vfr.mkv", "rotated.mp4", "--compact"],
    ["h264_aac.mp4", "--field", "video.fps"], ["h264_aac.mp4", "--field", "nope"], ["h264_aac.mp4", "--field", "format"],
    ["h264_aac.mp4", "--field", "format", "--json"], ["h264_aac.mp4", "--field", "video", "--json"], ["hdr10.mp4", "--field", "video.hdr10_static"],
    ["empty.mp4"], ["empty.mp4", "--json"], ["adir", "--json"], ["text.mp4", "--json"], ["fake.png", "--json"], ["missing.mp4", "--json"],
    ["missing.mp4", "--dry-run", "--json"], ["missing.mp4", "--dry-run", "--compact"], ["h264_aac.mp4", "--keyframe-window", "3", "--json"],
    ["h264_aac.mp4", "--feild", "x"], ["--json"],
]


def compare_probe(py_tool, rs_tool, work):
    d = work / "probe"
    d.mkdir()
    (d / "meta.txt").write_text(";FFMETADATA1\ntitle=Chaptered\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1500\ntitle=One\n"
                                "[CHAPTER]\nTIMEBASE=1/1000\nSTART=1500\nEND=3000\ntitle=Two\n", encoding="utf-8")
    (d / "s.srt").write_text("1\n00:00:00,000 --> 00:00:01,000\nhi\n", encoding="utf-8")
    for name, args in PROBE_FIXTURES:
        import shlex
        subprocess.run(["ffmpeg", "-y", "-v", "error", *shlex.split(args), name], cwd=d, check=True)
    (d / "empty.mp4").write_bytes(b"")
    (d / "adir").mkdir()
    (d / "text.mp4").write_text("not media\n")
    (d / "fake.png").write_text("no\n")
    failures = 0
    for argv in PROBE_CASES:
        got = []
        for base in ([sys.executable, str(py_tool)], [str(rs_tool)]):
            proc = subprocess.run(base + argv, cwd=d, capture_output=True, text=True, encoding="utf-8", errors="replace")
            # ffmpeg's log prefixes carry the address of a context, which differs on every run
            got.append((proc.returncode, re.sub(r"@ (0x)?[0-9a-fA-F]+\]", "@ ADDR]", proc.stdout)))
        same = got[0] == got[1]
        failures += not same
        print(f"{'same' if same else 'DIFF'}  probe {' '.join(argv)}")
        if not same:
            import difflib
            print(f"      exit codes: py {got[0][0]}, rs {got[1][0]}")
            for line in list(difflib.unified_diff(got[0][1].splitlines(), got[1][1].splitlines(), "py", "rs", lineterm=""))[2:40]:
                print("      " + line)
    return len(PROBE_CASES), failures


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
    ap.add_argument("--tool", choices=["cut", "probe", "all"], default="all")
    args = ap.parse_args()
    tools = ["cut", "probe"] if args.tool == "all" else [args.tool]
    for t in tools:
        for p in (Path(args.py).resolve() / "scripts" / f"{t}.py", Path(args.rs).resolve() / t):
            if not p.exists():
                sys.exit(f"not found: {p}")
    work = Path(tempfile.mkdtemp(prefix="ffskill-compare-"))
    total, failures = 0, 0
    if "probe" in tools:
        n, f = compare_probe(Path(args.py).resolve() / "scripts" / "probe.py", Path(args.rs).resolve() / "probe", work)
        total, failures = total + n, failures + f
    if "cut" not in tools:
        shutil.rmtree(work, ignore_errors=True)
        print(f"\n{total - failures} of {total} cases agree")
        return 1 if failures else 0
    py_tool = Path(args.py).resolve() / "scripts" / "cut.py"
    rs_tool = Path(args.rs).resolve() / "cut"
    clip = work / "clip.mp4"
    make_clip(clip)
    total += len(CASES)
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
    print(f"\n{total - failures} of {total} cases agree")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
