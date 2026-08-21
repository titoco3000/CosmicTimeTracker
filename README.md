# Cosmic Time Tracker

A COSMIC panel applet for tracking time spent on tasks. See `idea.md` for
the original concept and `TASKS.md` for the design decisions and phased
build plan.

## Development setup

Building against `libcosmic` needs a few system `-devel` packages (Wayland
client, xkbcommon, EGL/GL, fontconfig, freetype, expat headers):

```sh
sudo dnf install wayland-devel libxkbcommon-devel mesa-libEGL-devel \
    fontconfig-devel freetype-devel expat-devel
```

If you don't have sudo access on the machine you're building on, run
`scripts/setup-dev-sysroot.sh` instead — it downloads the same packages as
an unprivileged user and sets up a local sysroot; the script prints the
`PKG_CONFIG_SYSROOT_DIR`/`PKG_CONFIG_PATH` to export before building.

## Build & run

```sh
cargo build --release
```

The applet is a `cosmic-panel` plugin, not a standalone app — to try it:

1. `install -Dm0755 target/release/cosmic-time-tracker ~/.local/bin/cosmic-time-tracker`
2. `install -Dm0644 resources/app.desktop ~/.local/share/applications/io.github.titoco3000.CosmicTimeTracker.desktop`
3. `install -Dm0644 resources/icon.svg ~/.local/share/icons/hicolor/scalable/apps/io.github.titoco3000.CosmicTimeTracker.svg`
4. In COSMIC Settings → Panel → Configure panel applets, add "Cosmic Time Tracker".

For quick iteration without touching your live panel, you can also just run
`cargo run` directly — it opens as a standalone layer-shell surface, which
is enough to confirm it starts and renders without crashing.
