#!/usr/bin/env bash
# Writes the v0.2.0 save fixture (#583, slice F): a career save made by v0.2.0's own code, which
# src-tauri/crates/db/tests/v020_save_loads.rs opens with the current build.
#
#   scripts/generate-v020-save-fixture.sh [seed]
#
# Checks out the v0.2.0 tag into a disposable worktree, appends scripts/v020-save-fixture/writer.rs
# to its commands/game.rs and runs that one ignored test. The world, the club and the matchday come
# from v0.2.0's generator and simulation, seeded: getrandom is built with its custom backend, which
# the appended module feeds from the seed, so the same seed and Cargo.lock give the same career.
#
# Needs: git with the v0.2.0 tag, a Rust toolchain, and Tauri's Linux build libraries.
set -euo pipefail

SCRIPT_VERSION=2
SEED="${1:-583}"
TAG="v0.2.0"
ROOT="$(git rev-parse --show-toplevel)"
FIXTURE="$ROOT/src-tauri/crates/db/tests/fixtures/v0.2.0-save"
WRITER="$ROOT/scripts/v020-save-fixture/writer.rs"
TARGET_TRIPLE="$(rustc -vV | sed -n 's/^host: //p')"

work="$(mktemp -d)"
cleanup() {
  git -C "$ROOT" worktree remove --force "$work/v0.2.0" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

git -C "$ROOT" rev-parse --verify --quiet "$TAG^{commit}" >/dev/null \
  || git -C "$ROOT" fetch --quiet origin "refs/tags/$TAG:refs/tags/$TAG"
commit="$(git -C "$ROOT" rev-parse "$TAG^{commit}")"
git -C "$ROOT" worktree add --quiet --detach "$work/v0.2.0" "$commit"
tree="$work/v0.2.0"

cat "$WRITER" >> "$tree/src-tauri/src/commands/game.rs"
# v0.2.0 reads its name pools in HashMap order, which std randomises per process outside any seed,
# so names and nationalities would change on every run. Sort those keys: one of the orders a real
# v0.2.0 run could take, made the same every time. Each patch must apply exactly where expected.
patch_pool_order() {
  local file="$tree/src-tauri/crates/ofm_core/src/generator/$1" from="$2" to="$3" expected="$4"
  local found
  found="$(grep -cF -- "$from" "$file" || true)"
  if [ "$found" != "$expected" ]; then
    echo "Expected $expected of '$from' in $1, found $found" >&2
    exit 1
  fi
  FROM="$from" TO="$to" perl -0pi -e 's/\Q$ENV{FROM}\E/$ENV{TO}/g' "$file"
}
patch_pool_order generation.rs \
  'let keys: Vec<&String> = names_def.pools.keys().collect();' \
  'let mut keys: Vec<&String> = names_def.pools.keys().collect(); keys.sort();' 1
patch_pool_order mod.rs \
  'let country_codes: Vec<String> = names_def.pools.keys().cloned().collect();' \
  'let mut country_codes: Vec<String> = names_def.pools.keys().cloned().collect(); country_codes.sort();' 2
# v0.2.0 committed no Cargo.lock. The first run resolves one and the fixture keeps it, so a
# regeneration builds v0.2.0 against the same crates.
if [ -f "$FIXTURE/Cargo.lock" ]; then
  cp "$FIXTURE/Cargo.lock" "$tree/src-tauri/Cargo.lock"
fi
# tauri::generate_context! needs frontendDist to exist; the test never serves it.
mkdir -p "$tree/dist"
printf '<!doctype html>\n' > "$tree/dist/index.html"

out="$work/out"
mkdir -p "$out"
# --target keeps the cfg off build scripts and proc macros, which link getrandom for the host.
OFM_FIXTURE_SEED="$SEED" OFM_FIXTURE_OUT="$out" \
  RUSTFLAGS='--cfg getrandom_backend="custom"' \
  cargo test --manifest-path "$tree/src-tauri/Cargo.toml" --release --lib \
    --target "$TARGET_TRIPLE" \
    commands::game::write_v020_save_fixture::write_v020_save_fixture \
    -- --ignored --exact --test-threads=1
# A filter that matches nothing still exits 0; the writer's output is the proof it ran.
if [ ! -f "$out/facts.json" ] || [ ! -d "$out/saves" ]; then
  echo "The v0.2.0 writer did not run: no facts.json or saves/ in $out" >&2
  exit 1
fi

rm -rf "$FIXTURE/saves"
mkdir -p "$FIXTURE"
cp -R "$out/saves" "$FIXTURE/saves"
cp "$out/facts.json" "$FIXTURE/facts.json"
cp "$tree/src-tauri/Cargo.lock" "$FIXTURE/Cargo.lock"
cat > "$FIXTURE/PROVENANCE.md" <<NOTE
# The v0.2.0 save fixture

Written by v0.2.0's own code; do not edit by hand. Regenerate with
\`scripts/generate-v020-save-fixture.sh $SEED\`.

- Tag: $TAG ($commit)
- Seed: $SEED
- Script version: $SCRIPT_VERSION
- Toolchain: $(rustc --version)

Reproducible from the seed: every row of the database and every value in \`facts.json\` come out
the same. What differs between runs is wall-clock time (the save's created and last-played stamps
in \`save_index.json\` and the database's \`game_meta\`, and the index checksum over them) and the
order v0.2.0 inserts \`player_match_stats\` rows in, not the rows. The script sorts v0.2.0's
name-pool keys, which v0.2.0 reads in a per-process random HashMap order.

\`saves/\` is the saves folder v0.2.0 left: the save database and \`save_index.json\`. The career
is synthetic: a generated world, a manager called Fixture Manager born 1 Jan 1980, and the club
with the lowest id, played through its first league match. \`facts.json\` is
what v0.2.0 reported about it when it wrote it. \`Cargo.lock\` is the dependency resolution
v0.2.0 was built with (the tag has none).
NOTE
echo "Fixture written to $FIXTURE"
