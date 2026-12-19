# Packaging

RHEL/Rocky 10+ is the main target and the reference build. Everything below
was built and installed in clean containers for 0.1.0 (see docs/TESTING.md).

| Package | Built on | How |
|---|---|---|
| RPM (el10) | Rocky 10.3, Rocky's own Rust | `rpmbuild -ta phosphor-convert-<v>-vendored.tar.gz` |
| .deb | Debian 13 | copy `packaging/debian` to `debian/` in the vendored tree, then `dpkg-buildpackage -b -us -uc` |
| Arch | Arch | `packaging/arch/PKGBUILD` (`makepkg`), AUR-ready |
| AppImage | Ubuntu 24.04 (glibc 2.39) | `make appimage` |
| Flatpak | GNOME 50 runtime | `build-aux/flatpak/…yml` with flatpak-builder |
| Tarballs | any | `make tarballs` |

Debian 13 ships Rust 1.85; gtk-rs 0.11 needs 1.92. The release .deb is built
with a rustup 1.97 toolchain inside a Debian 13 container, so the package
links Debian's own GTK 4.18 and libadwaita 1.7. The .deb's dependencies come
from `dpkg-shlibdeps`, not from the toolchain.

The engines are never dependencies: RPM uses Recommends, Debian Recommends /
Suggests, Arch optdepends. Convert works with whatever subset is installed.
