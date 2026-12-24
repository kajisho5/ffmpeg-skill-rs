# Where the time goes

Asked on 2026-12-25: would rewriting parts of the program by the rules of Blood (no hidden allocation, buffers used again,
flat data) make it quicker? The rule was set before measuring: only what takes 20 % of the whole or more is worth it.

`make short` on 65 s of 1920x1080 talk, nothing kept from before, four cores: 43.6 s.

| Step | Seconds | Who works |
|---|---|---|
| listening, and looking for faces | 20.2 | the neural nets, in the library `rten`: all 143 samples of a busy thread |
| planning | 0.01 | this program |
| sound, letters, encoding | 23.3 | FFmpeg |
| checking the result | 0.07 | FFmpeg |

Nothing of this program's own reaches 20 %, or 2 %. By the rule there is nothing to rewrite, and nothing was. What made 5.0
quicker than 4.x is less work: one encode instead of three, stretches that are kept, sound known by its hash, faces looked
for only where something moves. The next gain would come from smaller or fewer runs of the neural nets.
