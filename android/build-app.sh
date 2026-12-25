#!/usr/bin/env bash
# The APK, after build-engine.sh. "emu": one for the emulator, open to its tests.
set -e
cd "$(dirname "$0")"
# Where the JDK, Android SDK, Gradle and the build output live (one folder with room): ARCADE_ANDROID, else D:/arcade-android.
A="${ARCADE_ANDROID:-D:/arcade-android}"
export JAVA_HOME="$A/jdk" GRADLE_USER_HOME="$A/gradle-home" ANDROID_HOME="$A/sdk" ARCADE_ANDROID="$A"
G="$A/gradle-8.11.1/bin/gradle"
if [ "$1" = emu ]; then $G -q :app:assembleDebug -Pemu; ls -l "$A"/app-build/outputs/apk/debug/*.apk
else $G -q :app:assembleRelease; ls -l "$A"/app-build/outputs/apk/release/*.apk; fi
