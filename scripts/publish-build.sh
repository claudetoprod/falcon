#!/usr/bin/env bash
# Publish the packages from this workflow run after all platform checks pass.
set -euo pipefail
cd "$(dirname "$0")/.."

repo="repos/$GITHUB_REPOSITORY"
commit=$(git rev-parse HEAD)
version=$(sed -n 's/^version = "\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)"$/\1/p' Cargo.toml)
[[ -n $version ]] || { echo "Missing base workspace version" >&2; exit 1; }
tag=$GITHUB_REF_NAME
title="Falcon $tag"
notes=docs/release-notes.md
if [[ -n ${FALCON_BUILD_NUMBER:-} ]]; then
    [[ $GITHUB_REF == refs/heads/main && $commit == "$GITHUB_SHA" && $FALCON_BUILD_NUMBER =~ ^[1-9][0-9]*$ ]]
    tag="build-$FALCON_BUILD_NUMBER-${commit:0:12}"
    title="Falcon $version+build.$FALCON_BUILD_NUMBER (alpha)"
    notes="$RUNNER_TEMP/falcon-release-notes.md"
    printf 'Automated alpha build of Falcon.\n\nSource commit: %s\n' "$commit" > "$notes"
else
    [[ $GITHUB_REF == "refs/tags/v$version" ]] || { echo "Tag $tag does not match version $version" >&2; exit 1; }
fi

# Check the remote tag, including tags left by an interrupted upload.
ref="refs/tags/$tag"
existing_ref=$(gh api "$repo/git/matching-refs/tags/$tag" --jq ".[] | select(.ref == \"$ref\") | .ref")
if [[ -z $existing_ref && -n ${FALCON_BUILD_NUMBER:-} ]]; then
    gh api "$repo/git/refs" -f ref="$ref" -f sha="$commit" >/dev/null
fi
target=$(gh api "$repo/commits/$tag" --jq .sha)
[[ $target == "$commit" ]] || { echo "Tag $tag points at $target, expected $commit" >&2; exit 1; }

# The CLI lookup also finds drafts, which the release-by-tag API omits.
if release=$(gh release view "$tag" --json isDraft,databaseId 2>&1); then
    if [[ $(jq -r .isDraft <<< "$release") == false ]]; then
        echo "Release $tag already exists."
        exit 0
    fi
elif [[ $release == 'release not found' ]]; then
    gh release create "$tag" --draft --verify-tag --title "$title" --notes-file "$notes"
    release=$(gh release view "$tag" --json isDraft,databaseId)
else
    echo "$release" >&2
    exit 1
fi
[[ $(jq -r .isDraft <<< "$release") == true ]]
release_id=$(jq -er .databaseId <<< "$release")

packages=(Falcon-arm64.dmg Falcon-x86_64.AppImage Falcon-x86_64.deb Falcon-x86_64-setup.exe Falcon-x86_64-portable.zip)
cd dist
sha256sum "${packages[@]}" > SHA256SUMS
assets=("${packages[@]}" SHA256SUMS)
gh release upload "$tag" "${assets[@]}" --clobber

# Verify every uploaded asset by hash before the release is public.
expected=$(sha256sum "${assets[@]}" | awk '{print $2 " sha256:" $1}' | sort)
uploaded=$(gh api "$repo/releases/$release_id/assets" --paginate --jq '.[] | select(.state == "uploaded") | "\(.name) \(.digest)"' | sort)
[[ $uploaded == "$expected" ]] || { echo "Release $tag has incorrect assets" >&2; exit 1; }

latest=true
if current=$(gh api "$repo/releases/latest" --jq .tag_name 2>&1); then
    if [[ -n ${FALCON_BUILD_NUMBER:-} && $current =~ ^build-([1-9][0-9]*)-[0-9a-f]{12}$ ]]; then
        if (( BASH_REMATCH[1] >= FALCON_BUILD_NUMBER )); then
            latest=false
        fi
    else
        current_sha=$(gh api "$repo/commits/$current" --jq .sha)
        relation=$(gh api "$repo/compare/$current_sha...$commit" --jq .status)
        case "$relation" in
            ahead) ;;
            identical) [[ -z ${FALCON_BUILD_NUMBER:-} ]] || latest=false ;;
            *) latest=false ;;
        esac
    fi
elif [[ $current != *'(HTTP 404)'* ]]; then
    echo "$current" >&2
    exit 1
fi
gh release edit "$tag" --draft=false --latest="$latest"
