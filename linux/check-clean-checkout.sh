#!/usr/bin/env bash
# Enforce clean, canonical tracked source bytes before building a candidate.
set -euo pipefail
cd -- "$(git rev-parse --show-toplevel)"

# A CRLF checkout of a file with eol=crlf is correct; its index blob must
# nevertheless contain LF. Detect noncanonical index bytes even if Git's
# stat cache currently makes the worktree appear clean.
noncanonical=$(git ls-files --eol | awk '$1 ~ /^i\/(crlf|mixed)$/ && $3 == "attr/text" && ($4 == "eol=lf" || $4 == "eol=crlf")')
if [[ -n $noncanonical ]]; then
    printf '%s\n' 'Noncanonical tracked line endings (normalize the committed blobs):' "$noncanonical" >&2
    exit 1
fi

status=$(git status --porcelain --untracked-files=all)
if [[ -n $status ]]; then
    printf '%s\n' 'Use a clean checkout. Unexpected working-tree changes:' "$status" >&2
    exit 1
fi
