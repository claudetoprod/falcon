#!/bin/sh
# Check the packaged artifacts on their native platforms.
set -eu
cd "$(dirname "$0")/.."

fail() {
  echo "$*" >&2
  exit 1
}

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
[ -n "$version" ] || fail "Missing workspace version"
base=${version%%+*}
build=${FALCON_BUILD_NUMBER:-}
if [ -n "$build" ]; then
  [ "$version" = "$base+build.$build" ] || fail "Workspace version does not match build $build"
fi

scratch=$(mktemp -d "${TMPDIR:-/tmp}/falcon-package-test.XXXXXXXX")
mount=
cleanup() {
  if [ -n "$mount" ] && ! hdiutil detach "$mount"; then
    echo "Could not detach $mount" >&2
    exit 1
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

case "$(uname -s)" in
  Darwin)
    hdiutil attach target/macos/Falcon-arm64.dmg -readonly -nobrowse -noautoopen -mountpoint "$scratch/mount"
    mount=$scratch/mount
    app=$mount/Falcon.app
    plist=$app/Contents/Info.plist
    executable=$(/usr/libexec/PlistBuddy -c 'Print CFBundleExecutable' "$plist")
    [ "$executable" = Falcon ] && [ -x "$app/Contents/MacOS/$executable" ] || fail "Missing Falcon executable"
    lipo "$app/Contents/MacOS/$executable" -verify_arch arm64
    [ -f "$app/Contents/Frameworks/libavformat.61.dylib" ] || fail "Missing FFmpeg in the app bundle"
    [ -x "$app/Contents/MacOS/falcon-ifc-worker" ] || fail "Missing IFC worker in the app bundle"
    codesign --verify --deep --strict "$app"
    [ "$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$plist")" = "$base" ] ||
      fail "Expected CFBundleShortVersionString $base"
    [ "$(/usr/libexec/PlistBuddy -c 'Print CFBundleVersion' "$plist")" = "${build:-$base}" ] ||
      fail "Expected CFBundleVersion ${build:-$base}"
    ;;
  Linux)
    deb=$PWD/target/linux/Falcon-x86_64.deb
    image=$PWD/target/linux/Falcon-x86_64.AppImage
    [ "$(dpkg-deb -f "$deb" Package)" = falcon ] || fail "Expected Debian package falcon"
    [ "$(dpkg-deb -f "$deb" Architecture)" = amd64 ] || fail "Expected Debian architecture amd64"
    [ "$(dpkg-deb -f "$deb" Version)" = "$version" ] || fail "Expected Debian version $version"
    apt-get -s --no-install-recommends install "$deb"
    dpkg-deb -x "$deb" "$scratch/deb"
    (cd "$scratch" && "$image" --appimage-extract > appimage-files.log)
    appdir=$scratch/squashfs-root
    cmp "$scratch/deb/usr/bin/falcon-app" "$appdir/usr/bin/falcon-app"
    for tree in "$scratch/deb" "$appdir"; do
      [ -x "$tree/usr/bin/falcon-app" ] || fail "Missing executable in $tree"
      [ -x "$tree/usr/lib/falcon/falcon-plugin-window" ] || fail "Missing plugin window in $tree"
      [ -f "$tree/usr/lib/falcon/libavformat.so.61" ] || fail "Missing FFmpeg in $tree"
      [ -f "$tree/usr/share/applications/falcon.desktop" ] || fail "Missing desktop entry in $tree"
    done

    smoke() (
      set -eu
      run=$1
      executable=$2
      library=$run/Test.library
      mkdir -p "$library/images" "$run/home"
      cat > "$library/metadata.json" <<'METADATA'
{"folders":[],"smartFolders":[],"quickAccess":[],"tagsGroups":[],"modificationTime":0,"applicationVersion":"0.0.0"}
METADATA
      echo '{"all":0}' > "$library/mtime.json"
      echo '{"historyTags":[],"starredTags":[]}' > "$library/tags.json"
      echo '[]' > "$library/saved-filters.json"
      export HOME=$run/home XDG_DATA_HOME=$run/home/data XDG_CONFIG_HOME=$run/home/config
      export XDG_STATE_HOME=$run/home/state XDG_CACHE_HOME=$run/home/cache XDG_RUNTIME_DIR=$run/runtime
      mkdir -m 700 "$XDG_RUNTIME_DIR"
      export LIBGL_ALWAYS_SOFTWARE=1 WINIT_UNIX_BACKEND=x11
      unset WAYLAND_DISPLAY
      if ! timeout --kill-after=5 90 xvfb-run -a python3 - "$executable" "$library" "$run/falcon.log" "$version" <<'PYTHON'
import json
import os
import subprocess
import sys
import time
import urllib.request

executable, library, log, version = sys.argv[1:]
library = os.path.realpath(library)
http = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def get(port, path):
    with http.open(f"http://127.0.0.1:{port}/api/v2/{path}", timeout=0.5) as response:
        reply = json.load(response)
    return reply.get("data", {}) if reply.get("status") == "success" else {}


def ready(app):
    deadline = time.monotonic() + 60
    while app.poll() is None and time.monotonic() < deadline:
        for port in range(41596, 41601):
            try:
                if get(port, "library/info").get("path") == library:
                    return get(port, "app/info").get("buildVersion") == f"falcon-{version}"
            except (OSError, ValueError):
                continue
        time.sleep(1)
    return False


with open(log, "w") as output:
    app = subprocess.Popen([executable, library], stdout=output, stderr=subprocess.STDOUT)
    try:
        success = ready(app)
    finally:
        app.terminate()
        try:
            app.wait(timeout=5)
        except subprocess.TimeoutExpired:
            app.kill()
            app.wait()
sys.exit(0 if success else 1)
PYTHON
      then
        [ ! -f "$run/falcon.log" ] || cat "$run/falcon.log" >&2
        fail "Falcon API did not report version $version from $executable"
      fi
    )

    smoke "$scratch/deb-run" "$scratch/deb/usr/bin/falcon-app"
    smoke "$scratch/image-run" "$appdir/AppRun"
    ;;
  *)
    fail "Run this on macOS or Linux"
    ;;
esac
echo "Falcon $version package checks passed"
