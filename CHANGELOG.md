# Changelog

What changed in each release of NtfyCtrl for Linux, newest first. Every release on the [Releases page](https://github.com/VoidedKN0X/NtfyCtrl-Linux/releases) has the same notes, with the download and its SHA-256.

This file follows the release list in the app's AppStream metadata (`data/com.vknxworks.NtfyCtrl.metainfo.xml`), which is what GNOME Software shows.

## v1.0.25 (2027-01-02)

**Fixed: no notifications after the phone's session bus was started again.** NtfyCtrl's service then went on running but couldn't show anything until the next login. Now it ends, and the system starts it again; on a PC with the phone's system, messages were shown again on the new bus.

**Fixed:** after a redirect to another server, your server's address and topic names are no longer sent along.

**Under the hood:** a file that is being saved for the first time at the very moment it is read is no longer taken for a damaged one, and the libraries for the connection to the keyring and to notifications are up to date. For half an hour on a PC, with the keyring and the notifications going away and coming back, the old and the new service showed all 90 messages each.

## v1.0.24 (2026-12-31)

**Fixed: a rare crash.** NtfyCtrl could, rarely, close by itself while a window to save a file closed.

Nothing else in it is different to use.

Seen on a PC with the phone's system and a made-up server: a settings file saved, cancelled and replaced; a topic made with another server, a name, a login and "High priority and above", saved and read back; a test message sent with that login, which arrived at the made-up server; every page in German and French on a screen of 360 points; at rest at most 10 ms of processor time in 30 seconds. On a Fairphone 6: the update from 1.0.23 with a PIN, a wrong and the right PIN, and three fresh starts. Not tried: a real server, and the window to save a file on the phone itself. The crash was too rare to show that it is gone in the app itself.

## v1.0.23 (2026-12-30)

**Fixed: saving a login while the phone asks for the keyring's password.** If you took longer than about 15 seconds to type that password, NtfyCtrl said that the login couldn't be saved. Now it waits, and saves it when you're done.

Tested on a Fairphone 6: updating over 1.0.22 with an app PIN, a wrong and a right PIN, and five starts from the lock page. The keyring's question was tried in the same system on a PC, with a made-up topic and a password typed after 25 seconds. Turning the phone itself and a finger on the screen were not tried.

## v1.0.22 (2026-12-30)

**Better: large text.** The names of the fields on a topic's page fit, or get smaller instead of being cut off. "Name shown (optional)" is now "Display name", and the line under the fields says that it's optional. The letters on your profile stay inside their square, and the text on the PIN page keeps clear of the edges of the screen.

**Also:** the line at the bottom of the profile page is in your phone's language, and the notes under the topics stand in line with the others.

Tested on a Fairphone 6: updating over 1.0.21 with an app PIN, a wrong and a right PIN, five starts from the lock page, and large text. The rest was seen in the same system on a PC, with made-up topics; the start was repeated 200 times there. Turning the phone itself and a finger on the screen were not tried.

## v1.0.21 (2026-12-30)

**Fixed: a keyring that answers late.** If your phone's keyring still waits for its password when you type your PIN, the lock page now says "Waiting for the keyring" and NtfyCtrl opens by itself as soon as the password is given. Before, it gave up and you had to type the PIN again.

**History:** a long title goes on in a second line. Where there is no room beside it, as at very large text, the time stands under the title, so that short titles are no longer cut.

Tested on a Fairphone 6: updating over 1.0.20 with an app PIN, a wrong and a right PIN, and five starts from the lock page. Large text and the rest were seen in the same system on a PC, with made-up topics; the start was repeated 200 times there. Turning the phone itself and a finger on the screen were not tried.

## v1.0.20 (2026-12-29)

At twice the text size NtfyCtrl's pages fit the screen again: the numbers on the Overview stand under each other when there is no room beside each other, and page titles and headings take two lines. A long topic name no longer makes the pages wider than the screen. With a real keyboard, Enter on the lock page gives your PIN instead of typing a digit once more. "Forgot PIN?" says what it waits for, and does nothing when NtfyCtrl was opened or locked again in the meantime.

## v1.0.19 (2026-12-29)

A long message in the history scrolls by finger from its text. Before, the finger marked the text. With a mouse it can still be marked.

A long message opens at its beginning. Before, it opened further down, with the title out of sight.

The history keeps up to 4096 characters of a message instead of 1000, so a message that is as long as ntfy allows by default is shown whole. What is still cut ends with "…", also in notifications.

In the list a message takes three lines at most, also one with many short lines.

Checked on a PC with the phone's system, a made-up ntfy server and a stand-in for the touch screen: a message of 4000 characters by finger, mouse and keyboard to its last word, a longer one, one with 31 lines, a message for a Ctrl app, all pages in low windows at normal and twice the text size, and 100 starts in a row. With 200 long messages in the history the service took about 0.6 MB more memory than before (three runs of each version). Checked on a Fairphone 6, also with a made-up server: the update from 1.0.18 with an app PIN, a wrong PIN, and a long message. Not tried: a real finger.

## v1.0.18 (2026-12-29)

**Better:** Typing with the phone on its side: when the keyboard leaves only a low strip of the window, the page scrolls to the field you type in and keeps the cursor in sight. The tab bar steps aside meanwhile. With large text, wide buttons show all their words. Pages that are built again with every message let go of what they showed before; found by reading the code.

Found by testing on a PC with the phone's system, and checked there: typing in windows as low as the keyboard leaves, at normal and twice the text size, all pages upright and sideways, new messages arriving while each tab is open, and 100 starts in a row. In the lowest strip with twice the text size, only the field's label is in sight. Checked on a Fairphone 6 with made-up topics: the update from 1.0.17 with an app PIN and a stand-in for the fingerprint reader, a wrong PIN, and changing the PIN. Not tried: a real finger, and turning the phone itself.

## v1.0.17 (2026-12-28)

**Better:** The PIN of the app lock and the sign-ins of your topics are kept more carefully. When the phone's storage is full or its keyring doesn't take a new PIN, NtfyCtrl says so and your old PIN keeps working. They also stay when the phone's keyring service, gnome-keyring, is replaced by its successor oo7. Held sideways, and with large text, the tile on the profile page stays a square. A rare case in which the app wouldn't have opened is gone; it was found by reading the code and never seen in NtfyCtrl.

Found by testing on a PC with the phone's system, and checked there: a full storage, the change of keyring service, "Forgot PIN?", 100 starts in a row, and all pages at twice the text size, upright and sideways. Checked on a Fairphone 6 with made-up topics on a stand-in server: the update from 1.0.16 with an app PIN and a stand-in for the fingerprint reader, a wrong PIN, changing the PIN, and the background service after the update, with a topic that needs a sign-in. Not tried: a real finger.

## v1.0.16 (2026-12-27)

Leaving Settings while NtfyCtrl asked for your finger could still turn fingerprint unlock on. The question now ends when you leave the page. (Seen on a Fairphone 6 with a stand-in fingerprint reader; not tried with a real finger.)

## v1.0.15 (2026-12-26)

Changing the PIN: when NtfyCtrl locked between your current and your new PIN and was opened with a fingerprint, it went on without asking for the current one, so a new PIN could be set without it. It starts at the current PIN again now.

A screen reader now says the name of the delete key on the PIN page.

Checked on a PC with the phone's system: locked at the new PIN, opened with a stand-in fingerprint reader; the current PIN is asked, a new one is refused, the old one still opens NtfyCtrl. Checked on a Fairphone 6: the update keeps the PIN; a wrong PIN is refused. Not tried: a real finger.

## v1.0.14 (2026-12-26)

Turning on "Unlock with fingerprint" asks for your PIN first now, so that nobody else can add a finger as a way in. When a fingerprint is added to or removed from your phone, fingerprint unlock turns off, and the lock page says so.

After this update, NtfyCtrl asks for your PIN once if you unlock with a fingerprint.

The fingerprint reader is given back when you leave NtfyCtrl, and the question comes back by itself when you return. A reader that another app is using is tried once more, without a red message.

Logins of topics: setting a login to "None", or removing a topic, while the phone's keyring didn't answer left the login in the keyring without a word. Now nothing changes then, and NtfyCtrl says so. When a topic couldn't be saved, its login was already gone; it stays now.

After turning the app lock on or off, Settings and the dot on the overview show it straight away.

The page that asks for your PIN in Settings has a back button now. Leaving it while the PIN is being checked turns nothing on or off afterwards, and when the lock comes on during that check, it stays on.

A setting that can't be saved is said now. In large text, messages and the buttons in questions show their whole text.

Tried on a Fairphone 6 with a made-up ntfy server and a stand-in fingerprint reader: topics, a message sent and received, the lock. The silent keyring and the lock coming on in the middle of a PIN check were tried on a PC with the phone's system. Not tried: a real finger, and logins on a real ntfy server.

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
