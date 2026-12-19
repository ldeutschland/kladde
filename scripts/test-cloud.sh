set -eu
relay_only="expired_session watching_device quick_sync_pushes does_not_hear new_account older_copy remembers_a_mark incompatible_run key_change_is_refused"
skips=""
for name in $relay_only; do skips="$skips --skip $name"; done
KLADDE_TEST_BACKEND=cloud cargo test --locked -p kladde-sync --features loopback-test,cloud-fake --test engine -- --ignored $skips
cargo test --locked -p kladde-sync --features cloud-fake --lib cloud
