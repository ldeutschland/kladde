set -eu
seconds=${FUZZ_SECONDS:-60}
cd "$(dirname "$0")/.."
targets=${*:-$(cargo +nightly fuzz list)}
for target in $targets; do
  set -- "fuzz/corpus/$target"
  mkdir -p "$1"
  if [ -d "fuzz/seeds/$target" ]; then set -- "$@" "fuzz/seeds/$target"; fi
  set -- "$@" -- -max_total_time="$seconds" -rss_limit_mb=2048 -malloc_limit_mb=512 -timeout=20
  if [ -f "fuzz/dicts/$target.dict" ]; then set -- "$@" "-dict=fuzz/dicts/$target.dict"; fi
  cargo +nightly fuzz run "$target" "$@"
done
