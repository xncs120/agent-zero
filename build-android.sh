#!/usr/bin/env bash
# Builds the Android app from WSL and puts it in release/. It is signed with this computer's debug
# key, which is fine for installing on your own phone.
set -e
. "$HOME/.local/android-env.sh"
cd "$(dirname "$0")"

# The engine the service calls: a small library without Tauri.
target=aarch64-linux-android
tools="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$tools/${target}30-clang" cargo build --release -p runner-jni --target $target
libs=plugins/tauri-plugin-agent/android/src/main/jniLibs/arm64-v8a
mkdir -p $libs release
cp target/$target/release/librunner_jni.so $libs/

npm run tauri android build -- --apk --target aarch64 "$@"
cp src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk release/agent-zero.apk
echo
echo "Android app: $(wslpath -w release/agent-zero.apk)"
