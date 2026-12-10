#!/usr/bin/env bash
# Build on the target OS. Cargo embeds frontend/web; archives retain the published app identity.
set -euo pipefail
label=${1:?platform label}
dest=${2:?output directory}
tag=${3:?release tag}
[[ "$tag" =~ ^[A-Za-z0-9][A-Za-z0-9._-]+$ ]]
: "${GITHUB_REPOSITORY:?repository for matching runtime archives}"
mkdir -p "$dest"
dest=$(cd "$dest" && pwd)
stage=$(mktemp -d "$dest/.native-stage.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
version=$(node -p 'require("./desktop.json").version')
name=$(node -p 'require("./desktop.json").name')
slug=$(node -p 'require("./desktop.json").slug')
identifier=$(node -p 'require("./desktop.json").identifier')
win=false
case "$label" in
  Windows-x64) win=true; node_name=node.exe ;;
  Linux-x64|macOS-x64|macOS-arm64) node_name=node ;;
  *) exit 2 ;;
esac
mkdir -p "$stage/driver" "$stage/browsers"
actual_node=$(node -p 'process.execPath')
if $win; then actual_node=$(cygpath -u "$actual_node"); fi
cp "$actual_node" "$stage/driver/$node_name"
npm pack playwright-core@1.61.1 --pack-destination "$stage" --silent
tar -xzf "$stage/playwright-core-1.61.1.tgz" -C "$stage/driver"
export PLAYWRIGHT_BROWSERS_PATH="$stage/browsers"
if $win; then export PLAYWRIGHT_BROWSERS_PATH=$(cygpath -w "$stage/browsers"); fi
node "$stage/driver/package/cli.js" install chromium --no-shell
parts=()
for part in driver browsers; do
  tmp="$stage/$part.tar.gz"
  tar --exclude='browsers/.links' -czf "$tmp" -C "$stage" "$part"
  hash=$(node -e 'const fs=require("fs"),h=require("crypto").createHash("sha256");fs.createReadStream(process.argv[1]).on("data",b=>h.update(b)).on("end",()=>console.log(h.digest("hex")))' "$tmp")
  base="$part-$hash.tar.gz"
  mv "$tmp" "$dest/$base"
  upper=$(echo "$part" | tr a-z A-Z)
  export "ZHISUAN_${upper}_SHA256=$hash"
  export "ZHISUAN_${upper}_URL=https://github.com/$GITHUB_REPOSITORY/releases/download/$tag/$base"
  parts+=("$dest/$base")
done
cargo build --release --locked -p zhisuan-desktop --bin zhisuan-desktop --message-format=json-render-diagnostics > "$stage/build.jsonl"
for kind in light bundled; do
  archive="Zhisuan-$version-$label"
  [[ "$kind" == light ]] || archive="$archive-bundled"
  payload="$stage/$archive"
  mkdir -p "$payload"
  bin="$payload"
  case "$label" in
    Windows-*)
      entry="$bin/$name.exe"
      cp target/release/zhisuan-desktop.exe "$entry"
      if [[ -f target/release/WebView2Loader.dll ]]; then cp target/release/WebView2Loader.dll "$bin/"; fi
      cp deploy/production/start-production.ps1 "$bin/"
      ;;
    macOS-*)
      contents="$payload/$name.app/Contents"
      bin="$contents/MacOS"
      mkdir -p "$bin"
      entry="$bin/$name"
      cp target/release/zhisuan-desktop "$entry"
      plutil -create xml1 "$contents/Info.plist"
      for kv in "CFBundleName:$name" "CFBundleExecutable:$name" "CFBundleIdentifier:$identifier" "CFBundlePackageType:APPL" "CFBundleShortVersionString:$version" "CFBundleVersion:${GITHUB_RUN_NUMBER:-1}"; do
        plutil -insert "${kv%%:*}" -string "${kv#*:}" "$contents/Info.plist"
      done
      ;;
    Linux-*)
      entry="$bin/$slug"
      cp target/release/zhisuan-desktop "$entry"
      printf '[Desktop Entry]\nType=Application\nName=智算\nExec=%s\nTerminal=false\nCategories=Utility;\n' "$slug" > "$bin/$slug.desktop"
      ;;
  esac
  if [[ "$kind" == bundled ]]; then
    resources="$bin"
    if [[ "$label" == macOS-* ]]; then resources="$contents/Resources"; mkdir -p "$resources"; fi
    cp "${parts[@]}" "$resources/"
  fi
  packaged_origin=$("$entry" --print-api-origin)
  if [[ "${packaged_origin%$'\r'}" != "${ZHISUAN_API_ORIGIN:-http://127.0.0.1:8788}" ]]; then
    echo "Packaged $label $kind executable has an unexpected API origin" >&2
    exit 1
  fi
  extracted="$stage/archived-desktop"
  packed="$stage/$archive.zip"
  case "$label" in
    macOS-*)
      codesign --force --sign - "$payload/$name.app"
      codesign --verify --deep --strict "$payload/$name.app" ;;
    Linux-*) packed="$stage/$archive.tar.gz" ;;
  esac
  bash scripts/archive-native-payload.sh "$label" "$payload" "$entry" "$packed" "$extracted"
  if [[ "$label" == macOS-* ]]; then
    restored="$stage/restored/$archive/$name.app"
    ditto -x -k "$packed" "$stage/restored"
    codesign --verify --deep --strict "$restored"
    plist="$restored/Contents/Info.plist"
    [[ "$(plutil -extract CFBundleIdentifier raw -o - "$plist")" == "$identifier" ]]
    [[ "$(plutil -extract CFBundleExecutable raw -o - "$plist")" == "$name" ]]
    [[ "$(plutil -extract CFBundleShortVersionString raw -o - "$plist")" == "$version" ]]
    restored_entry="$restored/Contents/MacOS/$name"
    arch=arm64
    if [[ "$label" == macOS-x64 ]]; then arch=x86_64; fi
    lipo "$restored_entry" -verify_arch "$arch"
    [[ "$("$restored_entry" --print-api-origin)" == "$packaged_origin" ]]
    for part in "${parts[@]}"; do
      resource="$restored/Contents/Resources/${part##*/}"
      if [[ "$kind" == bundled ]]; then cmp "$part" "$resource"; else [[ ! -e "$resource" ]]; fi
    done
  fi
  node scripts/check-packaged-ui.mjs "$stage/build.jsonl" "$extracted"
  mv -f "$packed" "$dest/"
done
