#!/bin/sh
# Khronos OpenXR Android loader, including the licence shipped inside its AAR.
set -eu
out=$1
aar=${OPENXR_AAR:-$out/openxr-1.1.43.aar}
digest=7e1b36141f9a4f1fa4a7e061936344fd9fcd36bce6c47eae2ad09812736167b6
if [ ! -f "$aar" ] && [ -z "${OPENXR_AAR:-}" ]; then
    curl -fsSL --retry 2 https://repo.maven.apache.org/maven2/org/khronos/openxr/openxr_loader_for_android/1.1.43/openxr_loader_for_android-1.1.43.aar -o "$aar.part"
    echo "$digest  $aar.part" | sha256sum --check -
    mv "$aar.part" "$aar"
fi
echo "$digest  $aar" | sha256sum --check -
unzip -p "$aar" prefab/modules/openxr_loader/libs/android.arm64-v8a/libopenxr_loader.so > "$out/apk/lib/arm64-v8a/libopenxr_loader.so"
unzip -p "$aar" META-INF/LICENSE > "$out/assets/licenses/OpenXR-loader.txt"
