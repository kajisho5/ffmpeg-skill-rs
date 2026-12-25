## 5.0.0

One program in place of 41 scripts, and nothing to install but FFmpeg. You say what should change, your agent makes one
call, and the file is measured after it is written. Everything 5.0 does another way than 4.x, call by call, is in
[docs/changes-5.0.md](docs/changes-5.0.md).

### Added

- `edit`: any number of wishes in one call and one encode: parts, joins, shape, captions, title, text, logo, sound, speed,
  size, fades, chapters. Captions, chapters and tags move with every cut.
- `make short`: somebody talking becomes an upright clip: pauses and ums out, the face kept in the frame, words lit up as
  they are said, loudness set. Too long for the place, it lists the sentences by number to choose from.
- `edit --behind PHOTO_OR_VIDEO` puts somebody out of a green or blue screen before something else.
- `edit --smaller` finds the strength at which a picture starts to suffer, and stays one step before it.
- `review` is an editor in the browser: strike a word and the picture is cut there. `make short --page` writes it as one
  file that can be sent to somebody.
- `prove "ffmpeg ..."` says what an FFmpeg command of your own would make, before it touches a file.
- `look --strip` draws a whole video as one picture and names the moments at which something changes.
- `setup`, `setup speech` and `doctor`. Speech is heard by the program itself; no other engine is needed.
- `edit --no-ums` and `make short` take the hesitating out and leave the words beside it whole. Where an "um" ends is read from
  the sound itself (English; other languages by what is heard).
  In 15 minutes of English meetings with 339 ums, 72 % of them go and 95 % of the cuts are ums; of 1,622 words 12 are lost
  and 48 lose an edge, and another listener understands the result as well as the original.
- The spoken language is found out by itself: right for 48 of 48 talks in 13 languages, English with a Dutch accent among them.
- Several agents can hear, correct and caption one video, or work through one folder, at the same time
  (`caption --split`, `--part`, `--merge`). 15 minutes of talk, 224 captions put into another language by one small model:
  99 s for one agent, 74 s for two, 55 s for four; all captions there and no time changed. Hearing the 15 minutes takes
  110 s on four cores whoever asks, and is done once.
- Another program can do the listening, whisper.cpp, faster-whisper or Parakeet for one: `FFMPEG_SKILL_LISTENER` holds its
  command line ([docs/listeners.md](docs/listeners.md)).
- `edit --captions en.srt --captions ja.srt --captions-to track`: several languages to choose from. `edit --gain -6@0:30-0:40`:
  quieter or louder for a while.
- Subtitles that are in the picture already are found, and left out of a cropped frame (#902).

### Changed

- Quicker, on 65 seconds of 1920x1080 talk and four cores: cut, vertical, captions and loudness together 83.3 s → 17.3 s;
  loudness 15.6 s → 4.1 s; pauses out 38.2 s → 15.2 s; captions 49.0 s → 25.2 s. A title or a word corrected in a clip of
  `make short`: 24 s → 6 s (`benchmarks/speed.py`).
- What an agent reads first is 6,614 characters, down from 15,475. The 24 everyday requests of `benchmarks/tasks.py` take
  6,157 written tokens, down from 24,666, and come out right 72 times of 72, up from 67.
- The MCP server is `ffmpeg-skill mcp`: four tools, plain schemas (#948), one form of a call (#853).
- Results say one fact once, as a number, and `null` with a reason where something was not measured.
- An option whose old value would silently mean something else is refused with the new call written out: `redact --rect`,
  `audio --denoise-strength`, `join --allow-silent N`.
- `check` judges only what you state or the place you name. `export` no longer cuts a video to a place's length by itself.
- A tool asked for by another name (`blur`, `slowmo`, `pip`) answers with the call that does it, and so does an option of
  `edit` that belongs to a tool of its own (`--split-screen`, `--audio-track`).
- A wish said twice adds up (`--cut 1-2 --cut 5-6`) or is asked about; the 41 tools say that only the last one counts.

### Fixed

- `fit --aspect 9:16` gives 1080x1920 instead of a small picture with bars (#860, #936).
- A caption without a place to break (Chinese between Japanese lines, Korean without spaces, a long address) goes on in the
  next line; a long word drawn smaller keeps its first and last letters.
- `edit --frame 9:16` gives 1080x1920 from 720p on, and an upright video stays upright with `--for x`, `linkedin` and `youtube`.
- A second sound track that is left out is named by every command (#935, #939).
- A mono cutaway in a 5.1 video is heard where it is placed (#947).
- `render --init` and `--write-project` write nothing in a dry run (#942); six more from #940.
- `join --sample-rate` counts for videos too; a time over a thousand hours or a sample rate nothing plays is refused at once
  instead of running for days; `h265` is taken for `hevc`.
- Thai, Hindi and other stacked scripts are shaped in every caption (#879); emoji are drawn in colour.
- Beats: other tempos that fit are named (#887, #895). GIF: frame rate, dither and palette size (#889, #892).
- Chapters follow a change of speed; interlaced and 10-bit sources are named (#696, #894).

### Removed

- Python. The scripts, `scripts/_contract.py` and `mcp/server.py` are gone: `ffmpeg-skill NAME`, `ffmpeg-skill tools --json`
  and `ffmpeg-skill mcp` take their place.
- Other speech engines (`--engine` is taken and not used) and their environment variables.

### Thanks

To the people whose reports and pull requests are in this release. The program is new, so their code could not be taken as it
was; what it was for is here, and tested.

- @iiankitsingh: `fit --aspect 9:16` alone gives a frame that can be uploaded, and the table of sizes (#936)
- @lvhaojie456: a mono cutaway in a 5.1 video is heard where it is placed (#947)
- @thejesh23: a benchmark does not count as right what it has no way to check (#951)
- @robert19001-cmyk: MCP schemas that strict clients accept (#948)
- @M-Colley: the other tempos that fit are named (#895)
- @romanized and @mr-codastic: frame rate, dither and colours of a GIF (#889, #892); @mr-codastic: interlaced sources (#894)
- @zhangkom: stacked Thai marks (#879)
- @wlzksilva: a Portuguese README (#835)
