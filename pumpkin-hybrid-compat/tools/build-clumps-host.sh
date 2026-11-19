#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 ]]; then
    printf 'Uso: bash tools/build-clumps-host.sh <directorio nuevo>\n' >&2
    exit 2
fi

tool_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
repo=$(git -C "$tool_dir" rev-parse --show-toplevel)
revision=$(git -C "$repo" rev-parse HEAD)
checkout=$(realpath -m -- "$1")
compat="$checkout/pumpkin-hybrid-compat"
target="$compat/target"
patch=pumpkin-hybrid-compat/docs/hybrid/experiments/clumps-orb-migration.patch
patch_body=$(git -C "$repo" show "$revision:$patch")

# The integration patch has exact line offsets for these upstream files.
while read -r entry first remainder; do
    case "$entry" in
        diff) file="${remainder##* b/}" ;;
        index)
            if [[ $(git -C "$repo" rev-parse "$revision:$file") != "${first%%..*}" ]]; then
                printf 'Ha cambiado %s. Actualiza el parche experimental de Clumps.\n' "$file" >&2
                exit 1
            fi
            ;;
    esac
done <<< "$patch_body"

git -C "$repo" worktree add --detach "$checkout" "$revision" >&2
git -C "$checkout" apply --index --unidiff-zero - <<< "$patch_body"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/clumps-mending-player.patch"
cargo +1.100.0 rustc --locked --release --manifest-path "$compat/Cargo.toml" \
    --target-dir "$target" -p pumpkin-hybrid-host -- --cfg pumpkin_clumps_bridge >&2
printf '%s\n' "$target/release/pumpkin-hybrid-host"
