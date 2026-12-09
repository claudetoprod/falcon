#!/usr/bin/env bash

# The shell must receive the entire block before it starts the installation.
{
  set -eu
  umask 077
  export LC_ALL=C

  fail() {
    printf 'Falcon: %s\n' "$*" >&2
    exit 1
  }

  fetch() {
    curl -q --fail --silent --show-error --location \
      --proto '=https' --proto-redir '=https' "$@"
  }

  release=https://github.com/claudetoprod/falcon/releases
  system=$(uname -s)
  architecture=$(uname -m)
  if [[ "$system:$architecture" == Darwin:x86_64 ]] &&
    [[ $(sysctl -n hw.optional.arm64 2>/dev/null) == 1 ]]; then
    architecture=arm64
  fi
  case "$system:$architecture" in
    Darwin:arm64)
      asset=Falcon-arm64.dmg
      ;;
    Linux:x86_64)
      asset=Falcon-x86_64.AppImage
      ;;
    *)
      fail "This installer supports Apple Silicon Macs and x86-64 Linux. See $release/latest for downloads."
      ;;
  esac

  : "${HOME:?Set HOME to your home directory}"
  tag_url=$(fetch -o /dev/null -w '%{url_effective}' "$release/latest")
  tag=${tag_url#"$release/tag/"}
  [[ "$tag" =~ ^(v[0-9]+\.[0-9]+\.[0-9]+|build-[0-9]+-[0-9a-f]{12})$ ]] || fail 'Could not identify the latest Falcon release.'
  downloads="$release/download/$tag"

  mountpoint=
  staged=
  backup=
  lock=
  destination=
  cleanup() {
    status=$?
    trap - EXIT
    if [[ -n "$backup" && -d "$backup" && ! -e "$destination" ]]; then
      if ! mv "$backup" "$destination"; then
        printf 'Falcon: The previous app is at %s\n' "$backup" >&2
        exit 1
      fi
    fi
    if [[ -n "$lock" ]]; then rmdir "$lock"; fi
    if [[ -n "$mountpoint" ]] && ! rmdir "$mountpoint" 2>/dev/null &&
      ! hdiutil detach "$mountpoint" >/dev/null; then
      printf 'Falcon: Could not unmount %s\n' "$mountpoint" >&2
      exit 1
    fi
    rm -rf -- "$staged"
    exit "$status"
  }

  if [[ "$asset" == *.dmg ]]; then
    install_dir="$HOME/Applications"
    destination="$install_dir/Falcon.app"
  else
    install_dir="$HOME/.local/bin"
    destination="$install_dir/falcon-app"
  fi
  mkdir -p "$install_dir"
  staged=$(mktemp -d "$install_dir/.falcon-install.XXXXXXXX")
  trap cleanup EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  trap 'exit 129' HUP

  printf 'Downloading Falcon %s…\n' "$tag"
  fetch -o "$staged/SHA256SUMS" "$downloads/SHA256SUMS"
  expected=$(awk -v asset="$asset" '
    $2 == asset {
      if (NF != 2 || length($1) != 64 || $1 ~ /[^0-9a-fA-F]/ || ++count != 1)
        exit 1
      digest = tolower($1)
    }
    END {
      if (count != 1 || !digest) exit 1
      print digest
    }
  ' "$staged/SHA256SUMS") || fail "Invalid checksum entry for $asset."
  fetch -o "$staged/$asset" "$downloads/$asset"
  if [[ "$asset" == *.dmg ]]; then
    digest=$(shasum -a 256 "$staged/$asset")
  else
    digest=$(sha256sum "$staged/$asset")
  fi
  [[ "${digest%% *}" == "$expected" ]] || fail "Checksum mismatch for $asset."

  if [[ "$asset" == *.dmg ]]; then
    if ! mkdir "$install_dir/.falcon-install-lock"; then
      fail "Another Falcon installation may be active. Check $install_dir/.falcon-install-lock."
    fi
    lock="$install_dir/.falcon-install-lock"
    if [[ -L "$destination" ]] || {
      [[ -e "$destination" ]] &&
        [[ $(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' \
          "$destination/Contents/Info.plist" 2>/dev/null) != dev.falcon.app ]]
    }; then
      fail "Move the existing $destination before installing."
    fi
    mountpoint="$staged/mount"
    mkdir "$mountpoint"
    hdiutil attach "$staged/$asset" -readonly -nobrowse -noautoopen \
      -mountpoint "$mountpoint" >/dev/null
    ditto "$mountpoint/Falcon.app" "$staged/Falcon.app"
    codesign --verify --deep --strict "$staged/Falcon.app"
    hdiutil detach "$mountpoint" >/dev/null
    mountpoint=
    if [[ -d "$destination" ]]; then
      backup="$staged/previous.app"
      mv "$destination" "$backup"
    fi
    mv "$staged/Falcon.app" "$destination"
    printf 'Installed Falcon at %s\n' "$destination"
    printf 'Open Falcon from that folder. If macOS blocks it, use Open Anyway in System Settings > Privacy & Security.\n'
  else
    if [[ -L "$destination" ]] || {
      [[ -e "$destination" ]] && {
        [[ ! -f "$destination" ]] ||
          [[ $(od -An -tx1 -j8 -N3 -- "$destination" | tr -d '[:space:]') != 414902 ]]
      }
    }; then
      fail "Move the existing $destination before installing."
    fi
    chmod 755 "$staged/$asset"
    mv -fT -- "$staged/$asset" "$destination"
    printf 'Installed Falcon at %s\n' "$destination"
    printf 'Run "%s" to start Falcon.\n' "$destination"
  fi
}
