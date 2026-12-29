# Install and deploy

English | [繁體中文](INSTALL.zh-TW.md)

## Quick install (Windows)

You need Windows 10 or 11, an internet connection and at least 30 GB of free space. KeyUp also works without a graphics card, but making songs takes longer.

1. **Install.** Run `karaoke-<version>-windows-x64-setup.exe` and follow the steps.
   If "Windows protected your PC" appears, make sure you trust where the file came from, then choose "More info" → "Run anyway".
2. **Open KeyUp and choose how you will use it.** Choose "Living room" or "Party" for singing together, "Friends far away" for online rooms, or "Just me" for singing on this computer only.
3. **Create the owner account.** Enter a name. The PIN has 6 digits or more. Set one if phones will connect.
4. **Choose song languages and how songs are processed.** The option marked "Recommended" is a good choice. If you choose to download after setup, the next step lists every item and its size, and nothing downloads until you confirm.
5. **Choose speakers and microphones,** then finish setup. When Windows asks about network access, choose "Allow" if you want to add songs from phones.
6. **Import the first song.** Choose "Import songs" and paste a YouTube or Bilibili link, or choose an audio file on the computer. The first song waits for the models and the Python environment, which can take a long time on a slow connection.
7. **Add songs from a phone.** Connect the phone to the same Wi-Fi and scan the QR code on the screen.

If you do not want to wait for downloads, or the computer cannot run the models, turn on "Simple mode" under Settings → Import. New songs then keep the vocals, have no scoring and need no models.

If something does not work, see [Troubleshooting](#troubleshooting).

> **Not tested yet:** a complete install on a clean computer, real microphones, speakers, amplifiers, phones and iPhones, and the macOS and Linux desktop apps. The server install steps for Linux and macOS and the kiosk steps have not been run either.

## Contents

- [Windows desktop app](#windows-desktop-app)
- [Updating](#updating)
- [macOS and Linux desktop apps](#macos-and-linux-desktop-apps)
- [Server](#server)
- [Docker and NAS](#docker-and-nas)
- [Music servers](#music-servers)
- [HTTPS and phone microphones](#https-and-phone-microphones)
- [Sharing work between computers](#sharing-work-between-computers)
- [Amplifiers and karaoke rooms](#amplifiers-and-karaoke-rooms)
- [Kiosk](#kiosk)
- [Phones](#phones)
- [Building from source](#building-from-source)
- [Code signing](#code-signing)
- [Troubleshooting](#troubleshooting)

## Windows desktop app

The installer only installs for the current user, in `%LOCALAPPDATA%\KeyUp`. It needs no administrator rights, installs no services and does not change the firewall. The interface uses the Microsoft Edge WebView2 that is part of Windows 11. On Windows 10, the installer downloads it from Microsoft if it is missing.

The Microsoft Visual C++ runtime that the models need is included next to the program (`msvcp140*.dll`, `vcruntime140*.dll`), so you do not have to install it. When you use the zip, extract all of it, not only the exe.

### What gets downloaded

The installer only contains the program. Everything else is downloaded from its author's site when it is needed, into the `tools`, `worker-env` and `models` folders:

| Item | When | Size (approx.) |
|---|---|---|
| WebView2 | During installation, only if missing | A 2 MB installer, which downloads the rest |
| FFmpeg, yt-dlp, Deno | The first time importing, searching or playing needs them | 150 MB in total |
| Python environment (with uv) | Together with the models, on computers with an NVIDIA graphics card | 2.3 GB with an NVIDIA card, 0.5 GB without. Installing needs at least 9 GB of free space |
| Models | After you choose a processing option in setup, or under Settings → "Models" | See below |

The size of the models depends on the processing option and the song languages. Every option separates lead and backing vocals. The default languages are Mandarin, Japanese, Korean and English:

| Option | Models (4 default languages) | With tools and Python environment (NVIDIA) | Notes |
|---|---|---|---|
| Fast, Balanced (CPU only) | about 1.4 and 2.2 GB | about 0.2 GB more | No Python environment. Lyrics recognition is weaker, and separation takes about three times the length of the song |
| Fast | 8.2 GB | about 10.7 GB | About 4 GB of video memory or more |
| Balanced | 9.0 GB | about 11.4 GB | About 4 GB of video memory or more |
| Best | 16.9 GB | about 19.4 GB | 10 GB of video memory (8 GB works while nothing else needs it) and 16 GB of memory or more |

- Adding Taiwanese Hokkien or Cantonese does not change the size of Fast and Balanced. In Best, Taiwanese adds 4.7 GB and Cantonese adds 3.6 GB. With both, the total is 25.2 GB.
- Fewer languages mean smaller downloads. With Mandarin only, Balanced is 5.7 GB and Best is 10.1 GB.
- The sizes for graphics cards include the language model that reads video titles (1.3 GB). You can turn it off under Settings → "Models" → "Advanced".
- Songs in other languages can still be imported. If a model is missing, KeyUp asks before downloading it.
- The models that separate the two singers of a duet are optional and not included in these sizes. They need a graphics card: one for a man and a woman (527 MB, no commercial use) and one for two similar voices (630 MB, its author states no license). Download them under Settings → "Models" → "Duets (optional)". For songs that are already in the library, choose "Reprocess" on the song's page afterwards.

If you only use Simple mode, which has no vocal separation or scoring, you need the tools but not the Python environment or the models.

The Python environment supports Windows x64, Linux x86_64 and Macs with Apple silicon. Other platforms, such as ARM NAS devices, Windows on ARM and Intel Macs, cannot use Fast, Balanced or Best on a graphics card. They can leave song processing to [another computer](#sharing-work-between-computers) or use Simple mode.

Neither the installer nor the Docker image contains models. The license of each model is shown under Settings → "Models". The default sets for graphics cards are for personal use: they include a model that does not allow commercial use, and Best also has one whose author states no license. For use in a business, see [Models and licenses](MODELS.md).

For many computers, `karaoke-<version>-windows-x64-setup.exe /S` installs silently and `/D=D:\Apps\Karaoke` sets the location. `/D` must be the last argument.

### Where the data is

KeyUp uses the first of these that applies:

1. `karaoke.exe --data-dir <folder>`
2. The environment variable `KARAOKE_DATA`
3. A file named `portable` next to the program: `data` in the same folder
4. The folder chosen in the program, which is saved in `%LOCALAPPDATA%\karaoke\location.json`
5. `%LOCALAPPDATA%\karaoke`

The server only looks at `--data`, `KARAOKE_DATA` and the default location. It does not read number 4.

| Content | Location | Notes |
|---|---|---|
| `library/` | Can be moved in the settings | Songs, about 100–300 MB each (an estimate that depends on the video quality) |
| `models/`, `worker-env/` | Can be moved in Settings → Models | Models and the Python environment, can be downloaded again |
| `worker/`, `tools/` | | Tools, can be downloaded again |
| `cache/` | | Temporary downloads, possibly several GB. You can delete it while the program is closed |
| `karaoke.db`, `settings.json` | | Accounts, scores and settings. **Close the program before you back up these two files and `library`** |
| `backgrounds/`, `avatars/`, `recordings/` | | Rotating backgrounds, users' pictures and recordings. A recording file holds only the voice; KeyUp adds the music when it plays or exports it. Back them up if you need them |
| `tls/` | | The self-signed certificate. If you delete it, phones have to install the certificate again |
| `desktop.json` | | Window position and stage display |
| `logs/` | | `desktop.log`, `crash-*.log` |

### Keeping the models on another drive

Models and the Python environment take up most of the space. To keep them on another drive, choose a folder during the first setup or under Settings → "Models" → "Location". Songs, accounts and settings stay where they are.

- Everything that is already downloaded moves along. KeyUp copies it first and deletes the old files only when the copy is complete, so you can stop at any time. You can keep singing, but you cannot download or delete models until it is done.
- If you choose a whole drive or a folder that contains other files, KeyUp makes its own `KeyUp` folder in it.
- When the drive is not connected, songs that are ready still play, but new ones cannot be processed.
- With `--models` or `KARAOKE_MODELS`, only the models are in that folder, and the location cannot be changed in the settings.

### Firewall

With "Just me", only this computer can connect and Windows does not ask anything. After you turn on access from the local network, Windows asks whether to allow it. KeyUp never adds a rule for you. If you chose "Cancel" and want to change it, go to Windows Security → Firewall & network protection → Allow an app through firewall, and tick "Private" for `karaoke`.

If your Wi-Fi is set as a public network, a rule for private networks has no effect. Change it to "Private" under Settings → Network & internet → Wi-Fi → properties.

### Opening files and links

Double-clicking a `.kara` song file opens the import page and lists the songs in it. They are only imported after you confirm. If the program is already open, the same window is used.

After installation, KeyUp appears under "Open with" when you right-click an audio or video file, and choosing it imports the file. Your default player does not change.

The portable version does not write to the registry, so it has neither of these. Drag files into the window instead.

`karaoke://` links open a page from a shortcut or another program: `karaoke://stage`, `karaoke://options`, `karaoke://join/<room code>`, `karaoke://import?url=<address>`. A link only opens the page. It never starts an import.

### Desktop options

Press `Ctrl+,` in the program, or open `karaoke://options` from the Run dialog. These are all off by default:

- Start when you sign in to Windows
- Show a tray icon: KeyUp keeps running after you close the window, and you quit from the icon's menu
- Open the stage at launch

The computer does not go to sleep while importing or singing. You can turn this off in the same place. The display turns off according to the system settings and only stays on while someone is singing on the stage.

### Command line

| Argument | Description |
|---|---|
| `--data-dir <folder>` | Use another folder |
| `--port <port>` | Override the port in the settings. 0 chooses one automatically |
| `--autostart` | For starting at sign-in. The main window is minimised to the taskbar, or hidden when the tray icon is on |
| `--quit` | Close the running program properly |

## Updating

The desktop app asks GitHub when it starts and once a day whether there is a new version. If there is, it asks whether you want to update now, later, or skip that version. You can also update from Settings → "About". KeyUp closes, installs the new version and opens again. Songs and settings are kept. To stop checking, turn off "Check for new versions" in the same place.

- You cannot update while songs are being imported or sung.
- The portable copy and the `.deb` package only show the notice, and the server does not check. For these, download the new version and replace the files yourself.
- Versions up to 0.1.2 do not check. Install a newer version by hand once.
- Every update is signed with a key that only the project has, together with its version number. A file that does not match is not installed.

## macOS and Linux desktop apps

| System | File | Notes |
|---|---|---|
| macOS 12+, Apple silicon | `.dmg` | Not signed or notarized yet. The first launch is blocked. Allow it under System Settings → Privacy & Security → Open Anyway |
| Debian, Ubuntu 22.04+ | `.deb` | `sudo apt install ./karaoke-*.deb` |
| Arch Linux | Built from source | See below |
| Other Linux | `.AppImage` | Run it after `chmod +x`. Needs WebKitGTK 4.1 |

**Arch Linux:** build a package from this repository and install it. pacman then manages the files, and also installs the GStreamer plugins that play song videos. To update, run `git pull` and the same commands again.

```sh
cd packaging/arch
makepkg -si
```

The Arch package has been built, installed and sung with on one computer (Hyprland, NVIDIA graphics card). The other builds come from the GitHub Actions workflow and **have not been tested on real machines**. The requirements and steps are based on documentation and may differ in practice. The web component on Linux has weaker video and audio support. If you have problems, use the server with Chromium instead.

On a Mac with macOS 14 and at least 16 GB of memory, KeyUp prepares songs on the GPU and falls back to the processor when that fails. This has been tested in GitHub's virtual Macs at most, not on a real one. To keep the GPU free, choose the Fast preset or start KeyUp with `KARAOKE_MPS=0`.

On Linux:

- WebKitGTK needs GStreamer plugins to play song videos: `gst-libav` and `gst-plugins-bad` on Arch, `gstreamer1.0-libav` and `gstreamer1.0-plugins-bad` on Debian and Ubuntu. KeyUp tells you if it finds no H.264 decoder.
- On Wayland, programs cannot place their windows. The stage opens on the display you chose only in full screen.
- KeyUp does not change the firewall. If phones cannot connect and ufw or firewalld is on, the window with the QR code shows the commands to run.

## Server

A single program that includes the web interface.

**Linux (systemd)**

```sh
tar xzf karaoke-server-<version>-linux-x64.tar.gz
cd karaoke-server
sudo ./install.sh
```

This creates a `karaoke` user and a service, with the data in `/var/lib/karaoke`. Put extra options in `/etc/karaoke.env`, for example `KARAOKE_PORT=8080`, then run `sudo systemctl restart karaoke`. To remove it, run `sudo ./install.sh --uninstall`.

**macOS:** extract the archive and run `./install.sh` without sudo.

**Windows:** extract the archive and run `karaoke-server.exe --headless`. Keep the DLLs from the zip in the same folder.

The first setup only works on the host itself, or on another device after entering the setup code from the console. To find the code, run `journalctl -u karaoke | grep "Setup code"`.

For every option, run `karaoke-server --help`.

| Environment variable | Description |
|---|---|
| `KARAOKE_DATA`, `KARAOKE_MODELS` | Data folder and models folder |
| `KARAOKE_PORT`, `KARAOKE_HTTPS_PORT` | Ports, 7800 and 7843 by default |
| `KARAOKE_BIND` | Address to listen on, for example `0.0.0.0` |
| `KARAOKE_SCENARIO` | Scenario for the first launch: `personal` (just me), `console` (living room), `party`, `friends` (friends far away) or `server` |
| `KARAOKE_HEADLESS` | `true` prints the setup code in the console |
| `KARAOKE_ALLOW_HOST` | More host names to allow, separated by commas |
| `KARAOKE_TRUSTED_PROXY` | Reverse proxies on another computer or in a container, separated by commas, for example `192.168.1.5`. Enter only the address of the proxy, never a whole range |
| `KARAOKE_SHARED_ADDRESS` | Addresses that many people share, separated by commas. Connections from them always count as external. Compose uses it to mark Docker's gateway. If a plain TCP tunnel runs on another computer or in a container, add its address too |
| `KARAOKE_UNTRUSTED_LOOPBACK` | `true` means that connections from the local address do not count as the host itself. Required with plain TCP tunnels |

## Docker and NAS

The image is `ghcr.io/owenliu0924/keyup`, for x86-64 and ARM64. It contains the server without any models; choose them in the first setup.

```sh
docker run -d --name keyup --restart unless-stopped -p 7800:7800 -p 7843:7843 -e KARAOKE_SHARED_ADDRESS=172.17.0.1 -v keyup:/data ghcr.io/owenliu0924/keyup:latest
docker logs keyup | grep "Setup code"
```

Open `http://<host IP>:7800` and enter the setup code. With Compose:

```sh
curl -LO https://raw.githubusercontent.com/owenliu0924/KeyUp/main/packaging/docker/docker-compose.yml
docker compose up -d
docker compose logs karaoke | grep "Setup code"
```

- The data is in a volume. To use a folder, replace `keyup:/data` (`data:/data` in the Compose file) with for example `/volume1/keyup:/data` and make sure that UID 1000 can write to it. Keep 30 GB or more free.
- The container only sees its own address, so the QR code points to the wrong place. Under Settings → "Network", set "Public address" to `http://<host IP>:7800`.
- Sound comes out of the device that shows the page, and the microphone is used there too. Browsers allow a microphone only over HTTPS: use port 7843 or see [HTTPS and phone microphones](#https-and-phone-microphones).
- `KARAOKE_SHARED_ADDRESS` is the gateway of the Docker network. Docker hides some visitors behind it, and they are then treated as external. On Docker Desktop (Windows, macOS) that is everyone, including phones at home: guests need the room code, which the QR code fills in for them, accounts without a PIN cannot sign in from a phone, and everyone shares one rate limit. Linux hosts do not have this limitation over IPv4.
- Do not open port 7800 to the internet. To allow access from outside, use Caddy or Tailscale as described below, and only open ports 80 and 443 on the router.
- The Compose file uses the fixed subnet `172.30.78.0/24` so that the server can recognize Caddy. If your network uses the same range, change every `172.30.78` in it.
- **Update:** `docker pull ghcr.io/owenliu0924/keyup:latest`, then `docker rm -f keyup` and the first command again, or `docker compose pull && docker compose up -d`. The data stays in the volume.
- **Build it yourself:** `docker build -f packaging/docker/Dockerfile -t keyup .` in the root of the project. It needs about 10 GB of temporary space.

For an NVIDIA graphics card, install the driver and the [NVIDIA Container Toolkit](https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html) on the host and add `--gpus all` to `docker run`. With Compose, download `docker-compose.cuda.yml` from the same folder too and use both files: `docker compose -f docker-compose.yml -f docker-compose.cuda.yml up -d`.

Tested on an x86-64 computer with the processor only: first setup, making a song from start to finish, and replacing the container without losing data. A graphics card in the container, NAS systems and real ARM computers have not been tried yet.

## Music servers

KeyUp can search and import songs from a music server you already run. Connect it under Settings → "Import" → "Music servers" → "Add server".

| Server | Address, for example | Sign-in |
|---|---|---|
| Jellyfin | `http://192.168.1.20:8096` | User name and password, or an API key |
| Navidrome and other servers with the Subsonic API | `http://192.168.1.20:4533` | User name and password |
| Plex | Found by itself with the code, otherwise `http://192.168.1.20:32400` | A code you enter at plex.tv/link, or a token |

- The computer that runs KeyUp must be able to reach the address. In Docker, `localhost` is the container itself, so use the address of the other machine or the name of its container.
- Songs, albums and playlists of the server then appear when you search on the "Songs" and "Import" pages. For an album or playlist you choose the songs before anything is imported.
- KeyUp copies the original file and processes it like any other song. Nothing is changed on the server.
- Only the owner can add or remove servers. Everybody who may request songs from the web can also search them.
- Passwords are not stored. KeyUp keeps the access token (Jellyfin, Plex) or a salted hash (Subsonic) in `music-servers.json` in its data folder. Anyone who can read that file can use the account, so a separate account that can only listen and download is a good idea.
- Certificates must be valid. With a self-signed certificate, use the http address, and only on your own network: http is not encrypted.
- Jellyfin accounts that are not allowed to download still work; KeyUp then reads the original file through the streaming address.

## Friends outside your home

Open an online room and choose "Invite friends". There are three ways. The app explains each one step by step with pictures, at `/help/hosting` or through "How it works" next to the button.

| Way | Good for | How |
|---|---|---|
| Invite link | Singing together now and then | One press. KeyUp starts a Cloudflare quick tunnel and shows an https address. If `cloudflared` is not installed, KeyUp asks before downloading it. No account and no router settings |
| Your own address | Singing together often | Point a tunnel or reverse proxy at KeyUp, for example a named Cloudflare Tunnel with the service `http://localhost:7800`. Enter the address under Settings → "Network" → "Public address" and choose "Check". Invitations then use it |
| Same Wi-Fi | Friends next to you | Turn on "Local network access" and let them scan the QR code |

- The invite link is new each time and ends when the last online room is closed, when you turn it off, or when KeyUp quits. Cloudflare offers these links for testing, without any guarantee, and allows at most 200 requests at once. Use your own address for regular evenings.
- Everything sent through either address passes through Cloudflare. Its terms may limit serving large amounts of audio.
- People who come through the link always count as external: they need the room code or an account.
- The host uploads about 4 Mbps for each friend while a song plays, about 110 MB per 4-minute song. 40 Mbps of upload is enough for about 8 friends.
- Voices go directly between devices. Some networks block that; songs, lyrics and scores still work. KeyUp does not include a TURN server, but you can enter your own under Settings → "Network".
- If a friend cannot connect, "Check connection" on the join page says why.

## HTTPS and phone microphones

Browsers only allow the microphone on https addresses or on the computer itself. Adding songs and remote control from a phone do not need https. Exporting a video has the same rule as the microphone: use the computer that runs KeyUp or an https address.

You can set this up before singing. Open the stage, choose "Use a phone as a mic" on the preparation screen, scan the QR code with the phone and choose "Turn on mic". Each phone counts as one singer. If the phone cannot connect, the screen takes you to the "Network" settings.

| Method | Good for | How |
|---|---|---|
| Built-in self-signed certificate | Use at home only | On by default for "Living room", "Party" and "Server". For "Just me", turn it on under Settings → "Network" → "HTTPS mode". The address is `https://<IP>:7843`. Each phone installs the certificate once, with steps on the screen |
| Tailscale | No certificate to install, or connecting home from outside | Add both the host and the phones to Tailscale and choose Tailscale in the settings. Tailscale provides the certificate |
| Caddy | You have a domain | See below |

```sh
KARAOKE_DOMAIN=karaoke.example.com caddy run --config packaging/caddy/Caddyfile
```

Also set the public address to `https://karaoke.example.com` in the settings, or the server does not accept the domain. With Docker: `KARAOKE_DOMAIN=karaoke.example.com KARAOKE_ALLOW_HOST=karaoke.example.com docker compose -f packaging/docker/docker-compose.yml --profile https up -d`.

If the reverse proxy is on another computer or in another container, add `--trusted-proxy <address of the proxy>`. Without it, everyone who comes through the proxy counts as external, including devices at home.

**Before you open it to the internet**

- The owner's PIN needs at least 6 digits. A shorter one cannot be saved while other devices can reach the host. We recommend PINs for the other accounts too.
- Use a method that forwards the visitor's address, such as Cloudflare Tunnel or Caddy, so that the server can tell people apart.
- With a plain TCP tunnel, such as frp or ngrok tcp, everyone appears to come from the same address and shares one rate limit. While someone keeps guessing room codes, new guests cannot join for a while. Devices that have joined before and members who are signed in are not affected. Run the tunnel on the same computer and always add `--untrusted-loopback`, or external connections count as the host itself. With this option, a browser on the host has to sign in as well. If the tunnel is on another computer or in a container, use `--shared-address <address of the tunnel>` instead, or external connections count as devices at home.
- Guests from outside need the room code. So do people who create an account from outside, and they must set a PIN. If the code leaks, choose "New room code" on the room page or in the settings. People who are already in stay in. New accounts need the owner's approval by default. You can turn off "Approve new accounts" under Settings → "Users".
- Repeated wrong PINs lock the account for longer each time. Devices that have signed in before are not affected by someone else's mistakes. On the host, `karaoke-server --reset-owner-pin` clears the owner's PIN.
- Streaming songs to the public may need a license.

## Sharing work between computers

One computer can do everything. If you have more, you can split three jobs between them and change it at any time:

| Job | What it needs |
| --- | --- |
| Singing: playback, microphones, scoring | The computer with the screen, speakers and microphones |
| Storing songs | A computer with a lot of disk space that is usually on |
| Processing new songs | A computer with an NVIDIA graphics card |

Install KeyUp on each of them. Under Settings → "Other computers", choose where this computer's songs are stored and who processes new songs. One computer can do both, or two can share the jobs. You can connect up to 8 computers for processing: each song goes to one that is free. The song library can also pass new songs on to other computers.

- **The computer that stores songs:** turn on "Allow other computers" and "Use as song library", then create a pairing code.
- **The computer that processes songs:** turn on "Allow other computers" and "Process new songs", then create a pairing code.
- **The computer for singing:** enter the address and pairing code under "Store songs on another computer" and "Process new songs on other computers". If they are the same computer, the second one needs no code. To add more computers for processing, choose "Connect another".

The computer for singing lists every song in the library. With "Download all", it fetches them in the background, so you can sing even when the library is offline. "Download when added" saves space, but a song has to download the first time it is added. With this choice, "Keep at most" limits the space for downloaded songs. When it is exceeded, the files of the songs sung longest ago are removed first. The songs stay in the list and download again when added. The limit is 20 GB when you connect a library for the first time.

The example below uses two computers: one at home that processes songs, and a laptop that you take with you.

### Example: process at home, sing with a laptop

The laptop at the party has no strong graphics card, but a computer at home does. Install KeyUp on both. The laptop handles the queue, playback, microphones and scoring by itself and only sends new songs home, so a slow connection does not affect singing.

**1. Connect the two**

We recommend [Tailscale](https://tailscale.com/download). Install it on both and sign in with the same account. You do not have to set up the router, and all traffic is encrypted. The home computer's Tailscale address starts with `100.` and is shown in the Tailscale menu. You can skip this step if both are always on the same Wi-Fi.

Do not open the port to the internet. The program only accepts https addresses and addresses on Tailscale or the local network.

**2. The computer at home**

1. Under Settings → "Network", turn on "Local network access". Choose "Allow" when Windows asks.
2. Under Settings → "Models", choose a processing option and the song languages, and download the models.
3. Under Settings → "Other computers", turn on "Allow other computers" and "Process new songs", and create the 6-digit pairing code. It is valid for 10 minutes and stops working after 5 wrong attempts.
4. On the same page, tick the playlists that the laptop may download.
5. Before you leave, keep the computer on and plugged in. In Windows Settings → System → Power, set sleep to "Never". You can change it back when you return.

**3. The laptop**

1. Choose "Split across computers" in setup, or go to Settings → "Other computers" → "Process new songs on other computers". Enter the home computer's address, for example `100.101.102.103:7800`, and the pairing code.
2. Before you leave, choose playlists on the same page and download them. An interrupted download can continue, and songs you already have are skipped. These songs no longer need a connection.

When you import a song at the party, the video is downloaded and processed at home and the finished song is sent back. If the home computer cannot be reached, imports wait until it is back, or move to another connected computer after 45 seconds. You can also use Simple mode, or process the song on the laptop, which is slower. Songs that someone requests for the room do not wait: after 45 seconds without any computer to process them, the laptop makes them itself.

When you no longer need it, remove the laptop under "Other computers" on the home computer.

**A browser alone also works.** Instead of installing KeyUp on the laptop, open the home server's https address. Video and music are then streamed all the time and stop when the connection drops. For a long party, use the method above.

## Amplifiers and karaoke rooms

The amplifier sends the voices straight to the speakers, and the computer only provides music and video. "Mic setup" is part of the first setup and of Settings → "Audio". One choice sets monitoring, effects, backing track removal, howling suppression and scoring together.

| Setup | Wiring | Option | Scoring |
|---|---|---|---|
| One channel per microphone | Microphones → mixer or multichannel audio interface → USB → computer. Computer audio output → amplifier | "Amp or mixer, with a separate signal per mic" | Each singer gets their own score |
| The amplifier's output | Amplifier REC OUT or AUX OUT → computer line in. Computer audio output or HDMI → amplifier | "Amp, with all mics mixed into one signal" | Works for one singer. Two or more get the same score |
| No signal to the computer | The computer only connects to the amplifier over HDMI or AUX. A phone or computer microphone is placed in the room | "Amp, with no signal to the computer" | Less accurate, and everyone gets the same score |
| No scoring | The computer only connects to the amplifier over HDMI or AUX | "Playback only, no mics" | None, and KeyUp does not ask for microphone access |

- **Echo and effects:** by default the amplifier adds them, and KeyUp does not play the microphones. Only when each microphone has its own signal can KeyUp add reverb and echo instead. Turn down the amplifier's echo in that case. Do not use KeyUp's effects when recording from REC OUT, because the sound loops back.
- **Volume:** set the main volume once and leave it. Balance music and voices on the amplifier. KeyUp's output does not change with the microphones. Keep the volume of Windows and the TV fixed too.
- **Key:** change it in KeyUp, not on the amplifier. Otherwise the backing track cannot be removed from the microphones and scoring becomes inaccurate.
- **Latency:** after you change the wiring, choose "Calibrate" under Settings → "Audio". Lyrics and scoring follow the measured time. Without microphones, set "Sound delay" by hand. If the picture is later than the sound, change "Picture delay". If only the video is off, change "Video offset".
- **A microphone that listens to the room:** turn off the lead vocals and keep the phone at least 1 metre from the speakers. The phone must reach the host's HTTPS address, see [HTTPS and phone microphones](#https-and-phone-microphones). If the room has no shared network, use the computer's microphone or a phone hotspot.
- **Two singers with different melodies** on one shared signal score clearly lower. For separate scores, give each microphone its own signal.

## Kiosk

**Windows, with the desktop app:** press `Ctrl+,` to open the desktop options, and turn on starting at sign-in and opening the stage at launch. Both are off by default.

**Windows, with the server on another computer:**

```powershell
./kiosk.ps1 -Install -Url http://192.168.1.10:7800/stage
```

Edge opens in full screen after you sign in. It needs no administrator rights, and Alt+F4 closes it. To lock the computer completely, use Kiosk in Windows Pro (Settings → Accounts → Other users), choose Microsoft Edge and enter the same address.

**Linux,** after installing the server:

```sh
sudo apt install cage chromium
sudo ./kiosk.sh --install
sudo reboot
```

The computer starts straight into the stage, without a desktop. To show another host, add `KARAOKE_KIOSK_URL=http://192.168.1.10:7800/stage` to `/etc/karaoke.env`. Chromium on Ubuntu is a snap package and may not start under cage, so we recommend Debian.

## Phones

Open KeyUp in the browser. To use it like an app:

- **iPhone:** Safari → Share → Add to Home Screen.
- **Android:** Chrome → menu → Add to Home screen. With an https address it is installed as an app and appears in the share menu, so you can share a link from YouTube to request it.

There are no installers for Android or iOS. The reasons and the plan are in [apps/desktop/README.md](../apps/desktop/README.md#phone-app).

## Building from source

You need [Rust](https://rustup.rs) 1.92 or newer, [Node.js](https://nodejs.org) 22.12 or newer and pnpm 11 or newer. Leave about 15 GB of free space, or 25 GB if you also build the debug version and the tests.

| System | Also needed |
|---|---|
| Windows | "Desktop development with C++" from [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) |
| macOS | `xcode-select --install` |
| Debian, Ubuntu | `sudo apt install build-essential pkg-config libasound2-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev patchelf file` |
| Arch Linux | `sudo pacman -S --needed base-devel git rust nodejs pnpm clang alsa-lib webkit2gtk-4.1 gtk3 libayatana-appindicator librsvg gst-libav gst-plugins-bad gst-plugins-good`. Building the WebAssembly part again also needs `rust-wasm` |

```powershell
./scripts/build.ps1                    # Windows
./scripts/build.ps1 -Skip desktop      # server only
./scripts/build.ps1 -Jobs 3            # limit parallel compilation
```

```sh
scripts/build.sh                       # macOS, Linux
scripts/build.sh --skip wasm,server --no-bundle   # only the desktop program, in target/release/karaoke
```

The results and `SHA256SUMS.txt` are in `dist/`. Before the web interface is built, `scripts/licenses.mjs` writes the third-party licenses of packages, models and tools to `web/public/licenses.txt`, and stops if it finds one that is not allowed, such as GPL. A running KeyUp serves the list at `/licenses.txt`.
Tauri downloads NSIS to `%LOCALAPPDATA%\tauri`. The VC++ runtime in the Windows builds comes from the `VC\Redist` folder of Visual Studio on the building computer. The build checks Microsoft's signature and prints the versions and SHA-256 hashes.

`.github/workflows/build.yml` builds all three platforms on GitHub. It runs when you push a `v*` tag or start it by hand.

## Code signing

The files are **not signed** at the moment. This means:

- Windows SmartScreen shows a warning, and some antivirus programs may flag the files by mistake. There is no free solution.
- The file alone does not prove where it came from. Compare it with `SHA256SUMS.txt`: `Get-FileHash <file>`.

Once you have a certificate:

- **Windows:** set `certificateThumbprint` and `timestampUrl` under `bundle.windows` in `tauri.conf.json`, or use `signCommand` with a cloud signing service.
- **macOS:** you need the Apple Developer Program. Set the environment variables `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` and `APPLE_TEAM_ID`, and Tauri signs and notarizes automatically.

## Troubleshooting

**A phone cannot connect**
1. The phone and the computer must be on the same Wi-Fi, and not on a guest network.
2. Turn on "Local network access" under Settings → "Network".
3. If it still does not connect, go to Windows Security → Firewall & network protection → Allow an app through firewall, and tick "Private" for `karaoke`.

**KeyUp says it could not start:** open the logs and check the last lines of `desktop.log`.

**A folder cannot be found:** the data is on an external drive that is not connected. Connect it and try again.

**The port in the address is not 7800:** KeyUp chooses another port when a different program uses 7800. Close that program and restart KeyUp, or set a fixed port in the settings.

**Importing is slow or waits for the graphics card:** another program is using the video memory. Close it, or choose a smaller processing option.

**The sound is late or scores are low:** choose "Calibrate" under Settings → "Audio". Bluetooth headphones have too much delay for singing.

**You forgot the owner's PIN:** close the desktop app, download the server and run `karaoke-server --reset-owner-pin` on the same computer.

**The program closes unexpectedly:** attach `crash-*.log` from the `logs` folder when you report the problem. Logs stay on your computer and are never sent automatically.
