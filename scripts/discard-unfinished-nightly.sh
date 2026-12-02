#!/usr/bin/env bash
# Remove the draft release a nightly run left when it did not finish: a platform failed, or a newer
# push cancelled the run (Windows is the slowest job, so it is the one usually missing). Without
# this the draft, holding only the platforms that finished, sits at the top of the Releases page.
#
# Only a draft is ever deleted. A published release was finished by a run in which every platform
# succeeded (finalize-nightly), and is left alone. A stable tag (v...) run through the nightly
# workflow as an override is left for a person to look at.
set -euo pipefail

: "${RELEASE_TAG:?RELEASE_TAG is required}"

if [[ "$RELEASE_TAG" == v* ]]; then
  echo "$RELEASE_TAG is a stable tag; the nightly cleanup leaves it alone."
  exit 0
fi

if ! is_draft="$(gh release view "$RELEASE_TAG" --json isDraft --jq .isDraft)"; then
  echo "No $RELEASE_TAG release to remove (no platform got as far as uploading)."
  exit 0
fi

if [[ "$is_draft" != "true" ]]; then
  echo "$RELEASE_TAG is published; leaving it."
  exit 0
fi

# A draft has no git tag yet (GitHub creates it on publish), so there is no tag to clean up.
gh release delete "$RELEASE_TAG" --yes
echo "Removed the unfinished nightly draft $RELEASE_TAG."
