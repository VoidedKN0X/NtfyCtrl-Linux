# NtfyCtrl for Linux phones

One small service for every [ntfy](https://ntfy.sh) notification of the Ctrl apps on a Linux phone
(postmarketOS / Phosh, aarch64 Alpine), plus a window in the Ctrl Tonal look to see what it does,
read the latest messages and subscribe to ntfy topics of your own. Native Rust; the service has no
GTK at all, the window is GTK4/libadwaita.

Without NtfyCtrl, every Ctrl app with notifications keeps a full GTK process in the background
(about 180 MB resident each, 25-30 MB of it its own) with its own ntfy connection and its own
timers. With NtfyCtrl switched on, those apps don't run in the background any more: one service of
about 5 MB holds every ntfy subscription on one connection per server, keeps the time for the apps'
background checks, and wakes an app's own code only when there is something for it to do. The
notifications are still made by each app itself, so they look exactly as before: same app name,
icon, title, body, buttons, sound and vibration, and a tap opens the app on the same screen.

## Features

- **One connection per ntfy server** for any number of topics (`/<t1>,<t2>/json`), for all Ctrl apps
  and your own topics together.
- **Nothing missed, nothing twice**: a reconnect asks the server for what came since (`since=`, kept
  per topic on disk) and drops messages already seen by their id. Retries back off from 5 seconds to
  5 minutes; when NetworkManager reports the network back or a new network, and when the phone wakes
  from suspend (logind's PrepareForSleep), every stream reconnects at once.
- **Background checks on one timer**: each app's interval is aligned to the clock (15-minute checks at
  :00, :15, …), so the phone wakes once for all apps, and checks that fell due during suspend run
  right after the resume. Daily checks (PaperCtrl's 9:00 inbox reminder) use the local time.
- **Waking an app**: through its own GApplication on the session bus (the `ntfyctrl` action with the
  push or check as JSON). An app that isn't running is started with `--gapplication-service`: no
  window, and it ends by itself ten seconds after its check. Two apps start at a time.
- **Notifications that outlive the app**: a woken app hands its notifications to NtfyCtrl with the
  exact arguments GLib's own notification backend would send, and NtfyCtrl posts, replaces and
  withdraws them by the app's id. A tap or a button starts the app if needed and runs the app's own
  action, as GLib does inside a running app. What is on screen is remembered in `$XDG_RUNTIME_DIR`, so
  a restarted service still knows its taps.
- **Apps that must stay on** (an open connection, a timer or a progress notification: MailCtrl with
  IMAP IDLE or messages to send later, ArrCtrl's "downloading" notification, AdCtrl's timed pauses,
  CraftyCtrl's monitor, PaperCtrl's waiting uploads) still run in the background for that, without
  their own ntfy connection; NtfyCtrl starts them at login instead of their own autostart entries.
- **Your own topics**: any server and topic, an optional access token or user and password (in the
  keyring only), a priority filter, mute, pause. Notifications look like the ntfy app's: emoji tags in
  front of the title, other tags under the message, priority as urgency, the click link as the tap,
  and the message's view and HTTP actions as buttons. Send a test message from the topic's page.
- **History**: the latest 200 messages and what happened to each (notified, woke an app, muted,
  filtered), kept in the service's memory only, never on disk.
- **Overview**: whether the service runs, its memory, its connections and their state, every Ctrl app
  it serves with its topics, interval, next check, last wake-up and notification categories, and
  "Check now".
- **The switch**: "Take over the Ctrl apps' notifications" in the window (or `ntfyctrl --handover
  on|off`). Off, every Ctrl app works alone as it always did.
- The series' usual: Ctrl Tonal look with amber as its own colour, "Colour from wallpaper", Reduce
  transparency, System/Light/Dark/Black, app lock with PIN (PBKDF2) and fingerprint (fprintd),
  settings backup and restore (never with logins), You page, English, Dutch, French and German.
- `ntfyctrl --status` (or `ntfyctrld --status`): what the service is doing, as JSON.

## How a Ctrl app hands over

With `~/.config/ntfyctrl/handover` present and `ntfyctrld` installed, a Ctrl app writes
`~/.config/ntfyctrl/apps.d/<app id>.json` (its topics, check interval, whether it must stay on, its
notification categories; only the topic name, never a login) and removes its own autostart entry.
The service notices the file (inotify) and subscribes. Its D-Bus interface `com.vknxworks.NtfyCtrl1`
(name `com.vknxworks.NtfyCtrl.Daemon`, at `/com/vknxworks/NtfyCtrl`) has `Notify`, `Withdraw`,
`Reload`, `CheckNow`, `Status`, `History`, `ClearHistory`, `SendTest`, `Resumed` and the `Changed`
signal. The app side is one file, [`client/ntfyctrl.rs`](client/ntfyctrl.rs), copied unchanged into
each app. A topic login (none of the Ctrl apps needs one today) would be a keyring item with
`application = com.vknxworks.NtfyCtrl`, `kind = ntfy-auth` and the attributes the registration names;
its secret is the whole Authorization header.

## Install on the phone

```
sudo apk add gtk4.0 libadwaita gnome-keyring
tar xzf NtfyCtrl-Linux-1.0.0-aarch64-alpine.tar.gz
cd NtfyCtrl-Linux-1.0.0-aarch64-alpine
sh install.sh --enable
ntfyctrl --handover on
```

`install.sh --enable` installs `ntfyctrl`, `ntfyctrld`, the app-grid entry, the icon and the systemd
user service `ntfyctrl.service` (restarted if it ever stops) and starts it. `ntfyctrl --handover on`
then hands the Ctrl apps over: each app follows the next time it starts, so log out and in once (or
open each app once). `sh install.sh --uninstall` removes everything, and the apps run by themselves
again the next time they start.

## Build

Cross-compiled on a PC for aarch64 musl against a sysroot of the phone's libraries
(`scripts/make-sysroot.sh`): `sh scripts/build-phone.sh --release -p ntfyctrl -p ntfyctrld`,
`sh scripts/make-release.sh` for the tarball, `scripts/install-phone.sh` to install over SSH.
Translations: `python3 -I scripts/i18n.py table . scripts/i18n-res` (tables from
`data/i18n/manual-*.json`). The icon: `python3 -I scripts/make-icon.py data/icons/com.vknxworks.NtfyCtrl.png`.

## Testing hooks

`NTFYCTRL_TEST=1` runs a separate instance (app id `com.vknxworks.NtfyCtrl.Test`, service
`com.vknxworks.NtfyCtrl.Test.Daemon`, its own keyring items); point `XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
`XDG_CACHE_HOME`, `XDG_STATE_HOME` at temporary folders. Ctrl apps in their own test mode talk to this
instance only. `NTFYCTRL_TAB=overview|topics|history`, `NTFYCTRL_PAGE=you|settings|settings:end|
topic-new|topic:<id>|lockon|lockoff|lockchange` (steps separated by `;`), `NTFYCTRL_THEME`,
`NTFYCTRL_PIN`, `NTFYCTRL_LOG=debug` for the service. The test service also has `TestInvoke(id, key)`,
a simulated tap. `ntfyctrl --test-forget-keys` removes a test instance's keyring items.

## Licence

GPL-3.0-only, like the other Ctrl apps.

## Not possible on Phosh

A Ctrl app woken by NtfyCtrl is a fresh process: it starts GTK without a window for a few seconds,
so a check costs about as much CPU as opening the app briefly (and on the first login after
switching over, each app starts once to hand over). Phosh shows every notification in its drawer
until it's dismissed; there is no way to list what is on screen, so after a crash of the service
NtfyCtrl relies on its own record in `$XDG_RUNTIME_DIR`. The service can't show a keyring prompt: a
topic login in a locked keyring is only read once the login keyring is unlocked (it is at login).
Android's battery exemptions and priority channels have no counterpart; Phosh decides sound and
vibration from each notification's urgency and category, which NtfyCtrl passes on unchanged.
