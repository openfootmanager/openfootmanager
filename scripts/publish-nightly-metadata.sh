#!/usr/bin/env bash
# Publishes one nightly's metadata to the nightly metadata branch, which the website reads: the
# nightly's entry in nightly-history.json and, only if it is the latest nightly, the branch's
# nightly-release-manifest.json and nightly-checksums.txt (#1552).
#
# Run by nightly-release-manifest.yml from a full-history checkout holding this nightly's
# nightly-release-manifest.json and nightly-checksums.txt. Writes `latest=true|false` to
# $GITHUB_OUTPUT: whether this nightly is now the latest, which gates the website rebuild.
#
# Metadata runs of different nightlies overlap (one group per tag, so none cancels another), and
# git is the lock: a push refused because another run moved the branch is redone on the new tip.
# Whether this nightly is the latest is decided there too, from the branch's own latest, so a
# decision taken earlier cannot be stale.
set -euo pipefail

branch="${RELEASE_METADATA_BRANCH:-release-metadata-nightly}"
history_script="$PWD/.github/scripts/update-nightly-history.mjs"
attempts=5

git config user.name "github-actions[bot]"
git config user.email "41898282+github-actions[bot]@users.noreply.github.com"

for attempt in $(seq 1 "$attempts"); do
  worktree_dir="$(mktemp -d)"
  # A branch that does not exist yet (the first nightly) cannot be fetched; it is made below.
  git fetch -q origin "+refs/heads/$branch:refs/remotes/origin/$branch" || true

  if git show-ref --verify --quiet "refs/remotes/origin/$branch"; then
    git worktree add -q --detach "$worktree_dir" "origin/$branch"
  else
    git worktree add -q --detach "$worktree_dir"
    git -C "$worktree_dir" checkout -q --orphan "nightly-metadata-$attempt"
    git -C "$worktree_dir" rm -rfq --ignore-unmatch . || true
    find "$worktree_dir" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
  fi

  # The last 30 builds with the commits between each, which the website's download page lists
  # as "Previous nightlies": every nightly's, whether or not it is the latest. git log runs here,
  # in the full-history checkout.
  if node "$history_script" "$worktree_dir/nightly-history.json" nightly-release-manifest.json; then
    if [ -f "$worktree_dir/nightly-history.json" ]; then
      git -C "$worktree_dir" add nightly-history.json
    fi
  else
    echo "::warning::nightly history not updated"
  fi

  latest="$(node "$history_script" moves-latest "$worktree_dir/nightly-release-manifest.json" nightly-release-manifest.json)"
  if [ "$latest" = "true" ]; then
    cp nightly-release-manifest.json nightly-checksums.txt "$worktree_dir"/
    git -C "$worktree_dir" add nightly-release-manifest.json nightly-checksums.txt
  else
    echo "A nightly published after ${RELEASE_TAG:-this one} is the latest; it stays the latest."
  fi

  published=false
  if git -C "$worktree_dir" diff --cached --quiet; then
    echo "No nightly metadata changes to publish."
    published=true
  else
    git -C "$worktree_dir" commit -q -m "chore: update nightly release metadata for ${RELEASE_TAG:-manual}"
    if git -C "$worktree_dir" push -q origin "HEAD:refs/heads/$branch"; then
      published=true
    fi
  fi
  git worktree remove --force "$worktree_dir"

  if [ "$published" = true ]; then
    echo "latest=$latest" >> "$GITHUB_OUTPUT"
    exit 0
  fi
  echo "The metadata branch moved under this run (attempt $attempt of $attempts); publishing again on its new tip."
done

echo "::error::the nightly metadata branch refused this run's push $attempts times."
exit 1
