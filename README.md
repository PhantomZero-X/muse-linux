# Muse for Linux (unofficial)

A lightweight native Linux desktop shell for [Muse](https://muse.ai),
built with Rust + [Tauri v2](https://v2.tauri.app) + the system WebKitGTK
renderer. No Electron, no bundled Chromium: the binary is a few MB and
uses the web engine your distro already ships.

## What this is / is not

Meta ships Muse desktop apps for macOS and Windows — basically the web
app in a native window, plus device pairing — but **no Linux app**, and
there is no public API for the personal-agent chat. This project is the
Linux equivalent of that shell, and nothing more:

- **Is:** muse.ai in a real native window, with tray, global shortcut,
  single instance, persistent login, downloads to `~/Downloads`.
- **Is not:** made by, endorsed by, or affiliated with Meta. It has
  **no device pairing** (your Linux machine will not show up as a paired
  device) and **no push notifications while closed** — web notifications
  only work while the app is running (including hidden in the tray).
  The icon is an original spark mark, not Meta's logo.

The remote page gets **no Tauri IPC access**: the capability file grants
nothing to remote URLs, so muse.ai cannot call native APIs through this
shell. Navigation is allowlisted (muse.ai + Meta/Google/Apple sign-in
hosts stay in-app; every other link opens in your system browser), so a
random link in a chat can't trap you in a fake "Muse" window.

## Install

### CachyOS / Arch (AppImage, recommended)

```bash
curl -LO https://github.com/PhantomZero-X/muse-linux/releases/download/v0.1.0/Muse_0.1.0_amd64.AppImage
chmod +x Muse_0.1.0_amd64.AppImage
./Muse_0.1.0_amd64.AppImage
```

The AppImage bundles its WebKitGTK/GTK libraries (that's why it's
~79 MB while the bare binary is 8.5 MB), so it should run as-is.
AppImages need FUSE; if yours complains, run with
`--appimage-extract-and-run`.

System deps for the full experience: media playback (voice/video)
needs GStreamer plugins, and the tray icon needs
`libayatana-appindicator`. Install them with a **full** upgrade —
partial upgrades on Arch/CachyOS break dependency pins and pacman
will refuse:

```bash
sudo pacman -Syu gst-plugins-base gst-plugins-good gst-libav libayatana-appindicator
```

For a proper launcher entry, either use
[AppImageLauncher](https://github.com/TheAssassin/AppImageLauncher), or
drop the bundled `packaging/ai.muse.linux.unofficial.desktop` into
`~/.local/share/applications/` and fix its `Exec=` path.

There's also `packaging/arch/PKGBUILD` if you'd rather build a native
Arch package from source: `cd packaging/arch && makepkg -si`.

### Debian / Ubuntu

```bash
curl -LO https://github.com/PhantomZero-X/muse-linux/releases/download/v0.1.0/Muse_0.1.0_amd64.deb
sudo apt install ./Muse_0.1.0_amd64.deb
```

## Use

- **Ctrl+Alt+Space** toggles the window from anywhere (same spirit as
  the official Windows app's quick-chat shortcut). On **Wayland** most
  compositors block global shortcut grabs from regular apps, so this
  may silently do nothing there — bind `muse-linux` (second launch
  focuses the running window) to a key in your compositor settings
  instead. X11 works as-is.
- **Close button hides to tray**, it does not quit. Tray menu:
  Open/Hide, Reload, Launch at Login, About, Quit. Left-clicking the
  tray icon toggles the window. On GNOME you may need the
  AppIndicator extension to see tray icons at all.
- Menu bar: Reload (Ctrl+R), Hide (Ctrl+W), Quit (Ctrl+Q), zoom
  in/out/reset, fullscreen (F11).
- `muse-linux --hidden` starts in the tray (that's what Launch at
  Login uses). `--help` / `--version` do the obvious.
- Login persists across restarts: cookies/storage live in
  `~/.local/share/ai.muse.linux.unofficial/`. Delete that directory to
  fully sign out / reset.
- Downloads land in `~/Downloads` (de-duplicated, never overwritten).

## Known limits

- **Google sign-in in embedded webviews can be flaky.** Google
  sometimes blocks OAuth from webviews it doesn't recognize
  ("This browser or app may not be secure"). This shell sends a current
  Chrome-on-Linux user agent, which usually avoids it, but if Google
  still refuses, sign in with your Meta account or email instead.
- No device pairing, no background push (see above). Not fixable from
  outside Meta.
- WebKitGTK is not Chromium: if muse.ai ships a feature that depends
  on a Chromium-only API, it may degrade here while working in Chrome.
- Wayland: global shortcut caveat above; tray needs an
  AppIndicator-capable shell.

## Build from source

Prerequisites (Debian/Ubuntu names):

```bash
sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
  librsvg2-dev libssl-dev libxdo-dev patchelf file build-essential python3-pil
# Arch/CachyOS: sudo pacman -S webkit2gtk-4.1 libayatana-appindicator \
#   librsvg openssl xdotool base-devel python-pillow
```

Then:

Icons are generated, not committed; generate them once, then build:

```bash
python3 scripts/generate-icons.py
cd src-tauri
cargo build --release          # binary: target/release/muse-linux
cargo test                     # navigation-allowlist unit tests
```

For AppImage/.deb bundles you need the Tauri CLI
(`cargo install tauri-cli --version "^2"`), then from the repo root:

```bash
cargo tauri build --bundles appimage,deb
```

## Layout

- `src-tauri/src/main.rs` — window, tray, menus, shortcut, downloads
- `src-tauri/src/nav.rs` — navigation allowlist (+ tests)
- `frontend/index.html` — placeholder; the window loads muse.ai
  directly, there is no local frontend
- `packaging/` — Arch PKGBUILD + a manual `.desktop` entry
- `scripts/generate-icons.py` — regenerates the icon PNGs (Pillow)

MIT licensed. Muse and muse.ai belong to Meta; this shell just opens
their website in a window.
