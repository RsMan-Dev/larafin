# larafin-encoder

An HLS encoder that changes bitrate, picture size and audio format inside one FFmpeg instance, on commands read from
stdin, where larafin restarts the `ffmpeg` command today. **It is not connected to larafin, and not ready to be.**

It uses the FFmpeg libraries through `ffmpeg-next`. The first prototype was built on `ez-ffmpeg`;
`patches/ezf-runtime-bitrate.patch` keeps its change of bitrate at run time.

## Measured

- Same picture as the command (PSNR within 0.1 dB, 1 to 6 % more bytes), CPU time equal or up to 10 % lower.
- Two hours of film with 100 changes: no error, memory flat after a few minutes.
- AC-3 and E-AC-3 switches between a copied and an encoded track without a gap; AAC within the source's rounding.

## Open

- **Blocking:** a job that starts mid-film with encoded audio writes about 10 s of sound before the first picture.
- Segments of this encoder next to segments of the command, after a start at 0:00: gaps of up to 64 ms were measured,
  against a reference that was itself in doubt. To be measured again with the server's own command.
- The first whole segment takes longer than with the command.
- MP3, DTS, TrueHD, FLAC and Opus tracks, and AVI files, are refused at start: the server keeps the command for them.

## Build

FFmpeg 7.1 headers and libraries are needed: `cargo build --release` in this folder.
