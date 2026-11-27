APP_ID := io.github.titoco3000.CosmicTimeTracker
BIN := cosmic-time-tracker
PREFIX ?= $(HOME)/.local
DESTDIR ?=
TARGET_DIR ?= target

.PHONY: build run install uninstall flatpak bundle cargo-sources

build:
	cargo build --release

# Standalone layer-shell window, for quick iteration without the panel.
run:
	cargo run

# Installs binary, desktop entry, icon and metainfo under $(DESTDIR)$(PREFIX).
# Defaults to ~/.local; the Flatpak manifest calls it with PREFIX=/app.
install:
	install -Dm0755 $(TARGET_DIR)/release/$(BIN) $(DESTDIR)$(PREFIX)/bin/$(BIN)
	install -Dm0644 resources/$(APP_ID).desktop $(DESTDIR)$(PREFIX)/share/applications/$(APP_ID).desktop
	install -Dm0644 resources/$(APP_ID).svg $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/$(APP_ID).svg
	install -Dm0644 resources/$(APP_ID).metainfo.xml $(DESTDIR)$(PREFIX)/share/metainfo/$(APP_ID).metainfo.xml

uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/$(BIN) \
		$(DESTDIR)$(PREFIX)/share/applications/$(APP_ID).desktop \
		$(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/$(APP_ID).svg \
		$(DESTDIR)$(PREFIX)/share/metainfo/$(APP_ID).metainfo.xml

# Regenerates the vendored crate list Flathub needs for its offline build.
# Rerun after every Cargo.lock change.
cargo-sources:
	uv run --script flatpak/flatpak-cargo-generator.py Cargo.lock -o flatpak/cargo-sources.json

# Local Flatpak build + install, as Flathub would build it.
flatpak:
	flatpak run --command=flathub-build org.flatpak.Builder --install $(APP_ID).json

# Single-file installer for GitHub releases; the runtime comes from Flathub.
bundle: flatpak
	flatpak build-bundle repo $(BIN).flatpak $(APP_ID) --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
