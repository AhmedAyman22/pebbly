<div align="center">

<img src="assets/readme/mark.png" width="88" alt="">

# Pebbly

**Live activities in the taskbar.**<br>
A small pill for Windows 11 and 10, inspired by Samsung One UI's Now Bar.

[![Latest release](https://img.shields.io/github/v/release/AhmedAyman22/pebbly?style=flat-square&label=release&labelColor=201E1C&color=F4A301)](https://github.com/AhmedAyman22/pebbly/releases/latest)
[![Windows 11 and 10](https://img.shields.io/badge/Windows-11%20%C2%B7%2010-4A4540?style=flat-square&labelColor=201E1C)](#known-limits)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-4A4540?style=flat-square&labelColor=201E1C)](LICENSE)

**[Download](https://github.com/AhmedAyman22/pebbly/releases/latest)** &nbsp;·&nbsp;
[pebbly.bar](https://pebbly.bar)

<br>

<img src="assets/readme/hero.png" width="880" alt="The playing song's pill in the taskbar with the music card open above it; beside it the Claude Code, match, timer, Galaxy Buds, weather and charging pills">

</div>

> [!NOTE]
> **This is a modified version of [Pebbly](https://github.com/nixesty/pebbly) by [nixesty](https://github.com/nixesty).**
> All credit for the original app goes to them. This fork is maintained by
> [AhmedAyman22](https://github.com/AhmedAyman22) and is not affiliated with or endorsed by the
> original author. Please report bugs in this version here, not upstream.
>
> Changes in this fork (since November 2026):
> - The pill floats at the top centre of the screen, like a Dynamic Island, and drops down when the cursor rests at the top edge
> - Clicking a media or Claude Code card brings that app's window to the front
> - Spotify's shuffle and repeat buttons work, through Spotify's Web API (repeat one included),
>   as do a heart, the queue, song search and Spotify's volume; see [Spotify](#spotify)
> - A wider, shorter media card
>
> Updates for this version come from [this fork's releases](https://github.com/AhmedAyman22/pebbly/releases).


<br>

A small pill sits in the taskbar and shows what's going on right now: the song that's playing, a
timer, a match's score, what Claude Code is doing. Click the pill and a card opens above it; move
the mouse away and it goes back into the pill.

## What it shows

<img src="assets/readme/pills.png" width="880" alt="Sample pills: music, Claude Code asking permission, a match, a timer, weather, a rain alert, charging, Galaxy Buds, camera and microphone, a Steam download, the shelf, a screen time limit, the clock and volume">

| Activity | What it shows |
|---|---|
| **Music** | Any app that opens a media session (Spotify, YouTube Music, browsers). The pill takes the cover's colour; with synced lyrics, the current line scrolls instead of the title. |
| **Timer and stopwatch** | Started from the picker (Win+Alt+N) or the tray menu; when time is up an alarm rings and the card opens. |
| **Quick reminders** | Press Win+Alt+Q and type "call Omar at 5", "stretch in 20 min" or "rent on 1 jan at 9"; at that time the alarm rings and the pill shows it until you press Done or +10 min. Dates work in any order ("5/1/2027", "2027-01-05", "jan 5th 2027"; a short one like 5/1 is read the way Windows writes dates), and so do repeats ("every day at 9", "every mon and thu", "every 2 hours", "on the 1st of every month"): Done waits for the next time, × in the list stops them. They can end by themselves too ("every day at 9 until 5 jan", "for 2 weeks"). One that came while the PC was off shows when Pebbly starts. |
| **Live match** | The score, minute and goals of the football and basketball teams you follow. |
| **Weather** | The clock and the weather when nothing else is on; alerts for rain, snow, storms, strong wind, extreme heat, frost and poor air quality. |
| **Sakinah** (سكينة) | Prayer times where you are, with a reminder as each prayer comes in, and the adhkar. Off until you turn it on ([below](#sakinah)). |
| **Next meeting** | A countdown to the next meeting on your Google Calendar, with **Join** for Meet, Zoom, Teams and others. Off until you add a calendar ([below](#next-meeting)). |
| **Jira** | The task you're working on: change its status and details, and time focus sessions that go into its work log. Off until you turn it on ([below](#jira)). |
| **Gmail** | A new message's sender and subject in the pill, its text on the card. Off until you sign in ([below](#gmail)). |
| **Galaxy Buds** | Both earbuds' and the case's charge, noise control; opening the case offers to connect them to the PC. |
| **Claude Code** | What Claude is doing, its task list and its permission requests; **Ask Claude** asks a question right in the card. |
| **Games** | Steam and Epic Games downloads, updates, pauses and play time. |
| **Digital Wellbeing** | The day's screen time, each app's share, the limits you set, and the week's music. |
| **Shelf** | Files you drop on the pill and new screenshots wait there until you drag them where you want them. |
| **File copying** | While Explorer copies, moves or deletes: the percentage and the time left. |
| **While you were away** | What happened while the PC was locked: work Claude finished, goals, alerts, finished downloads. |
| **System** | Volume, charging and low battery, the app using the microphone or camera, Bluetooth headphones. |

With more than one activity at a time, thin strips show to the right of the one in front; turn the
mouse wheel over the pill to switch. While a game, a video or a slideshow is full screen the pill
hides; what can't wait (Claude asking permission, a weather alert) shows on a small island at the
top of the screen.

## Cards

### Music

<img src="assets/readme/music.png" width="880" alt="The music card: cover, progress bar and buttons; beside it the same song's lyrics; below it the music pill">

The card has the cover, a wavy progress bar and a choice of audio output. **Lyrics** in the cover's
corner opens the lyrics: they come from `lrclib.net`, or when it doesn't have them from NetEase
Cloud Music or Kugou, and they flow with the song. When none of them has a slowed or sped-up
edit's lyrics, the original's are stretched to its length.

### Spotify

While Spotify's desktop app plays, the card also has a heart, the queue with song search, shuffle,
repeat and Spotify's volume. The first press opens Spotify's login in the browser; Spotify asks for
Premium.

Spotify lets a personal app like Pebbly's shared one serve only its owner and up to five people the
owner adds. If the login ends with **Spotify refused this account**, use a Spotify app of your own:

1. Open the [Spotify dashboard](https://developer.spotify.com/dashboard) with your Premium account
   and choose **Create app**. Any name and description will do.
2. Add the redirect address `http://127.0.0.1:20035/callback` exactly like this, tick **Web API**
   if it asks which API you'll use, and save.
3. Copy the app's **Client ID** (not the client secret, which Pebbly never needs).
4. Paste it in Pebbly's settings, under Media → Spotify → **Your own Spotify ID**.
5. Press the heart on the card and log in.

Changing the ID forgets the old login. Emptying the box goes back to the shared app. The environment
variable `PEBBLY_SPOTIFY_CLIENT_ID`, when set, comes before both.

### Your day

<img src="assets/readme/day.png" width="880" alt="The day's summary card, the timer card, the hourly weather card and the Digital Wellbeing card">

When nothing else is on, a click on the clock opens the day's summary: the weather, matches, the
last song played and screen time. **The week's music** shows your most played songs and artists of
the last seven days; it opens from the Digital Wellbeing card or the tray menu.

### Live

<img src="assets/readme/live.png" width="880" alt="The live match card, the Claude Code permission card, the Galaxy Buds card and the shelf card">

- The **Galaxy Buds** card is like Galaxy Wearable's: the earbuds and the case, their charge,
  where they are, their temperature, the listening time left and noise control. On Buds2 there are
  also the equalizer, ambient sound, find my earbuds, touch controls, touch and hold (it can mute
  the PC's microphone or skip the song), double tap the edge, hearing your own voice in calls,
  seamless connection and the fit test; these are kept in the earbuds and apply on the phone too.
  With more than one pair paired, the settings pick which one is shown.
- When **Claude Code** asks for permission, the card shows **Allow / Deny**
  ([below](#apps-and-scripts)).
- The **Shelf**'s buttons act on the files you selected (all of them with none selected):
  **Share** (Windows' share window; to your phone too if Quick Share is installed), **Copy text**
  (puts a screenshot's text on the clipboard), **Shrink** (a JPEG next to the original, its long
  side 1920 pixels at most) and **Zip**.

### Sakinah

A prayer companion, off until you turn it on (Settings → Sakinah). Each part has its own switch:

- As a prayer comes in, a card such as **Fajr Prayer** opens with a short verse or hadith about
  praying on time, always in Arabic, and closes by itself. It can also play one of
  Windows' notification sounds, or an adhan file of your own.
- What plays pauses at the adhan, unless you turn that off.
- A **heads-up** 10 minutes before (5 minutes to an hour), and from then on the time left in the
  pill when nothing else is on; a click shows the day's prayers. The countdown can stay all day.
- The day's prayer times on the morning card, **Now Brief**.
- **Morning and evening adhkar**, once a day each in their time: a card offers them for 5 seconds,
  and a click on it opens them in a window of their own, one by one, counting how many times each is
  said. Closed halfway, it goes on from there. The settings page opens them at any time.
- **Through the day**, a short dhikr in the pill: light (every 3 hours), moderate (every hour) or
  frequent (every 30 minutes), only while you use the PC, never over a full screen or in the quiet
  hours.
- English or Arabic. Verses, hadith and adhkar are always in Arabic; in English, the adhkar's
  window also has their meaning.

The times are worked out on the PC from your location or a city you pick, by your country's usual
method or another one, and each prayer can be moved by up to 30 minutes to match your mosque. Far
north and south, where the sun may not set or rise, they are estimates: follow your mosque there.

### Next meeting

Settings → Calendar. Pebbly reads a calendar through its private iCal link, so there is
no Google sign-in: in Google Calendar on the web, open Settings, pick your calendar under
**Settings for my calendars**, then **Integrate calendar**, and copy **Secret address in iCal
format** into the box. Add as many as eight calendars. Some work accounts don't offer the address.

- The pill counts down from 30 minutes before a meeting (15 minutes to 2 hours), with a heads-up 5
  minutes before. A minute before it starts the card opens with **Join**.
- All-day events, meetings you declined and events marked as free are left out; **Only online
  meetings** also passes over those without a link.
- The morning card, **Now Brief**, says how many meetings today has, and the next one.
- Calendars are read every 10 minutes (very large ones every 30), so a meeting added at the last
  moment can be missed.
- Whoever has the secret address can read that calendar. Pebbly keeps it encrypted for your Windows
  account. **Reset** in Google Calendar makes the old address useless.

### Jira

Your open Jira tasks, off until you turn it on and sign in (Settings → Jira). It works with Jira
Cloud (`yourteam.atlassian.net`), not with a Jira your company hosts itself.

- **Pick the task you're working on**; it waits in the pill when nothing else is on.
- On its card, change the **status**, title, priority, due date and description, or write a
  **comment**. Only what your Jira lets you change can be clicked. A description with formatting
  opens in Jira, so nothing of it is lost.
- The morning card, **Now Brief**, says how many tasks are open; a click lists them.
- **Focus sessions** count down on the task (25 minutes unless you choose otherwise) and log the
  time to its work log when they end. A session pauses by itself while the PC sleeps or is locked.
  Time Jira couldn't take is kept and sent later.

Signing in takes your Atlassian email and an **API token** you make on
[Atlassian's page](https://id.atlassian.com/manage-profile/security/api-tokens); Settings → Jira shows
the steps, with links. Atlassian's browser sign-in needs a secret inside the app, which a program
anyone can download can't keep. A token lasts up to a year; then make a new one.

### Gmail

Off until you sign in (Settings → Gmail). A new message leads the pill for a few seconds, then waits
behind what else is on until you open it: a click shows the sender, the subject and the text (the
wheel scrolls it), with **Open in Gmail** and arrows for the other new ones. It can also keep to the
Primary tab, play a sound, or say only that there is new mail.

The morning card, **Now Brief**, says how many are unread, and who wrote the newest.

Sign in with an [app password](https://support.google.com/accounts/answer/185833), not your normal
one: 16 letters made in your Google account, which needs 2-Step Verification. Google doesn't offer
them for most work and school accounts, with Advanced Protection, or when 2-Step Verification uses
only security keys; changing your Google password ends them. Pebbly opens the inbox read-only and
never marks a message as read, but an app password itself opens the whole mailbox: delete it in your
Google account when you stop using it.

## Settings

<img src="assets/readme/settings.png" width="880" alt="The settings window: pages on the left, previews of the pill and card sizes in the middle, appearance settings on the right">

The settings window opens from **Settings…** in the tray menu; every change shows on the pill at
once. The search at the top finds settings; on the Live match page it searches for teams, on the
Full screen page it adds exceptions. Ctrl+F goes to the search, Ctrl+K to the actions menu.

The **Features** page lists every feature with its on/off switch, so Pebbly shows only what you
want; **Turn everything off** is a quick way to start from nothing. With **Spotify controls** off,
Spotify is a player like any other: no heart, queue or volume, and nothing asks you to sign in.

**GitHub alerts** (Settings → GitHub) tell you when someone requests your review, and when
the GitHub Actions builds you started fail or pass. Sign in by pasting a short code on GitHub's page,
then choose which repositories Pebbly may see; it can only read pull requests and build results.
Builds are followed in the ten of those repositories pushed to last.

**GitLab alerts** (Settings → GitLab) do the same for gitlab.com: review requests, and the pipelines
you started that fail or pass, in the ten projects you pushed to last. The sign-in is a short code
too, and Pebbly can only read. A GitLab your company hosts itself isn't supported.

- **Profiles**: My setup, Work, Gaming and Minimal, from the tray menu or the Features page. Each
  keeps its own switches; the first time, it starts from yours with a few features off.
- **Quiet hours** (Features): no pop-ups or sounds between the times you choose. A timer or a
  reminder you set still rings, unless you turn that off too; a reminder then waits for the end of the
  quiet hours.
- **Order in the pill** (Appearance): your own order of what comes to the front first. Urgent
  things, such as a finished timer, stay ahead.
- **Sign out** of Spotify (Spotify page): deletes the login kept on this PC. To take Pebbly's access away
  on Spotify's side as well, remove it at [spotify.com/account/apps](https://www.spotify.com/account/apps/).

## Install

<img src="assets/readme/setup.png" width="440" align="right" alt="The setup window">

1. Download `pebbly-setup.exe` from the [latest release](https://github.com/AhmedAyman22/pebbly/releases/latest).
2. Run it. It needs no admin rights and installs to `%LOCALAPPDATA%\Programs\Pebbly` (**Change**
   picks another folder).
3. The options: **Start with Windows**, **Connect to Claude Code** (shown when Claude Code is on
   the PC), **Turn on app notifications** (off by default), **Desktop shortcut**, **Open settings
   when done**.
4. On a first install, **Next** leads to a list of features: turn off the ones you don't want.

A Start menu shortcut is always added. Running the setup again updates or repairs Pebbly. Pebbly
is uninstalled from Windows' Settings → Apps; the shortcuts, start with Windows and the Claude Code
hooks go too, and deleting the settings is up to you.

<br clear="right">

Silent install: `pebbly-setup.exe --quiet` (it leaves the app notifications setting as it is).
Silent uninstall: `"%LOCALAPPDATA%\Programs\Pebbly\pebbly-setup.exe" --uninstall --quiet`.

> [!NOTE]
> **Coming from Now Bar:** Pebbly used to be called Now Bar. Now Bar 0.5.0 or older moves to Pebbly
> by running `pebbly-setup.exe`. The settings, log and caches (the
> `%APPDATA%\NowBar` and `%LOCALAPPDATA%\NowBar` folders become `Pebbly`), start with Windows,
> the Claude Code connection and the shortcuts stay as they were; `%LOCALAPPDATA%\Programs\NowBar`
> moves to a `Pebbly` folder beside it. If your own scripts call `nowbar.exe push`, make it
> `pebbly.exe push`.

## Usage

| What | How |
|---|---|
| Open / close the card | Click the pill; the card closes by itself when the mouse leaves |
| Play / pause | Middle-click the pill |
| Switch between activities | Mouse wheel over the pill or the card |
| Timer picker | Win+Alt+N (can be changed in Settings → General) |
| New reminder | Win+Alt+Q (can be changed in Settings → Reminders) |
| Ask Claude | Win+Alt+C or Ctrl-click the pill (can be changed in Settings → Claude Code) |
| Select files on the shelf | Click a file on the card; click again to deselect it |
| Tray menu | Now Brief, Digital Wellbeing, The week's music, Ask Claude, New reminder, Start a timer or the stopwatch, Start with Windows, Settings…, Quit; **Update: x.y.z** at the top when there's a new version, **Open the match page** and **Hide the match** during a match |

**Ask Claude** needs Claude Code installed and signed in on the PC (run `claude` once in a
terminal, then `/login`).

## Apps and scripts

**From a script:** another program or a script can show an activity on the pill. When Pebbly
isn't running, the command quits without doing anything (its exit code is always 0, no output):

```
pebbly.exe push --id backup --title "Backup" --text "Documents" --progress 40
pebbly.exe push --id backup --title "Backup" --state done
```

`--state`: `run` (the default), `wait` (waiting for the user; comes to the front for a moment),
`done` (shows "Done" for 5 seconds), `clear` (removes it at once). An activity not updated for an
hour goes away by itself. Settings → Claude Code → Live activities turns this off.

**An API for apps:** other apps can show a notification or a live activity on the pill with a
single HTTP request, with their own icon, colour and up to two buttons. The API answers only on
this PC (`127.0.0.1:20034`) and stays off until you turn it on (**Turn on app notifications** in
the setup, or Settings → App notifications). The first time an app sends a request, the
pill asks ("Wants to show notifications"); your answer is remembered. The apps you allow, and what
they show, are your responsibility; Pebbly only shows it. For developers: [DOCS.md](DOCS.md).

```
curl -H "Content-Type: application/json" -d "{\"app\":\"Backup\",\"title\":\"Backup done\"}" http://127.0.0.1:20034/v1/notify
```

**Claude Code:** the setup's **Connect to Claude Code** installs the hooks; to install or remove
them by hand, use the commands below. The command writes the exe's own path, keeps a backup
(`settings.json.before-pebbly` the first time, `settings.json.pebbly-last` on every later write)
and leaves other hooks alone:

```
pebbly.exe claude-hooks install
pebbly.exe claude-hooks remove
```

The pill shows what Claude is doing and for how long ("pebbly · Editing: app.rs"); the card has
the task list's progress, the last steps and, when the work is done, the first line of the answer
("Done · 12 min · 9 files"). The card's **Allow / Deny** covers only single-line commands, files,
addresses and searches it shows in full; for a file, it shows the full path while the change
itself stays in Claude's window. Multi-line commands, questions and plan approval are answered in
Claude's window. Both stay open; whichever answers first counts. The card waits 60 seconds
(Settings → Claude Code → Live activities). It works in the desktop app's Code tab, the CLI and VS Code;
if Pebbly moves to another folder, the hooks follow it the next time it starts.

## Updates

A minute after it starts, and then once a day, Pebbly asks GitHub for the latest release
(`api.github.com`; nothing is sent but the request). **Check** in Settings → About asks without
waiting. When there's a newer one, **Update: x.y.z** shows in the tray menu and the About row turns
into **Update**. A click downloads the two exes, checks them against `SHA256SUMS.txt`, puts them in
place of the old ones and restarts Pebbly; an open settings window reopens in place with the new
version too. The About row says what is happening and, if it fails, why; if a step fails, the old
exes stay. If Pebbly is installed in a folder it can't write to (such as Program Files), the
release page opens instead. Settings → About → Check for updates turns the daily check off.
After an update **What's new** opens once, with a slide for each new feature; Settings → About opens it again.

## Files

| What | Where |
|---|---|
| Settings | `%APPDATA%\Pebbly\settings.json` |
| Reminders not done yet | `%APPDATA%\Pebbly\reminders.json`; they never leave this PC |
| Log | `%LOCALAPPDATA%\Pebbly\log.txt`: when and why the pill hid is here too (`pill: hidden (nothing active)` and the like) |
| Team crests | `%LOCALAPPDATA%\Pebbly\crests\` |
| Sakinah | `%LOCALAPPDATA%\Pebbly\sakinah.json` (which reminders were shown), `sakinah-adhkar.json` (how far the day's adhkar are), `sakinah-place.json` (the last place found) |
| Next meeting | The links, encrypted, in `settings.json`; `%LOCALAPPDATA%\Pebbly\calendar.json` (which of them no longer open) |
| Jira | `%LOCALAPPDATA%\Pebbly\jira.bin` (the sign-in, encrypted for your Windows account), `jira.json` (the task you're working on, the focus session, time not logged yet) |
| Gmail | `%LOCALAPPDATA%\Pebbly\mail.bin` (the address and app password, encrypted for your Windows account), `mail-state.json` (whether it is connected); the messages are not kept |
| The week's music | `%LOCALAPPDATA%\Pebbly\music.json` (the last seven days only) |
| What the shelf makes | Shrunk pictures and zips go next to their originals; when that folder can't be written to, into `%LOCALAPPDATA%\Pebbly\Raf\` |

## Privacy and network

Where Pebbly connects; none of them needs an API key, except Jira, which takes your own token:

| What | Where | What goes there |
|---|---|---|
| Lyrics | `lrclib.net`, then NetEase Cloud Music (`music.163.com`) and Kugou (`lyrics.kugou.com`) | The playing song's artist, title and length (Settings → Media → Lyrics turns it off) |
| Weather | Open-Meteo (`api.open-meteo.com`, `geocoding-api.open-meteo.com`) | The chosen city's coordinates |
| The place's name | OpenStreetMap (`nominatim.openstreetmap.org`) | With **Use my location**, coordinates rounded to about 1 km (the location comes from Windows, which asks first) |
| Sakinah | The two above, for its own city or **Use my location**; the prayer times need no network | The same |
| Next meeting | The calendars you add (`calendar.google.com` for Google's) | A request for each calendar's private link |
| Gmail | `imap.gmail.com` (port 993), once you sign in | Your address and app password; new messages are read from it |
| Matches | ESPN (`site.api.espn.com`), EuroLeague/EuroCup (`feeds.incrowdsports.com`, `live.euroleague.net`) | Score requests for the teams you follow; crests come from these sources too |
| Spotify's buttons | Spotify (`accounts.spotify.com`, `api.spotify.com`) | Only after you connect: your login, what you press, and requests for the player's state, the queue and whether the song is liked. The login is kept encrypted in `%LOCALAPPDATA%\Pebbly\spotify.bin` |
| Jira | Your own site (`….atlassian.net`), and `api.atlassian.com` for a token with scopes | Your email and token, the changes you make, and the focus time you log. Nothing while Jira is off |
| Updates | GitHub (`api.github.com`) | Only the latest release request |
| GitHub alerts | GitHub (`github.com`, `api.github.com`) | Once you sign in: your login (kept encrypted for your Windows account) and, once a minute, requests for your review requests and builds |
| GitLab alerts | GitLab (`gitlab.com`) | Once you sign in: your login (kept encrypted for your Windows account) and, once a minute, requests for your review requests, pushes and pipelines |
| Ask Claude | Claude Code on the PC (`claude -p`, with no tools) | Your question; Claude Code sends it to Anthropic with your own session |

What stays on this PC: the week's music is counted here; **Copy text** uses Windows' own text
recognition; **Share** only opens Windows' share window. While the paired Buds aren't connected to
this PC, Pebbly listens to nearby Bluetooth LE adverts to see the case open (it only listens and
sends nothing); Settings → Galaxy Buds → **Offer to connect when the case opens** turns this off.

With **app notifications** on, Pebbly listens only on `127.0.0.1:20034` and `[::1]`, which only
this PC can reach (if the port is taken, it writes the one Windows gives to
`%LOCALAPPDATA%\Pebbly\api.json`); with them off, no port is opened. Requests from web pages, the
network and other Windows users on this PC are refused. ShareX's screenshot folder and Windows'
`Pictures\Screenshots` are watched (Settings → Files → Screenshots). Claude Code's steps and
permission requests show in the taskbar; keep that in mind while sharing your screen.

## Known limits

- **Windows 11 or Windows 10 (1809 and later).** On Windows 10 the card's background isn't blurred
  and the icons come from Segoe MDL2 Assets; Windows 10's taskbar placement has only been tried in
  a simulation so far.
- **Galaxy Buds:** tried with Buds2; Buds2 Pro, Buds FE, Buds Core, Buds3, Buds3 FE and Buds4 use
  the same protocol, and Buds Pro is recognised too. The first Galaxy Buds, Buds+ and Buds Live
  aren't supported. While GalaxyBudsClient or Samsung's Galaxy Buds app uses the connection, Pebbly
  can't read the earbuds.
- Paused media leaves the pill after 10 minutes (Settings → Media → Stay when paused).
- The settings window shows a sample of each activity's pill, not live data.
- It works only in the main display's taskbar. When Explorer restarts, the pill comes back by
  itself; an open card closes.
- Idle use (with media paused, 2026-10-21): 5–10 ms of CPU time every 10 seconds, a 39–66 MB
  working set (25 MB private).

## Development

<details>
<summary><b>Building, tests, tools and releases</b></summary>

<br>

You need Rust (the MSVC toolchain) and, to embed the icon in the exes, the Windows SDK (`rc.exe`);
it builds without the SDK too, but then the exes keep Windows' default icon.

```
cargo b
cargo t
cargo lint
```

These are aliases in `.cargo\config.toml`, all in the quick profile: an exe as fast as a release
build, but the program isn't optimised as a whole (no LTO), so with a warm cache a build takes
seconds. `cargo lint` runs clippy inside the build. A plain `cargo build` or `cargo test` builds a
second full copy of the dependencies (tens of GB).

The output goes to `target\quick\`; clone the project to a short path (MSVC's path limit is 260
characters). `pebbly.exe` and `pebbly-settings.exe` must sit **in the same folder**: Pebbly looks for
the settings window next to itself. Copy both to `bin\` and run them from there; with start with
Windows on, the startup entry follows the copy that ran last.

**Fonts:** the pill and the card look in a `fonts\` folder next to the exe: One UI Sans if
`OneUISans*.ttf` is there (you can take it from your phone), otherwise `Inter*.ttf`, and without
that Windows' Segoe UI Variable. The settings window carries Inter inside it (`ui\fonts`).

**Tools:**

- `cargo sheet <name> -- <args>` renders sample pictures (PNG) without opening a window:
  `pillsheet`, `cardsheet`, `matchsheet`, `settingsheet`, `glyphsheet`.
  `fxsheet` (the weather's effects), `glidesheet` (the pill making room for the taskbar's buttons)
  and `islandsheet` (the in-game island) photograph the moving ones frame by frame off-screen.
- `readmesheet` with `tools\readme-images.py` redraws the pictures on this page
  (`assets\readme\`).
- `PEBBLY_SETTINGS_SHOTS=<folder> pebbly-settings.exe` photographs every settings page off-screen
  with the real renderer and closes without saving.
- `taskbarprobe`, `copyprobe`, `audioprobe`, `mediaprobe`, `footballprobe` print the taskbar,
  Explorer's copy windows, the audio outputs, the media sessions and the match data, read-only.
- `pebbly.exe --demo` starts with a one-minute sample timer; `--match-replay <folder>` replays a
  match from recorded scoreboards; `--update-from <folder>` tries an update without GitHub.
- `tools\*.ps1`: flicker, idle use, Explorer restarts and other measurements.
  `assets\make_icon.py` redraws the icon.

**Publishing a release:** raise `version` in `Cargo.toml` and run `tools\make-setup.ps1`. It builds
the release from scratch with the C runtime linked statically (no Visual C++ Redistributable
needed) into `dist\`, and deletes its build folder at the end (`-Keep` keeps it, `-Jobs` sets how
many jobs run at once; with the default 2 it takes about half an hour). Then:

```
gh release create vX.Y.Z dist\pebbly-setup.exe dist\pebbly.exe dist\pebbly-settings.exe dist\SHA256SUMS.txt
```

Releases up to 0.8.0 also carried `nowbar.exe` and `nowbar-settings.exe`, for the updater of Now Bar
0.2–0.5 (the app's name before). Those copies now move to Pebbly by running `pebbly-setup.exe`.

</details>

## License

Pebbly is licensed under the [GNU General Public License version 3](LICENSE) (GPL-3.0): you may
use, change and share the code; if you share a changed version, you have to publish its source
under the same license. Copyright © 2026 nixesty. Changes in this fork: Copyright © 2026
AhmedAyman22, under the same license.

Not covered by this license:

- The Galaxy Buds noise control icons (`src/activities/buds.rs`, `NoiseControl::icon`) were drawn
  from Samsung's SystemUI and belong to Samsung; they also show in the README's pictures.
- The Galaxy Buds pictures (`assets/buds/`; the Buds Pro, Buds2, Buds2 Pro, FE, Core, Buds3 and
  Buds4 families) come from [GalaxyBudsClient](https://github.com/timschneeb/GalaxyBudsClient);
  they are Samsung's product pictures and belong to Samsung.
- Claude's mark (`src/render/pill.rs`, `CLAUDE_ICON`) belongs to Anthropic; it shows in the
  pictures too.
- The settings window's font, Inter, comes with its own license (SIL Open Font License,
  `ui\fonts\Inter-OFL.txt`).
- Sakinah's Arabic verses are from the [Tanzil Project](https://tanzil.net)'s Quran text, unchanged
  (CC BY 3.0), in the Amiri font (SIL Open Font License, `assets/sakinah/Amiri-OFL.txt`). The
  adhkar's English is from Marmaduke Pickthall's 1930 translation for the Quran, and Pebbly's own for
  the rest. Each hadith is named beside its words. The Arabic of the adhkar is after
  [Morning-And-Evening-Adhkar-DB](https://github.com/Seen-Arabic/Morning-And-Evening-Adhkar-DB) (MIT).

---

<sub>Not affiliated with Samsung; an independent project inspired by One UI's Now Bar. The Galaxy
Buds noise control icons and earbud pictures belong to Samsung.</sub>
