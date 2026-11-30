#!/usr/bin/env bash
# build.sh <java home> <minecraft 26.3 server jar> <brigadier jar> <out jar>: the probe JAR, its
# classes compiled against the NeoForge API stubs in api/, which stay out of the JAR.
set -euo pipefail
cd "$(dirname "$0")"
java=$1; server=$2; brigadier=$3; out=$4
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
"$java/bin/javac" --release 25 -d "$work/api" $(find api -name '*.java') -cp "$server:$brigadier"
"$java/bin/javac" --release 25 -d "$work/mod" -cp "$work/api:$server:$brigadier" $(find mod -name '*.java')
cp -r mod/META-INF "$work/mod/"
(cd "$work/mod" && "$java/bin/jar" --create --file "$out" .)
