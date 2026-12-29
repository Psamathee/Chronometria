#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
NAME="时录·Chronometria"
VERSION="${1:-$(cat VERSION)}"
if [[ $# -gt 1 || ! "$VERSION" =~ ^[0-9]+([.][0-9]+){1,2}$ ]]; then
    echo "Usage: ./scripts/release.sh [1.2.3]" >&2
    exit 2
fi
mkdir -p .build/ModuleCache .build/cache .build/config .build/security release
swift_build=(swift build --disable-sandbox --cache-path "$PWD/.build/cache" --config-path "$PWD/.build/config" --security-path "$PWD/.build/security" -c release -debug-info-format none)
export CLANG_MODULE_CACHE_PATH="$PWD/.build/ModuleCache"
export SWIFTPM_MODULECACHE_OVERRIDE="$CLANG_MODULE_CACHE_PATH"
WORK="$(mktemp -d "$PWD/.package.XXXXXX")"
cleanup() {
    if [[ -d "$WORK/previous" && ! -e "release/$NAME.app" ]]; then
        mv "$WORK/previous" "release/$NAME.app" || return 1
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT
OUT="$WORK/new"
APP="$OUT/$NAME.app"
PLIST="$APP/Contents/Info.plist"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
"${swift_build[@]}" --product Shilu
bin=$("${swift_build[@]}" --show-bin-path)
cp "$bin/Shilu" "$APP/Contents/MacOS/"
cp Resources/Chronometria.icns "$APP/Contents/Resources/"
cp Resources/Info.plist "$PLIST"
plutil -replace CFBundleShortVersionString -string "$VERSION" "$PLIST"
BUILD_NUMBER=$(awk -F. '{print 10000*$1 + 100*$2 + $3}' <<< "$VERSION")
plutil -replace CFBundleVersion -string "$BUILD_NUMBER" "$PLIST"
plutil -lint "$PLIST"
codesign --force --sign "${CHRONOMETRIA_SIGN_IDENTITY:--}" "$APP"
codesign --verify --deep --strict "$APP"
ARCH="$(lipo -archs "$APP/Contents/MacOS/Shilu" | tr ' ' '-')"
ZIP="Chronometria-$VERSION-macOS-$ARCH.zip"
ditto -c -k --norsrc --noextattr --keepParent "$APP" "$OUT/$ZIP"
ditto -x -k "$OUT/$ZIP" "$WORK/check"
codesign --verify --deep --strict "$WORK/check/$NAME.app"
(cd "$OUT" && shasum -a 256 "$ZIP" > "$ZIP.sha256" && shasum -a 256 -c "$ZIP.sha256")

# Keep the outgoing app only until the new bundle is in place.
if [[ -d "release/$NAME.app" ]]; then
    mv "release/$NAME.app" "$WORK/previous"
fi
mv "$APP" release/
mv "$OUT/$ZIP" "$OUT/$ZIP.sha256" release/
printf '%s\n' "$VERSION" > VERSION
echo "Ready: release/$ZIP"
