#!/usr/bin/env python3
"""Aggregate reads/streams/actions results into report.md and one raw JSON.

usage: report.py <out dir> <reads.json> <streams.json> <actions.json>
notes.md (hand-written: the gravest gaps with their Jellyfin source line, what could not be tested) is inserted as is.
"""
import json
import os
import re
import sys
import time
from collections import Counter, defaultdict
from statistics import mean

from fid import REF_URL, Server, scrub, servers
from setup import secret_file

HERE = os.path.dirname(os.path.abspath(__file__))
CLASSES = ["ecart", "attendu 12.4", "attendu larafin", "bruit"]
# names any Jellyfin may use: kept, they say nothing about the instance
GENERIC = {"collections", "films", "movies", "series", "shows", "music", "musique", "playlists", "android", "web",
           "reads", "streams", "actions", "report", "fidelity", "admin"}
LABEL = {"ecart": "vrai écart", "attendu 12.4": "attendu 12.4", "attendu larafin": "attendu (choix larafin)", "bruit": "bruit"}


def cell(v, n=60):
    s = scrub(v if isinstance(v, str) else json.dumps(v, ensure_ascii=False))
    s = s.replace("|", "\\|").replace("\n", " ")
    return s if len(s) <= n else s[:n] + "…"


def instance_strings(ref):
    """Names that belong to the reference instance and its owner (server, users, libraries, devices): never in the report."""
    found = {(ref.get("/System/Info/Public")[2] or {}).get("ServerName")}
    found |= {(ref.get("/Startup/Configuration")[2] or {}).get("ServerName")}
    found |= {u.get("Name") for u in ref.get("/Users")[2] or [] if u.get("Name") != "fidbench"}
    found |= {v.get("Name") for v in ref.get("/Library/VirtualFolders")[2] or [] if not v.get("Name", "").startswith("Fid")}
    found |= {(ref.get("/System/Configuration")[2] or {}).get("ServerName")}
    for x in ref.get("/Sessions")[2] or []:
        found |= {x.get(k) for k in ("DeviceId", "UserName")}
    for x in (ref.get("/Devices")[2] or {}).get("Items", []):
        found |= {x.get(k) for k in ("Id", "LastUserName")}
    return sorted((f for f in found if isinstance(f, str) and len(f) >= 3 and not f.startswith(("fid-", "fidbench"))
                   and f.lower() not in GENERIC), key=len, reverse=True)


def redact(text, names):
    for n in names:
        text = re.sub(r"(?<!\w)" + re.escape(n) + r"(?!\w)", "<instance>", text)
    return text


def main(out, *files):
    rows = [r for f in files for r in json.load(open(f, encoding="utf-8"))]
    ref, lf = servers("report")
    ver = {s.name: (s.get("/System/Info/Public")[2] or {}).get("Version") for s in (ref, lf)}
    md = [f"# Banc de fidélité larafin / Jellyfin", "",
          f"{time.strftime('%Y-%m-%d %H:%M')} · référence Jellyfin {ver['ref']} · larafin {ver['lf']} · "
          f"{len(rows)} cas · bibliothèque synthétique (tools/fidelity/media.py)", "",
          "Score d'un cas : 100 sans vrai écart, 0 si le statut HTTP (ou la décision de lecture) diffère, "
          "sinon décroissant avec le nombre de vrais écarts. Les classes « attendu » et « bruit » ne coûtent rien.", "",
          "## Scores par volet", "", "| Volet | Cas | Score moyen | Cas à 100 |", "|---|---|---|---|"]
    by_volet = defaultdict(list)
    for r in rows:
        by_volet[r["volet"]].append(r)
    for v, rs in by_volet.items():
        md.append(f"| {v} | {len(rs)} | {mean(r['score'] for r in rs):.0f} | {sum(r['score'] == 100 for r in rs)} |")
    md += ["", "## Scores par catégorie", "", "| Volet | Catégorie | Cas | Score moyen |", "|---|---|---|---|"]
    cats = defaultdict(list)
    for r in rows:
        cats[r["volet"], r["category"]].append(r["score"])
    for (v, c), sc in sorted(cats.items(), key=lambda x: (x[0][0], mean(x[1]))):
        md.append(f"| {v} | {c} | {len(sc)} | {mean(sc):.0f} |")
    flux = [r for r in rows if r["volet"] == "flux" and "decision" in r]
    if flux:
        md += ["", "## Décisions de lecture (référence / larafin)", "", "| Cas | Référence | larafin |", "|---|---|---|"]
        md += [f"| {r['case']} | {r['decision'][0]} | {r['decision'][1]}{'' if r['decision'][0] == r['decision'][1] else ' ⚠'} |"
               for r in flux]
    notes = os.path.join(HERE, "notes.md")
    if os.path.exists(notes):
        md += ["", open(notes, encoding="utf-8").read().strip()]
    count = Counter(g["class"] for r in rows for g in r["gaps"])
    md += ["", "## Écarts par classe", "", " · ".join(f"{LABEL[c]} : {count.get(c, 0)}" for c in CLASSES)]
    for cls in CLASSES[:3]:
        groups = defaultdict(list)
        for r in rows:
            for g in r["gaps"]:
                if g["class"] == cls:
                    groups[r["volet"], g["path"], g["kind"], g.get("why", "")].append((r["case"], g))
        md += ["", f"### {LABEL[cls]} ({len(groups)} motifs)", "",
               "| Volet | Chemin | Type | Cas | Exemple | Référence | larafin |" + (" Raison |" if cls != "ecart" else ""),
               "|---|---|---|---|---|---|---|" + ("---|" if cls != "ecart" else "")]
        for (v, path, kind, why), hits in sorted(groups.items(), key=lambda x: (-len(x[1]), x[0])):
            case, g = hits[0]
            md.append(f"| {v} | `{cell(path, 70)}` | {kind} | {len(hits)} | {cell(case, 50)} | {cell(g['ref'])} | {cell(g['lf'])} |"
                      + (f" {cell(why, 90)} |" if cls != "ecart" else ""))
    noise = Counter(g.get("why", "") for r in rows for g in r["gaps"] if g["class"] == "bruit")
    md += ["", "### bruit (par raison)", ""] + [f"- {n} × {cell(w, 120)}" for w, n in noise.most_common()]
    os.makedirs(out, exist_ok=True)
    key = os.environ.get("FID_REF_ADMIN_KEY_FILE")  # admin view: the bench user cannot list users or devices
    names = instance_strings(Server("ref", REF_URL, secret_file(key)) if key else ref)
    with open(os.path.join(out, "report.md"), "w", encoding="utf-8") as f:
        f.write(redact("\n".join(md) + "\n", names))
    with open(os.path.join(out, "report.json"), "w", encoding="utf-8") as f:
        f.write(redact(scrub(json.dumps({"versions": ver, "results": [{k: v for k, v in r.items() if k != "raw"} for r in rows]},
                                        ensure_ascii=False, indent=1)), names))
    print(scrub(f"{len(rows)} cas, " + ", ".join(f"{v} {mean(r['score'] for r in rs):.0f}" for v, rs in by_volet.items())))


if __name__ == "__main__":
    main(sys.argv[1], *sys.argv[2:])
