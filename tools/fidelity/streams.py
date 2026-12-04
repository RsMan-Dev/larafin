#!/usr/bin/env python3
"""Volet 2 - streams: client profiles x media through PlaybackInfo, then the real playlists, segments,
direct stream (Range) and converted subtitles, compared with ffprobe.

usage: streams.py [case regex] > streams.json      (FFPROBE / FFMPEG env vars: binaries used to inspect what was fetched)
"""
import json
import os
import re
import subprocess
import sys
import time
from urllib.parse import parse_qsl, urlsplit

from fid import DATA, IdMap, classify, diff, load_rules, normalize, servers

FFPROBE = os.environ.get("FFPROBE", "ffprobe")
FFMPEG = os.environ.get("FFMPEG", "ffmpeg")
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(DATA, "streams")
PROFILES = ["web", "android_tv", "android_mobile", "findroid", "swiftfin", "kodi"]
MEDIA = ["Movie:Alpha", "Movie:Bravo", "Movie:Charlie", "Movie:Delta", "Movie:Echo", "Episode:Foxtrot:S1E1"]
FORCE = {"EnableDirectPlay": False, "EnableDirectStream": False}
# name, profile, media, extra PlaybackInfo fields, what the case is about
SPECIAL = [
    ("piste VF demandée (lecture directe)", "web", "Episode:Foxtrot:S1E1", {"AudioStreamIndex": 2}, "audio"),
    ("piste VF demandée (transcodage)", "web", "Episode:Foxtrot:S1E1", dict(FORCE, AudioStreamIndex=2), "audio"),
    ("piste VF demandée (Android TV)", "android_tv", "Episode:Foxtrot:S1E1", dict(FORCE, AudioStreamIndex=2), "audio"),
    ("PGS incrusté", "web", "Movie:Alpha", {"SubtitleStreamIndex": 5}, "burn"),
    ("ASS vers WebVTT", "web", "Movie:Alpha", {"SubtitleStreamIndex": 4}, "subs"),
    ("SRT externe", "web", "Movie:Delta", {}, "subs"),
    ("reprise à 15 s", "web", "Movie:Charlie", {"StartTimeTicks": 150_000_000}, "resume"),
    ("débit limité 1,5 Mbit/s", "web", "Movie:Alpha", {"MaxStreamingBitrate": 1_500_000}, "bitrate"),
]
URL_DROP = {"api_key", "ApiKey", "PlaySessionId", "DeviceId", "Tag", "MediaSourceId", "LiveStreamId"}


def profile(name):
    with open(os.path.join(HERE, "profiles", name + ".json"), encoding="utf-8") as f:
        return json.load(f)


def playback_info(srv, m, key, prof, extra):
    item = m.id_of(key)
    body = {"UserId": m.user_id, "DeviceProfile": prof, "MaxStreamingBitrate": prof.get("MaxStreamingBitrate"),
            "StartTimeTicks": 0, "IsPlayback": True, "AutoOpenLiveStream": True, "MediaSourceId": item}
    body.update(extra)
    st, _, r = srv.post(f"/Items/{item}/PlaybackInfo?userId={m.user_id}", body)
    return st, (r if isinstance(r, dict) else {})


def url_parts(url, m):
    if not url:
        return None
    u = urlsplit(url)
    q = [(k, v) for k, v in parse_qsl(u.query) if k not in URL_DROP]
    return {"path": normalize(u.path, m), "params": {k: normalize(v, m) for k, v in q}, "order": [k for k, _ in q]}


def decision(ms):
    if ms.get("SupportsDirectPlay"):
        return "DirectPlay"
    if ms.get("TranscodingUrl"):
        return "DirectStream" if "TranscodeReasons" not in ms["TranscodingUrl"] and ms.get("SupportsDirectStream") else "Transcode"
    return "DirectStream" if ms.get("SupportsDirectStream") else "aucune"


def summary(st, r, m):
    """What a client acts on, from one PlaybackInfo answer, ids normalised."""
    ms = (r.get("MediaSources") or [{}])[0]
    url = url_parts(ms.get("TranscodingUrl"), m)
    reasons = sorted((url or {}).get("params", {}).pop("TranscodeReasons", "").split(",")) if url else []
    subs = {str(s.get("Index")): {k: normalize(s.get(k), m) for k in ("DeliveryMethod", "DeliveryUrl", "IsExternal", "Codec")}
            for s in ms.get("MediaStreams") or [] if s.get("Type") == "Subtitle"}
    return {"http": st, "Décision": decision(ms), "TranscodeReasons": [x for x in reasons if x],
            **{k: ms.get(k) for k in ("SupportsDirectPlay", "SupportsDirectStream", "SupportsTranscoding",
                                      "TranscodingSubProtocol", "TranscodingContainer", "DefaultAudioStreamIndex",
                                      "DefaultSubtitleStreamIndex")},
            "TranscodingUrl": url, "Subtitles": subs}


def probe(path):
    p = subprocess.run([FFPROBE, "-v", "error", "-show_entries", "stream=codec_type,codec_name,width,height,pix_fmt,"
                        "color_transfer,channels:format=duration", "-of", "json", path], capture_output=True, text=True)
    try:
        d = json.loads(p.stdout)
    except ValueError:
        return {"erreur": "ffprobe"}
    out = {"durée": round(float(d.get("format", {}).get("duration", 0) or 0))}
    for s in d.get("streams", []):
        t = s.get("codec_type")
        out.setdefault(t, {k: s.get(k) for k in ("codec_name", "width", "height", "pix_fmt", "color_transfer", "channels") if s.get(k)})
    return out


def loudest(path, freqs=(330, 440, 500, 550, 660)):
    """Which synthetic tone the audio carries: tells the eng track (440 Hz) from the fre one (550 Hz)."""
    vol = {}
    for f in freqs:
        p = subprocess.run([FFMPEG, "-v", "info", "-i", path, "-t", "2", "-af", f"bandpass=f={f}:width_type=h:width=20,volumedetect",
                            "-f", "null", "-"], capture_output=True, text=True)
        m = re.search(r"mean_volume: (-?[\d.]+)", p.stderr)
        vol[f] = float(m.group(1)) if m else -999
    return max(vol, key=vol.get)


def burned(path):
    """True when the white PGS bar is visible at 1.5 s and not at 4 s (cues run 0.5-3 s, 5.5-8 s...)."""
    def yavg(t):
        p = subprocess.run([FFMPEG, "-v", "error", "-ss", str(t), "-i", path, "-frames:v", "1", "-vf",
                            "crop=iw*0.15:ih*0.03:iw*0.425:ih*0.90,signalstats,metadata=print:key=lavfi.signalstats.YAVG:file=-",
                            "-f", "null", "-"], capture_output=True, text=True)
        m = re.search(r"YAVG=([\d.]+)", p.stdout)
        return float(m.group(1)) if m else 0
    return yavg(1.5) - yavg(4.0) > 40


def first_cue(text):
    """Text of the first cue, whatever header (WEBVTT Region, [Script Info]) comes before it."""
    lines = text.splitlines()
    n = next((i for i, l in enumerate(lines) if "-->" in l or l.startswith("Dialogue:")), None)
    if n is None:
        return None
    if lines[n].startswith("Dialogue:"):
        return lines[n].split(",", 9)[-1]
    return lines[n + 1] if n + 1 < len(lines) else None


def fetch_hls(srv, url, dest, checks):
    """master -> main -> init + first segments; returns what ffprobe (and the checks) see."""
    out = {}
    st, _, master = srv.get(url, raw=True, timeout=120)
    out["master"] = st
    if st != 200:
        return out
    base = url.split("?")[0].rsplit("/", 1)[0] + "/"
    text = master.decode("utf-8", "replace")
    out["variantes"] = text.count("#EXT-X-STREAM-INF")
    if "#EXTINF" in text:  # a media playlist served as master: no variant to follow
        main = master
    else:
        variant = next((l for l in text.splitlines() if l and not l.startswith("#")), None)
        st, _, main = srv.get(variant if variant.startswith("/") else base + variant, raw=True, timeout=120)
        out["main"] = st
        if st != 200:
            return out
    lines = main.decode("utf-8", "replace").splitlines()
    segs = [l for l in lines if l and not l.startswith("#")]
    init = next((re.search(r'URI="([^"]+)"', l).group(1) for l in lines if l.startswith("#EXT-X-MAP")), None)
    out["segments"] = len(segs)
    out["format"] = "fmp4" if init else "ts"
    out["targetduration"] = next((l.split(":")[1] for l in lines if l.startswith("#EXT-X-TARGETDURATION")), None)
    blob = b""
    for part in ([init] if init else []) + segs[:2]:
        st, _, data = srv.get(part if part.startswith("/") else base + part, raw=True, timeout=180)
        if st != 200:
            out["segment_http"] = st
            return out
        blob += data
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    with open(dest, "wb") as f:
        f.write(blob)
    out["ffprobe"] = probe(dest)
    if "audio" in checks:
        out["tonalité"] = loudest(dest)
    if "burn" in checks:
        out["incrusté"] = burned(dest)
    return out


def fetch_direct(srv, m, key):
    item = m.id_of(key)
    st, h, _ = srv.get(f"/Videos/{item}/stream?static=true&mediaSourceId={item}", headers={"Range": "bytes=0-99"}, raw=True)
    return {"http": st, "Content-Range": h.get("content-range"), "Accept-Ranges": h.get("accept-ranges"),
            "Content-Type": h.get("content-type")}


def run_case(sides, maps, name, prof_name, key, extra, checks):
    prof = profile(prof_name)
    res = {}
    for srv in sides:
        m = maps[srv.name]
        st, r = playback_info(srv, m, key, prof, extra)
        ms = (r.get("MediaSources") or [{}])[0]
        s = summary(st, r, m)
        got = {"PlaybackInfo": s}
        if ms.get("TranscodingUrl"):
            got["HLS"] = fetch_hls(srv, ms["TranscodingUrl"], os.path.join(OUT, re.sub(r"\W+", "_", name), srv.name + ".bin"), checks)
            pid = dict(parse_qsl(urlsplit(ms["TranscodingUrl"]).query)).get("PlaySessionId", "")
            srv.call("DELETE", f"/Videos/ActiveEncodings?deviceId=fid-{srv.device}&playSessionId={pid}")
        elif s["Décision"] == "DirectPlay":
            got["Direct"] = fetch_direct(srv, m, key)
        subs = {}
        for st_ in ms.get("MediaStreams") or []:
            if st_.get("Type") == "Subtitle" and st_.get("DeliveryMethod") == "External" and st_.get("DeliveryUrl"):
                code, _, body = srv.get(st_["DeliveryUrl"], raw=True)
                text = body.decode("utf-8", "replace") if isinstance(body, bytes) else ""
                bom, text = text.startswith("\ufeff"), text.lstrip("\ufeff")
                subs[str(st_["Index"])] = {"http": code, "BOM": bom, "entête": text.split("\n", 1)[0].strip()[:20], "repères": text.count("-->"),
                                           "premier": first_cue(text)}
        if subs:
            got["Sous-titres"] = subs
        res[srv.name] = got
    return res


def main():
    ref, lf = servers("streams")
    maps = {s.name: IdMap(s) for s in (ref, lf)}
    rules = load_rules()
    cases = [(f"{p} × {k.split(':', 1)[1]}", p, k, {}, ()) for p in PROFILES for k in MEDIA]
    cases += [(n, p, k, e, (c,)) for n, p, k, e, c in SPECIAL]
    pick = re.compile(sys.argv[1] if len(sys.argv) > 1 else ".")
    results = []
    for name, p, key, extra, checks in [c for c in cases if pick.search(c[0])]:
        r = run_case((ref, lf), maps, name, p, key, extra, checks)
        gaps = []
        for path, kind, a, b in diff(r["ref"], r["lf"]):
            cls, why = classify(rules, "stream " + name, path, a, b)
            gaps.append({"path": path, "kind": kind, "ref": a, "lf": b, "class": cls, "why": why})
        real = [g for g in gaps if g["class"] == "ecart"]
        same = r["ref"]["PlaybackInfo"]["Décision"] == r["lf"]["PlaybackInfo"]["Décision"]
        score = 0 if not same else max(10, 100 - 15 * len(real))
        results.append({"volet": "flux", "category": checks[0] if checks else p, "case": name, "score": score,
                        "decision": [r["ref"]["PlaybackInfo"]["Décision"], r["lf"]["PlaybackInfo"]["Décision"]],
                        "gaps": gaps, "raw": r})
        print(f"{name}: {score}", file=sys.stderr)
        time.sleep(0.5)
    json.dump(results, sys.stdout, ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
