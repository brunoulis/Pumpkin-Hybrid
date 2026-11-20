#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 ]]; then
    printf 'Uso: bash tools/build-content-host.sh <directorio nuevo>\n' >&2
    exit 2
fi

tool_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
repo=$(git -C "$tool_dir" rev-parse --show-toplevel)
checkout=$(realpath -m -- "$1")
upstream=f38758a8654f891d66e15b30423951f1398da06e
compat="$checkout/pumpkin-hybrid-compat"
fixture="$compat/tests/experiments/cooking-pot-world"
target=$(realpath -m -- "${CARGO_TARGET_DIR:-$fixture/target}")

if ! git -C "$repo" cat-file -e "$upstream^{commit}" 2>/dev/null; then
    git -C "$repo" fetch --no-tags --no-write-fetch-head https://github.com/Pumpkin-MC/Pumpkin.git "$upstream" >&2
fi
git -C "$repo" worktree add --detach "$checkout" "$upstream" >&2
git -C "$repo" archive HEAD pumpkin-hybrid-compat | tar -x -C "$checkout"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/upstream-f38758a86.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-advancements.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-function-macros.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-structure-templates.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-carvers.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-placed-features.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-geodes.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-tree-size.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-ore-replacements.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-named-vegetation.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-simple-random.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-biased-heights.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-template-features.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-jigsaw-resources.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-jigsaw-structures.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-place-template-rotation.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-data-command-sources.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-execute-store-score.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-shared-scoreboard.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/host-test-fixtures.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-end-gateway-chunk-loading.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-forceload-tickets.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-forced-chunk-entities.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-function-returns.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-function-return-run.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-function-cursor.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-function-chunk-wait.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-execute-loaded.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-command-block-resume.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-command-minecart-resume.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-command-block-cadence.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-surface-rule-overrides.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-vanilla-carvers.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-configured-feature-overrides.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-spring-features.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-aquifers.patch"
git -C "$checkout" apply "$compat/docs/hybrid/experiments/fabric-spline-order.patch"
cp -- "$compat/Cargo.lock" "$fixture/Cargo.lock"
cargo +1.100.0 build --manifest-path "$fixture/Cargo.toml" --target-dir "$target" >&2
printf '%s\n' "$target/debug/cooking-pot-world-test"
