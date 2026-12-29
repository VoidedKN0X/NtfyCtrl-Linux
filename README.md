# NtfyCtrl for Linux phones

[![Tests](https://github.com/VoidedKN0X/NtfyCtrl-Linux/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/VoidedKN0X/NtfyCtrl-Linux/actions/workflows/ci.yml) [![Latest release](https://img.shields.io/github/v/release/VoidedKN0X/NtfyCtrl-Linux?label=release)](https://github.com/VoidedKN0X/NtfyCtrl-Linux/releases/latest) [![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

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

## Screenshots

<p><img src="data/screenshots/1-history.png" width="200" alt="Notifications from your ntfy topics"> <img src="data/screenshots/2-overview.png" width="200" alt="The service at a glance"> <img src="data/screenshots/3-topics.png" width="200" alt="Your topics"></p>

## Features

- **One connection per ntfy server** for any number of topics (`/<t1>,<t2>/json`), for all Ctrl apps
  and your own topics together.
- **Nothing missed, nothing twice**: a reconnect asks the server for what came since (`since=`, kept
  per topic on disk) and drops messages already seen by their id. Retries back off from 5 seconds to
  5 minutes; when NetworkManager reports the network back or a new network, and when the phone wakes
  from suspend (logind's PrepareForSleep), every stream reconnects at once.
- **Background checks on one timer**: each app's interval is aligned to the clock (15-minute checks at
  :00, :15, …), so the phone wakes once for all apps, and checks that fell due during suspend run
  right after the resume. Daily checks (BinCtrl's reminders, PaperCtrl's 9:00 inbox reminder) run at
  their local time, never before it and once a day; when the phone was off or asleep they come later.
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
- **History**: the latest 200 messages (up to 4096 characters of each) and what happened to each (notified, woke an app, muted,
  filtered), kept in the service's memory only, never on disk.
- **Overview**: whether the service runs, its memory, its connections and their state, every Ctrl app
  it serves with its topics, interval, next check, last wake-up and notification categories, and
  "Check now".
- **The switch**: "Take over the Ctrl apps' notifications" in the window (or `ntfyctrl --handover
  on|off`). Off, every Ctrl app works alone as it always did.
- The series' usual: Ctrl Tonal look with amber as its own colour, "Colour from wallpaper", Reduce
  transparency, System/Light/Dark/Black, app lock with PIN (PBKDF2) and fingerprint (fprintd; it
  also locks when the phone locks or sleeps, and "Forgot PIN?" asks for the phone's own password),
  settings backup and restore (never with logins), You page, English, Dutch, French and German.
- **Short vibrations** in the window when you switch tabs, flip a switch or type your PIN; a firmer
  one after a wrong PIN. They follow the phone's own feedback setting (feedbackd): on silent nothing
  vibrates. The app has no switch of its own for them.
- `ntfyctrl --status` (or `ntfyctrld --status`): what the service is doing, as JSON.

## How a Ctrl app hands over

With `~/.config/ntfyctrl/handover` present and `ntfyctrld` installed, a Ctrl app writes
`~/.config/ntfyctrl/apps.d/<app id>.json` (its topics, check interval, whether it must stay on, its
notification categories; only the topic name, never a login) and removes its own autostart entry.
The service notices the file (inotify) and subscribes. Its D-Bus interface `com.vknxworks.NtfyCtrl1`
(name `com.vknxworks.NtfyCtrl.Daemon`, at `/com/vknxworks/NtfyCtrl`) has `Notify`, `Withdraw`,
`Reload`, `CheckNow`, `Status`, `History`, `ClearHistory`, `SendTest`, `Resumed` and the `Changed`
signal. The app side is one file, [`client/ntfyctrl.rs`](client/ntfyctrl.rs), copied unchanged into
each app. `History`, `ClearHistory` and `SendTest` answer only NtfyCtrl's own window and `ntfyctrld
--status` from the same folder as the service (the message history and publishing with a stored login
are not for every program on your session; a program running as you could still imitate NtfyCtrl with
effort, so this stops casual access, not a determined one). A topic login (none of the Ctrl apps needs one today) would be a keyring item with
`application = com.vknxworks.NtfyCtrl`, `kind = ntfy-auth` and the attributes the registration names;
its secret is the whole Authorization header.

## Install on the phone

**With apk (recommended).** Add the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk) to the phone once (three commands, in its README), then:

```sh
sudo apk add ntfyctrl
```

It installs in `/usr` with everything it needs, and updates with the rest of the system (`sudo apk upgrade`, or GNOME Software's updates).

**Or by hand, from a release:**

```
sudo apk add gtk4.0 libadwaita gnome-keyring
tar xzf NtfyCtrl-Linux-<version>-aarch64-alpine.tar.gz
cd NtfyCtrl-Linux-<version>-aarch64-alpine
sh install.sh --enable
ntfyctrl --handover on
```

`install.sh --enable` installs `ntfyctrl`, `ntfyctrld`, the app-grid entry, the icon and the systemd
user service `ntfyctrl.service` (restarted if it ever stops) and starts it. `ntfyctrl --handover on`
then hands the Ctrl apps over: each app follows the next time it starts, so log out and in once (or
open each app once). `sh install.sh --uninstall` removes everything, and the apps run by themselves
again the next time they start.

## Built by GitHub

**Built by GitHub, not on a personal computer.** Releases are built by [GitHub Actions](.github/workflows/ci.yml)
from the code in this repository, natively on aarch64 in Alpine edge, after the tests pass; the job that
builds has no secrets and the job that publishes runs none of the app's code.

**Check a download.** Compare `sha256sum NtfyCtrl-Linux-<version>-aarch64-alpine.tar.gz` with the SHA-256 in
the release notes, and check where it was built with the [GitHub CLI](https://cli.github.com/):
`gh attestation verify NtfyCtrl-Linux-<version>-aarch64-alpine.tar.gz -R VoidedKN0X/NtfyCtrl-Linux --signer-workflow VoidedKN0X/ctrl-apk/.github/workflows/app-release.yml`
(the release workflow is shared by all Ctrl apps and lives in the Ctrl apk repository).

## Privacy

**No telemetry.** NtfyCtrl has no analytics, crash reporting, usage stats or tracking, and there is no
NtfyCtrl server.

- **What it connects to:** the ntfy servers of your own topics and of the topics the Ctrl apps hand over.
  Those servers see which topics you follow and your IP address. A new topic starts with `https://ntfy.sh`
  filled in, a public server; type your own instead if you have one. An address you type with `http://` is
  used without encryption.
- **Links and buttons in a message** go where the sender of the message pointed them, and only when you tap
  them: a link opens in your browser, an HTTP button sends its request from NtfyCtrl. Pictures and
  attachments are never downloaded; only an attachment's name is shown.
- **Messages:** the latest 200 are kept in the service's memory only, never on disk. For the notifications on
  screen, their links and what their buttons send are in
  `$XDG_RUNTIME_DIR`, which is gone when you log out.
- **Logins** of your topics are in the phone's keyring only, never in a file, a backup or the log. So are
  the app lock's keys; the PIN itself is never stored.
- **On the phone, not encrypted, in files only you can read:** your topics (server, name, filters) and the
  settings in `~/.config/ntfyctrl`, what the Ctrl apps handed over (their topics, check times and
  notification categories) in its folder `apps.d`, and in `~/.local/state/ntfyctrl` how far each topic was
  read (times and message ids) and when each daily check last ran. The app lock's wrong tries and waiting time
  are in `~/.local/share/ntfyctrl`. Anyone who can read those files knows the
  topic names, and on a server without logins a topic's name is all it takes to read it.
- **The log** never has a topic's name, a full address or the text of a message in it.
- The links on the You page (sponsor, report a bug, source code, licence) open in your browser, only when
  you tap them.

## Security

Found a security problem? Please don't open a public issue: [report it privately](https://github.com/VoidedKN0X/NtfyCtrl-Linux/security/advisories/new). [SECURITY.md](SECURITY.md) says what counts, which versions get fixes and how releases are built and protected.

## Not possible on Phosh

A Ctrl app woken by NtfyCtrl is a fresh process: it starts GTK without a window for a few seconds,
so a check costs about as much CPU as opening the app briefly (and on the first login after
switching over, each app starts once to hand over). Phosh shows every notification in its drawer
until it's dismissed; there is no way to list what is on screen, so after a crash of the service
NtfyCtrl relies on its own record in `$XDG_RUNTIME_DIR`. The service can't show a keyring prompt: a
topic login in a locked keyring is only read once the login keyring is unlocked (it is at login).
Android's battery exemptions and priority channels have no counterpart; Phosh decides sound and
vibration from each notification's urgency and category, which NtfyCtrl passes on unchanged.

## Building

See [DEVELOPMENT.md](DEVELOPMENT.md) for building from source.

## Support the project

NtfyCtrl is free and open source. If it's useful to you, you can support development on [GitHub Sponsors](https://github.com/sponsors/VoidedKN0X). Bugs and ideas are welcome in the [issue tracker](https://github.com/VoidedKN0X/NtfyCtrl-Linux/issues). Starring the repo helps too.

## The Ctrl series

Native apps for self-hosted services and everyday tools, all with the same design. Most of them exist for Android and for Linux phones (postmarketOS / Phosh). The Android apps install from their Releases page or the [CtrlF-Droid](https://github.com/VoidedKN0X/CtrlF-Droid) F-Droid repo, the Linux apps with apk from the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk).

| App | What it's for | Android | Linux |
| --- | --- | --- | --- |
| AdCtrl | Control your AdGuard Home DNS server | [AdCtrl](https://github.com/VoidedKN0X/AdCtrl) | [AdCtrl-Linux](https://github.com/VoidedKN0X/AdCtrl-Linux) |
| ArrCtrl | Radarr, Sonarr, Prowlarr, Bazarr, qBittorrent, autobrr and Cleanuparr in one app | [ArrCtrl](https://github.com/VoidedKN0X/ArrCtrl) | [ArrCtrl-Linux](https://github.com/VoidedKN0X/ArrCtrl-Linux) |
| AskCtrl | Chat with Claude, OpenAI and your own AI servers, with your own keys | [AskCtrl](https://github.com/VoidedKN0X/AskCtrl) | [AskCtrl-Linux](https://github.com/VoidedKN0X/AskCtrl-Linux) |
| AuthCtrl | Offline two-factor authenticator with an encrypted vault | [AuthCtrl](https://github.com/VoidedKN0X/AuthCtrl) | [AuthCtrl-Linux](https://github.com/VoidedKN0X/AuthCtrl-Linux) |
| BeamCtrl | TV remote for phones with an IR blaster | [BeamCtrl](https://github.com/VoidedKN0X/BeamCtrl) | – |
| BinCtrl | Waste collection calendar for Belgium, with reminders | [BinCtrl](https://github.com/VoidedKN0X/BinCtrl) | [BinCtrl-Linux](https://github.com/VoidedKN0X/BinCtrl-Linux) |
| CallCtrl | Phone app: dialer, call history and in-call screen | [CallCtrl](https://github.com/VoidedKN0X/CallCtrl) | – |
| CameraCtrl | Private camera with RAW (DNG) on every lens | [CameraCtrl](https://github.com/VoidedKN0X/CameraCtrl) | [CameraCtrl-Linux](https://github.com/VoidedKN0X/CameraCtrl-Linux) |
| ChatCtrl | Matrix chat client for matrix.org and self-hosted Synapse | [ChatCtrl](https://github.com/VoidedKN0X/ChatCtrl) | [ChatCtrl-Linux](https://github.com/VoidedKN0X/ChatCtrl-Linux) |
| ClockCtrl | Alarms, timers, stopwatch and world clock | [ClockCtrl](https://github.com/VoidedKN0X/ClockCtrl) | [ClockCtrl-Linux](https://github.com/VoidedKN0X/ClockCtrl-Linux) |
| ContactCtrl | Contacts: browse, edit, import and export | [ContactCtrl](https://github.com/VoidedKN0X/ContactCtrl) | – |
| CordCtrl | Unofficial, native Discord client | [CordCtrl](https://github.com/VoidedKN0X/CordCtrl) | [CordCtrl-Linux](https://github.com/VoidedKN0X/CordCtrl-Linux) |
| CraftyCtrl | Manage Minecraft servers on Crafty Controller | [CraftyCtrl](https://github.com/VoidedKN0X/CraftyCtrl) | [CraftyCtrl-Linux](https://github.com/VoidedKN0X/CraftyCtrl-Linux) |
| DateCtrl | Calendar for the calendars on your phone and your accounts | [DateCtrl](https://github.com/VoidedKN0X/DateCtrl) | [DateCtrl-Linux](https://github.com/VoidedKN0X/DateCtrl-Linux) |
| DiagCtrl | Offline phone tests and reports | [DiagCtrl](https://github.com/VoidedKN0X/DiagCtrl) | – |
| DocCtrl | Private, offline viewer for PDFs, e-books and comics | [DocCtrl](https://github.com/VoidedKN0X/DocCtrl) | [DocCtrl-Linux](https://github.com/VoidedKN0X/DocCtrl-Linux) |
| FilesCtrl | File manager with NFS, SMB, SFTP, FTP and WebDAV | [FilesCtrl](https://github.com/VoidedKN0X/FilesCtrl) | [FilesCtrl-Linux](https://github.com/VoidedKN0X/FilesCtrl-Linux) |
| FluxCtrl | Native Fluxer chat client with voice and video calls | [FluxCtrl](https://github.com/VoidedKN0X/FluxCtrl) | [FluxCtrl-Linux](https://github.com/VoidedKN0X/FluxCtrl-Linux) |
| FrigateCtrl | Watch and review your Frigate NVR cameras | [FrigateCtrl](https://github.com/VoidedKN0X/FrigateCtrl) | [FrigateCtrl-Linux](https://github.com/VoidedKN0X/FrigateCtrl-Linux) |
| GalleryCtrl | Private, offline gallery with an encrypted vault | [GalleryCtrl](https://github.com/VoidedKN0X/GalleryCtrl) | [GalleryCtrl-Linux](https://github.com/VoidedKN0X/GalleryCtrl-Linux) |
| HomeCtrl | Native app for your Home Assistant | [HomeCtrl](https://github.com/VoidedKN0X/HomeCtrl) | [HomeCtrl-Linux](https://github.com/VoidedKN0X/HomeCtrl-Linux) |
| ImmichCtrl | Photos and backup for your Immich server | [ImmichCtrl](https://github.com/VoidedKN0X/ImmichCtrl) | [ImmichCtrl-Linux](https://github.com/VoidedKN0X/ImmichCtrl-Linux) |
| JellyCtrl | Movies, shows, music and Live TV from Jellyfin | [JellyCtrl](https://github.com/VoidedKN0X/JellyCtrl) | [JellyCtrl-Linux](https://github.com/VoidedKN0X/JellyCtrl-Linux) |
| LijnCtrl | Live De Lijn bus and tram departures | [LijnCtrl](https://github.com/VoidedKN0X/LijnCtrl) | [LijnCtrl-Linux](https://github.com/VoidedKN0X/LijnCtrl-Linux) |
| LinkCtrl | Connect your phone and computer (KDE Connect) | [LinkCtrl](https://github.com/VoidedKN0X/LinkCtrl) | [LinkCtrl-Linux](https://github.com/VoidedKN0X/LinkCtrl-Linux) |
| LumenCtrl | Private, offline photo and video editor | [LumenCtrl](https://github.com/VoidedKN0X/LumenCtrl) | [LumenCtrl-Linux](https://github.com/VoidedKN0X/LumenCtrl-Linux) |
| MailCtrl | Email for Gmail and Proton Mail | [MailCtrl](https://github.com/VoidedKN0X/MailCtrl) | [MailCtrl-Linux](https://github.com/VoidedKN0X/MailCtrl-Linux) |
| MapsCtrl | Private, offline maps and navigation | [MapsCtrl](https://github.com/VoidedKN0X/MapsCtrl) | [MapsCtrl-Linux](https://github.com/VoidedKN0X/MapsCtrl-Linux) |
| MemoCtrl | Notes on your Memos server | [MemoCtrl](https://github.com/VoidedKN0X/MemoCtrl) | [MemoCtrl-Linux](https://github.com/VoidedKN0X/MemoCtrl-Linux) |
| NaviCtrl | Music player for Navidrome servers | [NaviCtrl](https://github.com/VoidedKN0X/NaviCtrl) | [NaviCtrl-Linux](https://github.com/VoidedKN0X/NaviCtrl-Linux) |
| **NtfyCtrl** (this app) | Shared ntfy push service for the Ctrl apps, with topics and history | – | [NtfyCtrl-Linux](https://github.com/VoidedKN0X/NtfyCtrl-Linux) |
| PaperCtrl | Scan and browse documents on Paperless-ngx | [PaperCtrl](https://github.com/VoidedKN0X/PaperCtrl) | [PaperCtrl-Linux](https://github.com/VoidedKN0X/PaperCtrl-Linux) |
| PrintCtrl | Bambu Lab printers through Bambuddy, and Spoolman spools | [PrintCtrl](https://github.com/VoidedKN0X/PrintCtrl) | [PrintCtrl-Linux](https://github.com/VoidedKN0X/PrintCtrl-Linux) |
| ProxCtrl | Manage your Proxmox VE server | [ProxCtrl](https://github.com/VoidedKN0X/ProxCtrl) | [ProxCtrl-Linux](https://github.com/VoidedKN0X/ProxCtrl-Linux) |
| RecorderCtrl | Private, offline voice recorder | [RecorderCtrl](https://github.com/VoidedKN0X/RecorderCtrl) | [RecorderCtrl-Linux](https://github.com/VoidedKN0X/RecorderCtrl-Linux) |
| ReelCtrl | Video and music player for the files on your phone and network streams | [ReelCtrl](https://github.com/VoidedKN0X/ReelCtrl) | [ReelCtrl-Linux](https://github.com/VoidedKN0X/ReelCtrl-Linux) |
| RideCtrl | Offline maintenance, fuel and mod log for your vehicles | [RideCtrl](https://github.com/VoidedKN0X/RideCtrl) | [RideCtrl-Linux](https://github.com/VoidedKN0X/RideCtrl-Linux) |
| SeerrCtrl | Request movies and shows on Seerr / Jellyseerr | [SeerrCtrl](https://github.com/VoidedKN0X/SeerrCtrl) | [SeerrCtrl-Linux](https://github.com/VoidedKN0X/SeerrCtrl-Linux) |
| SendCtrl | Send files and text to nearby devices with LocalSend | [SendCtrl](https://github.com/VoidedKN0X/SendCtrl) | [SendCtrl-Linux](https://github.com/VoidedKN0X/SendCtrl-Linux) |
| ShutterCtrl | Remote control and photo transfer for Canon cameras | [ShutterCtrl](https://github.com/VoidedKN0X/ShutterCtrl) | – |
| SkyCtrl | Weather, air quality, pollen and warnings for your places | [SkyCtrl](https://github.com/VoidedKN0X/SkyCtrl) | [SkyCtrl-Linux](https://github.com/VoidedKN0X/SkyCtrl-Linux) |
| SoundCtrl | JBL headphones and speakers, without the account | [SoundCtrl](https://github.com/VoidedKN0X/SoundCtrl) | – |
| SumCtrl | Offline calculator, unit converter and work tools | [SumCtrl](https://github.com/VoidedKN0X/SumCtrl) | [SumCtrl-Linux](https://github.com/VoidedKN0X/SumCtrl-Linux) |
| SynapseCtrl | Administer your Matrix Synapse server | [SynapseCtrl](https://github.com/VoidedKN0X/SynapseCtrl) | [SynapseCtrl-Linux](https://github.com/VoidedKN0X/SynapseCtrl-Linux) |
| TalkCtrl | Cardo intercom settings, radio and updates | [TalkCtrl](https://github.com/VoidedKN0X/TalkCtrl) | – |
| TapoCtrl | Tapo plugs, bulbs and cameras on your home network | [TapoCtrl](https://github.com/VoidedKN0X/TapoCtrl) | [TapoCtrl-Linux](https://github.com/VoidedKN0X/TapoCtrl-Linux) |
| TextCtrl | Private SMS and MMS messaging | [TextCtrl](https://github.com/VoidedKN0X/TextCtrl) | – |
| TrueCtrl | Monitor and manage your TrueNAS server | [TrueCtrl](https://github.com/VoidedKN0X/TrueCtrl) | [TrueCtrl-Linux](https://github.com/VoidedKN0X/TrueCtrl-Linux) |
| TubeCtrl | YouTube without ads, with SponsorBlock, Return YouTube Dislike and DeArrow | [TubeCtrl](https://github.com/VoidedKN0X/TubeCtrl) | [TubeCtrl-Linux](https://github.com/VoidedKN0X/TubeCtrl-Linux) |
| VaultCtrl | Bitwarden and Vaultwarden password manager | [VaultCtrl](https://github.com/VoidedKN0X/VaultCtrl) | [VaultCtrl-Linux](https://github.com/VoidedKN0X/VaultCtrl-Linux) |
| WakeCtrl | Keep the screen awake, per app or while charging | [WakeCtrl](https://github.com/VoidedKN0X/WakeCtrl) | – |
| WrtCtrl | Manage your OpenWrt router | [WrtCtrl](https://github.com/VoidedKN0X/WrtCtrl) | [WrtCtrl-Linux](https://github.com/VoidedKN0X/WrtCtrl-Linux) |

## License

GPL-3.0-only, like the other Ctrl apps.
