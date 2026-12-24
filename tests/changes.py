"""What 5.0 does another way than 4.x, as code: how a call written for 4.x is written now, and how an
answer of 4.x is given now. compare.py reads the reference through this, so whatever else differs is a
defect. docs/changes-5.0.md says the same to a reader, and tests/changed.py runs the new forms by
themselves, where there is nothing in 4.x to compare them with."""
import re

# the places whose own length 4.x cut a longer video at
CUT_AT = ("reels", "x", "tiktok", "shorts", "linkedin")


def _value(argv, *names):
    """Where an option's value is: (index, value, the option as `--name=` or None), or None."""
    for i, a in enumerate(argv):
        for n in names:
            if a == n and i + 1 < len(argv):
                return i + 1, argv[i + 1], None
            if a.startswith(n + "="):
                return i, a[len(n) + 1:], n + "="
    return None


def call(tool, argv):
    """(the case for 4.x, the case for 5.0), or None where 5.0 answers it in a way of its own."""
    old, new = list(argv), list(argv)
    if tool == "redact" and (at := _value(new, "--rect")):
        i, value, joined = at
        numbers = re.fullmatch(r"(\d+)[:,x](\d+)[:,x](\d+)[:,x](\d+)", value)
        if not numbers or {"--x", "--y", "--width", "--height"} & set(new) or max(map(len, numbers.groups())) > 9:
            return None
        words = [w for pair in zip(("--x", "--y", "--width", "--height"), numbers.groups()) for w in pair]
        new[i if joined else i - 1:i + 1] = words
    if tool == "audio" and (at := _value(new, "--denoise-strength")):
        i, value, joined = at
        if joined or not 20 <= float(value) <= 60:
            return None
        new[i - 1:i + 1] = ["--denoise-floor", "-" + value]
    if tool == "export" and (at := _value(old, "--preset")) and at[1] in CUT_AT and "--allow-long" not in old:
        old.append("--allow-long")
    if tool == "check" and not any(a.startswith("--platform") for a in argv):
        # no place means none now; 4.x took YouTube's rules and softened them
        old, new = old + ["--platform", "youtube"], new + ["--platform", "youtube"]
    if tool == "join" and (at := _value(new, "--allow-silent")):
        i, value, joined = at
        if joined or not re.fullmatch(r"[1-9]\d*(,[1-9]\d*)*", value):
            return None
        new[i] = ",".join(str(int(n) - 1) for n in value.split(","))  # counted from 0, as in the result
    return old, new


# ---- a document of 4.x as 5.0 gives it ----------------------------------------------------------

_CUT_TWICE = ("duration_error_ms", "requested_duration", "output_duration", "keyframe_snapped", "least_exact_precision")


def _probe(d):
    """A file's description: lists for its tracks, every count in one place."""
    subs = d.pop("subtitle_stream_details", [])
    d["stream_counts"] = dict(d.get("stream_counts") or {}, subtitle=len(subs), data=d.pop("data_streams", 0) or 0)
    d["subtitle_streams"] = subs
    d.setdefault("audio_streams", [])


def _levels(d):
    """loudnorm's own words as numbers."""
    silent, short = bool(d.pop("silent", False)), bool(d.pop("too_short", False))

    def number(key):
        v = d.pop(key, None)
        try:
            v = float(v)
        except (TypeError, ValueError):
            return None
        return None if silent or v in (float("inf"), float("-inf")) or (short and key != "input_tp") else v
    out = {"lufs": number("input_i"), "tp": number("input_tp"), "lra": number("input_lra"), "silent": silent}
    if short:
        out["too_short"] = True
    for k in ("input_thresh", "target_offset"):
        d.pop(k, None)
    d.update(out)


def _step(d):
    reason = d.get("reason") if isinstance(d.get("reason"), str) else ""
    if reason.startswith("not_measured") or reason == "source_alpha_unmeasured":
        d.pop("reason")
        d.pop("attribution", None)
        d.setdefault("measured", None)
        d["ok"] = None
        d["unmeasured"] = "<why>"
    if d.get("step") == "loudness":
        for k in ("lufs", "tp", "target_lufs", "target_tp"):
            d.pop(k, None)
        measured = d.get("measured")
        if isinstance(measured, dict):
            d["measured"] = {k: None if v == "-inf" else v for k, v in measured.items()}


_CARRIED = ("subtitles", "chapters", "cover_art", "audio_channels", "attachments", "video_streams", "creation_time",
            "audio_language", "timecode")


def _rows(d, new):
    """check's rows: what nothing is asked of is shown and not counted."""
    rows = []
    no_place = d.get("platform") in (None, "custom")
    for r in d["checks"]:
        name, status = r["check"], r["status"]
        if no_place and name == "audio" and ", silent" not in str(r["value"]):
            continue  # nothing asks for sound there
        if status == "INFO" or (not new and (r["expected"] == "any" or (name == "subtitles" and r["value"] == "none")
                                             or (name == "chapters") or (name == "colour" and d.get("platform") in ("podcast", "custom")))):
            continue
        r = {k: v for k, v in r.items() if k not in ("kind", "id", "measured", "limit", "unit")}
        if status == "PASS":
            r["fix"] = r["reason"] = ""
        if isinstance(r["value"], str):
            r["value"] = re.sub(r"^-inf (LUFS|dBTP)$", "silent", r["value"])
            r["value"] = re.sub(r", silent \(.*\)$", ", silent", r["value"])
            if name == "colour":
                r["value"] = re.sub(r"^None/None\b", "untagged", r["value"]).replace("None", "untagged")
        rows.append(r)
    d["checks"] = rows
    d["warnings"] = sum(r["status"] == "WARN" for r in rows)
    if no_place:
        d["platform"] = None
        # the loudness is measured and shown there too, and what may be named is said
        d["commands"] = [c for c in d.get("commands", []) if "-f null -" not in c]
        d["notes"] = [n for n in d.get("notes", []) if not n.startswith("no place and no limit")]
        if not d["notes"]:
            del d["notes"]


def _offsets(tool, d):
    """sync and multicam: one shape."""
    if tool == "sync" and "sources" in d:
        for k in ("second", "offset_seconds", "confidence", "meaning", "drift", "drift_skipped_reason"):
            d.pop(k, None)
        d["sources"] = [{"path": s["path"], "offset_seconds": s["offset_s"], "confidence": s["confidence"],
                         **({"ppm": s["drift_ppm"], "why": s["drift_skipped_reason"]} if "drift_ppm" in s else {})}
                        for s in d["sources"]]
    if tool == "multicam" and "offsets_seconds" in d:
        offsets, sure = d.pop("offsets_seconds"), d.pop("confidence")
        ppm, why = d.pop("drift_ppm", None), d.pop("drift_skipped_reason", None)
        d["reference"] = d["inputs"][0]
        d["sources"] = [{"path": p, "offset_seconds": offsets[i], "confidence": max(0.0, min(1.0, sure[i])),
                         **({"ppm": ppm[i], "why": why[i]} if ppm is not None else {})}
                        for i, p in enumerate(d["inputs"]) if i]


def _aligned(d):
    """5.0's sources in the form _offsets() gives those of 4.x."""
    for s in d["sources"]:
        s.pop("meaning", None)
        if "drift" in s:
            drift = s.pop("drift")
            s["ppm"], s["why"] = drift and drift["ppm"], s.pop("unmeasured", {}).get("drift")


def _sayings(tool, text):
    """A sentence of 4.x."""
    if tool == "join":
        text = re.sub(r" at #\d+(?:, #\d+)*", lambda m: f", {m[0].count('#')} times", text)
        text = re.sub(r"(?<![\w.])#\d+ (?=\S)", "", text)
    if tool == "redact":
        text = text.replace("give the rectangle as --rect X:Y:W:H (four whole numbers) or as --x --y --width --height",
                            "give the rectangle: --x --y --width --height, in pixels of the picture as it is shown")
    if tool == "audio":
        text = text.replace("--denoise-strength", "--denoise-floor")
    if tool == "export":
        text = text.replace("non_av_streams lists them", "source_carry lists them")
        text = text.replace("could not be measured after --normalize", "could not be measured after it was levelled")
        text = text.replace("--normalize: loudness failed:", "the sound could not be levelled:")
        text = text.replace("[dry-run] --normalize: ", "[dry-run] ").replace(" (integrated loudness -inf, ", " (")
        text = text.replace("--normalize: the levelled file", "the levelled file")
    text = text.replace("audio is silent (integrated loudness -inf)", "audio is silent")
    return text


def _both(tool, d, new):
    """What both sides are brought to: a dictionary, its children done."""
    if "check" not in d and isinstance(d.get("checks"), list) and "failed" in d:
        _rows(d, new)
    if "display_aspect" in d:
        for k in ("display_width", "display_height", "hdr_signal"):
            d.pop(k, None)
        if (d.get("rotation") or 0) % 180:
            d["display_aspect"] = "<as shown>"  # 4.x said the stored picture's
    if "step" in d and "unmeasured" in d:
        d["unmeasured"] = "<why>"
    carry = d.get("source_carry")
    if isinstance(carry, dict):
        gone = [x["item"] if isinstance(x, dict) else x for x in carry["dropped"]]
        carry = {k: [i for i in v if i in _CARRIED] for k, v in (("kept", carry["kept"]), ("dropped", gone))}
        d["source_carry"] = carry
        if not carry["kept"] and not carry["dropped"]:
            del d["source_carry"]
    if isinstance(d.get("error"), dict):
        e = d["error"]
        part = {"encoder_missing": "encoder", "filter_missing": "filter"}.get(e.get("reason"))
        if part:
            told = e.get("details") or {}
            names = told.get("names") or told.get("encoders") or ([told["name"]] if told.get("name") else [])
            e.update(kind="missing_tool", code="DEPENDENCY_MISSING", details={"component": part, "names": names})


def document(tool, value, new=False):
    """A document (or a part of one) of 4.x in 5.0's form; with `new`, one of 5.0 without what 4.x had no
    word for."""
    if isinstance(value, list):
        return [document(tool, v, new) for v in value]
    if isinstance(value, str):
        if new:
            return re.sub(r"('[^']*') is not a time; .* are$", r"invalid float value: \1", value, flags=re.M)
        return _sayings(tool, value)
    if not isinstance(value, dict):
        return value
    d = {k: document(tool, v, new) for k, v in value.items()}
    if not new:
        if "subtitle_streams" in d and "video" in d and "tags" in d:
            _probe(d)
        if "input_i" in d:
            _levels(d)
        if "step" in d:
            _step(d)
        if "least_exact_precision" in d:
            for k in _CUT_TWICE:
                d.pop(k)
        d.pop("dropped_non_av_streams", None)
        d.pop("non_av_streams", None)
        if isinstance(d.get("commands"), int) and "status" in d:
            d["command_count"] = d.pop("commands")
        if "status" in d:
            _offsets(tool, d)
        if tool == "report" and "report" in d:
            d["output"] = d.pop("report")
        if "planned_waveforms" in d:
            d["waveforms"] = d.pop("planned_waveforms")
        if tool == "loudness" and "loudnorm_mode" in d and d.get("dry_run"):
            d["result"] = {"lufs": None, "tp": None, "lra": None, "loudnorm_mode": d.pop("loudnorm_mode")}
        if tool == "scenes" and "scenes" in d and not d.get("_heard", True):
            pass
        if "target_lufs" in d and "normalized" in d:  # export's loudness
            if d.pop("reason", None) == "not_measured":
                d.pop("measured", None)
                d["unmeasured"] = {"lufs": "too_short" if d.pop("too_short", False) else "unreadable"}
            for k in ("lufs", "tp"):
                d[k] = None if d.get(k) == "-inf" else d.get(k)
        if tool == "batch" and "file" in d and "output" in d and (d.get("ok") is not True or d.get("written") is False):
            d["output"] = None
    elif tool in ("sync", "multicam") and "sources" in d and "reference" in d:
        _aligned(d)
    if new and tool == "export" and "status" in d:
        _within_length(d)
    _both(tool, d, new)
    return d


def _within_length(d):
    """What export says of a place's length, where 4.x cut the video to it."""
    warnings = (d.get("diagnostics") or {}).get("warnings", [])
    over = [w["message"] for w in warnings if w.get("code") == "length_over_limit"]
    if over:
        rest = [w for w in warnings if w.get("code") != "length_over_limit"]
        d["diagnostics"]["warnings"] = rest
        if not rest:
            del d["diagnostics"]["warnings"]
        if not d["diagnostics"]:
            del d["diagnostics"]
        d["notes"] = [n for n in d.get("notes", []) if n not in over]
        if not d["notes"]:
            del d["notes"]
    if isinstance(d.get("verification"), list):
        d["verification"] = [s for s in d["verification"]
                             if not (s.get("step") == "duration" and "max" in (s.get("expected") or {}))]


def _table(text):
    """check's table for a reader: the rows held against something."""
    out = []
    for line in text.splitlines():
        if re.match(r"  (PASS|WARN|FAIL) ", line):
            if "(expected any)" in line or re.match(r"  WARN (subtitles +none|chapters) ", line):
                continue
            line = line.replace("  [judgement]", "")
        elif line.startswith("       ") or line.startswith("  note: no place and no limit"):
            continue
        out.append(re.sub(r"  +", "  ", re.sub(r"^  \d+ checks, (\d+) failed, \d+ warnings", r"  \1 failed", line)))
    return "\n".join(out)


def outcome(tool, o, new=False):
    """Everything one side's run left behind, brought to what the other's can be held against."""
    o = dict(o)
    for key in ("doc", "said", "stdout"):
        if key in o:
            o[key] = document(tool, o[key], new)
    failed = re.compile(r"^((?:error: )?\d+) of \d+ (\w+ )?checks failed")
    if tool == "check":
        if isinstance(o.get("doc"), dict) and isinstance(o["doc"].get("error"), dict):
            o["doc"]["error"]["message"] = failed.sub(r"\1 \2checks failed", o["doc"]["error"]["message"])
        o["said"] = [failed.sub(r"\1 \2checks failed", s) for s in o.get("said", [])]
        if isinstance(o.get("stdout"), str):
            o["stdout"] = _table(o["stdout"])
    if tool in ("redact", "audio", "join", "export"):  # a plan holds the call as it was given
        o["sidecars"] = {k: re.sub(r'"argv": \[[^\]]*\]', '"argv": []', v) for k, v in o.get("sidecars", {}).items()}
    if "order" in o:
        o["order"] = ["command_count" if k == "commands" else k for k in o["order"]]
    if new and tool == "export":
        o["said"] = [s for s in o.get("said", []) if "takes (this tool's table" not in s]
    return o
