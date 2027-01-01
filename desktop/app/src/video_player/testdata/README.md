# Test clips

One second each, 320x180 at 30 pictures a second, with a 440 Hz tone. The MP4s
are made with FFmpeg from its own color sources. The index is at the end, as in long
recordings from Android.

- `portrait-h264.mp4`, `portrait-hevc.mp4`: stored lying down, with a quarter
  turn clockwise in the file. As stored: red and green on top, blue and white
  below.
- `hlg-hevc.mp4`, `pq-hevc.mp4`: 10-bit HDR. Four gray bars from left to right,
  as 10-bit brightness: 64, 397, white (721 in HLG, 573 in PQ) and 940.
- `iphone-h264.mov`, `iphone-hlg.mov`: the pictures of `portrait-h264.mp4` and
  `hlg-hevc.mp4` in a QuickTime file as an iPhone writes it: with a quarter turn
  clockwise, the sound as AAC and once more as spatial audio (APAC), and a track
  of metadata. Written on a Mac with Apple's own writer: `iphone.swift`.

```sh
QUADS="color=red:s=160x90:r=30:d=1[a];color=green:s=160x90:r=30:d=1[b];color=blue:s=160x90:r=30:d=1[c];color=white:s=160x90:r=30:d=1[d];[a][b]hstack[t];[c][d]hstack[u];[t][u]vstack"
SOUND="-c:a aac -b:a 24k -ac 2"
ffmpeg -filter_complex "$QUADS,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p[v];sine=f=440:r=48000:d=1,volume=0.2[s]" \
  -map "[v]" -map "[s]" -colorspace bt709 -c:v libx264 -g 10 -bf 2 -crf 30 $SOUND up.mp4
ffmpeg -display_rotation:v:0 -90 -i up.mp4 -c copy -movflags +write_colr portrait-h264.mp4

BARS="geq=lum='if(lt(X,80),64,if(lt(X,160),397,if(lt(X,240),721,940)))':cb=512:cr=512"
ffmpeg -filter_complex "color=black:s=320x180:r=30:d=1,format=yuv420p10le,$BARS[v];sine=f=440:r=48000:d=1,volume=0.2[s]" \
  -map "[v]" -map "[s]" -color_primaries bt2020 -color_trc arib-std-b67 -colorspace bt2020nc -color_range tv \
  -c:v libx265 -pix_fmt yuv420p10le -tag:v hvc1 -x265-params "keyint=10:bframes=2" -crf 20 $SOUND -movflags +write_colr hlg-hevc.mp4
```
