#!/usr/bin/env bash
set -euo pipefail
A="$1"
adb shell wm size 1080x2404; adb shell wm density 390; adb shell settings put system accelerometer_rotation 0
adb install -r /tmp/w/app.apk
adb shell appwidget grantbind --package dev.patina.player --user 0
shots(){ adb logcat -c; adb shell am start -n dev.patina.player/.Shots --es set "$1"; for n in $(seq 1 100); do adb logcat -d -s Shots | grep -q "done $1" && break; sleep 2; done; adb logcat -d -s Shots AppWidgetHostView RemoteViews AppWidgetServiceImpl AndroidRuntime | tail -80 > "pictures/$A-$1.log" || true; adb exec-out run-as dev.patina.player tar -C files -cf - "$1" > /tmp/t.tar; mkdir -p "pictures/$A-$1"; tar -xf /tmp/t.tar -C "pictures/$A-$1" --strip-components=1; adb shell am force-stop dev.patina.player; }
mkdir -p pictures
shots short
shots few
shots none
adb shell settings put system font_scale 1.3; sleep 3
shots long
adb shell settings put system font_scale 1.0
