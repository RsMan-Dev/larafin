#!/usr/bin/env python3
"""Volet 1 - reads: replay larafin's GET routes and real client queries on both servers, diff normalised JSON.

usage: reads.py <larafin routes.rs> > reads.json
"""
import json
import re
import sys

from fid import IdMap, classify, diff, generic, load_rules, normalize, servers

# streaming, files and host-specific pages are covered elsewhere or differ by nature
SKIP = re.compile(r"stream|/hls|\.m3u8|/socket|trickplay|attachments|subtitles|/logs|backup|download|/file$|remote_search|"
                  r"/environment|/info/storage|/packages|/repositories|/plugins|splashscreen|/health|bitrate_test|"
                  r"/live_tv/live|/images/\{kind\}/\{index\}/|/user_image|/web/|branding/css")
FIX = {"kind": "Primary", "index": "0", "index?": "0", "name": "x", "key": "encoding", "year": "2001", "language": "fr"}
VARIANTS = {"film": "Movie:Alpha", "serie": "Series:Foxtrot", "saison": "Season:Foxtrot:1", "ep": "Episode:Foxtrot:S1E1"}
# what real clients send (web home and detail pages, Android TV, Findroid, Swiftfin); {x} = paired ids
CLIENT = """
/UserViews?userId={uid}&includeExternalContent=false
/UserItems/Resume?userId={uid}&Limit=12&Fields=PrimaryImageAspectRatio&ImageTypeLimit=1&EnableImageTypes=Primary,Backdrop,Thumb&EnableTotalRecordCount=false&MediaTypes=Video
/Shows/NextUp?Limit=24&Fields=PrimaryImageAspectRatio,DateCreated,Path,MediaSourceCount&UserId={uid}&ImageTypeLimit=1&EnableImageTypes=Primary,Backdrop,Banner,Thumb&EnableTotalRecordCount=false&DisableFirstEpisode=false&EnableResumable=false&EnableRewatching=false
/Items/Latest?userId={uid}&Limit=16&Fields=PrimaryImageAspectRatio,Path&ImageTypeLimit=1&EnableImageTypes=Primary,Backdrop,Thumb&ParentId={films}
/Items?SortBy=SortName,ProductionYear&SortOrder=Ascending&IncludeItemTypes=Movie&Recursive=true&Fields=PrimaryImageAspectRatio,MediaSourceCount&ImageTypeLimit=1&EnableImageTypes=Primary,Backdrop,Banner,Thumb&StartIndex=0&ParentId={films}&Limit=100&userId={uid}
/Items?SortBy=SortName&SortOrder=Ascending&IncludeItemTypes=Series&Recursive=true&Fields=PrimaryImageAspectRatio&StartIndex=0&ParentId={series}&Limit=100&userId={uid}
/Items?SortBy=DateCreated,SortName&SortOrder=Descending&IncludeItemTypes=Movie&Recursive=true&Fields=MediaSources,MediaStreams,Overview,Genres&userId={uid}
/Items?ids={film},{ep}&Fields=MediaSources,MediaStreams,Chapters,Trickplay&userId={uid}
/Items?ParentId={saison}&Fields=ItemCounts,PrimaryImageAspectRatio,CanDelete,MediaSourceCount,Overview&userId={uid}
/Items?searchTerm=fox&Recursive=true&IncludeItemTypes=Series,Episode,Movie&Limit=24&userId={uid}
/Items/Filters?userId={uid}&parentId={films}&includeItemTypes=Movie
/Items/Filters2?userId={uid}&parentId={films}&includeItemTypes=Movie
/Items/Counts?userId={uid}
/Items/{film}?userId={uid}
/Users/{uid}/Items/{film}
/Users/{uid}/Items/{ep}
/Items/{film}/Similar?userId={uid}&limit=12&fields=PrimaryImageAspectRatio,CanDelete
/Items/{ep}/Ancestors?userId={uid}
/Items/{film}/Images
/Items/{ep}/Intros?userId={uid}
/Items/{film}/ThemeMedia?userId={uid}&InheritFromParent=true
/Items/{film}/SpecialFeatures?userId={uid}
/Shows/{serie}/Seasons?userId={uid}&Fields=ItemCounts,PrimaryImageAspectRatio,CanDelete,MediaSourceCount
/Shows/{serie}/Episodes?seasonId={saison}&userId={uid}&Fields=ItemCounts,PrimaryImageAspectRatio,CanDelete,MediaSourceCount,Overview
/Shows/{serie}/Episodes?adjacentTo={ep}&userId={uid}&Fields=MediaSources
/Items/{ep}/PlaybackInfo?userId={uid}
/MediaSegments/{ep}
/Search/Hints?searchTerm=alp&userId={uid}&Limit=20
/Genres?ParentId={films}&userId={uid}&SortBy=SortName
/DisplayPreferences/usersettings?userId={uid}&client=emby
/Users/{uid}
/Users/Me
/Sessions?ControllableByUserId={uid}
/System/Info/Public
/QuickConnect/Enabled
"""


def pascal(path):
    return "/".join("".join(w[:1].upper() + w[1:] for w in seg.split("_")) for seg in path.split("/"))


def route_urls(src):
    """(template, url with {ids}) for every GET route larafin declares."""
    out = []
    for path in dict.fromkeys(re.findall(r'route\.get\("([^"]+)"', open(src, encoding="utf-8").read())):
        if SKIP.search(path):
            continue
        variants = VARIANTS if "{id}" in path and not path.startswith(("/users/{id}", "/display_preferences")) else {"": None}
        for tag in variants:
            url = re.sub(r"\{([\w?]+)\}", lambda m: {"id": "{" + (tag or "uid") + "}", "user_id": "{uid}"}.get(
                m.group(1), FIX.get(m.group(1), "x")), re.sub(r"[^/{}]+(?=/|$)", lambda m: pascal(m.group(0)), path))
            out.append((path + (f" [{tag}]" if tag else ""), url + ("&" if "?" in url else "?") + "userId={uid}"))
    return out


def fill(url, m):
    names = dict(uid=m.user_id, films=m.id_of("View:Fid Films"), series=m.id_of("View:Fid Series"),
                 **{k: m.id_of(v) for k, v in VARIANTS.items()})
    return re.sub(r"\{(\w+)\}", lambda x: names.get(x.group(1)) or "missing", url)


def scope(name, body, m, device):
    """Keep what the bench made: the reference instance also carries its owner's libraries and other runs' sessions."""
    if not isinstance(body, list):
        return body
    if name == "/library/virtual_folders":
        return [v for v in body if str(v.get("Name", "")).startswith("Fid")]
    if name == "/scheduled_tasks":
        # unknown ids all normalize to one placeholder: tasks pair by their Key (larafin's ids are tested equal to Jellyfin's)
        return [dict(t, Id=t.get("Key")) for t in body]
    if name in ("/sessions", "client /Sessions"):
        # session ids are opaque per server (a GUID there, a row id here): the bench's own session pairs by that placeholder
        return [dict(x, Id="<session>") for x in body if x.get("UserId", "").replace("-", "") == m.user_id.replace("-", "")
                and x.get("DeviceId") == f"fid-{device}"]
    return body


def main(src):
    ref, lf = servers("reads")
    maps = {s.name: IdMap(s) for s in (ref, lf)}
    rules = load_rules()
    results = []
    cases = [("client " + u.split("?")[0], u) for u in CLIENT.split()] + route_urls(src)
    for name, tpl in cases:
        side = {}
        for s in (ref, lf):
            st, hdr, body = s.get(fill(tpl, maps[s.name]))
            body = scope(name, body, maps[s.name], s.device)
            side[s.name] = (st, normalize(body, maps[s.name]) if isinstance(body, (dict, list)) and st and st < 300 else None)
        (sa, ja), (sb, jb) = side["ref"], side["lf"]
        gaps = {}
        if sa == sb and ja is not None and jb is not None:
            for path, kind, a, b in diff(ja, jb):
                if kind == "ordre" and "SortBy" not in tpl:  # no SortBy: order is not part of the contract
                    continue
                g = generic(path)
                cls, why = classify(rules, name, path, a, b)  # precise path first: rules may look at the item id
                if cls == "ecart":
                    cls, why = classify(rules, name, g, a, b)
                if (g, cls) not in gaps:
                    gaps[g, cls] = {"path": g, "kind": kind, "ref": a, "lf": b, "class": cls, "why": why}
        elif sa != sb:
            cls, why = classify(rules, name, "$status")
            gaps["$status", cls] = {"path": "$status", "kind": "statut", "ref": sa, "lf": sb, "class": cls, "why": why}
        real = [g for g in gaps.values() if g["class"] == "ecart"]
        score = 100 if not real else 0 if any(g["path"] == "$status" for g in real) else max(10, 100 - 10 * len(real))
        results.append({"volet": "lectures", "category": tpl.split("?")[0].split("/")[1], "case": name,
                        "status": [sa, sb], "score": score, "gaps": list(gaps.values())})
    json.dump(results, sys.stdout, ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main(sys.argv[1])
