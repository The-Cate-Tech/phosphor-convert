<p align="center"><img src="data/icons/hicolor/256x256/apps/io.github.the_cate_tech.PhosphorConvert.png" width="160" alt="Phosphor Convert icon"></p>

# Phosphor Convert

**Drag a file in, pick what you want, done.** Video, audio, pictures, iPhone
photos, documents and Markdown, converted on your own computer. Part of the
Phosphor suite by Cate-Tech.

Phosphor Convert asks what you are trying to do, not which format you need:

| Goal | Takes | Makes |
|---|---|---|
| Smaller for email or Discord | video | MP4 under 8 / 10 / 25 / 50 MB (two-pass, sized in code) |
| Plays on any phone | video, audio | H.264 MP4 or AAC M4A |
| Make it a PDF | pictures, HEIC, documents, Markdown | PDF |
| Pull the audio out | video, audio | MP3 |
| Make it a JPG | PNG, WebP, GIF, TIFF, BMP, HEIC… | JPG |
| Shrink for the web | pictures | smaller JPG / PNG / WebP, metadata removed |
| Word or ODT to PDF | DOC, DOCX, ODT, RTF | PDF |
| Short clip for chat | video | silent, looping MP4 (instead of a GIF) |
| iPhone photo to JPG | HEIC, HEIF | JPG |
| Text to a Word document | Markdown, plain text | DOCX |

![Picking a goal](docs/screenshots/convert.png)

## What makes it different

- **Goal-first.** Formats and codecs are under *Advanced*, for when you want them.
- **Shows the command.** Every job shows the exact `ffmpeg` / `magick` /
  `pandoc` / `soffice` line it runs, with **Copy** and **Open in Pt**. Use it
  long enough and you'll know the terminal.
- **Never uploads.** It's the opposite of a "free online converter". No
  telemetry and no network code at all.
- **Private by default.** Location, camera and other hidden data are removed
  unless you turn that off (music keeps its tags).
- **Safe with your files.** The original is never touched and nothing is ever
  overwritten. A failed or cancelled job leaves no half-written file.
- **Works with what you have.** It runs your distro's own FFmpeg, ImageMagick,
  Pandoc, LibreOffice and libheif. *Engines* (in the menu) shows what's
  installed and the exact install command for anything missing.
- **No H.264? It tells you why.** Some distros leave H.264 out for patent
  reasons. Convert finds an encoder that actually works (x264, your NVIDIA GPU's
  NVENC, or OpenH264) and, if none does, explains your options. It never
  downloads codecs.

![The queue, with the command it ran](docs/screenshots/queue.png)

## Install

Grab a package from the [latest release](https://github.com/The-Cate-Tech/phosphor-convert/releases/latest):

| You run | Get |
|---|---|
| Rocky / RHEL / Alma 10, Fedora | `phosphor-convert-0.1.1-1.el10.x86_64.rpm` |
| Debian 13, Ubuntu 24.04+ | `phosphor-convert_0.1.1_amd64.deb` |
| Arch | `phosphor-convert-0.1.1-1-x86_64.pkg.tar.zst` or `packaging/arch/PKGBUILD` |
| Anything else | `Phosphor-Convert-0.1.1-x86_64.AppImage` |

Then install the engines you want. On Rocky / RHEL 10:

```sh
sudo dnf install epel-release
sudo dnf install ffmpeg-free ImageMagick pandoc libheif-tools
flatpak install flathub org.libreoffice.LibreOffice   # RHEL 10 has no LibreOffice package
```

Rocky's `ffmpeg-free` has no working H.264 encoder unless you have an NVIDIA
GPU (NVENC works). For x264, RPM Fusion's full FFmpeg replaces it (your
choice, for patent reasons it isn't in EPEL):

```sh
sudo dnf install epel-release
sudo dnf install rpmfusion-free-release
sudo dnf install --allowerasing ffmpeg
```

Rocky carries and signs the `rpmfusion-free-release` package itself. On RHEL, follow
[RPM Fusion's own instructions](https://rpmfusion.org/Configuration) for that step.

Debian / Ubuntu: `sudo apt install ffmpeg imagemagick pandoc libheif-examples libreoffice-writer-nogui`
Arch: `sudo pacman -S ffmpeg imagemagick pandoc-cli libheif libreoffice-fresh`

## Without the window

```sh
phosphor-convert --run small "Holiday.mov" --target-mb 25
phosphor-convert --run heic_jpg ~/Pictures/*.HEIC --out ~/Pictures/jpg
phosphor-convert --dry-run phone clip.mkv      # print the commands, run nothing
phosphor-convert --check-engines
phosphor-convert --selftest
```

## Phosphor (local AI) integration

Off by default. Turn on *Preferences → Phosphor bus* and Phosphor, or any
local model runner, can describe files and **propose** conversions over a
private socket (`$XDG_RUNTIME_DIR/phosphor-convert.sock`, mode 0600). A
proposal waits in the queue until you press **Start**; nothing ever runs on a
model's say-so. All size maths is done in code, never by the model. See
[docs/BUS.md](docs/BUS.md) and `phosphor-convert --tool-schema`.

## Build from source

Needs Rust 1.92+, GTK 4.14+ and libadwaita 1.5+ development files.

```sh
make && make test && ./target/release/phosphor-convert --selftest
sudo make install            # or: make install PREFIX=~/.local
```

Packaging notes: [packaging/README.md](packaging/README.md).

## AI assistance

Written with AI assistance (Claude, by Anthropic). Dennis Godowsky decides what it does and answers for it. Details: [AI-POLICY.md](AI-POLICY.md).

## Licence

GPL-3.0-or-later, © 2026 Dennis Walter Godowsky. The names "Phosphor" and
"Phosphor Convert" and the icon are trademarks: see [TRADEMARKS.md](TRADEMARKS.md).
Third-party notices: [THIRD-PARTY.md](THIRD-PARTY.md). Every licensing decision
and its reason: [docs/LICENSING.md](docs/LICENSING.md).
