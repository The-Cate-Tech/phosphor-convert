# Changelog

## 0.1.1 — 2027-01-01

- The RPM Fusion instructions no longer skip the package signature check.
- Store listing: shorter summary, brand colours and pictures.

## 0.1.0 — 2026-12-21

First release. Phosphor Convert turns a file into what you need it to be by
asking for the goal, not the format. Everything runs offline on your machine.

- Ten goals: smaller for email/Discord, plays on any phone, make it a PDF,
  pull the audio out (MP3), make it a JPG, shrink for the web, Word/ODT to PDF,
  short clip for chat, iPhone photo to JPG, text to a Word document.
- Drag and drop, file picker, or files on the command line; batches.
- Queue: one job at a time, progress from FFmpeg, cancel (stops helper
  processes too), every command shown with Copy and Open in Pt.
- Engines dialog: what's installed, the install command per distro, and an
  H.264 notice that test-encodes instead of trusting the encoder list.
- Location/camera data removed by default; originals never touched; no
  overwrites; no half-written files.
- The suite's icon look: dark Phosphor tile, two arrows around a file, "Convert" in phosphor green.
- Phosphor bus (off by default): probe, presets, propose_job, queue_status.
- `--run`, `--dry-run`, `--check-engines`, `--selftest`, `--tool-schema`.

**Downloads on this release**
- **AppImage**: one file, runs on most distros.
- **RPM** for Rocky/RHEL 10, plus the source RPM.
- **Flatpak** bundle.
- Source tarballs (plain, and vendored for offline builds).

Debian/Ubuntu and Arch users build their own package from `packaging/debian`
and `packaging/arch` in the source; those aren't attached as downloads yet.
