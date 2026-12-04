#!/usr/bin/env python3
"""Volet 3 - actions: client scenarios that write, replayed on both servers, state read back after each step.

usage: actions.py > actions.json
Every scenario is a generator yielding (step, status, state read back); both servers run the same
scenario and the steps are compared pairwise. Whatever a scenario creates it deletes.
NextUp / Resume of episodes follow larafin's own cursor model: checked against that model, not Jellyfin.
"""
import base64
import json
import os
import sys
import time
from urllib.parse import quote

from fid import DATA, Server, classify, diff, generic, load_rules, normalize, servers

PNG = base64.b64encode(bytes.fromhex(
    "89504e470d0a1a0a0000000d4948445200000001000000010806000000"
    "1f15c4890000000d49444154789c6360f8cf000000030101005d0c2a630000000049454e44ae426082"))


def pick(d, *keys):
    return {k: d.get(k) for k in keys} if isinstance(d, dict) else d


def ids(r):
    return [i.get("Id") for i in (r or {}).get("Items", [])] if isinstance(r, dict) else r


def resume_state(s, m, uid):
    out = {}
    for name, path in (("Resume", f"/UserItems/Resume?userId={uid}&Limit=12&MediaTypes=Video"),
                       ("NextUp", f"/Shows/NextUp?userId={uid}&Limit=24&DisableFirstEpisode=false")):
        _, _, r = s.get(path)
        # which items are listed is larafin's cursor model; that the count matches the list is the API shape
        out[name] = {"TotalRecordCount = nombre d'éléments": (r or {}).get("TotalRecordCount") in (None, len((r or {}).get("Items", []))),
                     "Items": [dict(Id=i["Id"], Pos=(i.get("UserData") or {}).get("PlaybackPositionTicks"))
                               for i in (r or {}).get("Items", [])]}
    return out


def userdata(s, item, uid):
    _, _, r = s.get(f"/UserItems/{item}/UserData?userId={uid}")
    return pick(r, "Played", "IsFavorite", "Likes", "PlaybackPositionTicks", "PlayCount")


def sc_auth(s, m, pw):
    st, _, r = Server(s.name, s.base, device=s.device).post("/Users/AuthenticateByName", {"Username": "fidbench", "Pw": pw})
    yield "AuthenticateByName", st, sorted(r) if isinstance(r, dict) else r
    st, _, r = Server(s.name, s.base, device=s.device).post("/Users/AuthenticateByName", {"Username": "fidbench", "Pw": "wrong"})
    yield "AuthenticateByName mauvais mot de passe", st, None


def play(s, m, item, pos, tag):
    uid, key = m.user_id, m.ids[item.replace("-", "").lower()]
    base = {"ItemId": item, "MediaSourceId": item, "PlaySessionId": "fid-" + item[:8], "CanSeek": True, "PlayMethod": "DirectPlay"}
    st, _, _ = s.post("/Sessions/Playing", dict(base, PositionTicks=0))
    yield f"Playing start {key} {tag}", st, None
    st, _, _ = s.post("/Sessions/Playing/Progress", dict(base, PositionTicks=pos // 2, IsPaused=False, EventName="timeupdate"))
    yield f"Playing progress {key} {tag}", st, None
    st, _, _ = s.post("/Sessions/Playing/Stopped", dict(base, PositionTicks=pos))
    yield f"Playing stopped {key} {tag}", st, userdata(s, item, uid)


def sc_playback(s, m, pw):
    uid, ep, film = m.user_id, m.id_of("Episode:Foxtrot:S1E1"), m.id_of("Movie:Alpha")
    for k in ("Episode:Foxtrot:S1E1", "Episode:Foxtrot:S1E2", "Episode:Foxtrot:S1E3", "Movie:Alpha"):
        s.call("DELETE", f"/UserPlayedItems/{m.id_of(k)}?userId={uid}")
    yield "remise à zéro: Resume/NextUp", 200, resume_state(s, m, uid)
    # a 30 s file is under MinResumeDurationSeconds (300): Jellyfin marks it played on stop
    yield from play(s, m, film, 100_000_000, "média court")
    s.call("DELETE", f"/UserPlayedItems/{film}?userId={uid}")
    _, _, conf = s.get("/System/Configuration")
    s.post("/System/Configuration", dict(conf, MinResumeDurationSeconds=0))
    for item, pos in ((ep, 120_000_000), (film, 100_000_000)):
        yield from play(s, m, item, pos, "")
    s.post("/System/Configuration", conf)
    yield "après arrêt: Resume/NextUp", 200, resume_state(s, m, uid)
    st, _, _ = s.post(f"/UserPlayedItems/{ep}?userId={uid}")
    yield "marquer vu S1E1", st, userdata(s, ep, uid)
    yield "après vu: Resume/NextUp", 200, resume_state(s, m, uid)
    st, _, _ = s.call("DELETE", f"/UserPlayedItems/{ep}?userId={uid}")
    yield "marquer non vu S1E1", st, userdata(s, ep, uid)
    s.call("DELETE", f"/UserPlayedItems/{film}?userId={uid}")


def sc_userdata(s, m, pw):
    uid, film = m.user_id, m.id_of("Movie:Bravo")
    for step, method, path in (("favori", "POST", f"/UserFavoriteItems/{film}"), ("retirer favori", "DELETE", f"/UserFavoriteItems/{film}"),
                               ("note j'aime", "POST", f"/UserItems/{film}/Rating?likes=true"),
                               ("retirer note", "DELETE", f"/UserItems/{film}/Rating"),
                               ("vu", "POST", f"/UserPlayedItems/{film}"), ("non vu", "DELETE", f"/UserPlayedItems/{film}")):
        st, _, r = s.call(method, path + ("&" if "?" in path else "?") + f"userId={uid}", body=b"" if method == "POST" else None)
        yield step, st, {"réponse": pick(r, "Played", "IsFavorite", "Likes"), "relu": userdata(s, film, uid)}


def sc_playlists(s, m, pw):
    uid = m.user_id
    a, b, e = m.id_of("Movie:Alpha"), m.id_of("Movie:Bravo"), m.id_of("Episode:Foxtrot:S1E1")
    st, _, r = s.post("/Playlists", {"Name": "Fid PL", "Ids": [a], "UserId": uid, "MediaType": "Video"})
    pl = (r or {}).get("Id") if isinstance(r, dict) else None
    yield "créer", st, sorted(r) if isinstance(r, dict) else None
    if not pl:
        return
    items = lambda: (lambda r: [pick(i, "Id") for i in (r or {}).get("Items", [])] if isinstance(r, dict) else r)(
        s.get(f"/Playlists/{pl}/Items?userId={uid}")[2])
    st, _, _ = s.post(f"/Playlists/{pl}/Items?ids={b},{e}&userId={uid}")
    yield "ajouter", st, items()
    _, _, r = s.get(f"/Playlists/{pl}/Items?userId={uid}")
    entries = [i.get("PlaylistItemId") for i in (r or {}).get("Items", [])] if isinstance(r, dict) else []
    st, _, _ = s.post(f"/Playlists/{pl}/Items/{entries[-1]}/Move/0") if entries else (None, 0, 0)
    yield "déplacer le dernier en tête", st, items()
    st, _, _ = s.call("DELETE", f"/Playlists/{pl}/Items?entryIds={entries[0]}") if entries else (None, 0, 0)
    yield "retirer", st, items()
    st, _, _ = s.call("DELETE", f"/Items/{pl}")
    yield "supprimer", st, s.get(f"/Playlists/{pl}")[0]


def sc_collections(s, m, pw):
    uid, a, b = m.user_id, m.id_of("Movie:Alpha"), m.id_of("Movie:Bravo")
    st, _, r = s.post(f"/Collections?name=Fid%20Coll&ids={a}")
    c = (r or {}).get("Id") if isinstance(r, dict) else None
    yield "créer", st, sorted(r) if isinstance(r, dict) else None
    if not c:
        return
    content = lambda: sorted(ids(s.get(f"/Items?ParentId={c}&userId={uid}")[2]) or [])
    st, _, _ = s.post(f"/Collections/{c}/Items?ids={b}")
    yield "ajouter", st, content()
    st, _, _ = s.call("DELETE", f"/Collections/{c}/Items?ids={b}")
    yield "retirer", st, content()
    time.sleep(3)  # Jellyfin refreshes a collection after each change; a delete racing that refresh is undone
    st, _, _ = s.call("DELETE", f"/Items/{c}")
    yield "supprimer", st, s.get(f"/Items/{c}?userId={uid}")[0]


def sc_prefs(s, m, pw):
    uid = m.user_id
    url = f"/DisplayPreferences/usersettings?userId={uid}&client=emby"
    _, _, d = s.get(url)
    d = dict(d or {}, SortBy="SortName", CustomPrefs=dict((d or {}).get("CustomPrefs") or {}, fid="1"))
    st, _, _ = s.post(url, d)
    yield "préférences d'affichage", st, pick(s.get(url)[2], "SortBy", "CustomPrefs", "Client")
    _, _, me = s.get("/Users/Me")
    old = (me or {}).get("Configuration") or {}
    st, _, _ = s.post(f"/Users/Configuration?userId={uid}", dict(old, AudioLanguagePreference="fre", SubtitleMode="Always"))
    yield "configuration utilisateur", st, pick((s.get("/Users/Me")[2] or {}).get("Configuration"), "AudioLanguagePreference", "SubtitleMode")
    s.post(f"/Users/Configuration?userId={uid}", old)


def sc_quickconnect(s, m, pw):
    anon = Server(s.name, s.base, device="qc")
    st, _, r = s.get("/QuickConnect/Enabled")
    yield "activé", st, r
    st, _, r = anon.post("/QuickConnect/Initiate")
    yield "initier", st, sorted(r) if isinstance(r, dict) else None
    if not isinstance(r, dict):
        return
    st, _, a = s.post(f"/QuickConnect/Authorize?code={r.get('Code')}&userId={m.user_id}")
    yield "autoriser", st, a
    st, _, c = anon.get(f"/QuickConnect/Connect?secret={quote(r.get('Secret', ''))}")
    yield "état", st, pick(c, "Authenticated")
    st, _, t = anon.post("/Users/AuthenticateWithQuickConnect", {"Secret": r.get("Secret")})
    yield "connexion", st, sorted(t) if isinstance(t, dict) else None


def sc_sessions(s, m, pw):
    st, _, _ = s.post("/Sessions/Capabilities/Full", {"PlayableMediaTypes": ["Video"], "SupportedCommands": ["DisplayMessage", "SetVolume"],
                                                      "SupportsMediaControl": True})
    _, _, r = s.get(f"/Sessions?deviceId=fid-{s.device}")
    me = (r or [{}])[0] if isinstance(r, list) else {}
    yield "capacités", st, pick(me, "Client", "DeviceName", "SupportsRemoteControl", "PlayableMediaTypes", "SupportedCommands", "UserName")
    sid = me.get("Id")
    st, _, _ = s.post(f"/Sessions/{sid}/Message", {"Header": "fid", "Text": "fid", "TimeoutMs": 1000})
    yield "message", st, None
    st, _, _ = s.post(f"/Sessions/{sid}/Playing/Pause")
    yield "commande pause", st, None
    st, _, _ = s.post("/SyncPlay/New", {"GroupName": "fid"})
    _, _, g = s.get("/SyncPlay/List")
    yield "SyncPlay créer", st, [pick(x, "GroupName", "State", "Participants") for x in g] if isinstance(g, list) else g
    st, _, _ = s.post("/SyncPlay/Leave")
    _, _, g = s.get("/SyncPlay/List")
    yield "SyncPlay quitter", st, g


def sc_edit(s, m, pw):
    uid, b = m.user_id, m.id_of("Movie:Bravo")
    _, _, it = s.get(f"/Items/{b}?userId={uid}")
    st, _, _ = s.post(f"/Items/{b}", dict(it or {}, Overview="fid overview", Tags=["fid"], OfficialRating="PG"))
    yield "éditer", st, pick(s.get(f"/Items/{b}?userId={uid}")[2], "Name", "Overview", "Tags", "OfficialRating", "LockedFields")
    s.post(f"/Items/{b}", it or {})  # the reference keeps an item across runs (its id comes from its path)
    st, _, _ = s.post(f"/Items/{b}/Images/Primary", PNG, headers={"Content-Type": "image/png"})
    images = lambda: [pick(i, "ImageType", "Width", "Height") for i in s.get(f"/Items/{b}/Images")[2] or []]
    yield "envoyer image", st, images()
    st, _, _ = s.call("DELETE", f"/Items/{b}/Images/Primary")
    yield "supprimer image", st, images()


def sc_library(s, m, pw):
    root = "/fidelite-media" if s.name == "ref" else "/media"
    names = lambda: sorted((v["Name"], v.get("CollectionType")) for v in s.get("/Library/VirtualFolders")[2] or []
                           if v["Name"].startswith("Fid"))  # the reference also holds the owner's libraries
    st, _, _ = s.post(f"/Library/VirtualFolders?name=Fid%20Extra&collectionType=movies&paths={quote(root + '/films')}&refreshLibrary=false",
                      {"LibraryOptions": {"EnableRealtimeMonitor": False}})
    yield "ajouter bibliothèque", st, names()
    st, _, _ = s.call("DELETE", "/Library/VirtualFolders?name=Fid%20Extra&refreshLibrary=false")
    yield "supprimer bibliothèque", st, names()
    st, _, _ = s.post("/Library/Refresh")
    yield "scanner", st, None
    _, _, tasks = s.get("/ScheduledTasks?isHidden=false")
    yield "tâches planifiées", 200, sorted(t.get("Key") for t in tasks or [])
    task = next((t["Id"] for t in tasks or [] if t.get("Key") == "RefreshLibrary"), None)
    st, _, _ = s.post(f"/ScheduledTasks/Running/{task}")
    yield "lancer RefreshLibrary", st, None


def sc_delete(s, m, pw):
    e, uid = m.id_of("Episode:Foxtrot:S1E3"), m.user_id
    st, _, _ = s.call("DELETE", f"/Items/{e}")
    yield "supprimer S1E3 sans le droit", st, s.get(f"/Items/{e}?userId={uid}")[0]
    _, _, me = s.get("/Users/Me")
    policy = me["Policy"]
    st, _, _ = s.post(f"/Users/{uid}/Policy", dict(policy, EnableContentDeletion=True))
    yield "accorder EnableContentDeletion", st, (s.get("/Users/Me")[2] or {}).get("Policy", {}).get("EnableContentDeletion")
    st, _, _ = s.call("DELETE", f"/Items/{e}")
    yield "supprimer S1E3", st, s.get(f"/Items/{e}?userId={uid}")[0]
    s.post(f"/Users/{uid}/Policy", policy)


def sc_livetv(s, m, pw):
    st, _, r = s.get("/LiveTv/Info")
    yield "info (aucune source)", st, pick(r, "IsEnabled", "Services")


SCENARIOS = [("connexion", sc_auth), ("lecture et reprise", sc_playback), ("données utilisateur", sc_userdata),
             ("listes de lecture", sc_playlists), ("collections", sc_collections), ("préférences", sc_prefs),
             ("Quick Connect", sc_quickconnect), ("sessions et SyncPlay", sc_sessions), ("édition", sc_edit),
             ("bibliothèques et tâches", sc_library), ("Live TV", sc_livetv), ("suppression", sc_delete)]


def cursor_model(step, state, m):
    """larafin's NextUp/Resume model (docs/PROGRESS.md): one cursor per (user, series).
    After stopping S1E1 at 12 s: Resume holds S1E1 at its position, NextUp hides Foxtrot (last episode not finished).
    After marking S1E1 played: both show S1E2. Films in Resume follow Jellyfin. Returns the broken expectations."""
    key = lambda i: m.ids.get(i["Id"].replace("-", "").lower(), "?")
    res, nxt = [key(i) for i in state["Resume"]["Items"]], [key(i) for i in state["NextUp"]["Items"]]
    eps = [k for k in res if k.startswith("Episode:Foxtrot")]
    want = {"après arrêt": (["Episode:Foxtrot:S1E1"], [], "Movie:Alpha" in res),
            "après vu": (["Episode:Foxtrot:S1E2"], ["Episode:Foxtrot:S1E2"], True)}
    for prefix, (w_res, w_next, film_ok) in want.items():
        if step.startswith(prefix):
            bad = [] if eps == w_res else [f"Resume épisodes {eps} au lieu de {w_res}"]
            bad += [] if nxt == w_next else [f"NextUp {nxt} au lieu de {w_next}"]
            return bad + ([] if film_ok else ["Alpha arrêté à 10 s absent de Resume"])
    return []


def main():
    ref, lf = servers("actions")
    from fid import IdMap
    maps = {s.name: IdMap(s) for s in (ref, lf)}
    with open(os.path.join(DATA, "secrets", "bench.pass"), encoding="utf-8") as f:
        pw = f.read().strip()
    rules, results = load_rules(), []
    for cat, sc in SCENARIOS:
        runs = {s.name: list(sc(s, maps[s.name], pw)) for s in (ref, lf)}
        for n, (a, b) in enumerate(zip(runs["ref"], runs["lf"])):
            name = f"{cat}: {a[0]}"
            gaps = []
            if a[1] != b[1]:
                cls, why = classify(rules, name, "$status")
                gaps.append({"path": "$status", "kind": "statut", "ref": a[1], "lf": b[1], "class": cls, "why": why})
            else:
                seen = set()
                for path, kind, x, y in diff(normalize(a[2], maps["ref"]), normalize(b[2], maps["lf"])):
                    cls, why = classify(rules, name, path, x, y)
                    if cls == "ecart":
                        cls, why = classify(rules, name, generic(path), x, y)
                    if (generic(path), cls) not in seen:
                        seen.add((generic(path), cls))
                        gaps.append({"path": generic(path), "kind": kind, "ref": x, "lf": y, "class": cls, "why": why})
            if "Resume/NextUp" in a[0]:
                gaps += [{"path": "$modèle", "kind": "modèle du curseur", "ref": None, "lf": msg, "class": "ecart",
                          "why": "docs/PROGRESS.md: Reprendre et À suivre par série"} for msg in cursor_model(a[0], b[2], maps["lf"])]
            real = [g for g in gaps if g["class"] == "ecart"]
            score = 100 if not real else 0 if any(g["path"] == "$status" for g in real) else max(10, 100 - 20 * len(real))
            results.append({"volet": "actions", "category": cat, "case": name, "status": [a[1], b[1]], "score": score, "gaps": gaps})
        if len(runs["ref"]) != len(runs["lf"]):
            results.append({"volet": "actions", "category": cat, "case": f"{cat}: scénario interrompu", "score": 0,
                            "status": [len(runs["ref"]), len(runs["lf"])],
                            "gaps": [{"path": "$étapes", "kind": "longueur", "ref": len(runs["ref"]), "lf": len(runs["lf"]),
                                      "class": "ecart", "why": "a step failed on one side only"}]})
        print(f"{cat}: {[r['score'] for r in results if r['category'] == cat]}", file=sys.stderr)
    json.dump(results, sys.stdout, ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
