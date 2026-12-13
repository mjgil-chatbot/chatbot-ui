#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
dafny=${DAFNY:-dafny}
case "$dafny" in
    /*) ;;
    */*) dafny="$PWD/$dafny" ;;
esac
case "${1:-}" in
    ''|--write) ;;
    *) printf 'Usage: %s [--write]\n' "$0" >&2; exit 2 ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$root/proof/Paging.dfy" "$work/"
(
    cd "$work"
    "$dafny" translate rs --enforce-determinism --rust-module-name=message_list::paging::generated Paging.dfy
)
target="$root/src/message_list/paging/generated.rs"
generated="$work/generated.rs"
sed 's/[[:blank:]]*$//' "$work/Paging-rust/src/Paging.rs" > "$generated"
if [[ ${1:-} == --write ]]; then
    cp "$generated" "$target"
else
    cmp "$generated" "$target"
fi
