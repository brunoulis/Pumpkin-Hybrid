#!/usr/bin/env bash
# The Mixin fixture against real Mixin: builds tests/fixtures/general-aot-mixins, compiles it
# natively, runs its cases inside a Fabric 26.3 server (where Knot applies the mixins and
# `fixture.mixin.Reference` writes the results) and compares both.
# Usage: mixin_reference.sh <.local directory> <compiler binary> <work directory>
set -euo pipefail
L=$1 B=$2 G=$3
here=$(cd "$(dirname "$0")" && pwd)
fixture=$here/../../tests/fixtures/general-aot-mixins
J=$L/java25/bin
mixin=$(find "$L/fabric-oracle/libraries" -name 'sponge-mixin*.jar' | head -1)
extras=$(ls "$L"/fabric-oracle/.fabric/processedMods/mixinextras-*.jar | head -1)
loader=$(find "$L/fabric-oracle/libraries" -name 'fabric-loader-*.jar' | head -1)
rm -rf "$G/classes" "$G/native" "$G/server"
mkdir -p "$G/classes" "$G/server/mods"
"$J/javac" --release 21 -cp "$mixin:$extras:$loader" -d "$G/classes" $(find "$fixture/fixture" -name '*.java')
cp "$fixture"/resources/* "$G/classes/"
(cd "$G/classes" && "$J/jar" cf ../mod.jar .)
"$B" aot-general-compile "$G/mod.jar" "$G/native" > /dev/null
(cd "$G/native" && python3 "$here/cases.py" manifest.tsv cases.tsv > /dev/null)
ln -s "$L/fabric-oracle/libraries" "$G/server/libraries"
ln -s "$L/fabric-oracle/versions" "$G/server/versions"
cp "$L/fabric-oracle/fabric-server.jar" "$L/fabric-oracle/eula.txt" "$G/server/"
printf 'online-mode=false\nserver-port=25871\nlevel-name=refworld\n' > "$G/server/server.properties"
cp "$G/mod.jar" "$G/server/mods/mixinfixture.jar"
(cd "$G/server" && timeout 300 systemd-run --user --scope -q -p MemoryMax=3G -p MemorySwapMax=0 \
    "$J/java" -Xmx1g -Dmixinref.manifest="$G/native/manifest.tsv" -Dmixinref.cases="$G/native/cases.tsv" \
    -Dmixinref.out="$G/native/java.tsv" -jar fabric-server.jar nogui > console.log 2>&1 &)
timeout 280 bash -c "until grep -q 'MIXIN-REF-DONE' '$G/server/console.log' 2>/dev/null; do sleep 3; done"
for pid in $(ps -eo pid,args | awk -v out="$G/native/java.tsv" 'index($0, "-Dmixinref.out=" out) && !/awk/ {print $1}'); do
    kill "$pid" 2>/dev/null || true
done
cd "$G/native"
awk -F'\t' '$3!="skip"{print $1"\t"$2}' java.tsv > ok.tsv
"$B" aot-general-run . ok.tsv > native.tsv
python3 "$here/compare.py" manifest.tsv java.tsv native.tsv | tail -2
