#!/usr/bin/env bash
# Background-only iOS candidate build; does not invoke pod, brew, Xcode UI or device signing.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VERSION=$(node -p 'require("./src-tauri/tauri.conf.json").version')
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
USQUE_SHA=6aa03fc97d12848dce34eedbd187fb1077b5d1ea
git init -q "$WORK/usque"
git -C "$WORK/usque" fetch -q --depth=1 https://github.com/Diniboy1123/usque.git "$USQUE_SHA"
git -C "$WORK/usque" checkout -q FETCH_HEAD
test "$(git -C "$WORK/usque" rev-parse HEAD)" = "$USQUE_SHA"
mkdir -p "$WORK/usque/mobile"
cp native/ios-warp/main*.go "$WORK/usque/mobile/"
export IPHONEOS_DEPLOYMENT_TARGET=15.0
export GOTOOLCHAIN=go1.26.3
SDK=$(xcrun --sdk iphoneos --show-sdk-path)
(
  cd "$WORK/usque"
  env -u IPHONEOS_DEPLOYMENT_TARGET go test -count=1 ./mobile
  GOOS=ios GOARCH=arm64 CGO_ENABLED=1 CC="$(xcrun --sdk iphoneos --find clang)" CGO_CFLAGS="-isysroot $SDK -miphoneos-version-min=15.0" CGO_LDFLAGS="-isysroot $SDK -miphoneos-version-min=15.0" go build -buildmode=c-archive -o "$ROOT/native/ios-warp/libhghubwarp.a" ./mobile
)
if [[ -n "${HGHUB_PNPM_STORE_DIR:-}" ]]; then
  pnpm install --frozen-lockfile --store-dir "$HGHUB_PNPM_STORE_DIR"
else
  pnpm install --frozen-lockfile
fi
pnpm build
TAURI_CONFIG='{"bundle":{"resources":[]}}' cargo build --locked --release --target aarch64-apple-ios --manifest-path src-tauri/Cargo.toml --lib
P="$WORK/apple"
mkdir -p "$P/Sources" "$P/Assets.xcassets/AppIcon.appiconset" "$P/huangguo-client_iOS" "$P/Externals/arm64/release"
cp native/ios-warp/xcode/project.yml "$P/"
/usr/bin/sed -i '' "s/1\.2\.10/$VERSION/g" "$P/project.yml"
cp native/ios-warp/xcode/main.mm "$P/Sources/"
cp native/ios-warp/xcode/LaunchScreen.storyboard "$P/"
cp native/ios-warp/ThirdPartyNotices.txt "$P/"
cp src-tauri/icons/ios/AppIcon-512@2x.png "$P/Assets.xcassets/AppIcon.appiconset/AppIcon.png"
printf '%s\n' '{"info":{"author":"xcode","version":1}}' > "$P/Assets.xcassets/Contents.json"
printf '%s\n' '{"images":[{"filename":"AppIcon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],"info":{"author":"xcode","version":1}}' > "$P/Assets.xcassets/AppIcon.appiconset/Contents.json"
cp src-tauri/target/aarch64-apple-ios/release/libhuangguo_client_lib.a "$P/Externals/arm64/release/"
# XcodeGen 2.49.1 release checksum was verified when this candidate was built.
# XcodeGen must be available on PATH; the build never installs it globally.
command -v xcodegen >/dev/null
(
  cd "$P"
  xcodegen generate
  XCODE_TOOLCHAIN="$(xcode-select -p)/Toolchains/XcodeDefault.xctoolchain"
  xcodebuild -toolchain com.apple.dt.toolchain.XcodeDefault build -project huangguo-client.xcodeproj -scheme huangguo-client_iOS -configuration release -sdk iphoneos -destination 'generic/platform=iOS' -jobs "${CARGO_BUILD_JOBS:-2}" -derivedDataPath "$WORK/build" TOOLCHAIN_DIR="$XCODE_TOOLCHAIN" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY=""
)
APP="$WORK/build/Build/Products/release-iphoneos/HGhub.app"
test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Info.plist")" = com.hghub.huangguo
test "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Info.plist")" = "$VERSION"
file "$APP/HGhub" | grep 'Mach-O.*arm64'
nm "$APP/HGhub" > "$WORK/nm"
grep -q 'T _hghub_warp_start' "$WORK/nm"
mkdir -p "$WORK/Payload" artifacts
cp -R "$APP" "$WORK/Payload/"
IPA="$ROOT/artifacts/HGhub_${VERSION}_ios.ipa"
(cd "$WORK" && zip -qr "$IPA" Payload)
unzip -tq "$IPA"
(cd artifacts && shasum -a 256 "$(basename "$IPA")" > "$(basename "$IPA").sha256")
