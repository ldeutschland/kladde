set -eu
target=${1:?Usage: sh backup.sh <backup folder>}
umask 077
mkdir -p "$target/blobs"
target=$(cd "$target" && pwd)
cd "$(dirname "$0")"
docker compose exec -T postgres pg_dump -U kladde -d kladde --format=custom > "$target/database.dump.next"
docker compose run --rm -T --volume "$target:/backup" --entrypoint cp upkeep /data/opaque.setup /backup/opaque.setup
docker compose run --rm -T --volume "$target:/backup" upkeep mirror-blobs /data/blobs /backup/blobs
mv "$target/database.dump.next" "$target/database.dump"
date -u +%Y-%m-%dT%H:%M:%SZ > "$target/complete"
