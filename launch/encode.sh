#!/bin/bash
# encode.sh: frames + the arranged song as the film, 60 pictures a second, -14 LUFS as the apps play it
cd "$(dirname "$0")"; P=/home/user/ffmpeg-skill-rs-v5/target/release/ffmpeg-skill
n=$(ls final2/*.jpg | wc -l); [ "$n" = 5400 ] || { echo "$n of 5400 pictures"; exit 1; }
ffmpeg -v error -y -framerate 60 -i final2/%05d.jpg -i song/arranged.wav -map 0:v -map 1:a \
  -vf "scale=in_range=pc:in_color_matrix=bt601:out_range=tv:out_color_matrix=bt709:flags=accurate_rnd+full_chroma_int,format=yuv420p" \
  -c:v libx264 -preset medium -crf 15 -profile:v high -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv \
  -c:a pcm_s24le -t 90 whole.mov && $P edit whole.mov -o ffmpeg-skill-5.0-launch.mp4 --lufs -14 --overwrite
