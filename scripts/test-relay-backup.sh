set -eu
binary=${1:?Pass the relay binary}
work=${2:?Pass a private work folder}
: "${DATABASE_URL:?}" "${BLOB_DIR:?}" "${OPAQUE_SETUP_FILE:?}" "${LISTEN_ADDR:?}"
backup="$work/backup"
pg() {
  tool=$1
  shift
  if [ -n "${KLADDE_PG_TEST_CONTAINER:-}" ]; then
    docker exec -i "$KLADDE_PG_TEST_CONTAINER" "$tool" -U postgres -d postgres "$@"
  else
    "$tool" -d "$DATABASE_URL" "$@"
  fi
}
mkdir -p "$backup"
before=$("$binary" check-blobs)
pg pg_dump --format=custom > "$backup/database.dump"
cp "$OPAQUE_SETUP_FILE" "$backup/opaque.setup"
"$binary" mirror-blobs "$BLOB_DIR" "$backup/blobs"
case "$("$binary" mirror-blobs "$BLOB_DIR" "$backup/blobs")" in *" copied=0 "*" removed=0 "*) ;; *) exit 1 ;; esac
test -n "$(find "$backup/blobs" -type f | head -n 1)"
pg psql -v ON_ERROR_STOP=1 -q -c "DELETE FROM blobs; DELETE FROM accounts"
rm -rf "$BLOB_DIR" "$OPAQUE_SETUP_FILE"
pg pg_restore --clean --if-exists --no-owner --single-transaction --exit-on-error < "$backup/database.dump"
cp "$backup/opaque.setup" "$OPAQUE_SETUP_FILE"
"$binary" mirror-blobs "$backup/blobs" "$BLOB_DIR"
after=$("$binary" check-blobs)
test "$before" = "$after"
diff -r "$backup/blobs" "$BLOB_DIR"
lost=$(find "$BLOB_DIR" -type f | head -n 1)
shelf=$(dirname "$lost")
stray=$(basename "$shelf")$(uuidgen | tr '[:upper:]' '[:lower:]' | cut -c3-)
rm "$lost"
printf stray > "$shelf/$stray"
if "$binary" check-blobs; then exit 1; fi
"$binary" check-blobs repair | grep -q " missing=1 stray=1 result=repaired"
"$binary" check-blobs | grep -q " missing=0 stray=0 result=clean"
test ! -e "$shelf/$stray"
"$binary" > "$work/restored.log" 2>&1 &
restored=$!
trap 'kill "$restored" 2>/dev/null || true' EXIT
for i in $(seq 1 80); do
  if curl -fsS "http://$LISTEN_ADDR/health" -o /dev/null 2>/dev/null; then break; fi
  sleep .25
done
curl -fsS "http://$LISTEN_ADDR/health" -o /dev/null
kill -TERM "$restored"
wait "$restored"
grep -q "^listening on $LISTEN_ADDR " "$work/restored.log"
grep -q "^stopped$" "$work/restored.log"
