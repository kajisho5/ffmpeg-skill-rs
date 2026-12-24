"""How 5.0 says what 4.x said: a tool is `ffmpeg-skill cut`, not a file `cut.py`, and a help text
does not tell which version brought what. compare.py reads the reference's words through this, and
gen_helps.py its help texts."""
import re

TOOLS = ("audio background batch broll caption check color crop cropdetect cut deinterlace denoise export fit freeze "
         "graphics grid insert join look loop loudness metadata multicam overlay pad probe proxy redact render report "
         "reverse scenes sequence silence speedramp sphere stabilize straighten sync verify waveform").split()
_TOOL = "(?:" + "|".join(sorted(TOOLS, key=len, reverse=True)) + ")"
_RULES = [(re.compile(a), b) for a, b in (
    (r"(?:python3 )?scripts/_contract\.py doctor", "ffmpeg-skill doctor"),
    # the corrected line a usage error offers (`try:`) starts with the program, not a path to a script
    (rf"\bpython3 \S*scripts/({_TOOL})\.py\b", r"ffmpeg-skill \1"),
    (rf"^({_TOOL})\.py$", r"\1"),
    (r'\["script\.py", args', '["tool", args'),
    (r"names a script that isn't one of this skill's own tools: (.*) \(must be a bare filename like 'silence\.py', found in scripts/\)",
     r"names no tool of ffmpeg-skill: \1 (a tool's name, like 'silence')"),
    (rf"(step \d+ \({_TOOL})\.py\)", r"\1)"),
    # 5.0 draws emoji in colour without a folder of pictures
    (r"\bcaption\.py/graphics\.py composite colour PNGs with --emoji-assets", "ffmpeg-skill edit --text, caption and graphics draw them in colour"),
    (r"\ba scenes\.py( --beats --json)? document\b", r"a document of ffmpeg-skill scenes\1"),
    # two tools at once
    (rf"\b({_TOOL})\.py/({_TOOL})\.py\b", r"ffmpeg-skill \1 or \2"),
    (rf"→ ({_TOOL})\.py\b", r"→ \1"),
    # the name alone reads better before these
    (rf"(?<![\w/.-])({_TOOL})\.py(?='s\b|:|(?: projects?| preset| call\(s\)| failed| did not finish| exited| started)\b)", r"\1"),
    (rf"(?<![\w/.-])({_TOOL})\.py\b", r"ffmpeg-skill \1"),
)]

# what a help text of 4.x tells about older versions and issue numbers
_HISTORY = (
    (". MCP/JSON callers may still send the 1.12 boolean true, which is the bare flag and so means medium", ""),
    (" (#808)", ""), (" (#805)", ""), (" (#692)", ""),
    (" Default 1, which is 1.16's behaviour exactly.", " Default 1."),
    (" (the default since 3.0.0)", " (the default)"),
    ("; the default since 3.0.0", "; the default"),
    ("(default sampled since 3.0.0:", "(default sampled:"),
    (" (the default since 4.0.0)", " (the default)"),
    (", every 2.x release's default", ""),
    (", as every 2.x release did", ""),
    (" (3.x's default)", ""),
    (" (the phone-editor vertical, 1.14)", " (the phone-editor vertical)"),
    ("'phrase' (default, 1.16)", "'phrase' (default)"),
    ("'measured' is 1.15's width-only wrap", "'measured' breaks by width alone"),
)


def now(text: str) -> str:
    """A sentence of 4.x in 5.0's words."""
    if ".py" in text:
        for a, b in _RULES:
            text = a.sub(b, text)
    return text


def help_now(text: str) -> str:
    """A help text of 4.x in 5.0's words, without its history."""
    for a, b in _HISTORY:
        text = text.replace(a, b)
    return now(text)
