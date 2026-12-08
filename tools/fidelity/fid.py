"""Shared helpers of the fidelity bench: HTTP client, id pairing, JSON normalisation and diff.

Secrets never live in the repo: tokens are read from the files named by FID_REF_TOKEN_FILE / FID_LF_TOKEN_FILE
(written by setup.py under $FID_DATA/secrets). Nothing here prints a token.
"""
import json
import os
import re
import urllib.error
import urllib.request

DATA = os.environ.get("FID_DATA", "storage/fidelity")
REF_URL = os.environ.get("FID_REF_URL", "http://127.0.0.1:18096")
LF_URL = os.environ.get("FID_LF_URL", "http://127.0.0.1:18877")
SECRET_RE = re.compile(r"(api_key=|ApiKey=|Token=|AccessToken\"?:\s*\"?|postgres://)[^&\"\s,]*", re.I)
GUID_RE = re.compile(r"\b[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}", re.I)  # no closing \b: a user data key glues a suffix to the series id


def scrub(text):
    """Remove anything that looks like a credential from a string meant for a report."""
    return SECRET_RE.sub(lambda m: m.group(1) + "<redacted>", str(text))


class Server:
    def __init__(self, name, base, token=None, device="fidelity"):
        self.name, self.base, self.token, self.device = name, base.rstrip("/"), token, device

    def auth(self):
        a = f'MediaBrowser Client="Fidelity", Device="{self.device}", DeviceId="fid-{self.device}", Version="1.0"'
        return a + (f', Token="{self.token}"' if self.token else "")

    def call(self, method, path, body=None, headers=None, raw=False, timeout=60):
        """Return (status, headers dict, parsed JSON | bytes | None). Never raises on HTTP errors."""
        data = None
        h = {"Authorization": self.auth()}
        if isinstance(body, (bytes, bytearray)):
            data = bytes(body)
        elif body is not None:
            data, h["Content-Type"] = json.dumps(body).encode(), "application/json"
        h.update(headers or {})
        req = urllib.request.Request(self.base + path, data=data, headers=h, method=method)
        try:
            resp = urllib.request.urlopen(req, timeout=timeout)
        except urllib.error.HTTPError as e:
            resp = e
        except Exception as e:  # timeout, refused: a result, not a crash
            return None, {}, f"{type(e).__name__}"
        with resp:
            payload = resp.read()
            hdrs = {k.lower(): v for k, v in resp.headers.items()}
            status = resp.status if hasattr(resp, "status") else resp.code
        if raw:
            return status, hdrs, payload
        if "json" in hdrs.get("content-type", "") and payload:
            try:
                return status, hdrs, json.loads(payload)
            except ValueError:
                return status, hdrs, payload
        return status, hdrs, payload or None

    def get(self, path, **kw):
        return self.call("GET", path, **kw)

    def post(self, path, body=None, **kw):
        return self.call("POST", path, body=body if body is not None else b"", **kw)


def servers(device="fidelity"):
    """The two servers, logged in as the bench user (tokens from files outside the repo)."""
    def tok(var, default):
        with open(os.environ.get(var, default), encoding="utf-8") as f:
            return f.read().strip()
    return (Server("ref", REF_URL, tok("FID_REF_TOKEN_FILE", f"{DATA}/secrets/ref.token"), device),
            Server("lf", LF_URL, tok("FID_LF_TOKEN_FILE", f"{DATA}/secrets/lf.token"), device))


def item_key(it):
    """Server-independent name of an item: what pairs ids across the two servers."""
    t = it.get("Type", "")
    if t == "Episode":
        return f"Episode:{it.get('SeriesName')}:S{it.get('ParentIndexNumber')}E{it.get('IndexNumber')}"
    if t == "Season":
        return f"Season:{it.get('SeriesName')}:{it.get('IndexNumber')}"
    return f"{t}:{re.sub(r' [(][0-9]{4}[)]$', '', it.get('Name') or '')}"


class IdMap:
    """id (dashless, lower) -> key, built per server from everything the bench user can see."""

    def __init__(self, srv):
        self.ids = {}
        _, _, me = srv.get("/Users/Me")
        self.user_id = me["Id"]
        self.add(me["Id"], "User:bench")
        _, _, views = srv.get(f"/UserViews?userId={self.user_id}")
        for v in views.get("Items", []):
            self.add(v["Id"], f"View:{v['Name']}")
        _, _, items = srv.get(f"/Items?userId={self.user_id}&Recursive=true&Fields=Path,MediaSources,ParentId")
        for it in items.get("Items", []):
            self.add(it["Id"], item_key(it))
            for ms in it.get("MediaSources") or []:
                self.add(ms["Id"], item_key(it))
        # the physical library folders: the reference lists them in a recursive query, larafin only resolves them by id
        for pid in {it["ParentId"] for it in items.get("Items", []) if it.get("ParentId")}:
            if pid.replace("-", "").lower() not in self.ids:
                st, _, folder = srv.get(f"/Items/{pid}?userId={self.user_id}")
                if st == 200 and folder.get("Type") == "Folder":
                    self.add(pid, item_key(folder))
        self.by_key = {k: i for i, k in self.ids.items()}

    def add(self, i, key):
        self.ids[i.replace("-", "").lower()] = key

    def id_of(self, key):
        return self.by_key.get(key)

    def first(self, prefix):
        return next((i for k, i in sorted(self.by_key.items()) if k.startswith(prefix)), None)


VOLATILE = re.compile(r"^(Date\w*|LastActivityDate|LastPlayedDate|LastLoginDate|LastPlaybackCheckIn|Etag|ETag|ServerId|"
                      r"PlaySessionId|AccessToken|LiveStreamId|ImageTags|BackdropImageTags|ParentBackdropImageTags|"
                      r"ImageBlurHashes|SeriesPrimaryImageTag|ParentThumbImageTag|ParentPrimaryImageTag|"
                      r"PrimaryImageTag|ChannelPrimaryImageTag|AlbumPrimaryImageTag|PremiereDate)$")


def normalize(v, idmap, key=None):
    """Ids -> pairing keys, volatile values -> '<v>', dict keys sorted. Ordered lists stay ordered."""
    if isinstance(v, dict):
        out = {}
        for k in sorted(v):
            if VOLATILE.match(k):
                out[k] = "<v>" if v[k] not in (None, [], {}) else v[k]
            else:
                out[k] = normalize(v[k], idmap, k)
        return out
    if isinstance(v, list):
        return [normalize(x, idmap, key) for x in v]
    if isinstance(v, str):
        s = GUID_RE.sub(lambda m: "<" + idmap.ids.get(m.group(0).replace("-", "").lower(), "id?") + ">", v)
        return SECRET_RE.sub(lambda m: m.group(1) + "<t>", s)
    return v


def diff(a, b, path="$", out=None):
    """Structural diff of two normalised documents: list of (path, kind, ref value, lf value)."""
    out = [] if out is None else out
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in b:
                out.append((f"{path}.{k}", "manque", short(a[k]), None))
            elif k not in a:
                out.append((f"{path}.{k}", "en trop", None, short(b[k])))
            else:
                diff(a[k], b[k], f"{path}.{k}", out)
    elif isinstance(a, list) and isinstance(b, list) and (a or b) and all(isinstance(x, dict) and "Id" in x for x in a + b):
        # items pair by their (normalised) Id, so one missing item does not shift every later comparison
        ia, ib = {x["Id"]: x for x in a}, {x["Id"]: x for x in b}
        for i in ia.keys() - ib.keys():
            out.append((f"{path}[]", "élément manquant", i, None))
        for i in ib.keys() - ia.keys():
            out.append((f"{path}[]", "élément en trop", None, i))
        common = [i for i in ia if i in ib]
        if common != [i for i in ib if i in ia]:
            out.append((f"{path}[]", "ordre", short(common), short([i for i in ib if i in ia])))
        for i in common:
            diff(ia[i], ib[i], f"{path}[{i}]", out)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append((f"{path}[]", "longueur", len(a), len(b)))
        for n, (x, y) in enumerate(zip(a, b)):
            diff(x, y, f"{path}[{n}]", out)
    elif type(a) is not type(b) and not (isinstance(a, (int, float)) and isinstance(b, (int, float))):
        out.append((path, "type", short(a), short(b)))
    elif a != b:
        out.append((path, "valeur", short(a), short(b)))
    return out


def short(v, n=80):
    s = json.dumps(v, ensure_ascii=False) if not isinstance(v, str) else v
    return scrub(s if len(s) <= n else s[:n] + "...")


def generic(path):
    """$.Items[3].UserData.Played -> $.Items[].UserData.Played, to count one gap once per route."""
    return re.sub(r"\[[^\]]*\]", "[]", path)


def load_rules(path=os.path.join(os.path.dirname(__file__), "rules.json")):
    with open(path, encoding="utf-8") as f:
        return [(re.compile(r["route"]), re.compile(r["path"]), r["class"], r.get("why", ""), r.get("tol"),
                 re.compile(r["value"]) if "value" in r else None) for r in json.load(f)]


def classify(rules, route, path, a=None, b=None):
    """'attendu larafin' | 'bruit' | 'ecart', with the reason of the matching rule.
    A rule with "value" only matches when the ref or lf value matches that regex.
    A rule with "tol" only matches two numbers within that relative distance (5 % of ffprobe drift, not 384 kb/s vs 7 Mb/s)."""
    for r_route, r_path, cls, why, tol, r_val in rules:
        if r_route.search(route) and r_path.search(path):
            if r_val and not (r_val.search(str(a)) or r_val.search(str(b))):
                continue
            if tol is not None:
                try:
                    x, y = float(a), float(b)
                except (TypeError, ValueError):
                    continue
                if abs(x - y) > tol * max(abs(x), abs(y), 1):
                    continue
            return cls, why
    return "ecart", ""
