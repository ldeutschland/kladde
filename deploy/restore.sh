set -eu
usage="Usage: sh restore.sh <backup folder> replace-server-data"
source=${1:?$usage}
if [ "${2:-}" != replace-server-data ]; then echo "$usage" >&2; exit 2; fi
source=$(cd "$source" && pwd)
if [ ! -s "$source/database.dump" ] || [ ! -e "$source/opaque.setup" ] || [ ! -d "$source/blobs" ]; then echo "Incomplete backup folder" >&2; exit 1; fi
cd "$(dirname "$0")"
docker compose up -d --wait postgres
docker compose stop relay
docker compose exec -T postgres pg_restore -U kladde -d kladde --clean --if-exists --no-owner --single-transaction --exit-on-error < "$source/database.dump"
docker compose run --rm -T --volume "$source:/backup:ro" --entrypoint cp upkeep /backup/opaque.setup /data/opaque.setup
docker compose run --rm -T --volume "$source:/backup:ro" upkeep mirror-blobs /backup/blobs /data/blobs
docker compose run --rm -T --entrypoint chown upkeep -R 10001:10001 /data
docker compose run --rm -T relay check-blobs repair
docker compose up -d
