#!/usr/bin/env bash
# build.sh <java home> <NeoForge 26.3.0.113 server dir> <out jar>: the probe JAR, compiled against
# the real NeoForge and Minecraft classes of an installed NeoForge server, which stay out of it.
set -euo pipefail
cd "$(dirname "$0")"
java=$1; lib=$2/libraries; out=$3
cp=$(find "$lib" -name '*.jar' | grep -v -e installer -e '/server-26.3.jar' | tr '\n' ':')
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
"$java/bin/javac" --release 25 -proc:none -d "$work" -cp "$cp" $(find mod -name '*.java')
cp -r mod/META-INF "$work/"
(cd "$work" && "$java/bin/jar" --create --file "$out" .)
