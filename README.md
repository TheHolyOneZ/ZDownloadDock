<div align="center">

<img src="images/icon.png" width="120" height="120" alt="ZDownloadDock">

# ZDownloadDock

**Paste a link. The file ends up downloaded, unpacked and in the right folder.**

A download manager for Windows and Linux that also does torrents and video streams,
and can use more than one internet connection at once.

<a href="https://zsync.eu/zdownloaddock/"><img src="https://img.shields.io/badge/website-zsync.eu%2Fzdownloaddock-f3f3f3?style=flat-square&labelColor=1f1f1f" alt="Website"></a>
<a href="https://zsync.eu/zdownloaddock/#download"><img src="https://img.shields.io/badge/download-Windows%20%7C%20Linux-f3f3f3?style=flat-square&labelColor=1f1f1f" alt="Download"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-f3f3f3?style=flat-square&labelColor=1f1f1f" alt="License"></a>
<img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri%202-f3f3f3?style=flat-square&labelColor=1f1f1f" alt="Built with Rust and Tauri 2">

<br>

<img src="images/downloads.webp" width="860" alt="The download list with four files loading">

</div>

---

## What is this?

I wanted one program for everything that gets downloaded. Not a browser that loses the
file when the Wi-Fi hiccups, plus a torrent client, plus something for videos, plus an
archive tool, and then half an hour of moving files around.

ZDownloadDock does all of it in one window. It is free, it has no account and no ads, and
it doesn't send anything about you anywhere.

## Features

### Downloading

- Web, FTP and SFTP with several connections per file. They adjust themselves to what the server can take.
- Interrupted downloads continue where they stopped, even after a crash.
- Torrents and magnet links. Pick the files you want, set limits, decide how long to seed.
- Video streams (HLS and DASH). You choose the quality and get one file.
- Links to GitHub releases, repositories and Hugging Face models show their files, so you can tick the ones you need. Checksums are compared after the download.
- A queue with priorities, speed limits, and a schedule for people whose internet is only fast at night.

### Several networks at once

Cable, Wi-Fi and your phone can load the same file together. If one of them drops out, the
others take over its part and the download doesn't even pause. Metered connections are left
alone unless nothing else works.

This only helps if the server allows more than one connection. Many don't, and for those
there is the [relay](#relay).

### After the download

- ZIP, RAR, 7z and TAR are unpacked on their own, also when they come in twelve parts or with a password.
- Rules sort your files. They read like normal sentences: *if the name contains "photos", save it in Pictures and tag it holiday.*
- You see what a rule would do before you turn it on, and Ctrl+Z undoes everything, moved files included.

<table>
<tr>
<td width="50%"><img src="images/networks.webp" alt="Cable and Wi-Fi share the traffic"></td>
<td width="50%"><img src="images/rules.webp" alt="Rules written as sentences"></td>
</tr>
<tr>
<td width="50%"><img src="images/video.webp" alt="Choosing the quality of a video"></td>
<td width="50%"><img src="images/github.webp" alt="Choosing files of a GitHub release"></td>
</tr>
</table>

## Install

Get it from **[zsync.eu/zdownloaddock](https://zsync.eu/zdownloaddock/#download)** or from the
[releases](https://github.com/TheHolyOneZ/ZDownloadDock/releases) here.

| System | File |
|---|---|
| Windows 10 and 11 | `x64-setup.exe` (`arm64-setup.exe` for ARM) |
| Windows without installing | `portable.zip` |
| Any Linux | `.AppImage` |
| Debian, Ubuntu, Mint | `.deb` |
| Fedora, openSUSE | `.rpm` |
| Flatpak | `.flatpak` |

> [!NOTE]
> Windows will show a blue "Windows protected your PC" window, because I don't have a paid
> certificate to sign the files with. Click **More info**, then **Run anyway**. If you want to
> be sure the file is fine, compare it with `SHA256SUMS.txt`.

There is no macOS version.

### Browser extension

It comes with the app. Open **Settings, System**, turn your browser on, and the app walks you
through it. From then on a click on a download goes to ZDownloadDock. If the app can't get the
file, the browser keeps it.

Works in Chrome, Edge, Brave, Vivaldi, Opera, Helium and Firefox. It isn't in the browser stores
yet, so you load it by hand once. Firefox forgets extensions added this way when you close it.

## Using it from other programs

`zdd` is the same app without a window:

```sh
zdd add https://example.org/file.zip --folder ~/Files --wait
zdd list --open
zdd watch
zdd serve
```

There is also a local HTTP API, off by default, that only answers on your own computer:

```sh
curl http://127.0.0.1:8990/v1/downloads \
  -H "Authorization: Bearer $TOKEN" \
  -d '{"links": ["https://example.org/file.zip"]}'
```

And webhooks, if you'd like a message in Discord or Slack when something is finished.
All of it is described [here](https://zsync.eu/zdownloaddock/docs/api.html).

### Plugins

A plugin teaches ZDownloadDock a new website. It is a single WebAssembly file, runs locked in,
and can only reach the servers it lists. You see that list before you add it.
[`plugins/internet-archive`](plugins/internet-archive) is a working one you can copy.

### Relay

Some servers allow one connection per file, and then two networks are no faster than one. If you
have a small server somewhere, run this on it:

```sh
zdd relay --host my-server.example.org
```

It fetches the file once and passes it on over all your networks. In my test network with an 80 and
a 50 Mbit/s line that was 113 instead of 75 Mbit/s. Only use a server that belongs to you, since it
sees what goes through it. The [guide](https://zsync.eu/zdownloaddock/docs/relay.html) has the rest.

## Privacy and security

Once a day the app asks GitHub whether there is a new version. You can turn that off. Nothing else
is sent.

Passwords go into the password store of your system and never into the app's own files. Archives are
opened by a separate process that can't reach your network or your other files on Linux, so a nasty
one can't do much. On Windows that process is limited too, but it can still read files.
Updates are only installed if their signature is right.

It doesn't get around DRM, paywalls or logins, and it won't.

Found a security problem? Please use [private reporting](https://github.com/TheHolyOneZ/ZDownloadDock/security/advisories/new)
instead of a public issue.

## Build it yourself

You need Rust, Node 24 with pnpm, CMake, Ninja and NASM. On Linux also the development packages of
WebKitGTK 4.1 and GTK 3.

```sh
pnpm install
pnpm native
pnpm tauri build --no-bundle
```

`pnpm native` downloads libtorrent and the Boost headers and checks them. The first build takes a
while because libtorrent is compiled along with the app.

To work on it, use `pnpm tauri dev`.

## Questions

**Can it download from YouTube?** No.

**Does it replace my torrent client?** For normal use, yes. If you run hundreds of torrents on a
server, stay with qBittorrent.

**Where is my data?** In `~/.local/share/eu.zsync.zdownloaddock` on Linux and in
`%LOCALAPPDATA%\eu.zsync.zdownloaddock` on Windows. The portable version keeps it next to the program.

**Something is broken.** Open an [issue](https://github.com/TheHolyOneZ/ZDownloadDock/issues) and say
what you did and what happened. The logs are under Settings, Look and data.

## License

[GPL-3.0-or-later](LICENSE). The licenses of everything it's built with are in the app under
Settings, About.

---

<div align="center">

Made by [TheHolyOneZ](https://github.com/TheHolyOneZ) · more tools on [zsync.eu](https://zsync.eu/) · game mods on [zlogic.eu/mods](https://zlogic.eu/mods)

</div>
