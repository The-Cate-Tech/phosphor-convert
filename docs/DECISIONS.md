# Decisions

Every choice that shaped Phosphor Convert, with the reason. Numbered so later
versions can refer back. Dennis's own calls are marked **(Dennis)**.

## 0.1.0 — 2026-12-19

**D1 — Rust + GTK4/libadwaita, written from scratch.** The suite default for
new apps (design guide). Floors: GTK 4.14, libadwaita 1.5 (Rocky 10 has 4.16 /
1.6, Debian 13 has 4.18 / 1.7). gtk-rs 0.11 sets the Rust floor at 1.92.

**D2 — Name, ID, command.** Phosphor Convert, `io.github.the_cate_tech.PhosphorConvert`,
command `phosphor-convert`. `convert` alone would clash with ImageMagick 6.

**D3 — Engines are separate programs, never linked or bundled.** FFmpeg,
ImageMagick, Pandoc, LibreOffice and libheif are started as processes. This
keeps Convert cleanly GPL-3.0-or-later, keeps patent-encumbered codecs the
distro's business, and means users get security updates from their distro.

**D4 — RHEL/Rocky 10+ first (Dennis).** The RPM built on Rocky with Rocky's
own Rust is the reference build. Debian and Arch are tested too.

**D5 — The ten goals (Dennis).** Smaller for email/Discord, plays on any
phone, make it a PDF, pull the audio out (MP3), make it a JPG, shrink for the
web, Word/ODT to PDF, video to a GIF-friendly MP4 clip, HEIC to JPG,
Markdown/text to Word. Format names live under *Advanced*.

**D6 — Numbers come from code.** Bitrates for a size limit are worked out from
the duration: (MB × 8 × 0.94) ÷ seconds − audio. 0.94 leaves room for the
container. Below 120 kb/s of video it refuses and says how long a video can fit,
instead of producing mush. Low budgets also lower the resolution (≥2.5 Mb/s
1920, ≥1 Mb/s 1280, ≥400 kb/s 854, else 640). Models never compute these.

**D7 — Never overwrite, never leave half a file.** Every job writes into a
private `.phosphor-convert-*` work folder next to the output (same filesystem,
so the final move is a rename, and Flatpak LibreOffice can reach it). The
result is moved to a new name (`-small`, `-phone`, `-web`, `-clip`, or
`(2)`, `(3)`…) only on success. The work folder is always deleted.

**D8 — Hidden data removed by default.** GPS, camera and software data go
unless the user turns that off. MP3 is the exception: music tags are the point.
*Shrink for the web* always strips.

**D9 — H.264 is test-encoded, not trusted.** Rocky's `ffmpeg-free` lists
`libopenh264`, but it is a stub until Cisco's library is installed; NVENC is
listed everywhere but needs an NVIDIA driver. Convert encodes a fifth of a
second of black with each candidate (x264, then NVENC, then OpenH264) and uses
the first that works. On Petra, NVENC should work with the stock EPEL FFmpeg.

**D10 — Codec notice, not codec installer.** When no H.264 encoder works, the
Engines dialog explains why and shows the commands. On Rocky 10 the RPM
Fusion route was run end to end in a clean Rocky 10.3 container on 2026-12-19:
release package from mirrors.rpmfusion.org, `dnf install --allowerasing ffmpeg`,
libx264 then encodes. Convert never runs these itself. Changed 2026-12-22: the
commands now install `rpmfusion-free-release` from Rocky's signed extras repository,
so nothing skips the signature check. The new route has not been rerun end to end.

**D11 — Photo PDFs are written by Convert.** ImageMagick writes PDF through
Ghostscript, and Debian/Ubuntu's ImageMagick policy blocks PDF. Wrapping a JPEG
in a one-page PDF needs no re-encode (DCTDecode passthrough). The page is
Letter or A4 from the locale (Letter for US, CA, MX, CL, CO, VE, PH), turned to
match the picture, with a 0.25 in margin, never enlarged past 1 pt per pixel.
The step is a real command (`phosphor-convert --jpeg-to-pdf`) so it shows up
like every other step.

**D12 — Install hints per distro family.** Read from os-release
(`/run/host/os-release` inside Flatpak). Rocky/RHEL 10 has no LibreOffice
package, so the hint there is the Flathub LibreOffice, which Convert detects
and runs (`flatpak run --command=soffice org.libreoffice.LibreOffice`). Convert
also finds the official LibreOffice RPMs under `/opt/libreoffice*`.

**D13 — Phosphor bus.** JSON lines over a 0600 socket in `$XDG_RUNTIME_DIR`,
off by default. Tools: presets, probe, propose_job, queue_status. Proposals
never start themselves, output always goes next to the original, and paths
are fenced to home and mounted drives after resolving symlinks.

**D14 — Flatpak protects little, and says so.** Convert must run host
engines (`flatpak-spawn --host`, which needs talk-name=org.freedesktop.Flatpak)
and read/write files anywhere (`--filesystem=host`). The Flatpak is for easy
install and updates. Convert's own `--jpeg-to-pdf` step runs inside the sandbox.

**D15 — One job at a time.** Encoders already use every core; running two at
once only makes both slower and the progress harder to read.

**D16 — Look.** Phosphor Modern tokens copied from Phosphor Mic. Convert uses
the suite GREEN token as its accent and the existing dark green as button and
switch fill; structure lines are white at low opacity. No new colour values.

**D17 — AppImage bundles GTK, not engines, and cleans the engines'
environment.** linuxdeploy's GTK hook sets GTK_*, GDK_PIXBUF_MODULE_FILE,
XDG_DATA_DIRS and so on for the bundled GTK. Those would leak into the host's
LibreOffice. Every engine is started with those removed and AppImage paths
stripped from PATH, LD_LIBRARY_PATH and XDG_DATA_DIRS. Two fixes carried over
from Phosphor Mic: drop GTK_THEME (it overrides libadwaita), and rewrite the
pixbuf loaders cache with absolute paths (or icons go missing).

**D18 — Cancel stops the whole step.** Each step runs in its own process
group; Cancel sends SIGTERM, then SIGKILL, to the group. LibreOffice's
soffice.bin and processes under flatpak-spawn stop too.

**D19 — Commands shown as a person would type them.** The work folder is
replaced by the real output, the program by its name on PATH, and flags only
the queue needs (`-y`, `-nostdin`, `-progress pipe:1`, `-loglevel`,
`-nostats`) are left out.

**D20 — Icon (Dennis).** Two black arrows chasing each other's tails, white
accent lines, "Convert" in Phosphor green across the middle. Dennis also chose
to add a small file shape in the centre, so at 16–32 px (where the word is
dropped) it doesn't read as "refresh". The letters are Inter ExtraBold outlines
turned into paths by `scripts/make-icon.py`, so no font is needed to show it.

**D21 — Packages (Dennis).** AppImage, RPM, .deb, Arch PKGBUILD, Flatpak and
tarballs, now the rule for every suite app. Engines are only ever
recommended, never required.

**D22 — .deb toolchain.** Debian 13 ships Rust 1.85, under gtk-rs 0.11's 1.92.
The release .deb is built in a Debian 13 container with rustup's 1.97 and links
Debian's own GTK and libadwaita. Building with Debian's rustc would mean
dropping to older gtk-rs for every app; not worth it.

**D23 — Settings.** `$XDG_CONFIG_HOME/phosphor-convert/settings.json`, 0600,
written atomically: look, bus on/off, save folder. Nothing else is stored; there
is no history of what you converted.

**D24 — Fi's "Convert this" waits (Dennis).** It comes after Convert 0.1
ships, so this release stands alone.

**D25 — AppImage prefers Wayland.** linuxdeploy's GTK hook forces
`GDK_BACKEND=x11`. Under Wayland that needs Xwayland and fails without it
(seen on Rocky 10.3 with a Wayland-only compositor). When `WAYLAND_DISPLAY` is
set, Convert sets `GDK_BACKEND=wayland,x11`. Like every AppImage, it expects
the usual desktop libraries from the host (fontconfig, freetype, HarfBuzz,
FriBidi, X11/xcb, libwayland-client, libgpg-error): any GNOME or KDE install
has them; a bare server does not.
