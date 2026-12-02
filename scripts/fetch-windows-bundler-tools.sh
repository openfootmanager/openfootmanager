#!/usr/bin/env bash
# Put the Windows bundler's tools (NSIS with Tauri's plugin, and WiX) where tauri-bundler looks
# for them, so it does not download them itself. Its own download is one unauthenticated attempt:
# on 1 Dec 2026 the NSIS one came back as something other than the zip twice ("hash mismatch of
# downloaded file") and those nightlies lost Windows. This one is authenticated (gh), retried, and
# checks the same hashes, so nothing that is not the real file is ever installed.
#
# The workflow runs it only on a cache miss and with continue-on-error: if it fails, the folder
# holds no partial tool, and the bundler falls back to downloading as before.
#
# The URLs, hashes and folder layout are copied from tauri-bundler at the Tauri CLI version below
# (crates/tauri-bundler/src/bundle/windows/nsis/mod.rs and msi/mod.rs, tag tauri-cli-v<version>).
# fetch-windows-bundler-tools.test.sh fails when package-lock.json moves to another CLI: re-read
# those two files at the new tag and update this block. The hashes can be overridden only so the
# test can serve fixture files.
set -euo pipefail

TAURI_CLI_VERSION=2.12.1
NSIS_URL=https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.11/nsis-3.11.zip
NSIS_SHA1="${NSIS_SHA1:-EF7FF767E5CBD9EDD22ADD3A32C9B8F4500BB10D}"
NSIS_TAURI_UTILS_URL=https://github.com/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v0.5.3/nsis_tauri_utils.dll
NSIS_TAURI_UTILS_SHA1="${NSIS_TAURI_UTILS_SHA1:-75197FEE3C6A814FE035788D1C34EAD39349B860}"
WIX_URL=https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip
WIX_SHA256="${WIX_SHA256:-6ac824e1642d6f7277d0ed7ea09411a508f6116ba6fae0aa5f2c7daa2ff43d31}"

tools="${1:?usage: fetch-windows-bundler-tools.sh <tauri tools folder>}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# download <url> <algorithm: sha1|sha256> <expected hash> <output file>
download() {
  local url="$1" algorithm="$2" expected="$3" out="$4"
  # https://github.com/<owner>/<repo>/releases/download/<tag>/<asset>
  local path="${url#https://github.com/}"
  local repo tag asset
  repo="$(cut -d/ -f1-2 <<<"$path")"
  tag="$(cut -d/ -f5 <<<"$path")"
  asset="$(cut -d/ -f6 <<<"$path")"
  local attempt
  for attempt in 1 2 3 4 5; do
    if gh release download "$tag" --repo "$repo" --pattern "$asset" -O "$out" --clobber; then
      local actual
      actual="$("${algorithm}sum" "$out" | cut -d' ' -f1)"
      if [[ "$(tr '[:upper:]' '[:lower:]' <<<"$actual")" == "$(tr '[:upper:]' '[:lower:]' <<<"$expected")" ]]; then
        return 0
      fi
      echo "$asset: hash $actual, expected $expected (attempt $attempt)" >&2
    else
      echo "$asset: download failed (attempt $attempt)" >&2
    fi
    rm -f "$out"
    sleep $((attempt * 5))
  done
  echo "$asset: no verified download after 5 attempts" >&2
  return 1
}

mkdir -p "$tools"

if [[ -e "$tools/NSIS/makensis.exe" && -e "$tools/NSIS/Plugins/x86-unicode/additional/nsis_tauri_utils.dll" ]]; then
  echo "NSIS is already in $tools/NSIS."
else
  download "$NSIS_URL" sha1 "$NSIS_SHA1" "$work/nsis.zip"
  download "$NSIS_TAURI_UTILS_URL" sha1 "$NSIS_TAURI_UTILS_SHA1" "$work/nsis_tauri_utils.dll"
  unzip -q "$work/nsis.zip" -d "$work/nsis"
  mkdir -p "$work/nsis/nsis-3.11/Plugins/x86-unicode/additional"
  cp "$work/nsis_tauri_utils.dll" "$work/nsis/nsis-3.11/Plugins/x86-unicode/additional/"
  rm -rf "$tools/NSIS"
  mv "$work/nsis/nsis-3.11" "$tools/NSIS"
  echo "NSIS is in $tools/NSIS."
fi

if [[ -e "$tools/WixTools314/candle.exe" ]]; then
  echo "WiX is already in $tools/WixTools314."
else
  download "$WIX_URL" sha256 "$WIX_SHA256" "$work/wix.zip"
  unzip -q "$work/wix.zip" -d "$work/wix"
  rm -rf "$tools/WixTools314"
  mv "$work/wix" "$tools/WixTools314"
  echo "WiX is in $tools/WixTools314."
fi
