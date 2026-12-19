# Changelog

## 0.1.0 — 2026-12-19

First release.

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
- Phosphor bus (off by default): probe, presets, propose_job, queue_status.
- `--run`, `--dry-run`, `--check-engines`, `--selftest`, `--tool-schema`.
- Packages: AppImage, RPM (el10), .deb, Arch, Flatpak manifest, tarballs.
