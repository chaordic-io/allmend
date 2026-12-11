# If Allmend doesn't start

Allmend is a desktop app for Linux, macOS and Windows. Most of what it needs comes with it. The
rest, the system's web view that draws the app, is part of macOS and Windows, and on Linux the
package installs it for you. This page lists what can still stop Allmend from opening, for each
system, and what to do about it.

If Allmend starts but can't open its window, it says so in a message box: why, in one sentence,
and a button that opens this page.

- [macOS](#macos)
- [Windows](#windows)
- [Linux](#linux)

## macOS

Allmend runs on Macs with Apple silicon (M1 and later); Intel Macs are not supported. Its builds are signed "ad hoc",
not by an Apple developer account and not notarized by Apple yet. So the first time you open it,
macOS stops it and asks you to allow it once:

1. Open the downloaded `.dmg` and drag Allmend to Applications.
2. Open Allmend. macOS says it can't check the app for malicious software and doesn't open it.
   Click **Done** (or **OK**).
3. Open **System Settings** → **Privacy & Security**, and scroll down to **Security**. Next to
   "Allmend was blocked to protect your Mac", click **Open Anyway**.
4. Confirm with your password or Touch ID, then click **Open**.

From then on Allmend opens like any other app. Check first that you downloaded it from the
project's own release page.

On macOS 14 (Sonoma) or older you can also Control-click Allmend in Applications, choose **Open**,
and confirm.

**"Allmend is damaged and can't be opened."** The builds are signed so that this shouldn't happen.
If you see it, the download was probably changed on its way to you: download it again from the
release page. If it still says so, and only for a copy you trust, run this in Terminal once, then
open Allmend as above:

```sh
xattr -dr com.apple.quarantine /Applications/Allmend.app
```

## Windows

Allmend runs on Windows 10 and 11 (x86_64). Its installer is not signed yet.

**"Windows protected your PC" (Microsoft Defender SmartScreen).** SmartScreen warns about
installers it doesn't know, and shows the publisher as unknown because the installer isn't signed.
Check that you downloaded it from the project's own release page, click **More info**, then
**Run anyway**.

**The web view.** Allmend draws its window with Microsoft Edge WebView2, which Windows 10 and 11
already have. If it is missing, the installer downloads and installs it, which needs an internet
connection during the install. If Allmend says it couldn't start because the system's web view
didn't start, install the **Evergreen WebView2 Runtime** from Microsoft
(<https://developer.microsoft.com/microsoft-edge/webview2/>) and open Allmend again.

## Linux

Allmend comes as a deb (Ubuntu, Debian and their derivatives), an rpm (Fedora) and an AppImage
(any other distribution, Arch included). It runs on x86_64, on Ubuntu 22.04 and Debian 12 or newer
and on current Fedora and Arch. Every release build is installed and started on clean images of
these systems before it is kept.

**deb (Ubuntu, Debian):** install it with apt, which also installs what it needs (the WebKitGTK web
view and GTK):

```sh
sudo apt install ./Allmend_0.1.0_amd64.deb
```

The `./` matters: without it apt looks for a package of that name online. Don't use `dpkg -i`: it
doesn't install what the package needs, and Allmend then can't start. If you already did, run
`sudo apt -f install` to fetch the rest.

**rpm (Fedora):** install it with dnf, which also installs what it needs:

```sh
sudo dnf install ./Allmend-0.1.0-1.x86_64.rpm
```

**AppImage (any distribution):** make it executable, then run it:

```sh
chmod +x Allmend_0.1.0_amd64.AppImage
./Allmend_0.1.0_amd64.AppImage
```

The AppImage carries the web view and most of what it needs, and takes the rest from your desktop
(GTK 3, the graphics libraries, sound), which every common desktop has.

- **"AppImages require FUSE to run"** or **"cannot mount AppImage"**: install FUSE 2
  (`sudo apt install libfuse2t64` on Ubuntu 24.04, `sudo apt install libfuse2` on Ubuntu 22.04 and
  Debian 12, `sudo pacman -S fuse2` on Arch), or run it without FUSE:
  `./Allmend_0.1.0_amd64.AppImage --appimage-extract-and-run`.
- **"version `GLIBC_2.xx' not found"**: your system is older than the oldest one Allmend supports
  (Ubuntu 22.04, Debian 12). Update the system, or use a newer one.

**Seeing why it stopped:** start Allmend from a terminal (`allmend-app` after installing the deb or
rpm, or the AppImage's path), and it prints what went wrong. Under Wayland, the global
quick-capture hotkey isn't available (see the release notes); the app itself runs.

## Still stuck?

Open an issue on the project's repository with your system and version, how you installed Allmend,
and what the message box or the terminal said.
