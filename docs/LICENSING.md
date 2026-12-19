# Licensing

**L1 — Convert is GPL-3.0-or-later**, copyright Dennis Walter Godowsky
personally, like the rest of the suite. Each source file carries an SPDX line.

**L2 — Names and icon are trademarks** (TRADEMARKS.md), under GPL-3.0 §7(e).
Forks rename and change the app ID.

**L3 — Engines are not linked** (DECISIONS D3), so their licences don't combine
with Convert's:

| Engine | Licence | How Convert uses it |
|---|---|---|
| FFmpeg | LGPL-2.1+ or GPL-2.0+ by build | separate process |
| ImageMagick | ImageMagick License | separate process |
| Pandoc | GPL-2.0-or-later | separate process |
| LibreOffice | MPL-2.0 | separate process, own throw-away profile |
| libheif tools | LGPL-3.0 / MIT | separate process |

**L4 — Codecs.** H.264 and AAC may be patent-encumbered where you live.
Convert ships no codec and never downloads one; the Engines dialog explains the
choice and shows commands, the user decides.

**L5 — Rust crates** are all MIT / Apache-2.0 / Unicode-3.0 style, checked
against an allow-list by `build-aux/gen-third-party.sh` (fails on anything new),
listed in THIRD-PARTY.md. All are GPL-3.0 compatible.

**L6 — Icon lettering.** Glyph outlines from Inter ExtraBold (SIL OFL 1.1),
converted to paths. The OFL allows embedding outlines in artwork; the font file
is not distributed and the name "Inter" isn't used for anything we ship.

**L7 — AppImage bundles GTK and friends** (LGPL-2.1+ mostly). Every bundled
library's package, version and licence files are inside the AppImage
(BUNDLED-LIBRARIES.txt, usr/share/licenses), and the matching source packages
are offered on the release page (`WITH_SOURCES=1`), which LGPL/GPL require
when shipping binaries.

**L8 — The .deb and RPM** link the distro's own GTK; the vendored crate sources
are in the vendored tarball on each release.

**L9 — No telemetry, no network code.** Convert contains no networking at all
apart from the local Unix socket of the opt-in bus. CI runs the self-test with
networking removed (`unshare -rn`) to show it.
