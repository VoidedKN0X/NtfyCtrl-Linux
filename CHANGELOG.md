# Changelog

What changed in each release of NtfyCtrl for Linux, newest first. Every release on the [Releases page](https://github.com/VoidedKN0X/NtfyCtrl-Linux/releases) has the same notes, with the download and its SHA-256.

This file follows the release list in the app's AppStream metadata (`data/com.vknxworks.NtfyCtrl.metainfo.xml`), which is what GNOME Software shows.

## v1.0.13 (2026-12-25)

When the file with your topics is damaged, NtfyCtrl's service no longer forgets how far it had read each topic, so messages from before don't come again or get lost. When the lock's own files are gone and this phone's keyring doesn't answer yet, NtfyCtrl waits with a page that says so. The keys of the PIN page stay in place while its text changes; at large text, taps could miss. What a keyring that doesn't answer or a damaged file means for the app lock is now told in the PIN page itself. Not tried: fingerprint, and a public ntfy server. New: short vibrations on tabs, switches and PIN keys, and a firmer one for a wrong PIN, in the same places as on Android. They follow the phone's own feedback setting.

## v1.0.12 (2026-12-25)

What you typed stays when NtfyCtrl locks: a half-filled topic was lost before. Open pages and windows are hidden while the app is locked and come back when you unlock it.

## v1.0.11 (2026-12-24)

With the app lock on, opening the menu of a text field no longer locks the app. When the phone's keyring doesn't answer, the lock screen says so instead of calling a right PIN wrong. The app's description in Dutch, French and German.

## v1.0.10 (2026-12-23)

Daily reminders of your apps no longer come too early and get lost: a daily check never runs before its time and once a day, and it is tried again when the app couldn't be started.

## v1.0.9 (2026-12-23)

The app lock's settings now say correctly that your phone checks the fingerprint.

## v1.0.8 (2026-12-23)

Tapping a message in History opens it. The overview no longer runs off the screen at large text in French and German. Stricter writing of private files.

## v1.0.7 (2026-12-22)

The background service now reports the same version as the app (it used to say 1.0.0).

## v1.0.6 (2026-12-22)

No visible change: ten new tests guard what the background service decides on its own (a message is shown once, where a reconnect starts, when checks run).

## v1.0.5 (2026-12-22)

The background service now gives the message history, and sends test messages, only to NtfyCtrl itself, not to any program on the phone. The app lock is harder to get around: it stays on if its file is deleted, it locks when the phone locks or sleeps, and Forgot PIN asks for the phone password first. Tapping the tab you are already on scrolls to the top, and messages show above the tab bar.

## v1.0.4 (2026-12-16)

Final review on a real phone: layout and text fixes (labels no longer cut off, in all four languages), lower idle CPU use where found, and screenshots for GNOME Software. Details in the commits.

## v1.0.3 (2026-12-15)

The floating tab bar sits lower: 12 px above the bottom edge instead of higher up, with lists, mini player, buttons and toasts moved along.

## v1.0.2 (2026-12-15)

Fixes from a security review and testing on a real phone: the app lock checks one PIN at a time (also for Enter on a keyboard), plus app-specific fixes listed in the commits.

## v1.0.1 (2026-12-15)

Full review: memory leaks fixed, lower idle battery use, smoother scrolling with the Android blur, text grows with the system text size, no keyboard popping up on page open, a "Run in the background" switch where the app can run in the background, translations and dates in your language, and many smaller look and stability fixes.

## v1.0.0 (2026-12-14)

First release.
