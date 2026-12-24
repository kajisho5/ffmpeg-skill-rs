# What 5.0 changes for a caller (working list)

Settled from the review of 4.40.43: every item was found by one reader and checked by a second. This
becomes the page that lists each old call beside the new one. "Notice in 4.x" means 4.x can accept
the new form, or say what is coming, before 5.0 refuses the old one.

## Rules behind the list

- A name that worked and was not misleading keeps working. A guess that runs beats a guess that is
  corrected.
- A value that would silently mean something else is refused with the new call written out, never
  reinterpreted.
- A result says one fact once, as a number where it is a number, and `null` where it was not
  measured.

## Options

| Tool | 4.x | 5.0 | Notice in 4.x |
|---|---|---|---|
| `redact` | `--rect X:Y:W:H`, the other order than `fit` and `crop` | `--rect` is refused, and the refusal writes the call with `--x --y --width --height` filled in | the box is printed with its names |
| `audio` | `--denoise-strength N`: a higher number removes less | `--denoise-floor DB`, the level under which sound is noise | the new name accepted |
| `check` | no platform means YouTube, and a stated `--lufs`, `--tp`, `--aspect` or `--max-duration` only warns | no platform means none; what the caller states fails when missed; loudness, peak, size, rate and codec are still measured and shown | |
| `check` | a missing subtitle track or podcast chapters count as a warning | shown, not counted; a track without a language tag still warns | |
| `export` | `--preset reels` (x, tiktok, shorts, linkedin) cuts a longer video at the platform's length | writes the whole video and says how much is over; `--duration` cuts | `--allow-long` keeps working |
| `batch` | `--timeout` with `--jobs` limits the whole batch | `--timeout` is one FFmpeg run everywhere; `--total-timeout` is the whole batch | the unasked 30-minute limit goes |
| `silence` | `--filler` removes `é` (pt), `este` and `esto` (es), which are ordinary words | not by default; `--filler-extra` adds them | |
| `join` | `--allow-silent 1` counts from 1 while results count from 0 | takes the path, or the number results use; a number whose clip is not silent is refused | that refusal |
| every tool | some time options take only seconds | every time option takes `90`, `1:30` and `0:01:30.5` | yes, additive |
| `cut` | `--keep-hevc`, `--edit-list` do nothing | refused as unknown | listed as deprecated |
| `export` | `--normalize` does nothing (it is the default) | refused as unknown; `--no-normalize` stays | listed as deprecated |
| `freeze` | `--mode extend` is what leaving `--at` out does | `--mode` goes | listed as deprecated |
| `caption`, `graphics` | `--wrap measured` keeps the line breaks of 1.15 | `--wrap` goes | listed as deprecated |
| 11 tools without a video encode | `--fast` changes nothing and marks the result a preview | not an option there | `preview` only when a preset was replaced |

Kept as they are: `crop`, every second spelling (`--size`, `--language`, `--seconds`, ...),
`pad --start/--end` (with `--before/--after` added), `caption --size` and the sizes in brand files
and projects (relative to the frame, so one file serves every size), the words `--filler` removes in
Japanese, `cut --no-keep-hevc`, `overlay --emoji`.

An emoji in the text of `caption` and `graphics` is drawn in colour from the emoji face the machine has (Apple Color
Emoji, Segoe UI Emoji, Noto Color Emoji); 4.x needed a folder of pictures (`--emoji-assets`, which still works and goes
first) and left the emoji out without one. It stands in its own gap: libass is asked where the gap came to be, where 4.x
reckoned it from average letter widths and laid the picture beside the gap or over a letter in Japanese, Arabic and any
bold or narrow face. It is as large as the letters beside it in every face, a box behind the line goes on behind it, and
it slides up with its line.

Every tool now reads a value below zero whatever its unit is (`--gain -3dB`, `--sound-delay -500ms`); 4.x took
a bare number only. `multicam --switch 4` changes the camera every four seconds (`--auto 4` still does).

## One call in place of several

The single tools stay. What 4.x needed several of them for, one after the other, is one call of `edit`, one encode and
one check of the result:

| 4.x | 5.0 |
|---|---|
| `silence`, `fit`, `caption` with a hand-shifted SRT, `loudness` | `edit talk.mp4 -o out.mp4 --for reels --no-pauses --captions talk.srt` |
| `cut --segments`, then `caption --shift` for each cut | `edit in.mp4 -o out.mp4 --cut 5-8,15-19 --captions in.srt --captions-to out.srt` |
| `join --transition`, `audio --music`, `fit` | `edit a.mp4 b.mp4 -o out.mp4 --size 1920x1080 --crossfade 1 --music m.wav --fade-out 1` |
| `audio --clean`, `loudness`, `metadata --chapters FILE --title` | `edit in.wav -o out.mp3 --trim --clean --lufs -16 --title T --chapters "0:00 Intro, 0:20 Talk"` |
| `overlay --logo`, `overlay --text`, `loudness`, `export --max-mb` | `edit in.mp4 -o out.mp4 --logo l.png --text "ANNA@1-4" --lufs -14 --max-mb 3` |

Captions, chapters and tags move with whatever is cut out or played faster. A sound of one channel stays one, as loud as
it was.

## Subtitles that are in the picture already

4.x did not notice them: a clip brought to 9:16 with new captions said everything twice, and every check passed
([#902](https://github.com/kajisho5/ffmpeg-skill/issues/902)). 5.0 finds lines that come back in the same rows with
other words, while it looks for faces.

| What is asked | What happens to the old ones |
|---|---|
| `make short`, or `edit` with another `--frame` and `--captions` | the frame ends above (or begins below) them, and the answer says so |
| the same, where that would take more than 30% of the picture's height | `make short` writes no new captions over them and says so; `edit` writes what it was told to and warns |
| `edit --captions` in the same frame | they stay, with a warning; `--old-captions cut` zooms in until they are outside |
| another `--frame` without new captions | they stay, with a warning that the sides may cut them off |

`--old-captions cut` and `--old-captions keep` decide it by hand. A name tag, a logo that never changes, a ticker and a
slide full of words are not subtitles.

## Projects, plans and brand files

| 4.x | 5.0 |
|---|---|
| `template`, `export.preset` and `check.platform` each name the destination | one `platform`; `export` and `check` may still differ from it when they say so |
| the picture's size in `frame` or in `fit` | `frame` holds aspect, fit, width, height and fps; `fit` holds duration, method and smooth |
| a value nothing reads is accepted (`export` without a preset, two caption sources, two layers in one) | refused, naming the value |
| `loudness` beside an `export` that already sets it | in templates only where there is no export |
| a saved plan runs under whatever version reads it | carries its version; a 4.x plan is refused with "make a new plan" |
| a batch cache entry made by another version is served | made again when the version that decides the result differs |
| a recipe's relative paths are read from three folders | from the recipe's folder; `output_dir` from the media folder, as documented |
| `caption` and `styles.caption` in a brand file, `color` and `colour` | `caption`, `color`; the shipped example's old keys are read with a note |

## Results

| 4.x | 5.0 |
|---|---|
| "not measured" in seven spellings, one of them a false `0.0` | `null`, with the reason in `unmeasured: {key: code}`; only the keys the call's mode would have |
| `"-inf"` for a silent track | `null` beside `silent: true` |
| `loudness`: strings named `input_i`, `input_tp`, for the output too | `{lufs, tp, lra}` as numbers, in `measured` (source) and `result` (written file) |
| what the output lost: up to seven places | `source_carry: {kept, dropped: [{item, reason}]}` |
| `cut`: five values under two names each | `precision`, `start_snapped`, `expected_duration`, `duration_delta_seconds` |
| `probe`: `audio_streams` a list, `subtitle_streams` a number, `hdr` and `hdr_signal` | lists for both, every count in `stream_counts`, `hdr` |
| `probe a b`: an array | `{status, files: [...]}` |
| `sync` and `multicam`: three shapes for an offset | `{reference, sources: [{path, offset_seconds, confidence, drift}]}` |
| a portrait phone clip described as landscape | the size and aspect a player shows, beside the stored ones |
| `commands` a list, or a number with `--json-brief` | always a list; `command_count` in the brief form |
| a missing encoder and a missing filter under two kinds | one kind, `{component, names}` |
| `check`'s rows in prose | `id`, `measured`, `limit`, `unit` beside the sentence |
| `batch` names an output it did not write | `null` |
| `report` does not say which file it wrote | `output` |
| `doctor` fails when any one of 41 tools cannot run | fails when a stable tool cannot; the others are listed |

Kept: `error.code`, `verified: false` in a dry run, `[start, end]` pairs, `mode: hybrid`, the three
encoder keys.

## Ships in 4.x first

Everything in the last column of the first table, and: reasons for the commonest refusals
(`input_missing`, `no_video_stream`, `no_audio_stream`, `asr_engine_missing`), `status` in `probe`,
`side_files` in `caption`, `look`'s document over MCP, `--lang` on `overlay`, `platform` in a
project, the version in a saved plan, and a list of ranges read from a file by `cut --segments`.

## Setting it up

| 4.x | 5.0 |
|---|---|
| Python 3.10 or newer, and FFmpeg | FFmpeg |
| `npx ffmpeg-skill` copies the scripts into each agent's folder of skills | `npx ffmpeg-skill setup` puts one program in a place of its own and onto PATH, and a single page of text into each agent's folder. `npx ffmpeg-skill` alone, and the options of 4.x's installer (`--cursor`, `--codex`, `--all`, `--project`, `--dir`, `--uninstall`), still work |
| on a Mac: `brew install ffmpeg-full`, and an `export PATH` line in the shell profile | `brew install ffmpeg`: `edit`, `make` and `review` draw their letters themselves. `caption`, `graphics` and `overlay --text` still need the fuller build |
| `--uninstall` removes the skill | it removes the program and the speech model too, unless an agent is named |
| `doctor` lists what FFmpeg can do | says in a few lines: ready or not, what is missing and what to run, and which agents have the skill, of this version or another |

A folder of that name that holds something else is left alone, and `setup` says so.

## While a file is written

- An output on a drive that knows no links (exFAT, FAT, some network shares) is written like any other.
- What a killed run left beside an output is taken over by the next run, as in 4.x; it stands in the result's
  `diagnostics.fallbacks`, and there is no log file for it any more.
- A git or vendor build of FFmpeg, or one newer than the tests know, works. The single tools warn on each run as 4.x
  did; `edit`, `make` and `review`, which measure what they made, leave it to `doctor` and to the result document.

## The MCP server

| 4.x | 5.0 |
|---|---|
| `python3 mcp/server.py`; the 12 core tools listed by default, 41 on request | `ffmpeg-skill mcp`; four tools: `edit`, `make_short`, `look`, `tool` (the 41 by name, called as on a command line) |
| an answer as JSON, in `content` and again in `structuredContent` (#853) | the few lines the command prints; `"json": true` among the wishes gives JSON |
| `look` answers with a path | `look` answers with the picture |
| MCP 2024-11-05 | 2026-07-28 (no handshake, `server/discover`), and every version from 2024-11-05 to 2025-11-25 |

A client's settings change from `"command": "python3", "args": [".../mcp/server.py"]` to
`"command": "npx", "args": ["-y", "ffmpeg-skill", "mcp"]`. `FFMPEG_SKILL_MCP_TOOLS` and `FFMPEG_SKILL_MCP_FULL` do nothing any more.

## The review page

| 4.x | 5.0 |
|---|---|
| a page that shows a finished file and takes notes, to be handed to an agent | an editor: the words are listed while the program still listens, and striking one cuts the picture |
| a change is seen after the agent has made the file again | seen at once over the source: the program's own planner answers in 0.2 ms inside the page, 12 ms from the program for a source of seven minutes |
| a note in prose, up to a page of JSON | one line: `ffmpeg-skill make short talk.mp4 --edit '{"cut":[[4.03,4.22]]}'` |
| needs an agent to do anything | "Make it" runs the job from the page: no agent, no tokens |
| captions drawn by the browser, near what they will be | the very pictures the clip will have, when the program serves the page |
| the page needs its video beside it | `--page` writes one file with the planner, the letters and a small copy of the video in it: it works from a phone, and can be sent to somebody who has nothing installed |

Closing the tab ends the program, and what was changed is printed as the call that makes it.

What an edit names it names by time, not by number: a word belongs to the stretch its middle lies in
and is never cut in two. So an edit made in the page holds when only a part of the source is listened
to again, or with another speech model.
