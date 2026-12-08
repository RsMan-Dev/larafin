#!/usr/bin/env bash
# One command for the whole fidelity bench.
# needs: a larafin server on $FID_LF_URL (fresh database, MEDIA_ROOT=$FID_DATA/media), the reference on $FID_REF_URL,
#        FID_REF_ADMIN_KEY_FILE (admin token of the reference), FFMPEG/FFPROBE, LARAFIN_ROUTES (larafin's src/jellyfin/routes.rs).
# env FID_KEEP=1 leaves the bench user and libraries on the reference.
set -euo pipefail
cd "$(dirname "$0")"
DATA=${FID_DATA:-storage/fidelity}
python3 media.py "$DATA/media"
python3 setup.py up
python3 reads.py "${LARAFIN_ROUTES:?path of larafin src/jellyfin/routes.rs}" > "$DATA/reads.json"
python3 streams.py > "$DATA/streams.json"
python3 actions.py > "$DATA/actions.json"   # last: it deletes an episode
python3 report.py . "$DATA/reads.json" "$DATA/streams.json" "$DATA/actions.json"
[ -n "${FID_KEEP:-}" ] || python3 setup.py down
