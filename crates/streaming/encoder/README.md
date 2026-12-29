# larafin-encoder

An HLS encoder that changes bitrate, picture size and audio format inside one FFmpeg instance, on commands read from
stdin, where larafin restarts the `ffmpeg` command today. `crates/streaming/hls` runs it when `LARAFIN_ENCODER`
names it; ffmpeg keeps the streams it refuses or fails on.

It uses the FFmpeg libraries through `ffmpeg-next`. The first prototype was built on `ez-ffmpeg`;
`patches/ezf-runtime-bitrate.patch` keeps its change of bitrate at run time.

## Measured

- Same picture as the command (PSNR within 0.1 dB, 1 to 6 % more bytes), CPU time equal or up to 10 % lower.
- Two hours of film with 100 changes: no error, memory flat after a few minutes.
- Next to segments made by larafin's own server: joins at 0.0 ms, both ways, from 0:00 and mid-film (one film, copied AC-3).
- AC-3 and E-AC-3 switches between a copied and an encoded track without a gap; AAC within the source's rounding.

## Open

- The first whole segment takes longer than with the command.
- MP3, TrueHD, FLAC and MP2 tracks, and AVI files, are left to the command. Opus and DTS are encoded, mixed down when asked.

## Build

FFmpeg 7.1 headers and libraries are needed: `cargo build --release` in this folder.
