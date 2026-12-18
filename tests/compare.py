#!/usr/bin/env python3
"""Run the Rust port and ffmpeg-skill's Python tool on the same inputs and compare the results.

The Python version is the reference: a case passes when both versions agree on whether the call
succeeds, on the error's kind when it fails, and on the written file's packets (their hashes), its
measured length and its notes when it succeeds. A difference is a defect in one of them.
For the analysis tools (cropdetect, scenes, check) a case compares the exit code, the whole document
(or the text printed without --json), every stderr line, and the bytes of every file left.
For the re-encoding tools (deinterlace, denoise, proxy, reverse, pad, straighten, sphere,
background, speedramp, freeze, redact, stabilize, insert) a case compares the exit code, the whole
result or failure document (the run's folder, file mtimes, the ffmpeg path and pids masked), what
the tool says on stderr (wrote/error/hint/warning lines), the decoded output, and the files left in
the folder.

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



# The re-encoding tools (deinterlace, denoise, proxy) write files, so each case runs in a folder of
# its own per side. Fixtures are made here by ffmpeg; "@name" in a case copies fixture `name` into
# the case's folder and passes it by that name. OUT.ext is the output, EXISTS.mp4 a file already at
# the output, LINK a symlink to the first @fixture, ADIR a folder, EMPTY.mp4 a 0-byte file,
# TEXT.mp4 a text file, LIST.m3u8 a playlist. --json and --overwrite are added unless the case
# says NOJSON / --no-overwrite (--json-brief replaces --json). NONDET marks a case whose encode the
# Python version does not reproduce byte for byte on two runs (x265; x264 fed a 10-bit picture):
# its sizes and frame hashes are not compared (`--py-twice` shows which cases need it).
WRITE_FIXTURES = [
    ("sdr.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i sine=d=2 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                "-c:a aac -shortest"),
    ("noaudio.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("vfr.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -vf \"setpts='if(lt(N,30),N/30,1+(N-30)/15)/TB'\" -fps_mode vfr "
                "-c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("subs.mp4", "-i sdr.mp4 -i s.srt -map 0 -map 1 -c copy -c:s mov_text -metadata:s:s:0 language=eng"),
    ("tc.mov", "-i sdr.mp4 -c copy -timecode 10:00:00:00"),
    ("tc25.mov", "-f lavfi -i testsrc2=s=320x240:r=25:d=2 -c:v libx264 -preset veryfast -pix_fmt yuv420p -timecode 01:00:00:12"),
    ("hdr.mp4", "-f lavfi -i testsrc2=s=320x240:r=25:d=1 -c:v libx265 -preset ultrafast -pix_fmt yuv420p10le -x265-params "
                "colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:master-display=G(13250,34500)B(7500,3000)R(34000,16000)"
                "WP(15635,16450)L(10000000,1):max-cll=1000,400:log-level=error"),
    ("twoaudio.mp4", "-i sdr.mp4 -f lavfi -i sine=f=880:d=2 -map 0:v -map 0:a -map 1:a -c:v copy -c:a aac "
                     "-metadata:s:a:0 language=jpn -metadata:s:a:1 language=eng -shortest"),
    ("odd.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -vf scale=321:241 -c:v libx264 -preset veryfast -pix_fmt yuv444p"),
    ("odd601.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -vf scale=321:241 -c:v libx264 -preset veryfast -pix_fmt yuv444p "
                   "-colorspace smpte170m"),
    ("bt601.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                  "-colorspace smpte170m -color_primaries smpte170m -color_trc smpte170m"),
    ("rgb.mov", "-f lavfi -i testsrc2=s=160x120:r=10:d=1 -c:v qtrle -pix_fmt rgb24"),
    ("tenbit.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p10le"),
    ("sar.mp4", "-f lavfi -i testsrc2=s=352x240:r=30:d=1 -vf setsar=10/11 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("chapters.mp4", "-i sdr.mp4 -i meta.txt -map_metadata 1 -map_chapters 1 -c copy"),
    ("interlaced.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                       "-flags +ilme+ildct -top 1"),
    ("rotated.mp4", "-display_rotation:v:0 90 -i sdr.mp4 -c copy"),
    ("attach.mkv", "-i sdr.mp4 -i s.srt -map 0 -map 1 -c copy -attach meta.txt -metadata:s:t mimetype=text/plain"),
    ("webm.webm", "-f lavfi -i testsrc2=s=160x120:r=10:d=1 -c:v libvpx-vp9 -deadline realtime -cpu-used 8"),
    ("vfraudio.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i sine=d=2 -vf \"setpts='if(lt(N,30),N/30,1+(N-30)/15)/TB'\" "
                     "-fps_mode vfr -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -shortest"),
    ("late.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i sine=d=1.5 -af adelay=300:all=1 -c:v libx264 "
                 "-preset veryfast -pix_fmt yuv420p -c:a aac"),
    ("longsound.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -f lavfi -i sine=d=1.6 -c:v libx264 -preset veryfast "
                      "-pix_fmt yuv420p -c:a aac"),
    ("bt601a.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -f lavfi -i sine=d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                   "-colorspace smpte170m -color_primaries smpte170m -color_trc smpte170m -c:a aac -shortest"),
    ("odda.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -f lavfi -i sine=d=1 -vf scale=321:241 -c:v libx264 -preset veryfast "
                 "-pix_fmt yuv444p -c:a aac -shortest"),
    ("fullrange.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuvj420p"),
    ("vertical.mp4", "-f lavfi -i testsrc2=s=180x320:r=30:d=1 -f lavfi -i sine=d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                     "-c:a aac -shortest"),
    ("still.png", "-f lavfi -i testsrc2=s=320x240:d=1 -frames:v 1"),
    ("still.jpg", "-f lavfi -i testsrc2=s=320x240:d=1 -frames:v 1"),
    ("oddstill.png", "-f lavfi -i testsrc2=s=321x241:d=1 -frames:v 1"),
    ("sarstill.png", "-f lavfi -i testsrc2=s=352x240:d=1 -vf setsar=10/11 -frames:v 1"),
    ("rgba.png", "-f lavfi -i testsrc2=s=160x120:d=1 -vf format=rgba -frames:v 1"),
    ("gray.png", "-f lavfi -i testsrc2=s=160x120:d=1 -vf format=gray -frames:v 1"),
    ("pct%d.png", "-f lavfi -i testsrc2=s=160x120:d=1 -frames:v 1 -update 1"),
]

# what every one of the three tools is asked, then each tool's own options
COMMON_WRITE_CASES = [
    ("an SDR clip", ["@sdr.mp4", "-o", "OUT.mp4"]),
    ("a clip with no audio", ["@noaudio.mp4", "-o", "OUT.mp4"]),
    ("a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4"]),
    ("a subtitle track into MP4", ["@subs.mp4", "-o", "OUT.mp4"]),
    ("a subtitle track into Matroska", ["@subs.mp4", "-o", "OUT.mkv"]),
    ("a timecode track into MOV", ["@tc.mov", "-o", "OUT.mov"]),
    ("a timecode track into Matroska", ["@tc.mov", "-o", "OUT.mkv"]),
    ("an HDR10 clip", ["@hdr.mp4", "-o", "OUT.mp4", "NONDET"]),
    ("two audio tracks", ["@twoaudio.mp4", "-o", "OUT.mp4"]),
    ("an odd-sized picture", ["@odd.mkv", "-o", "OUT.mkv"]),
    ("a BT.601 source", ["@bt601.mp4", "-o", "OUT.mp4"]),
    ("an odd-sized BT.601 source", ["@odd601.mkv", "-o", "OUT.mkv"]),
    ("an RGB source", ["@rgb.mov", "-o", "OUT.mov"]),
    ("a 10-bit SDR source", ["@tenbit.mkv", "-o", "OUT.mkv", "NONDET"]),
    ("non-square pixels", ["@sar.mp4", "-o", "OUT.mp4"]),
    ("chapters", ["@chapters.mp4", "-o", "OUT.mp4"]),
    ("a rotated clip", ["@rotated.mp4", "-o", "OUT.mp4"]),
    ("attachments into Matroska", ["@attach.mkv", "-o", "OUT.mkv"]),
    ("attachments into MP4", ["@attach.mkv", "-o", "OUT.mp4"]),
    ("a WebM source, default output name", ["@webm.webm"]),
    ("the default output name", ["@sdr.mp4"]),
    ("-o=OUT", ["@sdr.mp4", "-o=OUT.mp4"]),
    ("-oOUT", ["@sdr.mp4", "-oOUT.mov"]),
    ("--output=OUT", ["@sdr.mp4", "--output=OUT.mkv"]),
    ("a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--dry-run"]),
    ("a dry run over an existing output", ["@sdr.mp4", "-o", "EXISTS.mp4", "--dry-run"]),
    ("an existing output without --overwrite", ["@sdr.mp4", "-o", "EXISTS.mp4", "--no-overwrite"]),
    ("an existing output replaced", ["@sdr.mp4", "-o", "EXISTS.mp4"]),
    ("the output is the input", ["@sdr.mp4", "-o", "sdr.mp4"]),
    ("the output is the input through a link", ["@sdr.mp4", "-o", "LINK"]),
    ("a missing input", ["MISSING.mp4", "-o", "OUT.mp4"]),
    ("a folder as input", ["ADIR", "-o", "OUT.mp4"]),
    ("an empty input", ["EMPTY.mp4", "-o", "OUT.mp4"]),
    ("a text file as input", ["TEXT.mp4", "-o", "OUT.mp4"]),
    ("a playlist as input", ["LIST.m3u8", "-o", "OUT.mp4"]),
    ("an output with no extension", ["@sdr.mp4", "-o", "OUT"]),
    ("an output no muxer takes", ["@sdr.mp4", "-o", "OUT.xyz"]),
    ("a WebM output", ["@sdr.mp4", "-o", "OUT.webm"]),
    ("an audio-only output", ["@sdr.mp4", "-o", "OUT.m4a"]),
    ("a WMA output", ["@sdr.mp4", "-o", "OUT.wma"]),
    ("an AVI output", ["@sdr.mp4", "-o", "OUT.avi"]),
    ("a .nut output", ["@sdr.mp4", "-o", "OUT.nut"]),
    ("an output folder that does not exist", ["@sdr.mp4", "-o", "nodir/out.mp4"]),
    ("a folder as output", ["@sdr.mp4", "-o", "ADIR"]),
    ("a URL as output", ["@sdr.mp4", "-o", "http://127.0.0.1:9/out.mp4"]),
    ("a playlist as output", ["@sdr.mp4", "-o", "OUT.m3u8"]),
    ("--quality 99", ["@sdr.mp4", "-o", "OUT.mp4", "--quality", "99"]),
    ("--quality -1", ["@sdr.mp4", "-o", "OUT.mp4", "--quality", "-1"]),
    ("--quality 1e8 (not an int)", ["@sdr.mp4", "-o", "OUT.mp4", "--quality", "1e8"]),
    ("--quality 99999999", ["@sdr.mp4", "-o", "OUT.mp4", "--quality", "99999999"]),
    ("--quality 24", ["@sdr.mp4", "-o", "OUT.mp4", "--quality", "24"]),
    ("--timeout -1", ["@sdr.mp4", "-o", "OUT.mp4", "--timeout", "-1"]),
    ("--timeout nan", ["@sdr.mp4", "-o", "OUT.mp4", "--timeout", "nan"]),
    ("--timeout 1e9", ["@sdr.mp4", "-o", "OUT.mp4", "--timeout", "1e9"]),
    ("--timeout 60", ["@sdr.mp4", "-o", "OUT.mp4", "--timeout", "60"]),
    ("--codec hevc", ["@sdr.mp4", "-o", "OUT.mp4", "--codec", "hevc"]),
    ("--codec hevc on HDR at --quality 50", ["@hdr.mp4", "-o", "OUT.mp4", "--codec", "hevc", "--quality", "50", "NONDET"]),
    ("--codec h264 on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--codec", "h264"]),
    ("--codec prores", ["@sdr.mp4", "-o", "OUT.mov", "--codec", "prores"]),
    ("--codec prores into MP4", ["@sdr.mp4", "-o", "OUT.mp4", "--codec", "prores"]),
    ("--codec prores without -o", ["@sdr.mp4", "--codec", "prores"]),
    ("--codec av1", ["@sdr.mp4", "-o", "OUT.mkv", "--codec", "av1", "--quality", "60"]),
    ("--codec av1 --quality 64", ["@sdr.mp4", "-o", "OUT.mkv", "--codec", "av1", "--quality", "64"]),
    ("--codec vp9", ["@sdr.mp4", "-o", "OUT.mp4", "--codec", "vp9"]),
    ("--no-hw", ["@sdr.mp4", "-o", "OUT.mp4", "--no-hw"]),
    ("--hw --no-hw", ["@sdr.mp4", "-o", "OUT.mp4", "--hw", "--no-hw"]),
    ("--json-brief", ["@sdr.mp4", "-o", "OUT.mp4", "--json-brief"]),
    ("--json-brief, a dry run", ["@sdr.mp4", "-o", "OUT.mp4", "--json-brief", "--dry-run"]),
    ("without --json", ["@sdr.mp4", "-o", "OUT.mp4", "NOJSON"]),
    ("--fast", ["@sdr.mp4", "-o", "OUT.mp4", "--fast"]),
    ("--progress", ["@sdr.mp4", "-o", "OUT.mp4", "--progress"]),
    ("--audio-stream 1", ["@twoaudio.mp4", "-o", "OUT.mp4", "--audio-stream", "1"]),
    ("--audio-stream 5", ["@sdr.mp4", "-o", "OUT.mp4", "--audio-stream", "5"]),
    ("--audio-stream -1", ["@sdr.mp4", "-o", "OUT.mp4", "--audio-stream", "-1"]),
    ("--audio-stream 1 without audio", ["@noaudio.mp4", "-o", "OUT.mp4", "--audio-stream", "1"]),
    ("a misspelt flag", ["@sdr.mp4", "-o", "OUT.mp4", "--overwrit"]),
    ("a shared flag shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--dry"]),
    ("no input", ["-o", "OUT.mp4"]),
]

TOOL_WRITE_CASES = {
    "deinterlace": [
        ("--mode field", ["@interlaced.mp4", "-o", "OUT.mp4", "--mode", "field"]),
        ("--mode field on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--mode", "field"]),
        ("--parity tff --only-interlaced", ["@interlaced.mp4", "-o", "OUT.mp4", "--parity", "tff", "--only-interlaced"]),
        ("--parity bff", ["@interlaced.mp4", "-o", "OUT.mp4", "--parity", "bff"]),
        ("--preset ultrafast", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "ultrafast"]),
        ("--preset slow --fast", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "slow", "--fast"]),
        ("--mode=field shortened to --mo", ["@sdr.mp4", "-o", "OUT.mp4", "--mo=field"]),
        ("--mode bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--mode", "bogus"]),
        ("--mode field --codec hevc on HDR", ["@hdr.mp4", "-o", "OUT.mkv", "--mode", "field", "--codec", "hevc", "NONDET"]),
    ],
    "denoise": [
        ("--strength high", ["@sdr.mp4", "-o", "OUT.mp4", "--strength", "high"]),
        ("--strength low on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--strength", "low", "NONDET"]),
        ("each value given", ["@sdr.mp4", "-o", "OUT.mp4", "--luma-spatial", "6", "--chroma-spatial", "0",
                              "--luma-temporal", "8.25", "--chroma-temporal", "6"]),
        ("--luma-spatial -1", ["@sdr.mp4", "-o", "OUT.mp4", "--luma-spatial", "-1"]),
        ("--luma-spatial 1e7", ["@sdr.mp4", "-o", "OUT.mp4", "--luma-spatial", "1e7"]),
        ("--luma-spatial nan", ["@sdr.mp4", "-o", "OUT.mp4", "--luma-spatial", "nan"]),
        ("--luma-spatial nan without --json", ["@sdr.mp4", "-o", "OUT.mp4", "--luma-spatial", "nan", "NOJSON"]),
        ("--chroma-temporal abc", ["@sdr.mp4", "-o", "OUT.mp4", "--chroma-temporal", "abc"]),
        ("--fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "24"]),
        ("--fps 30000/1001", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "30000/1001"]),
        ("--fps 60/2", ["@vfr.mp4", "-o", "OUT.mp4", "--fps", "60/2"]),
        ("--fps 0", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "0"]),
        ("--fps -5", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "-5"]),
        ("--fps abc", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "abc"]),
        ("--fps inf", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "inf"]),
        ("--fps 1/0", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "1/0"]),
        ("--fps 50 relabels a 25 fps timecode", ["@tc25.mov", "-o", "OUT.mov", "--fps", "50"]),
        ("--fps 30000/1001 relabels a 25 fps timecode", ["@tc25.mov", "-o", "OUT.mov", "--fps", "30000/1001"]),
        ("--fps 25 on a 25 fps timecode", ["@tc25.mov", "-o", "OUT.mov", "--fps", "25"]),
        ("--fps on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--fps", "15"]),
        ("--strength strong", ["@sdr.mp4", "-o", "OUT.mp4", "--strength", "strong"]),
    ],
    "proxy": [
        ("--width 160", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "160"]),
        ("--width 161", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "161"]),
        ("--width 0", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "0"]),
        ("--width 99999", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "99999"]),
        ("--width 1", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "1"]),
        ("--height 120", ["@sdr.mp4", "-o", "OUT.mp4", "--height", "120"]),
        ("--height 1", ["@sdr.mp4", "-o", "OUT.mp4", "--height", "1"]),
        ("--height on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--height", "100"]),
        ("--scale 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--scale", "0.5"]),
        ("--scale 0", ["@sdr.mp4", "-o", "OUT.mp4", "--scale", "0"]),
        ("--scale 2", ["@sdr.mp4", "-o", "OUT.mp4", "--scale", "2"]),
        ("--scale -0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--scale", "-0.5"]),
        ("--scale 0.001", ["@sdr.mp4", "-o", "OUT.mp4", "--scale", "0.001"]),
        ("--scale on a rotated clip", ["@rotated.mp4", "-o", "OUT.mp4", "--scale", "0.5"]),
        ("--no-audio", ["@sdr.mp4", "-o", "OUT.mp4", "--no-audio"]),
        ("--no-audio on two audio tracks", ["@twoaudio.mp4", "-o", "OUT.mp4", "--no-audio"]),
        ("--fps 10", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "10"]),
        ("--fps 50 relabels a 25 fps timecode", ["@tc25.mov", "-o", "OUT.mov", "--fps", "50"]),
        ("--quality 40 on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--quality", "40", "NONDET"]),
        ("--width shortened to --wid", ["@sdr.mp4", "-o", "OUT.mp4", "--wid", "200"]),
    ],
    "reverse": [
        ("--no-audio", ["@sdr.mp4", "-o", "OUT.mp4", "--no-audio"]),
        ("--no-audio on chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--no-audio"]),
        ("--no-audio on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--no-audio"]),
        ("a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4"]),
        ("a late sound", ["@late.mp4", "-o", "OUT.mp4"]),
        ("a sound longer than the picture", ["@longsound.mp4", "-o", "OUT.mp4"]),
        ("a 25 fps clip", ["@tc25.mov", "-o", "OUT.mp4"]),
        ("a BT.601 clip with sound", ["@bt601a.mp4", "-o", "OUT.mp4"]),
        ("an odd-sized clip with sound", ["@odda.mkv", "-o", "OUT.mkv"]),
        ("--preset ultrafast", ["@sdr.mp4", "-o", "OUT.mp4", "--preset", "ultrafast"]),
        ("--no-a shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--no-a"]),
        ("chapters, a dry run", ["@chapters.mp4", "-o", "OUT.mp4", "--dry-run"]),
    ],
    "pad": [
        ("--start 1 --end 1", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "1"]),
        ("--end only", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "0", "--end", "1.5"]),
        ("--end only, subtitles into MP4", ["@subs.mp4", "-o", "OUT.mp4", "--start", "0", "--end", "1"]),
        ("--end only, chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--start", "0", "--end", "1"]),
        ("--start 0.23425 (not whole frames)", ["@tc25.mov", "-o", "OUT.mov", "--start", "0.23425"]),
        ("--start 0.23425 with sound", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "0.23425", "--end", "0.0005"]),
        ("--start 0:01.5", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "0:01.5"]),
        ("--start 00:00:01:15@30", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "00:00:01:15@30"]),
        ("--start 00:00:01:15 (no rate)", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "00:00:01:15"]),
        ("--start 1:75", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "1:75"]),
        ("--start abc", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "abc"]),
        ("--start -1", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "-1"]),
        ("--start nan", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "nan"]),
        ("--start 0 --end 0", ["@sdr.mp4", "-o", "OUT.mp4", "--start", "0", "--end", "0"]),
        ("--color red", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "red"]),
        ("--color 0x101010", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "0x101010"]),
        ("--color #FF000080", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "#FF000080"]),
        ("--color red@0.5", ["@noaudio.mp4", "-o", "OUT.mp4", "--color", "red@0.5"]),
        ("--color blue on a full-range clip", ["@fullrange.mp4", "-o", "OUT.mp4", "--color", "blue"]),
        ("--color blue on --codec prores", ["@sdr.mp4", "-o", "OUT.mov", "--color", "blue", "--codec", "prores"]),
        ("--color nosuch", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "nosuch"]),
        ("--color black,drawtext", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "black,drawtext=text=x"]),
        ("--color red@2", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "red@2"]),
        ("--color 0x12345", ["@sdr.mp4", "-o", "OUT.mp4", "--color", "0x12345"]),
        ("a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4", "--start", "1", "--end", "0.5"]),
        ("a late sound", ["@late.mp4", "-o", "OUT.mp4"]),
        ("a BT.601 clip with sound", ["@bt601a.mp4", "-o", "OUT.mp4"]),
        ("an odd-sized clip with sound", ["@odda.mkv", "-o", "OUT.mkv", "--color", "green"]),
        ("a 48 kHz sound, --end 0.0001", ["@sdr.mp4", "-o", "OUT.mp4", "--end", "0.0001"]),
    ],
    "straighten": [
        ("--degrees -2.5", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "-2.5"]),
        ("--angle 10 --fit pad", ["@sdr.mp4", "-o", "OUT.mp4", "--angle", "10", "--fit", "pad"]),
        ("--fit pad --fill-color red", ["@sdr.mp4", "-o", "OUT.mp4", "--fit", "pad", "--fill-color", "red"]),
        ("--fit pad --pad-color 0x101010", ["@sdr.mp4", "-o", "OUT.mp4", "--fit", "pad", "--pad-color", "0x101010"]),
        ("--fill-color without --fit pad", ["@sdr.mp4", "-o", "OUT.mp4", "--fill-color", "red"]),
        ("--fill-color black without --fit pad", ["@sdr.mp4", "-o", "OUT.mp4", "--fill-color", "black"]),
        ("--fill-color bogus!", ["@sdr.mp4", "-o", "OUT.mp4", "--fit", "pad", "--fill-color", "bo;gus"]),
        ("--fit pad on a full-range clip", ["@fullrange.mp4", "-o", "OUT.mp4", "--fit", "pad", "--fill-color", "blue"]),
        ("--fit pad on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--fit", "pad", "--fill-color", "blue"]),
        ("--fit pad on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--fit", "pad", "--fill-color", "red"]),
        ("--fit pad --codec prores", ["@sdr.mp4", "-o", "OUT.mov", "--fit", "pad", "--fill-color", "red", "--codec", "prores"]),
        ("--degrees 0", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "0"]),
        ("--degrees 46", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "46"]),
        ("--degrees -45", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "-45"]),
        ("--degrees nan", ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "nan"]),
        ("no --degrees", ["@sdr.mp4", "-o", "OUT.mp4", "NODEG"]),
        ("--fit bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--fit", "bogus"]),
        ("--fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "24"]),
        ("a vertical clip", ["@vertical.mp4", "-o", "OUT.mp4", "--degrees", "7"]),
        ("--deg shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--deg", "1"]),
    ],
    "sphere": [
        ("--yaw 90 --pitch 10 --roll 5", ["@sdr.mp4", "-o", "OUT.mp4", "--yaw", "90", "--pitch", "10", "--roll", "5"]),
        ("--h-fov 100 --v-fov 70", ["@sdr.mp4", "-o", "OUT.mp4", "--h-fov", "100", "--v-fov", "70"]),
        ("--fov 120 --v-fov 90", ["@sdr.mp4", "-o", "OUT.mp4", "--fov", "120", "--v-fov", "90"]),
        ("--v-fov square already", ["@sdr.mp4", "-o", "OUT.mp4", "--v-fov", "73.74"]),
        ("--h-fov 170 --width 160 --height 480", ["@sdr.mp4", "-o", "OUT.mp4", "--h-fov", "170", "--width", "160", "--height", "480"]),
        ("--h-fov 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--h-fov", "0.5"]),
        ("--yaw 181", ["@sdr.mp4", "-o", "OUT.mp4", "--yaw", "181"]),
        ("--yaw -180", ["@sdr.mp4", "-o", "OUT.mp4", "--yaw", "-180"]),
        ("--width 321", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "321"]),
        ("--width 0", ["@sdr.mp4", "-o", "OUT.mp4", "--width", "0"]),
        ("--height -2", ["@sdr.mp4", "-o", "OUT.mp4", "--height", "-2"]),
        ("--input-projection fisheye --stereo sbs", ["@sdr.mp4", "-o", "OUT.mp4", "--input-projection", "fisheye", "--stereo", "sbs"]),
        ("--stereo tb --interp nearest", ["@sdr.mp4", "-o", "OUT.mp4", "--stereo", "tb", "--interp", "nearest"]),
        ("--interp bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--interp", "bogus"]),
        ("--fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--fps", "24"]),
        ("--yaw 12.5 shown with g", ["@sdr.mp4", "-o", "OUT.mp4", "--yaw", "12.5", "--pitch", "-0.25"]),
    ],
    "speedramp": [
        ("three segments", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-0.5:2", "--segment", "0.5-1.2:0.25", "--segment", "1.2-2:1"]),
        ("segments out of order", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "1-2:0.5", "--segment", "0-1:3"]),
        ("segments in m:s", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0:00-0:01:1.5", "--segment", "0:01-0:02:0.75"]),
        ("a factor of 0.05", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-0.2:0.05", "--segment", "0.2-2:1"]),
        ("a factor of 20", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1.8:20", "--segment", "1.8-2:1"]),
        ("a factor of 0.3 (two atempo stages)", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-0.5:0.3", "--segment", "0.5-2:1"]),
        ("a factor of 0.04", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:0.04", "--segment", "1-2:1"]),
        ("a factor of 21", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:21"]),
        ("a factor of 0", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:0"]),
        ("a factor of nan", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:nan"]),
        ("a factor of inf", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:inf"]),
        ("a factor of 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:1e308"]),
        ("a factor that is not a number", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:fast"]),
        ("a segment with no colon", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2"]),
        ("a segment with no dash", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "2:1"]),
        ("a segment end before its start", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "1-0.5:1"]),
        ("a segment start that is not a time", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "x-2:1"]),
        ("a segment end of nan", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-nan:1"]),
        ("a segment end of 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1e308:1"]),
        ("segments not from 0", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0.5-2:1"]),
        ("segments short of the end", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:1"]),
        ("segments past the end within 0.5 s", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:2", "--segment", "1-2.4:1"]),
        ("segments short of the end within 0.5 s", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:2", "--segment", "1-1.7:1"]),
        ("a gap between segments", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:2", "--segment", "1.1-2:1"]),
        ("overlapping segments", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1:2", "--segment", "0.9-2:1"]),
        ("a segment that holds no frame", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-0.01:2", "--segment", "0.01-2:1"]),
        ("one-frame segments", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-0.0333:1", "--segment", "0.0333-0.0667:2",
                                "--segment", "0.0667-0.1:1", "--segment", "0.1-2:1"]),
        ("a bound in milliseconds", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-1.902:0.5", "--segment", "1.902-2:1"]),
        ("--speed alone", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2"]),
        ("--speed .5 --start 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", ".5", "--start", "0.5"]),
        ("--speed 3. --end 1", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "3.", "--end", "1"]),
        ("--speed 1", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "1", "--start", "0.5", "--end", "1"]),
        ("--speed 1.0 over the whole clip", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "1.0"]),
        ("--speed 0", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "0"]),
        ("--speed -1", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "-1"]),
        ("--speed nan", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "nan"]),
        ("--speed 1e3", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "1e3"]),
        ("--speed 100", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "100"]),
        ("--speed 99999999999999999999", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "99999999999999999999"]),
        ("--speed with times as m:s", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2.5", "--start", "0:00.5", "--end", "0:01.5"]),
        ("--speed --start -1", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start", "-1"]),
        ("--speed --end 99", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--end", "99"]),
        ("--speed --end before --start", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start", "1", "--end", "0.5"]),
        ("--speed --start nan", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start", "nan"]),
        ("--speed --end of a few microseconds", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start", "0", "--end", "0.00001"]),
        ("--speed --start empty", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--start="]),
        ("--speed and --segment", ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--segment", "0-2:1"]),
        ("neither --speed nor --segment", ["@sdr.mp4", "-o", "OUT.mp4"]),
        ("--start with --segment", ["@sdr.mp4", "-o", "OUT.mp4", "--segment", "0-2:1", "--start", "1"]),
        ("a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4", "--segment", "0-0.7:2", "--segment", "0.7-1.5:0.5", "--segment", "1.5-2:1"]),
        ("a late sound", ["@late.mp4", "-o", "OUT.mp4", "--segment", "0-1:0.5", "--segment", "1-2:2"]),
        ("a sound longer than the picture", ["@longsound.mp4", "-o", "OUT.mp4", "--segment", "0-0.5:2", "--segment", "0.5-1:1"]),
        ("chapters across segments", ["@chapters.mp4", "-o", "OUT.mp4", "--segment", "0-0.5:2", "--segment", "0.5-1.5:0.5", "--segment", "1.5-2:1"]),
        ("a 25 fps clip", ["@tc25.mov", "-o", "OUT.mov", "--segment", "0-1:1.5", "--segment", "1-2:1"]),
        ("a still", ["@still.png", "-o", "OUT.mp4", "--speed", "2"]),
        ("--speed 1, a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--speed", "1", "--dry-run"]),
        ("--segment, a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--segment", "0-1:2", "--dry-run"]),
        ("--seg shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--seg", "0-2:2"]),
        ("--speed=2 --start=0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--speed=2", "--start=0.5"]),
    ],
    "freeze": [
        ("--at 1 --hold 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "--hold", "0.5"]),
        ("--at 1 --duration 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "--duration", "0.5"]),
        ("--at 0", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "0", "--hold", "1"]),
        ("--at 0.01 (before the second frame)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "0.01", "--hold", "0.5"]),
        ("--at 1.902", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1.902", "--hold", "0.5"]),
        ("--at 1.99 (past the last frame)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1.99", "--hold", "0.5"]),
        ("--at 2 (the end)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "2", "--hold", "0.5"]),
        ("--at 0:01", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "0:01", "--hold", "0.5"]),
        ("--at 00:00:01:15 (the source's fps)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "00:00:01:15", "--hold", "0.5"]),
        ("--at 00:00:01:15@25", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "00:00:01:15@25", "--hold", "0.5"]),
        ("--at a source timecode", ["@tc.mov", "-o", "OUT.mov", "--at", "10:00:01:00", "--hold", "0.5"]),
        ("--at past a source timecode's end", ["@tc.mov", "-o", "OUT.mov", "--at", "10:00:09:00", "--hold", "0.5"]),
        ("--at a 25 fps timecode, JSON", ["@tc25.mov", "-o", "OUT.mov", "--at", "01:00:00:20", "--hold", "0.5"]),
        ("--at 3 (outside)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "3", "--hold", "0.5"]),
        ("--at -1", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "-1", "--hold", "0.5"]),
        ("--at nan", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "nan", "--hold", "0.5"]),
        ("--at 1e308", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1e308", "--hold", "0.5"]),
        ("--at abc", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "abc", "--hold", "0.5"]),
        ("--hold 0", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "0"]),
        ("--duration 0", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "0"]),
        ("--hold -1", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "-1"]),
        ("--hold nan", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "nan"]),
        ("--hold inf", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "inf"]),
        ("--hold 1e7", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "1e7"]),
        ("--hold abc", ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "abc"]),
        ("--hold 0.04 (one frame)", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "--hold", "0.04"]),
        ("--hold 0.001", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "--hold", "0.001"]),
        ("no --hold", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "NOHOLD"]),
        ("--mode extend", ["@sdr.mp4", "-o", "OUT.mp4", "--mode", "extend", "--hold", "1"]),
        ("--mode extend --at 1", ["@sdr.mp4", "-o", "OUT.mp4", "--mode", "extend", "--at", "1", "--hold", "1"]),
        ("--mode extend --at 1.995", ["@sdr.mp4", "-o", "OUT.mp4", "--mode", "extend", "--at", "1.995", "--hold", "1"]),
        ("--mode bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--mode", "bogus", "--hold", "1"]),
        ("--at 0 on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--at", "0", "--hold", "1"]),
        ("--at 1.2 on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--at", "1.2", "--hold", "0.5"]),
        ("--at 0.06 on a VFR clip with sound", ["@vfraudio.mp4", "-o", "OUT.mp4", "--at", "0.06", "--hold", "0.5"]),
        ("--at 0.5 on a late sound", ["@late.mp4", "-o", "OUT.mp4", "--at", "0.5", "--hold", "0.5"]),
        ("--at 0 on a late sound", ["@late.mp4", "-o", "OUT.mp4", "--at", "0", "--hold", "0.5"]),
        ("--at 0.5 on a sound longer than the picture", ["@longsound.mp4", "-o", "OUT.mp4", "--at", "0.5", "--hold", "0.5"]),
        ("--at 1 with chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--at", "1", "--hold", "0.5"]),
        ("--at 0 with chapters", ["@chapters.mp4", "-o", "OUT.mp4", "--at", "0", "--hold", "0.5"]),
        ("--at 1 with subtitles", ["@subs.mp4", "-o", "OUT.mkv", "--at", "1", "--hold", "0.5"]),
        ("--at 0.5 with no audio", ["@noaudio.mp4", "-o", "OUT.mp4", "--at", "0.5", "--hold", "0.5"]),
        ("--at 0.5 on a BT.601 clip with sound", ["@bt601a.mp4", "-o", "OUT.mp4", "--at", "0.5", "--hold", "0.5"]),
        ("--at 0.5 on an odd-sized clip", ["@odda.mkv", "-o", "OUT.mkv", "--at", "0.5", "--hold", "0.5"]),
        ("--at 0.5 on an RGB clip", ["@rgb.mov", "-o", "OUT.mov", "--at", "0.5", "--hold", "0.5"]),
        ("--at 0.5 --codec prores", ["@sdr.mp4", "-o", "OUT.mov", "--at", "0.5", "--hold", "0.5", "--codec", "prores"]),
        ("--at 0.5 on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--at", "0.5", "--hold", "0.5", "NONDET"]),
        ("a still", ["@still.png", "-o", "OUT.mp4", "--hold", "1"]),
        ("a still, --at 1", ["@still.png", "-o", "OUT.mp4", "--at", "1", "--hold", "1"]),
        ("--ho shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--at", "1", "--ho", "0.5"]),
    ],
    "redact": [
        ("--x --y --width --height", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "10", "--y", "10", "--width", "40", "--height", "40"]),
        ("--rect at an odd position", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "11:13:40:40"]),
        ("--rect with commas", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10,10,40,40"]),
        ("--rect with x", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10x10x40x40"]),
        ("--rect and --x", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--x", "1"]),
        ("--rect of three numbers", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40"]),
        ("--rect negative", ["@sdr.mp4", "-o", "OUT.mp4", "--rect=-1:0:40:40"]),
        ("--rect of 40 digits", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:0:" + "9" * 40 + ":2"]),
        ("no rectangle", ["@sdr.mp4", "-o", "OUT.mp4", "NORECT"]),
        ("--x only", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "1"]),
        ("--x -1", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "-1", "--y", "0", "--width", "40", "--height", "40"]),
        ("--width 0", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "0", "--y", "0", "--width", "0", "--height", "40"]),
        ("--width 41", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "0", "--y", "0", "--width", "41", "--height", "40"]),
        ("--width 1e7", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "0", "--y", "0", "--width", "1e7", "--height", "40"]),
        ("--width 9999998", ["@sdr.mp4", "-o", "OUT.mp4", "--x", "0", "--y", "0", "--width", "9999998", "--height", "40"]),
        ("a rectangle past the frame", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "300:200:40:40"]),
        ("the whole frame", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:0:320:240"]),
        ("a 4 px region", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:4:4"]),
        ("a 30 px region", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:30:30"]),
        ("--blur-strength 1", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur-strength", "1"]),
        ("--blur-strength 0", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur-strength", "0"]),
        ("--blur-strength -1", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur-strength", "-1"]),
        ("--blur-strength 1000000", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur-strength", "1000000"]),
        ("--blur-strength nan", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur-strength", "nan"]),
        ("--mode pixelate", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "11:11:60:40", "--mode", "pixelate"]),
        ("--mode pixelate --block-size 8", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "pixelate", "--block-size", "8"]),
        ("--block-size 1", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "pixelate", "--block-size", "1"]),
        ("--block-size 0", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "pixelate", "--block-size", "0"]),
        ("--block-size 99999", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "pixelate", "--block-size", "99999"]),
        ("--block-size with --mode blur", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--block-size", "8"]),
        ("--blur-strength with --mode pixelate", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "pixelate", "--blur-strength", "5"]),
        ("--blur-strength 20 with --mode delogo", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo", "--blur-strength", "20"]),
        ("--mode delogo", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo"]),
        ("--mode delogo on the edge", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:10:60:40", "--mode", "delogo"]),
        ("--mode delogo to the right edge", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "260:10:60:40", "--mode", "delogo"]),
        ("--mode delogo on a 10-bit clip", ["@tenbit.mkv", "-o", "OUT.mkv", "--rect", "10:10:60:40", "--mode", "delogo"]),
        ("--mode delogo on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo"]),
        ("--mode delogo on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo"]),
        ("--mode delogo on non-square pixels", ["@sar.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo"]),
        ("--mode delogo --fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "delogo", "--fps", "24"]),
        ("--mode bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:60:40", "--mode", "bogus"]),
        ("--fps 24", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--fps", "24"]),
        ("--fps 0", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--fps", "0"]),
        ("--fps 30000/1001 on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--fps", "30000/1001"]),
        ("an odd rectangle on a 10-bit clip", ["@tenbit.mkv", "-o", "OUT.mkv", "--rect", "11:11:40:40", "NONDET"]),
        ("an odd rectangle on HDR", ["@hdr.mp4", "-o", "OUT.mp4", "--rect", "11:11:40:40", "NONDET"]),
        ("an odd rectangle, --codec prores", ["@tenbit.mkv", "-o", "OUT.mov", "--rect", "11:11:40:40", "--codec", "prores"]),
        ("a rotated clip, the displayed frame", ["@rotated.mp4", "-o", "OUT.mp4", "--rect", "100:250:40:40"]),
        ("a rotated clip, past the displayed frame", ["@rotated.mp4", "-o", "OUT.mp4", "--rect", "250:100:40:40"]),
        ("an RGB clip", ["@rgb.mov", "-o", "OUT.mov", "--rect", "11:11:40:40"]),
        ("a 4:4:4 clip, a 30 px region", ["@odd.mkv", "-o", "OUT.mkv", "--rect", "10:10:30:30"]),
        ("a still", ["@still.png", "-o", "OUT.png", "--rect", "10:10:40:40"]),
        ("--blur shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "10:10:40:40", "--blur", "5"]),
    ],
    "stabilize": [
        ("--shakiness 8 --smoothing 20 --zoom 5", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "8", "--smoothing", "20", "--zoom", "5"]),
        ("--tripod --crop black", ["@sdr.mp4", "-o", "OUT.mp4", "--tripod", "--crop", "black"]),
        ("--strength 3", ["@sdr.mp4", "-o", "OUT.mp4", "--strength", "3"]),
        ("--strength 0", ["@sdr.mp4", "-o", "OUT.mp4", "--strength", "0"]),
        ("--shakiness 0", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "0"]),
        ("--shakiness 11", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "11"]),
        ("--shakiness -1", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "-1"]),
        ("--shakiness 1.5", ["@sdr.mp4", "-o", "OUT.mp4", "--shakiness", "1.5"]),
        ("--smoothing 0", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "0"]),
        ("--smoothing 1000", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "1000"]),
        ("--smoothing 1001", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "1001"]),
        ("--smoothing -1", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "-1"]),
        ("--smoothing 99999999", ["@sdr.mp4", "-o", "OUT.mp4", "--smoothing", "99999999"]),
        ("--zoom 0.5", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "0.5"]),
        ("--zoom 100", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "100"]),
        ("--zoom 101", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "101"]),
        ("--zoom -1", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "-1"]),
        ("--zoom nan", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "nan"]),
        ("--zoom 1e-7", ["@sdr.mp4", "-o", "OUT.mp4", "--zoom", "1e-7"]),
        ("--crop bogus", ["@sdr.mp4", "-o", "OUT.mp4", "--crop", "bogus"]),
        ("--tripod on a VFR clip", ["@vfr.mp4", "-o", "OUT.mp4", "--tripod"]),
        ("an RGB clip --codec prores", ["@rgb.mov", "-o", "OUT.mov", "--codec", "prores"]),
        ("a rotated clip", ["@rotated.mp4", "-o", "OUT.mp4", "--zoom", "3"]),
        ("an odd-sized clip with sound", ["@odda.mkv", "-o", "OUT.mkv"]),
        ("a still", ["@still.png", "-o", "OUT.mp4"]),
        ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--dry-run"]),
        ("--stren shortened", ["@sdr.mp4", "-o", "OUT.mp4", "--stren", "4"]),
    ],
}

# what each of these tools needs on top of a common case (pad pads nothing by default, straighten
# requires --degrees, sphere's default 1920x1080 view is cut down to keep the encodes small)
TOOL_EXTRA = {
    "pad": ["--start", "0.5"],
    "straighten": ["--degrees", "3"],
    "sphere": ["--width", "320", "--height", "180"],
    "speedramp": ["--speed", "2", "--start", "0.2", "--end", "0.6"],
    "freeze": ["--hold", "0.5"],
    "redact": ["--rect", "20:20:40:40"],
}

# background makes its clip from ffmpeg's own sources: no input, its own cases
BACKGROUND_CASES = [
    ("a black clip", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240"]),
    ("--color 0x101010", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--color", "0x101010"]),
    ("--color red", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--color", "red"]),
    ("--color red into MOV, prores", ["-o", "OUT.mov", "--duration", "0.5", "--width", "160", "--height", "120", "--color", "red", "--codec", "prores"]),
    ("--gradient", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--gradient", "0xff6a00:0x0057ff"]),
    ("--gradient --angle 45", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "180", "--gradient", "0xff6a00:0x0057ff", "--angle", "45"]),
    ("--gradient --angle 135", ["-o", "OUT.mp4", "--duration", "1", "--width", "180", "--height", "320", "--gradient", "red:blue", "--angle", "135"]),
    ("--gradient --angle -90", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--gradient", "black:white", "--angle", "-90"]),
    ("--gradient one colour", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--gradient", "red"]),
    ("--gradient three colours", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--gradient", "red:green:blue"]),
    ("--gradient a bad colour", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--gradient", "red:nosuch"]),
    ("--color and --gradient", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--color", "red", "--gradient", "red:blue"]),
    ("--angle without --gradient", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--angle", "45"]),
    ("--fps 30000/1001", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--fps", "30000/1001"]),
    ("--fps 25 --duration 00:00:01:05", ["-o", "OUT.mp4", "--duration", "00:00:01:05", "--width", "320", "--height", "240", "--fps", "25"]),
    ("--duration 0:01.5", ["-o", "OUT.mp4", "--duration", "0:01.5", "--width", "160", "--height", "120"]),
    ("--duration 0", ["-o", "OUT.mp4", "--duration", "0", "--width", "320", "--height", "240"]),
    ("--duration abc", ["-o", "OUT.mp4", "--duration", "abc", "--width", "320", "--height", "240"]),
    ("--width 321", ["-o", "OUT.mp4", "--duration", "1", "--width", "321", "--height", "240"]),
    ("--height 0", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "0"]),
    ("--fps 0", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--fps", "0"]),
    ("--alpha-codec without --transparent", ["-o", "OUT.mov", "--duration", "1", "--width", "320", "--height", "240", "--alpha-codec", "png"]),
    ("--alpha-mode bogus", ["-o", "OUT.mov", "--duration", "1", "--width", "320", "--height", "240", "--alpha-mode", "bogus"]),
    ("no -o", ["--duration", "1", "--width", "320", "--height", "240"]),
    ("no --duration", ["-o", "OUT.mp4", "--width", "320", "--height", "240"]),
    ("an input given", ["sdr.mp4", "-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240"]),
    ("--codec hevc", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--codec", "hevc", "NONDET"]),
    ("a dry run", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--dry-run"]),
    ("an existing output without --overwrite", ["-o", "EXISTS.mp4", "--duration", "1", "--width", "320", "--height", "240", "--no-overwrite"]),
    ("an existing output replaced", ["-o", "EXISTS.mp4", "--duration", "1", "--width", "320", "--height", "240"]),
    ("an output no muxer takes", ["-o", "OUT.xyz", "--duration", "1", "--width", "320", "--height", "240"]),
    ("an audio-only output", ["-o", "OUT.m4a", "--duration", "1", "--width", "320", "--height", "240"]),
    ("--json-brief", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--json-brief"]),
    ("without --json", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "NOJSON"]),
    ("--fast --quality 30", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--fast", "--quality", "30"]),
    ("--grad shortened", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--grad", "red:blue"]),
    ("a misspelt flag", ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--colour", "red"]),
]

# insert makes a clip of a still: its own cases, on the still fixtures
INSERT_CASES = [
    ("a PNG", ["@still.png", "-o", "OUT.mp4", "--duration", "1"]),
    ("a JPEG", ["@still.jpg", "-o", "OUT.mp4", "--duration", "1"]),
    ("an odd-sized PNG", ["@oddstill.png", "-o", "OUT.mp4", "--duration", "0.5"]),
    ("a PNG of non-square pixels", ["@sarstill.png", "-o", "OUT.mp4", "--duration", "0.5"]),
    ("an RGBA PNG", ["@rgba.png", "-o", "OUT.mp4", "--duration", "0.5"]),
    ("a grey PNG", ["@gray.png", "-o", "OUT.mp4", "--duration", "0.5"]),
    ("a % in the name", ["@pct%d.png", "-o", "OUT.mp4", "--duration", "0.5"]),
    ("the default output name", ["@still.png", "--duration", "0.5"]),
    ("--width 320 --height 180", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "320", "--height", "180"]),
    ("--width 199", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "199"]),
    ("--height 101", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--height", "101"]),
    ("--height on non-square pixels", ["@sarstill.png", "-o", "OUT.mp4", "--duration", "0.5", "--height", "120"]),
    ("--width 0", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "0"]),
    ("--width -2", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "-2"]),
    ("--width 1e7", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "1e7"]),
    ("--width 99999999", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--width", "99999999"]),
    ("--fps 24", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "24"]),
    ("--fps 30000/1001", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "30000/1001"]),
    ("--fps 0", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "0"]),
    ("--fps -1", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "-1"]),
    ("--fps nan", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "nan"]),
    ("--fps abc", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "abc"]),
    ("--fps 1e7", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fps", "1e7"]),
    ("--duration 0", ["@still.png", "-o", "OUT.mp4", "--duration", "0"]),
    ("--duration -1", ["@still.png", "-o", "OUT.mp4", "--duration", "-1"]),
    ("--duration nan", ["@still.png", "-o", "OUT.mp4", "--duration", "nan"]),
    ("--duration abc", ["@still.png", "-o", "OUT.mp4", "--duration", "abc"]),
    ("--duration 0:00.5", ["@still.png", "-o", "OUT.mp4", "--duration", "0:00.5"]),
    ("--duration 00:00:00:12 at --fps 24", ["@still.png", "-o", "OUT.mp4", "--duration", "00:00:00:12", "--fps", "24"]),
    ("--duration 00:00:00:12@25", ["@still.png", "-o", "OUT.mp4", "--duration", "00:00:00:12@25"]),
    ("--duration 0.0001", ["@still.png", "-o", "OUT.mp4", "--duration", "0.0001"]),
    ("no --duration", ["@still.png", "-o", "OUT.mp4"]),
    ("--zoom in", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "in", "--width", "160", "--height", "120"]),
    ("--zoom out --zoom-amount 1.5", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "out", "--zoom-amount", "1.5",
                                      "--width", "160", "--height", "120"]),
    ("--zoom in --pan left", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "in", "--pan", "left", "--width", "160", "--height", "120"]),
    ("--zoom in --pan right", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "in", "--pan", "right", "--width", "160", "--height", "120"]),
    ("--zoom out --pan up", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "out", "--pan", "up", "--width", "160", "--height", "120"]),
    ("--zoom out --pan down --fps 30000/1001", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "out", "--pan", "down",
                                                "--width", "160", "--height", "120", "--fps", "30000/1001"]),
    ("--zoom in on non-square pixels", ["@sarstill.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "in", "--width", "160"]),
    ("--pan without --zoom", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--pan", "left"]),
    ("--zoom-amount 1", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "in", "--zoom-amount", "1"]),
    ("--zoom-amount 0", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom-amount", "0"]),
    ("--zoom-amount -2", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom-amount", "-2"]),
    ("--zoom-amount nan", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom-amount", "nan"]),
    ("--zoom-amount 1e7", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom-amount", "1e7"]),
    ("--zoom-amount without --zoom", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom-amount", "2"]),
    ("--zoom bogus", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoom", "bogus"]),
    ("a video", ["@sdr.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("a silent video", ["@noaudio.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("a dry run of a missing input", ["MISSING.mp4", "-o", "OUT.mp4", "--duration", "1", "--dry-run"]),
    ("a folder as input", ["ADIR", "-o", "OUT.mp4", "--duration", "1"]),
    ("an empty input", ["EMPTY.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("a text file as input", ["TEXT.mp4", "-o", "OUT.mp4", "--duration", "1"]),
    ("a dry run", ["@still.png", "-o", "OUT.mp4", "--duration", "1", "--dry-run"]),
    ("an existing output without --overwrite", ["@still.png", "-o", "EXISTS.mp4", "--duration", "1", "--no-overwrite"]),
    ("an existing output replaced", ["@still.png", "-o", "EXISTS.mp4", "--duration", "0.5"]),
    ("the output is the input", ["@still.png", "-o", "still.png", "--duration", "0.5"]),
    ("a PNG output", ["@still.png", "-o", "OUT.png", "--duration", "0.5"]),
    ("an output no muxer takes", ["@still.png", "-o", "OUT.xyz", "--duration", "0.5"]),
    ("an audio-only output", ["@still.png", "-o", "OUT.m4a", "--duration", "0.5"]),
    ("--codec prores", ["@still.png", "-o", "OUT.mov", "--duration", "0.5", "--codec", "prores"]),
    ("--codec hevc", ["@still.jpg", "-o", "OUT.mp4", "--duration", "0.5", "--codec", "hevc"]),
    ("--codec vp9", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--codec", "vp9"]),
    ("--quality 99", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--quality", "99"]),
    ("--fast --quality 30", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--fast", "--quality", "30"]),
    ("--json-brief", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--json-brief"]),
    ("without --json", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "NOJSON"]),
    ("--timeout nan", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--timeout", "nan"]),
    ("--zoo shortened", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--zoo", "in"]),
    ("a misspelt flag", ["@still.png", "-o", "OUT.mp4", "--duration", "0.5", "--widht", "100"]),
    ("no input", ["-o", "OUT.mp4", "--duration", "0.5"]),
]

# what the ports refuse (exit 2, "not ported to Rust yet"): checked on the Rust side only
WRITE_REFUSED = {
    "background": [["-o", "OUT.mov", "--duration", "1", "--width", "320", "--height", "240", "--transparent"],
                   ["-o", "OUT.mp4", "--duration", "1", "--width", "320", "--height", "240", "--hw"]],
    "reverse": [["@sdr.mp4", "-o", "OUT.mp4", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--hw"]],
    "pad": [["@sdr.mp4", "-o", "OUT.mp4", "--start", "1", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--start", "1", "--hw"]],
    "straighten": [["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "1", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--degrees", "1", "--hw"]],
    "sphere": [["@sdr.mp4", "-o", "OUT.mp4", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--hw"]],
    "speedramp": [["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--speed", "2", "--hw"]],
    "freeze": [["@sdr.mp4", "-o", "OUT.mp4", "--hold", "1", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--hold", "1", "--hw"]],
    "redact": [["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:0:20:20", "--plan", "OUT.json"],
               ["@sdr.mp4", "-o", "OUT.mp4", "--rect", "0:0:20:20", "--hw"]],
    "stabilize": [["@sdr.mp4", "-o", "OUT.mp4", "--plan", "OUT.json"], ["@sdr.mp4", "-o", "OUT.mp4", "--hw"]],
    "insert": [["@still.png", "-o", "OUT.mp4", "--duration", "1", "--plan", "OUT.json"],
               ["@still.png", "-o", "OUT.mp4", "--duration", "1", "--hw"]],
}

WRITE_TOOLS = ("deinterlace", "denoise", "proxy", "reverse", "pad", "straighten", "sphere", "background",
               "speedramp", "freeze", "redact", "stabilize", "insert")
_ADDR = re.compile(r"@ (0x)?[0-9a-fA-F]+\]")


def make_write_fixtures(fx: Path) -> None:
    import shlex
    fx.mkdir()
    (fx / "meta.txt").write_text(";FFMETADATA1\ntitle=Chaptered\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1000\ntitle=One\n"
                                 "[CHAPTER]\nTIMEBASE=1/1000\nSTART=1000\nEND=2000\ntitle=Two\n", encoding="utf-8")
    (fx / "s.srt").write_text("1\n00:00:00,000 --> 00:00:01,000\nhi\n", encoding="utf-8")
    for name, spec in WRITE_FIXTURES:
        subprocess.run(["ffmpeg", "-y", "-v", "error", *shlex.split(spec), name], cwd=fx, check=True)


def _normalise(value, d: Path):
    """The parts of a document that differ between two correct runs: the folder each side runs in,
    a file's mtime, the absolute ffmpeg path at the head of a command, a pid in a staging name, and
    ffmpeg's context addresses."""
    if isinstance(value, dict):
        return {k: ("<mtime>" if k == "mtime_ns" else _normalise(v, d)) for k, v in value.items()}
    if isinstance(value, list):
        return [_normalise(v, d) for v in value]
    if isinstance(value, str):
        value = value.replace(str(d), "<dir>")
        value = re.sub(r"ffskill-\d+", "ffskill-<pid>", value)
        value = re.sub(r"ffmpeg-skill-text-[A-Za-z0-9_]+/chapters-\d+-", "ffmpeg-skill-text-<tmp>/chapters-<pid>-", value)
        value = re.sub(r"ffmpeg-skill-vidstab-[A-Za-z0-9_]+/", "ffmpeg-skill-vidstab-<tmp>/", value)
        return _ADDR.sub("@ ADDR]", value)
    return value


def write_outcome(rc, stdout, stderr, d: Path):
    o = {"exit": rc}
    try:
        doc = json.loads(stdout)
    except ValueError:
        doc = None
    if rc == 2:
        # argparse's refusal (or a flag the port refuses): no document in either contract
        o["json"] = doc is not None
        return o, None
    if isinstance(doc, dict):
        doc = _normalise(doc, d)
        if isinstance(doc.get("commands"), list):
            doc["commands"] = [re.sub(r"^\S*ffmpeg ", "ffmpeg ", c) for c in doc["commands"]]
        o["doc"] = doc
    else:
        o["stdout"] = _normalise(stdout, d)
    # what the tool says on stderr besides the commands it echoes and ffmpeg's progress
    o["said"] = [_normalise(ln, d) for ln in stderr.splitlines()
                 if ln.startswith(("wrote ", "[dry-run] would write", "error: ", "hint: ", "warning: "))]
    out = None
    if isinstance(doc, dict) and doc.get("status") == "completed" and not doc.get("dry_run"):
        out = d / doc["output"]
    elif doc is None and rc == 0 and stdout.strip():
        out = d / stdout.strip()
    return o, out


def decoded(out: Path, nondet: bool):
    """The output as a decoder sees it: picture and sound decoded, other streams' packets. For a
    case whose encoder the reference itself does not reproduce bit for bit (NONDET: x265, and x264
    fed a 10-bit picture), the frame hashes are left out and the frames' times and sizes kept."""
    if not out or not out.is_file():
        return None
    av = subprocess.run(["ffmpeg", "-v", "error", "-i", str(out), "-map", "0:v?", "-map", "0:a?", "-f", "framemd5", "-"],
                        capture_output=True, text=True)
    kinds = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0", str(out)],
                           capture_output=True, text=True).stdout.split()
    other = None
    if {"subtitle", "data"} & set(kinds):
        other = subprocess.run(["ffmpeg", "-v", "error", "-i", str(out), "-map", "0:s?", "-map", "0:d?", "-c", "copy",
                                "-f", "framemd5", "-"], capture_output=True, text=True).stdout
    frames = av.stdout
    if nondet:
        frames = "\n".join(ln.rsplit(",", 1)[0] if not ln.startswith("#") else ln for ln in frames.splitlines())
    return {"av": frames, "av_ok": av.returncode == 0, "other": other, "streams": kinds}


_SIZES = ("size", "size_bytes", "bitrate")


def _mask_sizes(value):
    if isinstance(value, dict):
        return {k: ("<size>" if k in _SIZES and isinstance(v, int) else _mask_sizes(v)) for k, v in value.items()}
    if isinstance(value, list):
        return [_mask_sizes(v) for v in value]
    return value


def run_write_case(base, argv, d: Path, fx: Path):
    d.mkdir()
    cmd = list(base)
    first = None
    for a in argv:
        if a in ("--no-overwrite", "NOJSON", "NONDET", "NODEG", "NOHOLD", "NORECT"):
            continue
        if a.startswith("@"):
            shutil.copy(fx / a[1:], d / a[1:])
            first = first or a[1:]
            a = a[1:]
        elif a.startswith("OUT"):
            a = "out" + a[3:]
        elif "OUT" in a:
            a = a.replace("OUT", "out")
        elif a == "EXISTS.mp4":
            (d / "exists.mp4").write_bytes(b"x")
            a = "exists.mp4"
        elif a == "LINK":
            (d / "link.mp4").symlink_to(d / first)
            a = "link.mp4"
        elif a == "ADIR":
            (d / "adir").mkdir(exist_ok=True)
            a = "adir"
        elif a == "EMPTY.mp4":
            (d / "empty.mp4").write_bytes(b"")
            a = "empty.mp4"
        elif a == "TEXT.mp4":
            (d / "text.mp4").write_text("not media\n")
            a = "text.mp4"
        elif a == "LIST.m3u8":
            (d / "list.m3u8").write_text("#EXTM3U\n#EXTINF:1,\nsdr.mp4\n")
            a = "list.m3u8"
        elif a == "MISSING.mp4":
            a = "missing.mp4"
        cmd.append(a)
    if "NOJSON" not in argv and "--json-brief" not in argv:
        cmd.append("--json")
    if "--no-overwrite" not in argv:
        cmd.append("--overwrite")
    before = {p.name: p.read_bytes() for p in d.iterdir() if p.is_file() and not p.is_symlink()}
    # libvidstab spreads its motion search over OpenMP threads and its result depends on their
    # timing (two runs of the Python version differ under load): one thread makes it reproducible
    env = dict(os.environ, OMP_NUM_THREADS="1")
    proc = subprocess.run(cmd, cwd=d, capture_output=True, text=True, encoding="utf-8", errors="replace", env=env)
    o, out = write_outcome(proc.returncode, proc.stdout, proc.stderr, d)
    if proc.returncode == 2:
        o["not_ported"] = "not ported to Rust yet" in proc.stderr
    if "NONDET" in argv and "doc" in o:
        o["doc"] = _mask_sizes(o["doc"])
    o["decoded"] = decoded(out, "NONDET" in argv)
    # every input is as it was, and nothing is left beside the output (a staging file, a lock)
    o["inputs_unchanged"] = all((d / n).read_bytes() == b for n, b in before.items()
                                if not (out and n == out.name) and (d / n).is_file()) and all((d / n).exists() for n in before)
    o["files"] = sorted(p.name for p in d.iterdir())
    return o


def compare_write_tool(tool, py_tool, rs_tool, work: Path, fx: Path, py_twice: bool, only: str = ""):
    if tool == "background":
        cases = BACKGROUND_CASES
    elif tool == "insert":
        cases = INSERT_CASES
    else:
        extra = TOOL_EXTRA.get(tool, [])
        cases = [(n, a + extra) for n, a in COMMON_WRITE_CASES]
        for n, a in TOOL_WRITE_CASES[tool]:
            if tool == "straighten" and not {"--degrees", "--angle", "--deg", "NODEG"} & set(a):
                a = a + extra
            elif tool == "sphere" and not {"--width", "--height"} & set(a):
                a = a + extra
            elif tool == "freeze" and not {"--hold", "--duration", "--ho", "NOHOLD"} & set(a):
                a = a + extra
            elif tool == "redact" and not {"--rect", "--x", "--y", "--width", "--height", "NORECT"} & set(a) \
                    and not any(x.startswith("--rect=") for x in a):
                a = a + extra
            cases.append((n, a))
    cases = [c for c in cases if only in c[0]]
    failures = 0
    for i, (name, argv) in enumerate(cases):
        results = {}
        sides = (("py", [sys.executable, str(py_tool)]),
                 ("rs", [sys.executable, str(py_tool)] if py_twice else [str(rs_tool)]))
        for side, base in sides:
            results[side] = run_write_case(base, argv, work / f"{tool}_{i:02d}_{side}", fx)
        same = results["py"] == results["rs"]
        failures += not same
        print(f"{'same' if same else 'DIFF'}  {tool} {name}")
        if not same:
            import difflib
            a = json.dumps(results["py"], indent=1, sort_keys=True).splitlines()
            b = json.dumps(results["rs"], indent=1, sort_keys=True).splitlines()
            for line in list(difflib.unified_diff(a, b, "py", "rs", lineterm=""))[2:60]:
                print("      " + line[:300])
    refused_bad = 0
    if not py_twice and not only:
        for j, argv in enumerate(WRITE_REFUSED.get(tool, [])):
            o = run_write_case([str(rs_tool)], argv, work / f"{tool}_refused_{j:02d}", fx)
            ok = o["exit"] == 2 and o.get("not_ported") and not o.get("json")
            refused_bad += not ok
            print(f"{'refused' if ok else 'NOT REFUSED'}  {tool} {' '.join(argv)}")
    return len(cases), failures + refused_bad


# The analysis tools (cropdetect, scenes, check) write no media of their own (scenes' --sheet PNG
# and --edl list aside): a case compares the exit code, the whole result or failure document (or
# the text a tool prints without --json), every line the tool says on stderr, and the bytes of
# every file it leaves. Fixtures are made here by ffmpeg, as for the writing tools; IDENTITY in a
# case is the first fixture's SIZE:MTIME_NS (copied with its mtime, so both sides agree).
ANALYSIS_FIXTURES = [
    ("full.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i sine=d=2 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                 "-c:a aac -shortest"),
    ("lb.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=4 -f lavfi -i sine=d=4 -vf drawbox=x=0:y=0:w=320:h=30:color=black:t=fill,"
               "drawbox=x=0:y=210:w=320:h=30:color=black:t=fill -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -shortest"),
    ("pillar.mp4", "-f lavfi -i testsrc2=s=240x240:r=25:d=2 -vf pad=320:240:40:0 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("cuts.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=3 -f lavfi -i smptebars=s=320x240:r=30:d=3 -f lavfi -i mandelbrot=s=320x240:r=30 "
                 "-f lavfi -i sine=f=300:d=9 -f lavfi -i sine=f=900:d=9 -filter_complex "
                 "\"[2:v]trim=duration=3,setpts=PTS-STARTPTS[m];[0:v][1:v][m]concat=n=3:v=1:a=0[v];"
                 "[4:a]volume=enable='between(t,3,6)':volume=8[b];[3:a][b]amix=inputs=2[a]\" "
                 "-map [v] -map [a] -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -shortest"),
    ("noaudio.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("tone.wav", "-f lavfi -i sine=f=440:d=3 -c:a pcm_s16le"),
    ("tone22.wav", "-f lavfi -i sine=f=440:d=1:sample_rate=22050 -c:a pcm_s16le"),
    ("silent.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i anullsrc=r=48000:cl=stereo -c:v libx264 -preset veryfast "
                   "-pix_fmt yuv420p -c:a aac -t 2"),
    ("short.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=0.3 -f lavfi -i sine=d=0.3 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                  "-c:a aac -shortest"),
    ("sar.mp4", "-f lavfi -i testsrc2=s=352x240:r=30:d=2 -vf setsar=10/11 -c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("rotated.mp4", "-display_rotation:v:0 90 -i lb.mp4 -c copy"),
    ("tenbit.mkv", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p10le"),
    ("hdr.mp4", "-f lavfi -i testsrc2=s=320x240:r=25:d=1 -c:v libx265 -preset ultrafast -pix_fmt yuv420p10le -x265-params "
                "colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:log-level=error"),
    ("bt601.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                  "-colorspace smpte170m -color_primaries smpte170m -color_trc smpte170m"),
    ("tagged709.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=1 -c:v libx264 -preset veryfast -pix_fmt yuv420p "
                      "-colorspace bt709 -color_primaries bt709 -color_trc bt709"),
    ("vfr.mp4", "-f lavfi -i testsrc2=s=320x240:r=30:d=2 -vf \"setpts='if(lt(N,30),N/30,1+(N-30)/15)/TB'\" -fps_mode vfr "
                "-c:v libx264 -preset veryfast -pix_fmt yuv420p"),
    ("vertical.mp4", "-f lavfi -i testsrc2=s=1080x1920:r=30:d=1 -f lavfi -i sine=d=1 -c:v libx264 -preset ultrafast -pix_fmt yuv420p "
                     "-c:a aac -shortest"),
    ("subs.mp4", "-i full.mp4 -i s.srt -map 0 -map 1 -c copy -c:s mov_text -metadata:s:s:0 language=eng"),
    ("subsnolang.mkv", "-i full.mp4 -i s.srt -map 0 -map 1 -c copy -c:s srt"),
    ("episode.m4a", "-f lavfi -i sine=d=2 -i meta.txt -map 0 -map_metadata 1 -map_chapters 1 -c:a aac"),
    ("surround.m4a", "-f lavfi -i sine=d=2 -af pan=5.1|c0=c0|c1=c0|c2=c0|c3=c0|c4=c0|c5=c0 -c:a aac"),
    ("stream.ts", "-i lb.mp4 -c copy -f mpegts"),
    ("rgb.mov", "-f lavfi -i testsrc2=s=160x120:r=10:d=1 -c:v qtrle -pix_fmt rgb24"),
]

ANALYSIS_COMMON = [
    ("a missing input", ["MISSING.mp4"]),
    ("a folder as input", ["ADIR"]),
    ("an empty input", ["EMPTY.mp4"]),
    ("a text file as input", ["TEXT.mp4"]),
    ("a playlist as input", ["LIST.m3u8"]),
    ("a dry run of a missing input", ["MISSING.mp4", "--dry-run"]),
    ("--json-brief", ["@full.mp4", "--json-brief"]),
    ("--timeout -1", ["@full.mp4", "--timeout", "-1"]),
    ("--timeout 60", ["@full.mp4", "--timeout", "60"]),
    ("--fast", ["@full.mp4", "--fast"]),
    ("a misspelt flag", ["@full.mp4", "--overwrit"]),
    ("a shared flag shortened", ["@full.mp4", "--dry"]),
    ("--codec (not an option here)", ["@full.mp4", "--codec", "h264"]),
    ("no input", []),
]

ANALYSIS_CASES = {
    "cropdetect": [
        ("letterbox", ["@lb.mp4"]),
        ("letterbox without --json", ["@lb.mp4", "NOJSON"]),
        ("letterbox --motion-centre", ["@lb.mp4", "--motion-centre"]),
        ("no bars", ["@full.mp4"]),
        ("pillarbox", ["@pillar.mp4", "--motion-centre"]),
        ("non-square pixels", ["@sar.mp4", "--motion-centre"]),
        ("a rotated clip", ["@rotated.mp4", "--motion-centre"]),
        ("MPEG-TS", ["@stream.ts"]),
        ("VFR", ["@vfr.mp4"]),
        ("an RGB source", ["@rgb.mov"]),
        ("10-bit --limit 1", ["@tenbit.mkv", "--limit", "1"]),
        ("--limit 1", ["@lb.mp4", "--limit", "1"]),
        ("--limit 0", ["@lb.mp4", "--limit", "0"]),
        ("--limit 0.5", ["@lb.mp4", "--limit", "0.5"]),
        ("--limit 1.5", ["@lb.mp4", "--limit", "1.5"]),
        ("--limit nan", ["@lb.mp4", "--limit", "nan"]),
        ("--limit abc", ["@lb.mp4", "--limit", "abc"]),
        ("--samples 1", ["@lb.mp4", "--samples", "1"]),
        ("--samples 2 --seconds 30", ["@lb.mp4", "--samples", "2", "--seconds", "30", "--motion-centre"]),
        ("--samples 0", ["@lb.mp4", "--samples", "0"]),
        ("--samples 101", ["@lb.mp4", "--samples", "101"]),
        ("--seconds 0", ["@lb.mp4", "--seconds", "0"]),
        ("--seconds -1", ["@lb.mp4", "--seconds", "-1"]),
        ("--duration 0.2", ["@lb.mp4", "--duration", "0.2"]),
        ("--round 2", ["@lb.mp4", "--round", "2"]),
        ("--round 3", ["@lb.mp4", "--round", "3"]),
        ("--round 1", ["@lb.mp4", "--round", "1"]),
        ("--round 0", ["@lb.mp4", "--round", "0"]),
        ("--round -4", ["@lb.mp4", "--round", "-4"]),
        ("--sam shortened", ["@lb.mp4", "--sam", "2"]),
        ("no video", ["@tone.wav"]),
        ("no audio", ["@noaudio.mp4", "--dry-run"]),
        ("a dry run", ["@lb.mp4", "--dry-run"]),
    ],
    "scenes": [
        ("three scenes", ["@cuts.mp4"]),
        ("without --json", ["@cuts.mp4", "NOJSON"]),
        ("--threshold 20", ["@cuts.mp4", "--threshold", "20"]),
        ("--threshold 101", ["@cuts.mp4", "--threshold", "101"]),
        ("--ratio 0.5", ["@cuts.mp4", "--ratio", "0.5"]),
        ("--ratio -1", ["@cuts.mp4", "--ratio", "-1"]),
        ("--min-scene 4", ["@cuts.mp4", "--min-scene", "4"]),
        ("--highlights 2", ["@cuts.mp4", "--highlights", "2"]),
        ("--highlights 2 --rank-by duration", ["@cuts.mp4", "--highlights", "2", "--rank-by", "duration"]),
        ("--highlights 3 --target 3", ["@cuts.mp4", "--highlights", "3", "--target", "3"]),
        ("--highlights 1 --max-scene 0.7", ["@cuts.mp4", "--highlights", "1", "--max-scene", "0.7"]),
        ("--highlights 9 (more than scenes)", ["@cuts.mp4", "--highlights", "9", "--target", "5"]),
        ("--highlights 1 --target 0.004", ["@cuts.mp4", "--highlights", "1", "--target", "0.004"]),
        ("--highlights 2 --edl", ["@cuts.mp4", "--highlights", "2", "--edl", "OUT.txt"]),
        ("--edl under --dry-run", ["@cuts.mp4", "--highlights", "2", "--edl", "OUT.txt", "--dry-run"]),
        ("--edl over an existing file", ["@cuts.mp4", "--highlights", "2", "--edl", "EXISTS.mp4", "--no-overwrite"]),
        ("--edl replacing a file", ["@cuts.mp4", "--highlights", "2", "--edl", "EXISTS.mp4"]),
        ("--edl is the input", ["@cuts.mp4", "--highlights", "2", "--edl", "cuts.mp4"]),
        ("--edl is the --sheet", ["@cuts.mp4", "--highlights", "2", "--edl", "OUT.png", "--sheet", "OUT.png"]),
        ("--edl in a missing folder", ["@cuts.mp4", "--highlights", "2", "--edl", "nodir/x.txt"]),
        ("--edl without --highlights", ["@cuts.mp4", "--edl", "OUT.txt"]),
        ("--target without --highlights", ["@cuts.mp4", "--target", "5"]),
        ("--rank-by without --highlights", ["@cuts.mp4", "--rank-by", "duration"]),
        ("--rank-by audio without --highlights", ["@cuts.mp4", "--rank-by", "audio"]),
        ("--no-timecode without --sheet", ["@cuts.mp4", "--no-timecode"]),
        ("--beat-step without --beats", ["@cuts.mp4", "--beat-step", "0.02"]),
        ("--beat-range without --beats", ["@cuts.mp4", "--beat-range", "80-120"]),
        ("--highlights -1", ["@cuts.mp4", "--highlights", "-1"]),
        ("--highlights 1 --target 0", ["@cuts.mp4", "--highlights", "1", "--target", "0"]),
        ("--highlights 1 --max-scene 0", ["@cuts.mp4", "--highlights", "1", "--max-scene", "0"]),
        ("--rank-by bogus", ["@cuts.mp4", "--highlights", "1", "--rank-by", "bogus"]),
        ("--shots", ["@cuts.mp4", "--shots"]),
        ("--audio-peaks --speech", ["@cuts.mp4", "--audio-peaks", "--speech"]),
        ("everything", ["@cuts.mp4", "--shots", "--audio-peaks", "--speech", "--highlights", "2", "--edl", "OUT.txt",
                        "--sheet", "OUT.png"]),
        ("--sheet", ["@cuts.mp4", "--sheet", "OUT.png"]),
        ("--sheet --no-timecode", ["@cuts.mp4", "--sheet", "OUT.png", "--no-timecode"]),
        ("--sheet of non-square pixels", ["@sar.mp4", "--sheet", "OUT.png"]),
        ("--sheet of a rotated clip", ["@rotated.mp4", "--sheet", "OUT.png", "--shots"]),
        ("--sheet of a BT.601 clip", ["@bt601.mp4", "--sheet", "OUT.png"]),
        ("--sheet under --dry-run", ["@cuts.mp4", "--sheet", "OUT.png", "--dry-run"]),
        ("--sheet over an existing file", ["@cuts.mp4", "--sheet", "EXISTS.mp4", "--no-overwrite"]),
        ("--sheet .txt", ["@cuts.mp4", "--sheet", "OUT.txt"]),
        ("audio only", ["@tone.wav"]),
        ("audio only --speech --audio-peaks --highlights 1", ["@tone.wav", "--speech", "--audio-peaks", "--highlights", "1"]),
        ("audio only --shots --sheet", ["@tone.wav", "--shots", "--sheet", "OUT.png"]),
        ("no audio", ["@noaudio.mp4", "--audio-peaks", "--speech", "--highlights", "1"]),
        ("a silent track", ["@silent.mp4", "--audio-peaks", "--speech"]),
        ("MPEG-TS", ["@stream.ts", "--shots"]),
        ("VFR", ["@vfr.mp4", "--shots"]),
        ("a dry run", ["@cuts.mp4", "--dry-run"]),
        ("a dry run of a missing input with --shots", ["MISSING.mp4", "--dry-run", "--shots", "--speech"]),
        ("--hi shortened", ["@cuts.mp4", "--hi", "1"]),
    ],
    "check": [
        ("no platform", ["@full.mp4"]),
        ("no platform, text", ["@full.mp4", "NOJSON"]),
        ("youtube", ["@full.mp4", "--platform", "youtube"]),
        ("youtube, text", ["@full.mp4", "--platform", "youtube", "NOJSON"]),
        ("tiktok", ["@full.mp4", "--platform", "tiktok"]),
        ("tiktok, vertical", ["@vertical.mp4", "--platform", "tiktok"]),
        ("tiktok, vertical, text", ["@vertical.mp4", "--platform", "tiktok", "NOJSON"]),
        ("reels an HDR clip", ["@hdr.mp4", "--platform", "reels"]),
        ("youtube an HDR clip", ["@hdr.mp4", "--platform", "yt"]),
        ("x a BT.601 clip", ["@bt601.mp4", "--platform", "twitter"]),
        ("a tagged BT.709 clip", ["@tagged709.mp4"]),
        ("a 10-bit clip", ["@tenbit.mkv", "--platform", "custom"]),
        ("an RGB clip", ["@rgb.mov"]),
        ("non-square pixels", ["@sar.mp4", "--platform", "ig"]),
        ("a rotated clip", ["@rotated.mp4", "--platform", "shorts"]),
        ("VFR", ["@vfr.mp4", "--platform", "linkedin"]),
        ("broadcast", ["@full.mp4", "--platform", "broadcast"]),
        ("facebook, text", ["@full.mp4", "--platform", "fb", "NOJSON"]),
        ("podcast, a tone", ["@tone.wav", "--platform", "podcast"]),
        ("podcast, chapters", ["@episode.m4a", "--platform", "podcast"]),
        ("podcast, 5.1", ["@surround.m4a", "--platform", "podcast"]),
        ("podcast, no audio", ["@noaudio.mp4", "--platform", "podcast"]),
        ("custom, no audio", ["@noaudio.mp4", "--platform", "custom"]),
        ("custom --tp -3", ["@full.mp4", "--platform", "custom", "--tp", "-3"]),
        ("custom --tp 0, text", ["@full.mp4", "--platform", "custom", "--tp", "0", "NOJSON"]),
        ("a 22.05 kHz tone", ["@tone22.wav"]),
        ("a silent track", ["@silent.mp4", "--platform", "youtube"]),
        ("a silent track, --no-loudness", ["@silent.mp4", "--no-loudness"]),
        ("a silent track, custom", ["@silent.mp4", "--platform", "custom"]),
        ("shorter than a loudness block", ["@short.mp4", "--platform", "youtube"]),
        ("--no-loudness", ["@full.mp4", "--no-loudness"]),
        ("subtitles tagged", ["@subs.mp4"]),
        ("subtitles untagged", ["@subsnolang.mkv"]),
        ("--max-duration 1", ["@full.mp4", "--max-duration", "1"]),
        ("--max-duration 1 on youtube", ["@full.mp4", "--platform", "youtube", "--max-duration", "1"]),
        ("--max-duration 0", ["@full.mp4", "--max-duration", "0"]),
        ("--max-duration -1", ["@full.mp4", "--max-duration", "-1"]),
        ("--max-mb 0.01", ["@full.mp4", "--platform", "x", "--max-mb", "0.01"]),
        ("--max-mb nan", ["@full.mp4", "--max-mb", "nan"]),
        ("--aspect 4:3", ["@full.mp4", "--platform", "youtube", "--aspect", "4:3"]),
        ("--aspect 1:1, 9:16", ["@full.mp4", "--platform", "youtube", "--aspect", "1:1, 9:16"]),
        ("--lufs -23 --tp -2", ["@full.mp4", "--platform", "youtube", "--lufs", "-23", "--tp", "-2"]),
        ("--platform bogus", ["@full.mp4", "--platform", "bogus"]),
        ("--levels-window -1", ["@full.mp4", "--levels-window", "-1"]),
        ("--levels-tolerance 150", ["@full.mp4", "--levels-tolerance", "150"]),
        ("--expect-identity", ["@full.mp4", "--expect-identity", "IDENTITY"]),
        ("--expect-identity wrong", ["@full.mp4", "--expect-identity", "1:2"]),
        ("--expect-identity junk", ["@full.mp4", "--expect-identity", "abc"]),
        ("--expect-identity empty", ["@full.mp4", "--expect-identity="]),
        ("--expect-identity on a missing file", ["MISSING.mp4", "--expect-identity", "1:2"]),
        ("a dry run", ["@full.mp4", "--dry-run"]),
        ("a dry run, text", ["@full.mp4", "--dry-run", "NOJSON"]),
        ("--plat shortened", ["@full.mp4", "--plat", "x"]),
        ("--lev ambiguous", ["@full.mp4", "--lev", "3"]),
    ],
}

# what the port refuses (exit 2, "not ported to Rust yet"): checked on the Rust side only
ANALYSIS_REFUSED = {
    "cropdetect": [["@lb.mp4", "--plan", "OUT.json"]],
    "scenes": [["@cuts.mp4", "--beats"], ["@cuts.mp4", "--find", "x", "--words", "w.json"], ["@cuts.mp4", "--nth", "1"],
               ["@cuts.mp4", "--plan", "OUT.json"]],
    "check": [["@full.mp4", "--content"], ["@full.mp4", "--levels", "bt709"], ["@full.mp4", "--compare", "full.mp4"],
              ["@full.mp4", "--compare", "full.mp4", "--expect-changed", "0-1"], ["@full.mp4", "--expect-removed", "0-1"],
              ["@full.mp4", "--expect-audio-changed", "none"], ["@full.mp4", "--change-grid", "64"],
              ["@full.mp4", "--change-floor", "30"], ["@full.mp4", "--plan", "OUT.json"]],
}

ANALYSIS_TOOLS = ("cropdetect", "scenes", "check")
_FFMPEG_ECHO = re.compile(r"^((?:\[dry-run\] )?\$ )\S*/ffmpeg ")


def make_analysis_fixtures(fx: Path) -> None:
    import shlex
    fx.mkdir()
    (fx / "meta.txt").write_text(";FFMETADATA1\ntitle=Episode\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1000\ntitle=One\n"
                                 "[CHAPTER]\nTIMEBASE=1/1000\nSTART=1000\nEND=2000\ntitle=Two\n", encoding="utf-8")
    (fx / "s.srt").write_text("1\n00:00:00,000 --> 00:00:01,000\nhi\n", encoding="utf-8")
    for name, spec in ANALYSIS_FIXTURES:
        subprocess.run(["ffmpeg", "-y", "-v", "error", *shlex.split(spec), name], cwd=fx, check=True)


def run_analysis_case(base, argv, d: Path, fx: Path):
    d.mkdir()
    cmd = list(base)
    first = None
    for a in argv:
        if a in ("--no-overwrite", "NOJSON"):
            continue
        if a.startswith("@"):
            shutil.copy2(fx / a[1:], d / a[1:])
            first = first or a[1:]
            a = a[1:]
        elif a.startswith("OUT"):
            a = "out" + a[3:]
        elif a == "IDENTITY":
            st = os.stat(d / first)
            a = f"{st.st_size}:{st.st_mtime_ns}"
        elif a == "EXISTS.mp4":
            (d / "exists.mp4").write_bytes(b"x")
            a = "exists.mp4"
        elif a == "ADIR":
            (d / "adir").mkdir(exist_ok=True)
            a = "adir"
        elif a == "EMPTY.mp4":
            (d / "empty.mp4").write_bytes(b"")
            a = "empty.mp4"
        elif a == "TEXT.mp4":
            (d / "text.mp4").write_text("not media\n")
            a = "text.mp4"
        elif a == "LIST.m3u8":
            (d / "list.m3u8").write_text("#EXTM3U\n#EXTINF:1,\nfull.mp4\n")
            a = "list.m3u8"
        elif a == "MISSING.mp4":
            a = "missing.mp4"
        cmd.append(a)
    if "NOJSON" not in argv and "--json-brief" not in argv:
        cmd.append("--json")
    if "--no-overwrite" not in argv:
        cmd.append("--overwrite")
    before = {p.name: p.read_bytes() for p in d.iterdir() if p.is_file()}
    proc = subprocess.run(cmd, cwd=d, capture_output=True, text=True, encoding="utf-8", errors="replace")
    o = {"exit": proc.returncode}
    try:
        doc = json.loads(proc.stdout)
    except ValueError:
        doc = None
    if proc.returncode == 2:
        o["json"] = doc is not None
        o["not_ported"] = "not ported to Rust yet" in proc.stderr
    else:
        if isinstance(doc, dict):
            doc = _normalise(doc, d)
            if isinstance(doc.get("commands"), list):
                doc["commands"] = [re.sub(r"^\S*ffmpeg ", "ffmpeg ", c) for c in doc["commands"]]
            o["doc"] = doc
        else:
            o["stdout"] = _normalise(proc.stdout, d)
        o["said"] = [_FFMPEG_ECHO.sub(r"\1ffmpeg ", _normalise(ln, d)) for ln in proc.stderr.splitlines()]
    import hashlib
    o["files"] = {p.name: (hashlib.sha256(p.read_bytes()).hexdigest() if p.is_file() else "dir")
                  for p in sorted(d.iterdir())}
    o["inputs_unchanged"] = all((d / n).is_file() and (d / n).read_bytes() == b for n, b in before.items()
                                if n not in ("exists.mp4",))
    return o


def compare_analysis_tool(tool, py_tool, rs_tool, work: Path, fx: Path, py_twice: bool, only: str = ""):
    cases = [c for c in ANALYSIS_COMMON + ANALYSIS_CASES[tool] if only in c[0]]
    failures = 0
    for i, (name, argv) in enumerate(cases):
        results = {}
        sides = (("py", [sys.executable, str(py_tool)]),
                 ("rs", [sys.executable, str(py_tool)] if py_twice else [str(rs_tool)]))
        for side, base in sides:
            results[side] = run_analysis_case(base, argv, work / f"{tool}_{i:02d}_{side}", fx)
        same = results["py"] == results["rs"]
        failures += not same
        print(f"{'same' if same else 'DIFF'}  {tool} {name}")
        if not same:
            import difflib
            a = json.dumps(results["py"], indent=1, sort_keys=True).splitlines()
            b = json.dumps(results["rs"], indent=1, sort_keys=True).splitlines()
            for line in list(difflib.unified_diff(a, b, "py", "rs", lineterm=""))[2:60]:
                print("      " + line[:300])
    refused_bad = 0
    if not py_twice and not only:
        for j, argv in enumerate(ANALYSIS_REFUSED[tool]):
            o = run_analysis_case([str(rs_tool)], argv, work / f"{tool}_refused_{j:02d}", fx)
            ok = o["exit"] == 2 and o.get("not_ported") and not o.get("json")
            refused_bad += not ok
            print(f"{'refused' if ok else 'NOT REFUSED'}  {tool} {' '.join(argv)}")
    return len(cases), failures + refused_bad


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--py", required=True, help="an ffmpeg-skill checkout")
    ap.add_argument("--rs", required=True, help="the folder with the built Rust tools")
    ap.add_argument("--tool", choices=["cut", "probe", *WRITE_TOOLS, *ANALYSIS_TOOLS, "all"], default="all")
    ap.add_argument("--only", default="", help="run only the writing tools' cases whose name contains this text")
    ap.add_argument("--py-twice", action="store_true",
                    help="run the Python version on both sides of the writing tools' cases: shows the comparison "
                         "itself is deterministic (x264, x265 and the masks)")
    args = ap.parse_args()
    tools = ["cut", "probe", *WRITE_TOOLS, *ANALYSIS_TOOLS] if args.tool == "all" else [args.tool]
    for t in tools:
        for p in (Path(args.py).resolve() / "scripts" / f"{t}.py", Path(args.rs).resolve() / t):
            if not p.exists():
                sys.exit(f"not found: {p}")
    work = Path(tempfile.mkdtemp(prefix="ffskill-compare-"))
    total, failures = 0, 0
    if "probe" in tools:
        n, f = compare_probe(Path(args.py).resolve() / "scripts" / "probe.py", Path(args.rs).resolve() / "probe", work)
        total, failures = total + n, failures + f
    writing = [t for t in tools if t in WRITE_TOOLS]
    if writing:
        fx = work / "fixtures"
        make_write_fixtures(fx)
        for t in writing:
            n, f = compare_write_tool(t, Path(args.py).resolve() / "scripts" / f"{t}.py", Path(args.rs).resolve() / t,
                                      work, fx, args.py_twice, args.only)
            print(f"  {t}: {n - f} of {n} cases agree")
            total, failures = total + n, failures + f
    analysis = [t for t in tools if t in ANALYSIS_TOOLS]
    if analysis:
        afx = work / "analysis_fixtures"
        make_analysis_fixtures(afx)
        for t in analysis:
            n, f = compare_analysis_tool(t, Path(args.py).resolve() / "scripts" / f"{t}.py", Path(args.rs).resolve() / t,
                                         work, afx, args.py_twice, args.only)
            print(f"  {t}: {n - f} of {n} cases agree")
            total, failures = total + n, failures + f
    if "cut" in tools:
        n, f = compare_cut(Path(args.py).resolve() / "scripts" / "cut.py", Path(args.rs).resolve() / "cut", work)
        total, failures = total + n, failures + f
    shutil.rmtree(work, ignore_errors=True)
    print(f"\n{total - failures} of {total} cases agree")
    return 1 if failures else 0


def compare_cut(py_tool, rs_tool, work):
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
    return len(CASES), failures


if __name__ == "__main__":
    sys.exit(main())
