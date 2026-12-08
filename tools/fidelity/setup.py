#!/usr/bin/env python3
"""Prepare (or tear down) the bench user and the synthetic libraries on both servers.

usage: setup.py up | down
env: FID_REF_ADMIN_KEY_FILE  file holding an admin token of the reference Jellyfin (never printed)
     FID_DATA                data dir (media/, secrets/), default storage/fidelity
     FID_REF_CONTAINER       docker container of the reference, default larafin-jfref
"""
import os
import secrets
import subprocess
import sys
import time
from urllib.parse import quote

from fid import DATA, LF_URL, REF_URL, Server

USER = "fidbench"
CONTAINER = os.environ.get("FID_REF_CONTAINER", "larafin-jfref")
REF_MEDIA = "/fidelite-media"
LIBS = [("Fid Films", "movies", "films"), ("Fid Series", "tvshows", "series")]
SECRETS = os.path.join(DATA, "secrets")
# no internet metadata, no images, nothing written next to the media: both servers see only the files
OPTIONS = {"EnableRealtimeMonitor": False, "EnableInternetProviders": False, "SaveLocalMetadata": False,
           "EnableChapterImageExtraction": False, "ExtractChapterImagesDuringLibraryScan": False,
           "EnableTrickplayImageExtraction": False, "ExtractTrickplayImagesDuringLibraryScan": False,
           "MetadataSavers": [], "DisabledLocalMetadataReaders": [],
           "TypeOptions": [{"Type": t, "MetadataFetchers": [], "ImageFetchers": []}
                           for t in ("Movie", "Series", "Season", "Episode")]}


def secret(name, make=None):
    path = os.path.join(SECRETS, name)
    if not os.path.exists(path) and make:
        os.makedirs(SECRETS, mode=0o700, exist_ok=True)
        with open(os.open(path, os.O_WRONLY | os.O_CREAT, 0o600), "w") as f:
            f.write(make())
    with open(path, encoding="utf-8") as f:
        return f.read().strip()


def login(base, password):
    s = Server("x", base)
    st, _, r = s.post("/Users/AuthenticateByName", {"Username": USER, "Pw": password})
    assert st == 200, f"login {base}: HTTP {st}"
    return r["AccessToken"]


def add_libs(srv, root):
    _, _, have = srv.get("/Library/VirtualFolders")
    names = {v["Name"] for v in have or []}
    for name, kind, sub in LIBS:
        if name not in names:
            st, _, _ = srv.post(f"/Library/VirtualFolders?name={quote(name)}&collectionType={kind}"
                                f"&paths={quote(root + '/' + sub)}&refreshLibrary=true", {"LibraryOptions": OPTIONS})
            assert st in (200, 204), f"{srv.name} add library {name}: HTTP {st}"
    _, _, have = srv.get("/Library/VirtualFolders")
    return [v["ItemId"] for v in have if v["Name"] in {n for n, _, _ in LIBS}]


def wait_scan(srv, want=8, limit=300):
    for _ in range(limit // 3):
        _, _, r = srv.get("/Items?Recursive=true&IncludeItemTypes=Movie,Episode&Fields=Path")
        # an episode still being probed has no IndexNumber yet
        if isinstance(r, dict) and r.get("TotalRecordCount", 0) >= want and all(
                i.get("IndexNumber") for i in r["Items"] if i["Type"] == "Episode"):
            return
        time.sleep(3)
    raise SystemExit(f"{srv.name}: scan did not finish ({want} items expected)")


def up():
    password = secret("bench.pass", lambda: secrets.token_urlsafe(18))
    # reference: media copied into the container, user restricted to the bench libraries
    # copied over whatever an interrupted run left there, which may miss the file actions.py deletes
    subprocess.run(["docker", "exec", "-u", "0", CONTAINER, "mkdir", "-p", REF_MEDIA], check=True)
    subprocess.run(["docker", "cp", os.path.join(DATA, "media") + "/.", f"{CONTAINER}:{REF_MEDIA}"], check=True)
    admin = Server("ref", REF_URL, secret_file(os.environ["FID_REF_ADMIN_KEY_FILE"]))
    lib_ids = add_libs(admin, REF_MEDIA)
    _, _, users = admin.get("/Users")
    user = next((u for u in users if u["Name"] == USER), None)
    if not user:
        st, _, user = admin.post("/Users/New", {"Name": USER, "Password": password})
        assert st == 200, f"ref create user: HTTP {st}"
    policy = dict(user["Policy"], IsAdministrator=True, EnableAllFolders=False, EnabledFolders=lib_ids)
    st, _, _ = admin.post(f"/Users/{user['Id']}/Policy", policy)
    assert st in (200, 204), f"ref policy: HTTP {st}"
    # larafin: fresh instance, the wizard creates the bench user as its administrator
    lf = Server("lf", LF_URL)
    _, _, pub = lf.get("/System/Info/Public")
    if not pub.get("StartupWizardCompleted"):
        lf.post("/Startup/Configuration", {"UICulture": "en-US", "MetadataCountryCode": "US", "PreferredMetadataLanguage": "en"})
        lf.get("/Startup/User")
        lf.post("/Startup/User", {"Name": USER, "Password": password})
        lf.post("/Startup/Complete")
    for side, base in (("ref", REF_URL), ("lf", LF_URL)):
        path = os.path.join(SECRETS, f"{side}.token")
        with open(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
            f.write(login(base, password))
    ref, lf = (Server(n, b, secret(f"{n}.token")) for n, b in (("ref", REF_URL), ("lf", LF_URL)))
    # same culture on both sides, before the first scan: season names are fixed when the scan creates them
    _, _, rc = ref.get("/System/Configuration")
    _, _, lc = lf.get("/System/Configuration")
    lf.post("/System/Configuration", dict(lc, **{k: rc[k] for k in ("UICulture", "MetadataCountryCode", "PreferredMetadataLanguage")}))
    lf_libs = add_libs(lf, "/media")  # larafin shows its MEDIA_ROOT as /media
    # same folder restriction as the reference user, or Policy.EnableAllFolders/EnabledFolders differ on every user route
    _, _, me = lf.get("/Users/Me")
    st, _, _ = lf.post(f"/Users/{me['Id']}/Policy", dict(me["Policy"], EnableAllFolders=False, EnabledFolders=lf_libs))
    assert st in (200, 204), f"lf policy: HTTP {st}"
    for srv in (ref, lf):  # files regenerated since the last run (actions.py deletes one)
        srv.post("/Library/Refresh")
    wait_scan(ref)
    wait_scan(lf)
    print("ready")


def secret_file(path):
    with open(path, encoding="utf-8") as f:
        return f.read().strip()


def down():
    admin = Server("ref", REF_URL, secret_file(os.environ["FID_REF_ADMIN_KEY_FILE"]))
    for name, _, _ in LIBS:
        admin.call("DELETE", f"/Library/VirtualFolders?name={quote(name)}&refreshLibrary=false")
    _, _, users = admin.get("/Users")
    for u in users or []:
        if u["Name"] == USER:
            admin.call("DELETE", f"/Users/{u['Id']}")
    # collections outlive their members' library: a leftover "Fid" one would show on the next run's film
    _, _, sets = admin.get("/Items?IncludeItemTypes=BoxSet&Recursive=true&searchTerm=Fid")
    for b in (sets or {}).get("Items", []):
        if b["Name"].startswith("Fid"):
            admin.call("DELETE", f"/Items/{b['Id']}")
    subprocess.run(["docker", "exec", "-u", "0", CONTAINER, "rm", "-rf", REF_MEDIA])
    admin.post("/Library/Refresh")  # removed libraries leave their items behind until a scan finds the files gone
    print("reference cleaned")


if __name__ == "__main__":
    {"up": up, "down": down}[sys.argv[1]]()
