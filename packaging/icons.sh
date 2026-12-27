#!/bin/sh
# Redraws every icon from icon.svg and icon-small.svg. Needs ImageMagick with librsvg.
set -eu
cd "$(dirname "$0")"
mkdir -p icons
for s in 16 24 32 48 64 128 256 512 1024; do
    f=icon.svg
    [ $s -gt 48 ] || f=icon-small.svg
    magick -background none -density 384 $f -resize ${s}x$s -strip PNG32:icons/$s.png
done
cd icons
magick 16.png 24.png 32.png 48.png 64.png 128.png 256.png ../icon.ico
