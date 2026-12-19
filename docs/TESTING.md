# Testing

## Automated

- `cargo test` — 41 unit tests: planning for all ten goals (bitrate maths, too
  long for a size, NVENC fallback, no H.264, clip range, HEIC via libheif,
  photo PDF, PNG stays PNG, Markdown → PDF chain, missing engine, wrong kind),
  unique names, quoting, paper size, the runner (success, no overwrite, failure
  text, empty result, cancel within seconds), the PDF writer's byte offsets,
  ffprobe parsing, the bus fence (system files, symlinks), the tool schema.
- `phosphor-convert --selftest` — internal checks, then a real conversion per
  goal through each installed engine, with format checks on the output.

## Manual checklist (do on Petra before tagging a release)

1. Install the RPM. Launch from the app grid: the icon shows on the launcher,
   in the window, and in the dock.
2. Drop a phone video. Goals shown: Smaller, Phone, MP3, Clip.
3. *Smaller* at 10 MB on a 1–2 minute video: result is under 10,000,000 bytes.
   The note says which encoder (NVENC on Petra with stock EPEL FFmpeg).
4. *Clip*: start 5 s, 6 s long; result is 6 s, silent.
5. Cancel a long *Phone* job mid-way: it stops within a second, no
   `-phone.mp4` and no `.phosphor-convert-*` folder left.
6. Drop a HEIC from the Fold. *iPhone photo to JPG* works; `exiftool` shows no
   GPS on the JPG with the switch on.
7. Drop a DOCX with Flathub LibreOffice installed: *Word or ODT to PDF* works.
8. *Make it a PDF* on three photos and a Markdown file at once is refused with
   "These files don't share a goal" only if kinds differ (photos + Markdown are
   both PDF-able, so this batch is allowed).
9. Commands → **Open in Pt**: Pt opens in the output folder; paste runs the job.
10. Preferences → Phosphor bus on: `--tool-schema`; propose a job with socat;
    it waits for Start.
11. AppImage on a stock Rocky 10.3 VM: starts, Phosphor Modern look, icons
    present, LibreOffice from Flathub still works (environment cleaned).

## Results for 0.1.0 (2026-12-19, in clean containers)

| Where | Built | Installed | Self-test |
|---|---|---|---|
| Rocky 10.3, GTK 4.16.7, libadwaita 1.6.10 | RPM with `rpmbuild -ta`, Rocky's Rust 1.97.1, **no network** | yes | passed: MP3, JPG, web, PDF, DOCX; MP4 goals correctly blocked (stock `ffmpeg-free`: OpenH264 is a stub, no NVIDIA); after RPM Fusion's `ffmpeg`, all MP4 goals pass with libx264 |
| Debian 13, GTK 4.18.6, libadwaita 1.7.6 | .deb with `dpkg-buildpackage`, rustup 1.97, **no network** | yes | **all 10 goals passed**, including HEIC (libheif + x265 plugin) and LibreOffice PDF |
| Arch, GTK 4.24.2, libadwaita 1.10 | `makepkg`, Arch Rust 1.100, **no network** | yes | 9 of 10 passed (LibreOffice not installed) |
| Ubuntu 24.04 (build host) | AppImage | — | all but HEIC (no HEVC encoder to make a sample) |
| Rocky 10.3 **without GTK installed** | — | AppImage | self-test passed; window opens on Wayland (weston headless) |
| GNOME 50 runtime | Flatpak bundle, offline from the vendored tarball | yes | `--version`, `--goals`, `--jpeg-to-pdf` run inside the sandbox |

Also checked by hand on a virtual display: drop → goal → options → Advanced
commands → Convert → queue progress → Done with Show in folder / Open; the
Engines dialog; a Phosphor bus proposal (refused for /tmp and /etc by the
fence, accepted from ~/Videos, waited for Start, then ran); the self-test with
networking removed (`unshare -rn`).

**Not yet run:** on Petra (real NVIDIA NVENC, KDE, Pt), the Flatpak's
`flatpak-spawn --host` path to host engines, Flathub LibreOffice, a real
iPhone/Fold HEIC.
