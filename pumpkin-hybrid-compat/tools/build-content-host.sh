#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 ]]; then
    printf 'Uso: bash tools/build-content-host.sh <directorio nuevo>\n' >&2
    exit 2
fi

tool_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
repo=$(git -C "$tool_dir" rev-parse --show-toplevel)
checkout=$(realpath -m -- "$1")
draft=32831d67a9861964784106e113485cc48854e8c7
compat="$checkout/pumpkin-hybrid-compat"
fixture="$compat/tests/experiments/cooking-pot-world"
target=$(realpath -m -- "${CARGO_TARGET_DIR:-$fixture/target}")

if ! git -C "$repo" cat-file -e "$draft^{commit}" 2>/dev/null; then
    git -C "$repo" fetch --no-tags --no-write-fetch-head https://github.com/Pumpkin-MC/Pumpkin.git refs/pull/3887/head >&2
fi
git -C "$repo" worktree add --detach "$checkout" "$draft" >&2
git -C "$repo" archive HEAD pumpkin-hybrid-compat | tar -x -C "$checkout"
for patch in "$compat/docs/hybrid/experiments/"{dynamic-block-chunk-properties,dynamic-block-entities,fabric-registry-sync,fabric-extended-menu,clumps-registry-draft,ordered-block-ticks,fabric-menu-content-updates,fabric-energy-component,clumps-mending-player,java-player-tracking-order,fabric-cooking-pot-components,fabric-component-wire-ids,dynamic-comparator-output,piped-console-shutdown,case-sensitive-commands,dynamic-dimensions,vanilla-dimension-generators,mining-portal-hooks,placed-feature-overrides,explicit-climate-biomes,fabric-biome-tags,fabric-biomes,fabric-density,fabric-noise-parameters,fabric-dimension-types,stronghold-cache-fallback,loot-location-dimension,fabric-block-loot,fabric-block-tags,fabric-functions,fabric-biome-replacements,fabric-biome-spawns,fabric-structure-sets}.patch; do
    git -C "$checkout" apply "$patch"
done
cp -- "$compat/Cargo.lock" "$fixture/Cargo.lock"
cargo +1.100.0 build --manifest-path "$fixture/Cargo.toml" --target-dir "$target" >&2
printf '%s\n' "$target/debug/cooking-pot-world-test"
