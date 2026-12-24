#!/usr/bin/env bash
set -euo pipefail
SDK="$ANDROID_HOME"; BT="$(ls -d "$SDK"/build-tools/*/ | grep -v rc | sort -V | tail -1)"; PF="$(ls -d "$SDK"/platforms/android-[0-9]*/ | grep -v ext | sort -V | tail -1)"
W=/tmp/w; rm -rf $W; mkdir -p $W/gen $W/c $W/dex
"$BT/aapt2" compile --dir android/res -o $W/res.zip
"$BT/aapt2" link -o $W/b.apk -I "$PF/android.jar" --manifest widget_check/AndroidManifest.xml -A widget_check/assets --min-sdk-version 28 --target-sdk-version 35 --java $W/gen $W/res.zip
javac --release 11 -Xlint:all -cp "$PF/android.jar" -d $W/c widget_check/java/dev/patina/player/*.java $W/gen/dev/patina/player/R.java android/java/dev/patina/player/NowPlayingWidget.java android/java/dev/patina/player/WidgetFit.java
"$BT/d8" --min-api 28 --lib "$PF/android.jar" --output $W/dex $(find $W/c -name '*.class')
(cd $W/dex && zip -q $W/b.apk classes.dex)
"$BT/zipalign" -f 4 $W/b.apk $W/al.apk
keytool -genkeypair -keystore $W/k -storepass android -keypass android -alias d -keyalg RSA -validity 1000 -dname CN=d
"$BT/apksigner" sign --ks $W/k --ks-pass pass:android --out $W/app.apk $W/al.apk
