# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Dennis Walter Godowsky
# Native build/install (no Flatpak, no AppImage).
#   make                         build the release binary
#   make test                    unit tests
#   make selftest                internal checks + a real conversion per engine
#   sudo make install            -> /usr/local
#   make install PREFIX=~/.local -> just for you, no sudo
#   sudo make uninstall

PREFIX ?= /usr/local
ID     := io.github.the_cate_tech.PhosphorConvert
BIN    := target/release/phosphor-convert
ICON_SIZES := 16 24 32 48 64 128 256 512
CARGO_FLAGS ?= --locked

.PHONY: all test selftest licenses install uninstall appimage tarballs clean

all: $(BIN)

$(BIN):
	cargo build --release $(CARGO_FLAGS)

test:
	cargo test $(CARGO_FLAGS)

selftest: $(BIN)
	$(BIN) --selftest

licenses:
	bash build-aux/gen-third-party.sh

install: $(BIN)
	install -Dm755 $(BIN) $(DESTDIR)$(PREFIX)/bin/phosphor-convert
	install -Dm644 data/$(ID).desktop $(DESTDIR)$(PREFIX)/share/applications/$(ID).desktop
	install -Dm644 data/$(ID).metainfo.xml $(DESTDIR)$(PREFIX)/share/metainfo/$(ID).metainfo.xml
	install -Dm644 data/icons/hicolor/scalable/apps/$(ID).svg \
		$(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/$(ID).svg
	for z in $(ICON_SIZES); do \
		install -Dm644 data/icons/hicolor/$${z}x$${z}/apps/$(ID).png \
			$(DESTDIR)$(PREFIX)/share/icons/hicolor/$${z}x$${z}/apps/$(ID).png; \
	done
	install -Dm644 -t $(DESTDIR)$(PREFIX)/share/licenses/phosphor-convert/ LICENSE THIRD-PARTY.md TRADEMARKS.md
	# Caches only for a direct install; packages run their own triggers.
	if [ -z "$(DESTDIR)" ]; then \
		gtk-update-icon-cache -qtf $(PREFIX)/share/icons/hicolor 2>/dev/null || true; \
		update-desktop-database -q $(PREFIX)/share/applications 2>/dev/null || true; \
	fi

uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/phosphor-convert \
	      $(DESTDIR)$(PREFIX)/share/applications/$(ID).desktop \
	      $(DESTDIR)$(PREFIX)/share/metainfo/$(ID).metainfo.xml \
	      $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/$(ID).svg
	for z in $(ICON_SIZES); do rm -f $(DESTDIR)$(PREFIX)/share/icons/hicolor/$${z}x$${z}/apps/$(ID).png; done
	rm -rf $(DESTDIR)$(PREFIX)/share/licenses/phosphor-convert

appimage:
	bash build-aux/appimage/build-appimage.sh

tarballs:
	bash build-aux/make-tarballs.sh

clean:
	cargo clean
