#!/bin/sh
# Build NtfyCtrl for the phone here, then install it into the phone user's ~/.local (no root needed):
# window, service, app-grid entry, icon and the systemd user unit. A running service is restarted on
# the new binary; a stopped one stays stopped (see install.sh --enable).
#   PHONE=user@172.16.42.1 scripts/install-phone.sh
set -eu
cd "$(dirname "$0")/.."
PHONE="${PHONE:-user@172.16.42.1}"
SSH_OPTS="${SSH_OPTS:-}"
PROFILE="${PROFILE:-release}"
sh scripts/build-phone.sh --profile "$PROFILE" -p ntfyctrl -p ntfyctrld
T=target/aarch64-unknown-linux-musl/$PROFILE
tar -cf - -C "$T" ntfyctrl ntfyctrld -C "$PWD/data" com.vknxworks.NtfyCtrl.desktop ntfyctrl.service -C "$PWD/data/icons" com.vknxworks.NtfyCtrl.png -C "$PWD/scripts" install.sh.in |
ssh $SSH_OPTS "$PHONE" 'set -e
  d=$(mktemp -d); tar -xf - -C "$d"; mv "$d/install.sh.in" "$d/install.sh"
  sh "$d/install.sh"
  rm -rf "$d"'
