#!/usr/bin/env bash
# Refuse to publish a nightly unless every platform's installers are on it. finalize-nightly runs
# when the publish matrix succeeded, but "Re-run failed jobs" re-runs only the failed leg: if the
# first attempt's draft was discarded (discard-unfinished-nightly), that leg alone creates a fresh
# draft, the matrix now reads as succeeded, and without this check a Windows-only nightly would
# go public. One pattern per matrix leg and installer, as tauri-action names them.
set -euo pipefail

: "${RELEASE_TAG:?RELEASE_TAG is required}"

required=(
  "macOS arm64|_aarch64\.dmg$"
  "macOS arm64|_aarch64\.app\.tar\.gz$"
  "macOS x64|_x64\.dmg$"
  "macOS x64|_x64\.app\.tar\.gz$"
  "Linux x64|_amd64\.AppImage$"
  "Linux x64|_amd64\.deb$"
  "Linux x64|\.x86_64\.rpm$"
  "Linux arm64|_aarch64\.AppImage$"
  "Linux arm64|_arm64\.deb$"
  "Linux arm64|\.aarch64\.rpm$"
  "Windows|_x64-setup\.exe$"
  "Windows|_x64_.*\.msi$"
)

if ! assets="$(gh release view "$RELEASE_TAG" --json assets --jq '.assets[].name')"; then
  echo "Unable to read the assets of $RELEASE_TAG; refusing to publish." >&2
  exit 1
fi

missing=()
for entry in "${required[@]}"; do
  platform="${entry%%|*}"
  pattern="${entry#*|}"
  if ! grep -Eq -- "$pattern" <<<"$assets"; then
    missing+=("$platform (${pattern})")
  fi
done

if ((${#missing[@]} > 0)); then
  echo "$RELEASE_TAG is missing installers, so it stays a draft:" >&2
  printf '  - %s\n' "${missing[@]}" >&2
  echo "Re-run all jobs (not only the failed ones) to rebuild every platform." >&2
  exit 1
fi

echo "$RELEASE_TAG has every platform's installers."
