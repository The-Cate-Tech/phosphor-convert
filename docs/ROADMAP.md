# Roadmap

## 0.2 — "batch and recipes"

1. **Recipes**: save a goal + options as a named recipe ("Discord 10 MB
   720p"), run it on a folder. Stored as JSON in the config folder.
2. **Folder input**: drop a folder; Convert lists what it can take and skips
   the rest, with a count.
3. **Fi integration**: "Convert this" in Fi's right-click menu (calls
   `phosphor-convert` with the files; Fi side lands in Fi 0.2).
4. **Combine pictures into one PDF** (multi-page; one page per picture).
5. **Trim before Smaller**: when a video is too long for the size, offer a
   start/end trim right there instead of only saying so.
6. **Custom size** for *Smaller* (any MB) and **custom long edge** for *Shrink*.
7. **Phosphor tool runner** (Phosphor side): natural-language requests →
   `propose_job` (the bus is ready; Phosphor 0.13+ consumes it).
8. **Engine hints for Fedora's Cisco OpenH264** tested on a Fedora VM.
9. **Translations scaffolding** (gettext), English only shipped.

## Later (from the handoff)

- RAW/RW2 to JPG through Phosphor Photo's engine.
- Ebooks (calibre's `ebook-convert`, GPL-3.0, as a separate program).
- Subtitle burn-in, GIF export.
- HDR/10-bit awareness (keep 10-bit HEVC phone video looking right when
  converted to 8-bit H.264: tone-map rather than clip).
