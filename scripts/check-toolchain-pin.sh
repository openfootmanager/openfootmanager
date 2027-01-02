#!/usr/bin/env bash
#
# Assert that nothing in the repository can select a Rust toolchain other than the one
# `rust-toolchain.toml` names.
#
# Why this exists: the local default toolchain and CI's pinned one used to drift, so a change
# could be clean locally and red on CI (1.95's clippy carries lints 1.94 lacks). `rust-toolchain.toml`
# fixes that for anyone running cargo — but only while nothing overrides or contradicts it.
#
# Each Mac release job passes its own target to the toolchain action. If the action and
# rust-toolchain.toml disagree, cargo can pick a toolchain the action never prepared.
#
# Deliberately enumerates rather than checking a known list of files: a script that verifies the
# four pins it already knows about passes happily on the day someone adds a fifth, which is the
# only day it matters.
#
# Usage: check-toolchain-pin.sh [workflow_dir] [toolchain_file]
# The arguments exist so the fixtures in scripts/tests/toolchain-pin/ can drive this script
# against deliberately broken repositories. Nothing else should pass them.

set -euo pipefail

# ⚠ Never pipe into `grep -q`, here or anywhere below. `grep -q` exits the moment it matches, the
# process feeding it takes SIGPIPE, and `pipefail` then reports the *pipeline* as failed even
# though the pattern was found. Every match test in this script is spelled `|| continue` or
# `&& continue`, so that inverted status silently skips the file — a real unpinned `cargo build`
# in a workflow larger than the 64 KB pipe buffer was accepted for exactly this reason, on the
# rule this script mainly exists to enforce. Buffer into a variable and use a here-string, which
# has no upstream process to kill. Fixtures `oversized-*` are generated at test time and hold
# this shut.

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
workflow_dir="${1:-$repo_root/.github/workflows}"
toolchain_file="${2:-$repo_root/rust-toolchain.toml}"

# Report paths relative to the repository so the default run reads the way it always has.
relative() { printf '%s' "${1#"$repo_root"/}"; }

fail() {
    echo "check-toolchain-pin: $1" >&2
    exit 1
}

[ -f "$toolchain_file" ] || fail "$(relative "$toolchain_file") is missing. It is what makes local cargo match CI."
[ -d "$workflow_dir" ] || fail "$(relative "$workflow_dir") is missing, so no workflow could be checked."

# channel = "1.95.0"  ->  1.95.0
channel="$(sed -n 's/^[[:space:]]*channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$toolchain_file")"
[ -n "$channel" ] || fail "no channel found in $(relative "$toolchain_file")"

case "$channel" in
    stable | beta | nightly | nightly-*)
        fail "$(relative "$toolchain_file") pins '$channel', which is a moving target. Pin an exact version."
        ;;
esac

status=0

# ── 1. Every action pin names the same version ────────────────────────────────────────────────
while IFS= read -r line; do
    file="${line%%:*}"
    rest="${line#*:}"
    lineno="${rest%%:*}"
    pin="$(printf '%s\n' "$line" | sed 's/.*dtolnay\/rust-toolchain@//; s/[[:space:]].*//')"

    if [ "$pin" != "$channel" ]; then
        echo "$(relative "$file"):$lineno: pins dtolnay/rust-toolchain@$pin but $(relative "$toolchain_file") says $channel" >&2
        status=1
    fi
done < <(grep -rn "dtolnay/rust-toolchain@" "$workflow_dir" || true)

# A shell continuation splits one command over several lines, and every rule below reads the
# file a line at a time. `cargo \` on its own line followed by `  build --release` is a real
# Rust build that no per-line pattern can see — the first line ends at the backslash and the
# second never says `cargo`. Joining the continuations first is what makes the rules read the
# commands that actually run rather than the lines they happen to be typed on.
#
# Carriage returns come off first, in their own pass. A continuation in a CRLF workflow ends
# `\` CR LF, so the backslash is no longer last and the join silently does not happen — the rule
# then reads two harmless lines instead of one `cargo build`. There is no `.gitattributes` in
# this repository, so nothing stops a CRLF file being committed. Stripping inside the join loop
# would not do: after `N` the appended line still carries its own CR.
#
# Piping sed into sed is safe in a way piping into `grep -q` is not — sed reads its input to the
# end, so there is no early exit and nothing takes SIGPIPE.
unwrap_continuations() {
    sed 's/\r$//' | sed -e :a -e '/\\$/N; s/\\\n//; ta'
}

# ── 2. Nothing overrides the toolchain on the cargo command line ──────────────────────────────
# `cargo +nightly build` beats rust-toolchain.toml outright: rustup honours the `+toolchain`
# argument above the file. It is the one spelling that defeats the pin rather than merely
# ignoring it, so it is banned rather than pin-checked — there is no version it could name that
# would be safe, because the whole point of the file is to be the single answer.
while IFS= read -r line; do
    file="${line%%:*}"
    rest="${line#*:}"
    lineno="${rest%%:*}"
    content="${rest#*:}"

    # Full-line comments are skipped, for the reason recorded under rule 3: this rule used to
    # demand a pin from a workflow whose only offence was *documenting* the spelling nobody may
    # use. Found the hard way — a new fixture was rejected for its own explanatory header rather
    # than for the command it existed to test, which made it prove nothing.
    grep -q '^[[:space:]]*#' <<<"$content" && continue

    echo "$(relative "$file"):$lineno: uses \`cargo +<toolchain>\`, which overrides $(relative "$toolchain_file")" >&2
    status=1
done < <(grep -rnE '(^|[^[:alnum:]_-])cargo[[:space:]]+\+' "$workflow_dir" || true)

# The loop above keeps line numbers, which a continuation destroys. So a second pass reads each
# file with its continuations joined and reports the file alone — worth the weaker message,
# because otherwise `cargo \` on one line and `+nightly build` on the next walks straight past
# the one rule that has no safe version to fall back on.
#
# Both greps below read the file with comments already stripped, and the first one is the reason
# why. It exists only to stop a file the loop above has already reported being reported twice,
# so it has to see what that loop saw — and the loop skips comments. Reading the raw text
# instead meant an ordinary maintainer's note ("never write cargo +nightly here") short-circuited
# the whole file, and the real override further down was never looked at. The second grep needs
# the same treatment for the mirror-image reason: a comment split across a continuation would
# otherwise join into a violation nobody wrote.
for workflow in "$workflow_dir"/*.yml "$workflow_dir"/*.yaml; do
    [ -e "$workflow" ] || continue

    code="$(grep -v '^[[:space:]]*#' "$workflow" || true)"

    joined="$(unwrap_continuations <<<"$code")"

    grep -qE '(^|[^[:alnum:]_-])cargo[[:space:]]+\+' <<<"$code" && continue
    grep -qE '(^|[^[:alnum:]_-])cargo[[:space:]]+\+' <<<"$joined" || continue

    echo "$(relative "$workflow"): uses \`cargo +<toolchain>\` across a line continuation, which overrides $(relative "$toolchain_file")" >&2
    status=1
done

# ── 3. A workflow that builds Rust installs the toolchain through the action ──────────────────
# Not because an unpinned job would otherwise get the runner's default — `rust-toolchain.toml`
# already prevents that, since rustup walks up from the checkout and installs the channel it
# names. The action prepares the selected targets and components before the build.
#
# Full-line comments are stripped first: the previous version of this matched the word `cargo`
# in a comment and demanded a pin from a workflow that builds nothing.
builds_rust='(^|[^[:alnum:]_-])cargo[[:space:]]+[+a-z]|uses:[[:space:]]*tauri-apps/tauri-action|(^|[^[:alnum:]_-])tauri[[:space:]]+build'

# `cargo deny` and `cargo machete` are not Rust builds. Both are prebuilt binaries — one shells
# out to `cargo metadata`, the other only parses manifests and greps sources — so they compile
# nothing, need no `targets`, and have no toolchain download to warm, which is the whole of what
# the rule above exists to guarantee. `rust-toolchain.toml` still governs any `cargo` they call,
# so they are pinned; they just do not need the action to be.
#
# Blanked token by token rather than line by line, so `cargo deny check && cargo build` still
# trips the rule on its second half. That matters more than it looks: a whole-line exclusion
# would turn this into a one-line bypass for any job willing to write both on one line.
#
# The trailing delimiter is load-bearing for the same reason. Matching a bare prefix would
# exempt `cargo deny-audit` — any future subcommand merely *starting* with an exempt name —
# and the exemption is meant to name two specific tools, not a namespace. Both delimiters are
# captured and put back so two exempt calls on one line still both blank.
#
# A token can end on something other than a space, which is why the trailing class carries the
# shell separators and the redirections too. `cargo deny; …` and `cargo deny>deny.log` both went
# unblanked and were reported as unpinned Rust builds — false alarms, and that is not the
# harmless direction: it is how a gate earns a reputation for noise and gets switched off.
#
# `-` is deliberately *not* in the class. Putting it there is exactly the `cargo deny-audit` hole
# again, so the two failure directions pull against each other and this class is where they meet:
# everything that can *end* a shell word, and nothing that can continue one.
strip_non_builders() {
    grep -v '^[[:space:]]*#' "$1" |
        unwrap_continuations |
        sed -E 's/(^|[^[:alnum:]_-])cargo[[:space:]]+(deny|machete)([[:space:];&|)<>]|$)/\1cargo-\2\3/g'
}

for workflow in "$workflow_dir"/*.yml "$workflow_dir"/*.yaml; do
    [ -e "$workflow" ] || continue

    commands="$(strip_non_builders "$workflow")"

    grep -qE "$builds_rust" <<<"$commands" || continue
    grep -q "dtolnay/rust-toolchain@" "$workflow" && continue

    echo "$(relative "$workflow"): builds Rust but never installs the toolchain through dtolnay/rust-toolchain@$channel" >&2
    status=1
done

if [ "$status" -ne 0 ]; then
    echo "" >&2
    fail "toolchain selection is not consistent. Fix the lines above, or the release matrices drift silently."
fi

echo "check-toolchain-pin: every Rust toolchain selection agrees on $channel"
