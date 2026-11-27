# Cosmic Time Tracker

A COSMIC panel applet for tracking time spent on tasks. See `idea.md` for
the original concept and `TASKS.md` for the design decisions and phased
build plan.

## Screenshots

![Applet popup with a running task](resources/screenshots/main.png)

![Session history with filters](resources/screenshots/history.png)

![More options](resources/screenshots/more.png)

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

1. `make build && make install` (installs into `~/.local`; override with `PREFIX=`)
2. In COSMIC Settings → Panel → Configure panel applets, add "Cosmic Time Tracker".

## Flatpak

The manifest is `io.github.titoco3000.CosmicTimeTracker.json` at the repo root (flatpak-builder only reads sources inside the manifest directory). Its crate list (`flatpak/cargo-sources.json`)
is generated from `Cargo.lock` and must be regenerated whenever the lockfile
changes:

```sh
make cargo-sources   # needs uv and network access
make flatpak         # needs org.flatpak.Builder from Flathub
```

The manifest builds from the local checkout (`"type": "dir"`). For the Flathub
submission, replace that source with a `git` source pointing at a release tag
and its commit hash.

## Credits

App icon: Vectors and icons by <a href="https://www.svgrepo.com" target="_blank">SVG Repo</a>

## License

MIT, see `LICENSE`.

For quick iteration without touching your live panel, you can also just run
`cargo run` directly — it opens as a standalone layer-shell surface, which
is enough to confirm it starts and renders without crashing.
