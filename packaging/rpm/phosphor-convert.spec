# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Dennis Walter Godowsky
#
# RPM for RHEL 10 / Rocky 10 / AlmaLinux 10 and Fedora (Copr-ready).
# Built offline from the vendored tarball, which carries this spec:
#   rpmbuild -ta phosphor-convert-0.1.1-vendored.tar.gz
%global debug_package %{nil}
%global app_id io.github.the_cate_tech.PhosphorConvert

Name:           phosphor-convert
Version:        0.1.1
Release:        1%{?dist}
Summary:        Offline file converter: pick what you want, not a format
# The binary also contains MIT/Apache-2.0 Rust crates; see THIRD-PARTY.md.
License:        GPL-3.0-or-later AND MIT AND Apache-2.0 AND (MIT OR Apache-2.0) AND Unicode-3.0
URL:            https://github.com/The-Cate-Tech/phosphor-convert
Source0:        %{url}/releases/download/v%{version}/%{name}-%{version}-vendored.tar.gz

BuildRequires:  rust >= 1.92
BuildRequires:  cargo
BuildRequires:  gcc
BuildRequires:  make
BuildRequires:  pkgconfig(gtk4) >= 4.14
BuildRequires:  pkgconfig(libadwaita-1) >= 1.5
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib

Requires:       gtk4 >= 4.14
Requires:       libadwaita >= 1.5
Requires:       hicolor-icon-theme
# Every engine is optional; Convert shows what each one unlocks.
Recommends:     (ffmpeg-free or ffmpeg)
Recommends:     ImageMagick
Recommends:     pandoc
Recommends:     libheif-tools
Suggests:       flatpak

%description
Phosphor Convert turns videos, audio, pictures and documents into what you need
without uploading anything: smaller for email or Discord, plays on any phone,
make it a PDF, pull the audio out, iPhone photos to JPG and more. It runs
FFmpeg, ImageMagick, Pandoc, LibreOffice and libheif from your own system and
shows every command it runs. No telemetry, no network code.

%prep
%autosetup

%build
make CARGO_FLAGS="--frozen --offline"

%install
%make_install PREFIX=%{_prefix}
# %%license below installs these itself
rm -rf %{buildroot}%{_datadir}/licenses/phosphor-convert

%check
cargo test --frozen --offline
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.desktop
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml

%files
%license LICENSE THIRD-PARTY.md TRADEMARKS.md
%doc README.md CHANGELOG.md docs/DECISIONS.md docs/LICENSING.md
%{_bindir}/phosphor-convert
%{_datadir}/applications/%{app_id}.desktop
%{_metainfodir}/%{app_id}.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/%{app_id}.*

%changelog
* Fri Jan 01 2027 Dennis Walter Godowsky <328848235+The-Cate-Tech@users.noreply.github.com> - 0.1.1-1
- The RPM Fusion instructions keep the package signature check on

* Sat Dec 19 2026 Dennis Walter Godowsky - 0.1.0-1
- First release
