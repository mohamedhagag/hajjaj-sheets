#!/bin/sh
# Packs a built program: packaging/appimage.sh target/release/hajjaj-sheets out.AppImage
set -eu
here=$(cd "$(dirname "$0")" && pwd)
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
mkdir -p "$d/app/usr/bin"
install -m755 "$1" "$d/app/usr/bin/hajjaj-sheets"
cp "$here/hajjaj-sheets.desktop" "$d/app/"
cp "$here/icon.png" "$d/app/hajjaj-sheets.png"
ln -s hajjaj-sheets.png "$d/app/.DirIcon"
ln -s usr/bin/hajjaj-sheets "$d/app/AppRun"
curl -fsSL -o "$d/tool" https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
chmod +x "$d/tool"
ARCH=x86_64 "$d/tool" --appimage-extract-and-run "$d/app" "$2"
