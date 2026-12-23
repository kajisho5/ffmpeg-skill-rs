#!/usr/bin/env python3
"""The npm package: a small starter, and the program for every system, packed.

    python3 npm/build.py OUT linux-x64=target/x86_64-unknown-linux-musl/dist/ffmpeg-skill darwin-arm64=... [--version V]
    python3 npm/build.py --try target/release/ffmpeg-skill      # pack it for this machine, install it, run it

OUT is then ready for `npm publish`. One package and not one for each system: nothing has to be set up on npm for it,
and a release is there whole or not at all. The price is a download of about 6 MB for each system instead of one.
"""
import argparse
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SYSTEMS = ("linux-x64", "linux-arm64", "darwin-arm64", "darwin-x64", "win32-x64")  # as Node names them
KEYWORDS = ["ffmpeg", "video", "video-editing", "captions", "subtitles", "shorts", "transcription", "audio", "loudness", "agent-skill",
            "agent-skills", "claude-code", "claude-skill", "cursor", "codex", "ai-agents", "mcp", "mcp-server", "skill"]
PACK = ("const z=require('zlib'),f=require('fs'),[,i,o]=process.argv;const b=f.readFileSync(i);"
        "f.writeFileSync(o,z.brotliCompressSync(b,{params:{[z.constants.BROTLI_PARAM_QUALITY]:11,[z.constants.BROTLI_PARAM_LGWIN]:24,"
        "[z.constants.BROTLI_PARAM_SIZE_HINT]:b.length}}))")


def version():
    return re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M)[1]


def package(out: Path, programs: dict, v: str):
    (out / "bin").mkdir(parents=True)
    (out / "programs").mkdir()
    (out / "package.json").write_text(json.dumps({
        "name": "ffmpeg-skill", "version": v, "mcpName": "io.github.kajisho5/ffmpeg-skill",
        "description": "Video editing for your AI agent. Say what should change: one command cuts, frames, captions and levels the video on your "
                       "machine and checks the file it wrote. Agent Skill for Claude Code, Cursor and Codex, and an MCP server.",
        "keywords": KEYWORDS, "license": "MIT", "author": "kajisho5", "homepage": "https://kajisho5.github.io/ffmpeg-skill/",
        "repository": {"type": "git", "url": "git+https://github.com/kajisho5/ffmpeg-skill.git"},
        "bugs": "https://github.com/kajisho5/ffmpeg-skill/issues", "funding": "https://github.com/sponsors/kajisho5",
        "bin": {"ffmpeg-skill": "bin/ffmpeg-skill.js"}, "files": ["bin/", "programs/*.br", "skill/"], "engines": {"node": ">=18"},
    }, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    shutil.copy(ROOT / "npm" / "ffmpeg-skill.js", out / "bin")
    (out / "bin" / "ffmpeg-skill.js").chmod(0o755)
    shutil.copy(ROOT / "LICENSE", out)
    shutil.copytree(ROOT / "skill", out / "skill")
    for kind, program in programs.items():
        subprocess.run([shutil.which("node"), "-e", PACK, str(program), str(out / "programs" / f"{kind}.br")], check=True)
    # npm shows the README without the repository's files beside it
    text = (ROOT / "README.md").read_text(encoding="utf-8")
    raw, page = "https://raw.githubusercontent.com/kajisho5/ffmpeg-skill/main/", "https://github.com/kajisho5/ffmpeg-skill/blob/main/"
    text = re.sub(r'(src=")(?!https?:)', rf"\1{raw}", text)
    text = re.sub(r'(href=")(?!https?:|#)', rf"\1{page}", text)
    text = re.sub(r"(\]\()(?!https?:|#)", rf"\1{page}", text)
    (out / "README.md").write_text(text, encoding="utf-8")


def here():
    system = {"Linux": "linux", "Darwin": "darwin", "Windows": "win32"}[platform.system()]
    return f"{system}-{'arm64' if system != 'win32' and platform.machine().lower() in ('arm64', 'aarch64') else 'x64'}"


def attempt(program: Path):
    """Pack, install from the packed file alone, and start it by its name."""
    npm, npx = shutil.which("npm"), shutil.which("npx")
    with tempfile.TemporaryDirectory() as t:
        t = Path(t)
        package(t / "out", {here(): program}, version())
        file = subprocess.run([npm, "pack", "--silent", "--pack-destination", str(t), str(t / "out")], check=True, capture_output=True, text=True).stdout.strip()
        app, home = t / "app", t / "home"
        app.mkdir()
        home.mkdir()
        (app / "package.json").write_text("{}")
        subprocess.run([npm, "install", "--silent", "--no-audit", "--no-fund", str(t / file)], cwd=app, check=True)
        env = dict(os.environ, HOME=str(home), USERPROFILE=str(home), LOCALAPPDATA=str(home), XDG_DATA_HOME=str(home / "data"), XDG_CACHE_HOME=str(home / "cache"))
        run = lambda *a: subprocess.run([npx, "--no-install", "ffmpeg-skill", *a], cwd=app, capture_output=True, text=True, env=env)  # noqa: E731
        begun = [subprocess.Popen([npx, "--no-install", "ffmpeg-skill", "--version"], cwd=app, stdout=subprocess.PIPE, text=True, env=env) for _ in range(4)]
        ok = [("four first starts at once", all(p.communicate()[0].strip() == f"ffmpeg-skill {version()}" for p in begun))]
        before = time.monotonic()
        subprocess.run([shutil.which("node"), str(app / "node_modules" / "ffmpeg-skill" / "bin" / "ffmpeg-skill.js"), "--version"], env=env, capture_output=True)
        later = time.monotonic() - before
        ok.append(("alone, it sets up", "would put the skill for Claude Code" in run("--claude", "--dry-run").stdout))
        r = run("setup", "--no-ffmpeg")
        ok.append(("setup", (home / ".claude" / "skills" / "ffmpeg-skill" / "SKILL.md").is_file() and "ffmpeg-skill" in r.stdout))
        ok.append(("an exit code comes through", run("edit", "nothing.mp4", "-o", "x.mp4").returncode == 1))
        size = (t / file).stat().st_size / 1e6
    for what, right in ok:
        print(f"{'ok   ' if right else 'WRONG'} {what}")
    print(f"{size:.1f} MB with one system's program; the starter takes {later * 1000:.0f} ms")
    return not all(right for _, right in ok)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("out", nargs="?", type=Path)
    ap.add_argument("programs", nargs="*", help="SYSTEM=PROGRAM")
    ap.add_argument("--version", default=version())
    ap.add_argument("--try", dest="attempt", type=Path, metavar="PROGRAM")
    a = ap.parse_args()
    if a.attempt:
        return attempt(a.attempt.resolve())
    programs = dict(p.split("=", 1) for p in a.programs)
    if not a.out or not programs or not set(programs) <= set(SYSTEMS):
        ap.error(f"OUT and one or more of {', '.join(SYSTEMS)}")
    if a.out.exists():
        ap.error(f"{a.out} is there already")
    package(a.out, {k: Path(p) for k, p in programs.items()}, a.version)
    print(a.out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
