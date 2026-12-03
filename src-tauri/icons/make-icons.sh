#!/usr/bin/env bash
# Makes every app icon from the SVGs here: source.svg (Windows and the square Android icon), round.svg,
# and android-fg.svg / android-bg.svg (the two layers Android shapes like the other app icons).
set -e
cd "$(dirname "$0")"
# Windows .ico and the other desktop sizes. The tool finds the project only from the folder with tauri.conf.json.
(cd .. && npx tauri icon icons/source.svg >/dev/null)
tmp=$(mktemp -d)
npx tauri icon source.svg -o "$tmp/sq" -p 48,72,96,144,192 >/dev/null
npx tauri icon round.svg -o "$tmp/round" -p 48,72,96,144,192 >/dev/null
npx tauri icon android-fg.svg -o "$tmp/fg" -p 108,162,216,324,432 >/dev/null
npx tauri icon android-bg.svg -o "$tmp/bg" -p 108,162,216,324,432 >/dev/null
res=../gen/android/app/src/main/res
for d in "mdpi 48 108" "hdpi 72 162" "xhdpi 96 216" "xxhdpi 144 324" "xxxhdpi 192 432"; do
  set -- $d
  mkdir -p "$res/mipmap-$1"
  cp "$tmp/sq/${2}x$2.png" "$res/mipmap-$1/ic_launcher.png"
  cp "$tmp/round/${2}x$2.png" "$res/mipmap-$1/ic_launcher_round.png"
  cp "$tmp/fg/${3}x$3.png" "$res/mipmap-$1/ic_launcher_foreground.png"
  cp "$tmp/bg/${3}x$3.png" "$res/mipmap-$1/ic_launcher_background.png"
done
# The tool's own white background colour is not used: the back layer is the black picture above.
rm -f "$res/values/ic_launcher_background.xml"
mkdir -p "$res/mipmap-anydpi-v26"
cat > "$res/mipmap-anydpi-v26/ic_launcher.xml" <<'XML'
<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
  <background android:drawable="@mipmap/ic_launcher_background"/>
  <foreground android:drawable="@mipmap/ic_launcher_foreground"/>
</adaptive-icon>
XML
rm -rf "$tmp"
echo "Icons made."
