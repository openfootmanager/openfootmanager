#!/usr/bin/env node
// The updater's side of a release (#583, slice C). Not built yet: the tests beside it come first.

export const FEED_TAG = "nightly-feed";

const notBuilt = () => {
  throw new Error("not built yet");
};

export const nightlyVersion = notBuilt;
export const isMinisignPublicKey = notBuilt;
export const signingPlan = notBuilt;
export const releaseOverlay = notBuilt;
export const updaterFeed = notBuilt;
export const feedVersionProblem = notBuilt;
export const publishFeed = notBuilt;
export const promoteNightlyFeed = notBuilt;
