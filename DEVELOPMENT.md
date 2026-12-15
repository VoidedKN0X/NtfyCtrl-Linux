# Developing NtfyCtrl for Linux

Notes for building and testing NtfyCtrl. For what the app does and how to install it, see
[README.md](README.md).

## Build

Cross-compiled on a PC for aarch64 musl against a sysroot of the phone's libraries
(`scripts/make-sysroot.sh`): `sh scripts/build-phone.sh --release -p ntfyctrl -p ntfyctrld`,
`sh scripts/make-release.sh` for the tarball, `scripts/install-phone.sh` to install over SSH.
Translations: `python3 -I scripts/i18n.py table . scripts/i18n-res` (tables from
`data/i18n/manual-*.json`). The icon: `python3 -I scripts/make-icon.py data/icons/com.vknxworks.NtfyCtrl.png`.

## Testing hooks

The hooks exist only in builds with the `testhooks` cargo feature (off by default, never in a
release): `sh scripts/build-phone.sh --release -p ntfyctrl -p ntfyctrld --features ntfyctrl/testhooks,ntfyctrld/testhooks`.

`NTFYCTRL_TEST=1` runs a separate instance (app id `com.vknxworks.NtfyCtrl.Test`, service
`com.vknxworks.NtfyCtrl.Test.Daemon`, its own keyring items); point `XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
`XDG_CACHE_HOME`, `XDG_STATE_HOME` at temporary folders. Ctrl apps in their own test mode talk to this
instance only. `NTFYCTRL_TAB=overview|topics|history`, `NTFYCTRL_PAGE=you|settings|settings:end|
topic-new|topic:<id>|lockon|lockoff|lockchange` (steps separated by `;`), `NTFYCTRL_THEME`,
`NTFYCTRL_PIN`, `NTFYCTRL_LOG=debug` for the service. The test service also has `com.vknxworks.NtfyCtrl1.Test.TestInvoke(id, key)`,
a simulated tap (test builds only). `ntfyctrl --test-forget-keys` removes a test instance's keyring items.

`NTFYCTRL_TEST_FRAMES=12` scrolls the visible list for 4 s after 12 s and prints the frame times
(`CTRL_BLUR=0` turns the blur behind the tab bar off, `CTRL_BLUR_RADIUS=<px>` changes its radius).

`NTFYCTRL_TEST_SOAK=<s>` steps through the screens every <s> seconds (memory, threads), `CTRL_TEST_RELEASE=1`
reports whether closed screens were freed. `NTFYCTRL_TEST_FONT=1.25` or `CTRL_FONT_SCALE=1.25` scales every text as the phone's text size setting would (GtkSettings gtk-xft-dpi), for
checking layouts with large text.

## Releases

Releases are built by GitHub Actions, not on the PC (`.github/workflows/ci.yml`): bump `version` in
`Cargo.toml`, write the release note as the commit message's body, push to main. The tests run first;
then `scripts/make-release.sh` builds the tarball natively on aarch64 in Alpine edge, and the release is
published with the tarball, its SHA-256 and a build attestation.
