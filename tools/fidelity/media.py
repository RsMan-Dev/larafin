#!/usr/bin/env python3
"""Generate the synthetic test library (ffmpeg only, nothing from a real library).

usage: media.py <out_dir>   (FFMPEG env var: an ffmpeg with x264, x265, svt-av1, ac3, eac3, dca, opus)
"""
import os
import struct
import subprocess
import sys

FFMPEG = os.environ.get("FFMPEG", "ffmpeg")
DUR = 30


def pgs(path, width, height, cues):
    """Write a minimal PGS (.sup) file: one white bar per cue (start_s, end_s)."""
    bw, bh = 400, 60

    def seg(pts, kind, data):
        return b"PG" + struct.pack(">IIBH", pts, 0, kind, len(data)) + data

    rle = b"".join(b"\x00" + struct.pack(">H", 0xC000 | bw) + b"\x01" + b"\x00\x00" for _ in range(bh))
    x, y = (width - bw) // 2, height - bh - 40
    out = b""
    for n, (start, end) in enumerate(cues):
        p0, p1 = int(start * 90000), int(end * 90000)
        pcs = struct.pack(">HHBHBBBB", width, height, 0x10, n * 2, 0x80, 0, 0, 1) + struct.pack(">HBBHH", 0, 0, 0, x, y)
        wds = struct.pack(">BBHHHH", 1, 0, x, y, bw, bh)
        pds = struct.pack(">BB", 0, 0) + bytes([1, 235, 128, 128, 255])
        ods = struct.pack(">HBB", 0, 0, 0xC0) + (len(rle) + 4).to_bytes(3, "big") + struct.pack(">HH", bw, bh) + rle
        out += seg(p0, 0x16, pcs) + seg(p0, 0x17, wds) + seg(p0, 0x14, pds) + seg(p0, 0x15, ods) + seg(p0, 0x80, b"")
        clear = struct.pack(">HHBHBBBB", width, height, 0x10, n * 2 + 1, 0x00, 0, 0, 0)
        out += seg(p1, 0x16, clear) + seg(p1, 0x17, wds) + seg(p1, 0x80, b"")
    with open(path, "wb") as f:
        f.write(out)


def srt(path, label):
    with open(path, "w", encoding="utf-8") as f:
        for n in range(DUR // 5):
            f.write(f"{n + 1}\n00:00:{n * 5:02d},500 --> 00:00:{n * 5 + 3:02d},000\n{label} {n + 1}\n\n")


def tone(freq, layout="stereo"):
    return ["-f", "lavfi", "-i", f"sine=frequency={freq}:duration={DUR}:sample_rate=48000,aformat=channel_layouts={layout}"]


H264 = ["-c:v", "libx264", "-preset", "ultrafast", "-crf", "35", "-pix_fmt", "yuv420p", "-g", "48"]
HEVC_HDR = ["-c:v", "libx265", "-preset", "ultrafast", "-crf", "35", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1",
            "-x265-params", "log-level=error:hdr10=1:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:"
            "master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):max-cll=1000,400",
            "-bsf:v", "hevc_metadata=colour_primaries=9:transfer_characteristics=16:matrix_coefficients=9"]
AV1 = ["-c:v", "libsvtav1", "-preset", "12", "-crf", "50", "-pix_fmt", "yuv420p"]

# name, relative path, video size, video args, [(audio input, codec args, lang, title)], [(sub file, codec, lang, title)]
FILES = [
    ("alpha", "films/Alpha (2001)/Alpha (2001).mkv", "1920x1080", H264,
     [(tone(440), ["aac", "-b:a", "128k"], "eng", "English"), (tone(550, "5.1"), ["ac3", "-b:a", "384k"], "fre", "Francais 5.1")],
     [("srt_eng", "subrip", "eng", "English"), ("ass_fre", "ass", "fre", "Francais ASS"), ("pgs_eng", "copy", "eng", "English PGS")]),
    ("bravo", "films/Bravo (2002)/Bravo (2002).mp4", "1280x720", H264,
     [(tone(440), ["aac", "-b:a", "128k"], "eng", None)], [("srt_fre", "mov_text", "fre", None)]),
    ("charlie", "films/Charlie (2003)/Charlie (2003).mkv", "1920x1080", HEVC_HDR,
     [(tone(330, "5.1"), ["eac3", "-b:a", "384k"], "eng", None), (tone(660), ["aac", "-b:a", "128k"], "jpn", None)],
     [("pgs_fre", "copy", "fre", None)]),
    ("delta", "films/Delta (2004)/Delta (2004).mkv", "1280x720", AV1,
     [(tone(440), ["libopus", "-b:a", "96k"], "eng", None), (tone(500), ["libopus", "-b:a", "96k"], "fre", None)], []),
    ("echo", "films/Echo (2005)/Echo (2005).mkv", "1280x720", H264,
     [(tone(440, "5.1"), ["dca", "-strict", "-2", "-b:a", "768k"], "eng", None)], [("srt_eng", "subrip", "eng", None)]),
] + [
    (f"foxtrot{e}", f"series/Foxtrot/Season 01/Foxtrot S01E0{e}.mkv", "1280x720", H264,
     [(tone(440), ["aac", "-b:a", "128k"], "eng", "VO"), (tone(550), ["aac", "-b:a", "128k"], "fre", "VF")],
     [("srt_fre", "subrip", "fre", None)])
    for e in (1, 2, 3)
]


def build(out):
    subs = os.path.join(out, "_subs")
    os.makedirs(subs, exist_ok=True)
    for lang in ("eng", "fre"):
        srt(f"{subs}/srt_{lang}.srt", f"Line {lang}")
        subprocess.run([FFMPEG, "-v", "error", "-y", "-i", f"{subs}/srt_{lang}.srt", f"{subs}/ass_{lang}.ass"], check=True)
    for lang, (w, h) in (("eng", (1920, 1080)), ("fre", (1920, 1080))):
        pgs(f"{subs}/pgs_{lang}.sup", w, h, [(n * 5 + 0.5, n * 5 + 3) for n in range(DUR // 5)])
    for _, rel, size, vargs, audios, subtitles in FILES:
        dest = os.path.join(out, rel)
        if os.path.exists(dest):
            continue
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        inputs, maps, codecs = ["-f", "lavfi", "-i", f"testsrc2=size={size}:rate=24:duration={DUR}"], ["-map", "0:v"], list(vargs)
        for n, (ain, acodec, lang, title) in enumerate(audios):
            inputs += ain
            maps += ["-map", f"{n + 1}:a"]
            codecs += [f"-c:a:{n}", acodec[0]] + [a if not a.startswith("-b:a") else f"-b:a:{n}" for a in acodec[1:]]
            codecs += [f"-metadata:s:a:{n}", f"language={lang}"] + ([f"-metadata:s:a:{n}", f"title={title}"] if title else [])
        base = 1 + len(audios)
        for n, (sub, scodec, lang, title) in enumerate(subtitles):
            ext = {"srt": "srt", "ass": "ass", "pgs": "sup"}[sub.split("_")[0]]
            inputs += ["-i", f"{subs}/{sub}.{ext}"]
            maps += ["-map", f"{base + n}:s"]
            codecs += [f"-c:s:{n}", scodec, f"-metadata:s:s:{n}", f"language={lang}"]
            codecs += [f"-metadata:s:s:{n}", f"title={title}"] if title else []
        subprocess.run([FFMPEG, "-v", "error", "-y"] + inputs + maps + codecs + ["-t", str(DUR), dest], check=True)
    # external sidecar subtitle, picked up next to the AV1 film
    srt(os.path.join(out, "films/Delta (2004)/Delta (2004).fr.srt"), "Ligne")


if __name__ == "__main__":
    build(sys.argv[1])
