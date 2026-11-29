#!/bin/sh
# Builds target/MiniStats.app.
set -eu
cd "$(dirname "$0")"

cargo build --release

app=target/MiniStats.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/ministats "$app/Contents/MacOS/ministats"
cp Info.plist "$app/Contents/Info.plist"
# Signed locally ("ad hoc"), which is enough to run it on this Mac.
codesign --force --sign - "$app"

echo "Built $app"
