#!/usr/bin/env python3
"""Write the website: site/page.html and page.js, in two languages, with the numbers that were measured.

    python3 site/build.py [OUT]        # index.html and ja/index.html into OUT (default: site/_site), and what they show

In page.html `[[English||Japanese]]` is a text in both languages and `{{name}}` is filled in here. Numbers come from
benchmarks/results (the newest file with three ways in it), so the page cannot say what was not measured.
clip.json is what `make short` found in the clip on the first screen, media/editor.html the page it wrote with --page.
The block about Velisa is the one the website has had, word for word; its logo stays where it is, in site/brand of the
main repository.
"""
import html
import json
import re
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
HOME = "https://kajisho5.github.io/ffmpeg-skill/"

# what is shown, what somebody says (in English, in Japanese), and what the agent adds to the call
WISHES = [
    ("upright", "make it upright", "縦長にして", "--frame 9:16", {}),
    ("captions", "put captions on it", "字幕をつけて", "--captions auto", {}),
    ("cut", "take out seconds 2 to 4", "2秒から4秒を抜いて", "--cut 2-4", {"not": "join"}),
    ("title", 'call it "Sunday"', "題を「Sunday」にして", '--title "Sunday"', {}),
    ("logo", "add our logo", "ロゴを入れて", "--logo logo.png", {}),
    ("pauses", "take the pauses out", "間を詰めて", "--no-pauses", {}),
    ("blur", "fill the sides with a blur", "余白をぼかしで埋めて", "--fit blur", {"needs": "upright"}),
    ("fast", "make it twice as fast", "2倍の速さにして", "--speed 2", {}),
    ("grey", "make it black and white", "白黒にして", "--grayscale", {}),
    ("loud", "set it as loud as the apps want", "音量をアプリの基準に合わせて", "--lufs -14", {}),
    ("join", "add b.mp4 after it", "後ろに b.mp4 をつないで", "", {"in": " b.mp4"}),
    ("turn", "turn it by 90 degrees", "90度回して", "--rotate 90", {}),
    ("fade", "fade in and out", "始めと終わりをフェードにして", "--fade 1", {}),
    ("music", "put this song under it", "この曲を下に流して", "--music song.mp3", {}),
    ("small", "keep it under 10 MB", "10 MB以下にして", "--max-mb 10", {}),
    ("last", "keep only the last 5 seconds", "最後の5秒だけにして", "--last 5", {"not": "join"}),
]
CHOSEN = ("upright", "captions", "logo")

SAY = {
    "en": {"copied": "Copied", "select": "Press copy", "pause": "Pause", "play": "Play", "mute": "Sound off", "loud": "Sound on",
           "out": "N s taken out", "quiet": "nobody speaks", "comma": ", ", "and": " and ", "ask": "Take talk.mp4, N.",
           "nothing": "Take talk.mp4, and …", "editor": "The editor"},
    "ja": {"copied": "コピー済み", "select": "選択中", "pause": "止める", "play": "再生", "mute": "音を消す", "loud": "音を出す",
           "out": "N秒を取った", "quiet": "だれも話していない", "comma": "、", "and": "、", "ask": "talk.mp4 を、N。",
           "nothing": "talk.mp4 を、……", "editor": "編集画面"},
}


def bars(heights, kept=lambda i: True, width=10):
    """A sound, drawn: one bar for each height out of 100."""
    n = len(heights)
    dull = lambda i: "" if kept(i) else ' class="dull"'  # noqa: E731
    out = "".join(f'<rect x="{i * 16 + (16 - width) / 2:g}" y="{50 - h / 2:g}" width="{width}" height="{h:g}" rx="4"{dull(i)}/>' for i, h in enumerate(heights))
    return f'<svg viewBox="0 0 {n * 16} 100" aria-hidden="true">{out}</svg>'


def drawn(name, wave):
    """The wishes that are heard and not seen, and one that is a size."""
    talk = [max(5, 1.5 * max(wave[i:i + 6])) for i in range(150, 246, 8)]
    if name == "pauses":
        parts = [40, 66, 34, 5, 5, 5, 5, 58, 78, 46, 5, 5, 5, 62, 36]
        return bars(parts, lambda i: parts[i] > 5)
    if name == "loud":
        return bars([min(94, h) for h in talk])
    if name == "music":
        return bars([24, 40, 30, 52, 34, 62, 44, 70, 40, 56, 30, 46, 26], lambda i: i % 2 == 1)
    if name == "small":
        return "<strong>10 <small>MB</small></strong>"
    if name == "last":
        return bars([44, 60, 38, 52, 66, 40, 58, 34, 62, 48, 56, 40], lambda i: i >= 8)
    return ""


def tiles(lang, root, wave):
    out = []
    for name, en, ja, option, more in WISHES:
        said = en if lang == "en" else ja
        clip = HERE / "media" / f"{name}.mp4"
        see = (f'<video muted loop playsinline preload="none" poster="{root}media/{name}.jpg" src="{root}media/{name}.mp4" tabindex="-1"></video>'
               if clip.exists() else drawn(name, wave))
        data = "".join(f' data-{k}="{html.escape(v)}"' for k, v in {"is": name, "say": said, "add": option, **more}.items() if v)
        out.append(f'<button class="tile" type="button" aria-pressed="{str(name in CHOSEN).lower()}"{data}><span class="see">{see}</span>'
                   f'<span class="words">{html.escape(said[0].upper() + said[1:])}<code>{html.escape(option or "talk.mp4 b.mp4")}</code></span></button>')
    return "\n".join(out)


def minutes(s, lang):
    m, s = divmod(round(s), 60)
    return f"{m}:{s:02d}"


def measured():
    """The newest measurement that compares the three ways."""
    for f in sorted((ROOT / "benchmarks" / "results").glob("*.json"), reverse=True):
        d = json.loads(f.read_text(encoding="utf-8"))
        if len(d.get("average", {})) == 3:
            return d
    raise SystemExit("benchmarks/results has no comparison of three ways")


def numbers(lang):
    d = measured()
    ways = list(d["average"].items())
    names = {"en": ["FFmpeg<br>alone", "ffmpeg-skill<br>4.40", "ffmpeg-skill<br>5.0"], "ja": ["FFmpeg<br>だけ", "ffmpeg-skill<br>4.40", "ffmpeg-skill<br>5.0"]}[lang]
    asked = 24 * len(next(iter(d["runs"].values())))
    rows = [
        (("What the agent writes", "tokens for 24 requests") if lang == "en" else ("AIが書く量", "24件分のトークン"), [a["tokens_written"] for _, a in ways], lambda v: f"{v:,}"),
        (("How long it takes", "minutes for 24 requests") if lang == "en" else ("かかる時間", "24件分、分:秒"), [a["seconds"] for _, a in ways], lambda v: minutes(v, lang)),
        (("What comes out wrong", f"files, of {asked}") if lang == "en" else ("できなかった数", f"{asked}件のうち"), [asked - a["right_of_72"] for _, a in ways], str),
    ]
    out = []
    for (title, unit), values, text in rows:
        top = max(values)
        mine = ["", "", ' class="mine"']
        cols = "".join(f'<div{mine[i]}><b>{text(v)}</b><i style="--h:{v / top:.4f};--k:{i}"></i><span>{names[i]}</span></div>' for i, v in enumerate(values))
        out.append(f'<div class="pile"><h3>{title}<small>{unit}</small></h3><div class="cols">{cols}</div></div>')
    head = ["", "right", "tokens written", "time", "commands"] if lang == "en" else ["", "正解", "書いたトークン", "時間", "コマンド"]
    body = "".join("<tr><th scope=\"row\">" + names[i].replace("<br>", " ") + f'</th><td>{a["right_of_72"]} / {asked}</td><td>{a["tokens_written"]:,}</td><td>{minutes(a["seconds"], lang)}</td>'
                   f'<td>{a["shell_calls"]:.0f}</td></tr>' for i, (_, a) in enumerate(ways))
    table = "<table><thead><tr>" + "".join(f'<th scope="col">{h}</th>' for h in head) + f"</tr></thead><tbody>{body}</tbody></table>"
    y, m, day = d["date"].split("-")
    return "\n".join(out), table, d["date"] if lang == "en" else f"{y}年{int(m)}月{int(day)}日"


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "_site"
    out.mkdir(parents=True, exist_ok=True)
    page, script = (HERE / "page.html").read_text(encoding="utf-8"), (HERE / "page.js").read_text(encoding="utf-8").strip()
    clip = json.loads((HERE / "clip.json").read_text(encoding="utf-8"))
    for lang in ("en", "ja"):
        root, piles = "" if lang == "en" else "../", numbers(lang)
        editor = HERE / "media" / "editor.html"
        data = {**clip, "say": SAY[lang], "editor": f"{root}media/editor.html", **({"ja": "ja/"} if lang == "en" else {})}
        fill = {"home": HOME, "root": root, "other": "ja/" if lang == "en" else "../", "tiles": tiles(lang, root, clip["wave"]), "piles": piles[0], "table": piles[1],
                "date": piles[2], "editor_mb": f"{editor.stat().st_size / 1e6:.1f}" if editor.exists() else "?", "script": script,
                "data": json.dumps(data, ensure_ascii=False, separators=(",", ":")).replace("</", "<\\/")}
        text = re.sub(r"\[\[(.*?)\|\|(.*?)\]\]", lambda m: m[1 if lang == "en" else 2], page, flags=re.S)
        text = re.sub(r"\{\{(\w+)\}\}", lambda m: fill[m[1]], text)
        to = out / ("index.html" if lang == "en" else "ja/index.html")
        to.parent.mkdir(exist_ok=True)
        to.write_text(text, encoding="utf-8")
    if out != HERE:
        for d in ("fonts", "media", "brand"):
            shutil.copytree(HERE / d, out / d, dirs_exist_ok=True)
        shutil.copy(ROOT / "brand" / "social-preview.png", out / "brand" / "social-preview.png")


if __name__ == "__main__":
    main()
