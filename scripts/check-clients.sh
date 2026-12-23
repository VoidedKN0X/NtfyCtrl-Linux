#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-only
# Compares every Ctrl app's copy of the client (src/ntfyctrl.rs on its main branch) with client/ntfyctrl.rs.
#   same      the current client
#   older     an earlier version of it: a warning, the app takes the current one with its next release
#   changed   no version of it (edited in the app, or a branch of its own): the check fails
# Needs this repository's history (git clone, or fetch-depth 0). Public files only, no token.
# Usage: scripts/check-clients.sh [app…]
set -eu
cd "$(dirname "$0")/.."
FILE=client/ntfyctrl.rs
OWNER=VoidedKN0X
APPS="${*:-AdCtrl ArrCtrl BinCtrl ChatCtrl CraftyCtrl FluxCtrl FrigateCtrl LijnCtrl MailCtrl MemoCtrl PaperCtrl PrintCtrl ProxCtrl RideCtrl SeerrCtrl SkyCtrl SynapseCtrl TrueCtrl WrtCtrl}"
out="${GITHUB_STEP_SUMMARY:-/dev/null}"
now=$(git hash-object "$FILE")
known=$(git log --format=%H -- "$FILE" | while read -r c; do git rev-parse -q --verify "$c:$FILE" || true; done)
[ -n "$known" ] || { echo "no history of $FILE here (fetch-depth: 0)"; exit 2; }
tmp=$(mktemp); trap 'rm -f "$tmp"' EXIT
bad=0
printf '| App | Client |\n|---|---|\n' >> "$out"
for a in $APPS; do
  if ! curl -fsSL --retry 3 --max-time 30 -o "$tmp" "https://raw.githubusercontent.com/$OWNER/$a-Linux/main/src/ntfyctrl.rs"; then
    s="can't be read"; bad=1; echo "::error::$a: src/ntfyctrl.rs can't be read"
  else
    h=$(git hash-object --no-filters "$tmp")
    if [ "$h" = "$now" ]; then s=same
    elif printf '%s\n' "$known" | grep -qx "$h"; then s=older; echo "::warning::$a has an older copy of $FILE"
    else s=changed; bad=1; echo "::error::$a: src/ntfyctrl.rs is no version of $FILE"
    fi
  fi
  echo "$a: $s"
  echo "| $a | $s |" >> "$out"
done
exit $bad
