<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
    <img src="docs/images/logo-light.svg" width="220" alt="SingularitySYS logo: a ringed black hole">
  </picture>
</p>

# Parallax

Parallax is a desktop shell for the [Umbriel](https://github.com/noctalia-dev/umbriel)
compositor, packaged for a Debian-based distribution. One Rust program (`parallax-bar`) draws the
bar, the dock, every menu, Settings, the desktop widgets, notifications, the lock screen and the
wallpaper, straight to Wayland.

**Parallax is a modified version of [Monolith](https://github.com/apolloKapa/monolith) by
apolloKapa** (forked from Monolith 8.1.0). It is not Monolith and is not supported by its author.
See [NOTICE](NOTICE) for credits and licences, [PARALLAX_PLAN.md](PARALLAX_PLAN.md) for what was
kept and removed, and [RENAMES.md](RENAMES.md) for what was renamed.

Status: phase 1 (the fork is cut down, renamed, builds and passes its unit tests). The shell has
not been run on Umbriel yet from this tree, and the Umbriel updater is designed, not written:
[docs/UMBRIEL_UPDATER.md](docs/UMBRIEL_UPDATER.md).

## What it is, and is not

- The shell is **not** a window manager: windows are Umbriel's. Parallax sets up Umbriel's config
  (`~/.config/umbriel/config.toml`, made from yours and Parallax's keys) and starts at login from it.
- Umbriel is **not a distro package** and is not built by the installer. Parallax will install,
  check, update and roll it back itself from prebuilt tarballs (`parallax umbriel
  check|update|rollback|status`, not written yet).
- The target is **SingularitySYS V2** (`ID=singularity`), a Debian 13 base whose package manager is
  forge (`sudo forge install|remove|update`; it unpacks with
  dpkg; there is **no apt**). The installer uses forge there. It still runs on a Debian or a distro
  made from it (`ID=debian` or `ID_LIKE` containing `debian`) that has apt, with the same package
  list; no Debian version is checked. `PARALLAX_PM=forge|apt` picks the tool when both are there.
- The shell's code still carries run-time backends for niri, Hyprland, sway, mango, DriftWM and
  Bedrock. They are never selected on Umbriel and are to be removed in phase 2.

## Install (from this tree, as your normal user)

```sh
bash install.sh            # the installer: language, packages, the shell, Umbriel's config, services
bash install/preview.sh    # the installer's pages with made-up data; installs nothing
```

It runs from the tree it is in. It does not download Parallax, and does not touch Umbriel's
binaries. `PARALLAX_NATIVE_BIN=/path/to/parallax-bar` installs a prebuilt shell binary instead of
building one with cargo.

Installed files: the program in `~/.local/bin/parallax-bar` and the command `parallax`; scripts and
data in `~/.local/share/parallax`; settings in `~/.config/parallax` (`next.json`); state and the
log (`shell.log`) in `~/.local/state/parallax`; the login screen theme, the lock screen's PAM
service (`/etc/pam.d/parallax`) and the login screen's session entry
(`/usr/share/wayland-sessions/parallax.desktop`, made when Umbriel is there) as root.

## Install as a package (SingularitySYS)

```sh
scripts/build-deb.sh                        # release build of the shell, then dist/parallax_<version>_<arch>.deb
sudo forge --yes install ./dist/parallax_0.1.0_amd64.deb
```

The package `parallax` (`debian/`) installs the shell (`/usr/bin/parallax-bar`), the Store's root helper and its polkit action, the command
(`/usr/bin/parallax`), the shell's data in `/usr/share/parallax`, the fonts and the icon pack, the
Wayland session entry "Parallax", the lock screen's PAM service (`/etc/pam.d/parallax`) and the SDDM
theme. **Umbriel is not part of it and not a dependency**: `parallax umbriel update` installs it for
the user (not written yet). It switches no login manager on. How a release is built and published:
[docs/RELEASING.md](docs/RELEASING.md). `scripts/build-deb.sh --check` looks at the packaging
without building anything.

The terminal is **foot** (the package depends on it): Mod+C, Umbriel's Mod+Return and every "run in a
terminal" button open it, unless Settings → Search → Terminal app says another. The shell writes
foot's config when you have none (`~/.config/foot/foot.ini`: JetBrains Mono 14) and the wallpaper's
colours into `~/.config/foot/colors.ini` (Settings → Appearance → Other apps' colours → foot, on by
default; a foot.ini of your own just gets one `include=` line at its top). foot never reads its config
again while it runs, so new windows read the file and the windows already open are recoloured with the
terminal's colour escape sequences (the way pywal does it). A `foot --server` reads its config once, when
it starts: restart it for new windows to get new colours. The 16 colours are Vesper's foot layout (matugen's roles: red is `error`, green `secondary`, yellow `tertiary`, blue `primary`, bright ones lightened 12 points in HSL, as matugen's `lighten: 12` does; light mode keeps the roles but darkens them until they read). kitty's colours are a separate row, off by
default, shown where kitty is installed.

The same page has **ShellTint**, off by default: it writes the palette that
[ShellTint](https://github.com/Jazzmedo/ShellTint) (a browser extension and its helper, MIT, not shipped
with Parallax: install it yourself) reads, so Firefox and Chromium and 130+ websites follow the
wallpaper. The file is `~/.cache/shelltint/sources/noctalia.json` (the one ShellTint's Auto source reads)
and `parallax.json` beside it; turning the row off removes both. No code of ShellTint is used.

The colours from your wallpaper are made by [matugen](https://github.com/InioX/matugen) when it is
installed. Debian 13 has no package of it, and a package-only install has no installer to build it, so
without it Parallax makes the colours itself from the picture (PNG and JPEG are read by the shell, no
ffmpeg needed; WebP, GIF and videos still go through ffmpeg): plainer, but the bar, menus and
terminal follow the wallpaper. Settings → Colours says when matugen is missing or no colours could be
made, and `~/.local/state/parallax/shell.log` says why.

## The Store

`parallax store` (or "Parallax Store" in the launcher and the dock, or Settings → Software) opens the shell's own
app installer: **Debian packages**, installed with forge through a small polkit-authorised helper
(`/usr/libexec/parallax/parallax-store-helper`, run by `pkexec`; the password prompt is the shell's own), and
**Flatpaks from Flathub**, installed for you alone without a password. Home with featured apps and categories,
search, an app page (description, screenshots, sizes, what a Flatpak may do), Installed with removal, Updates with
"Update all", and settings. It works from a cache when offline or when Settings → General → Internet lookups is
off. What the owner features, hides or prefers comes from a signed list (`store/curated.json`). Design and
decisions: [docs/STORE.md](docs/STORE.md). Part 1: not yet seen on a real screen or run against a real forge,
Flathub or `pkexec` (the document lists what only this computer can tell).

## Build the shell only

```sh
cd parallax/native/bar
export CARGO_TARGET_DIR=~/.cache/parallax_target CARGO_HTTP_MULTIPLEXING=false
nice -n 19 cargo build -j2 --release                 # add --no-default-features for the lighter build below
nice -n 19 cargo test -j2
```

- The committed `Cargo.lock` needs **Rust 1.89 or newer** (the installer checks this too:
  `pm_rust_ready`). Debian 13's own is 1.85; use `rustc-web`/`cargo-web` or rustup (checked with 1.100.1:
  [docs/BUILD.md](docs/BUILD.md)).
- The default `reader` feature (the capture menu's text reader, PaddleOCR through `rten`) needs
  **1.94**. With an older Rust build with `--no-default-features`; tesseract then reads text (the
  installer does this by itself).
- Libraries on Debian and SingularitySYS: `libxkbcommon-dev libpam0g-dev pkg-config gcc` (`sudo forge install ...`).
- Tests: 5 of the 507 (39 more are ignored) fail in a debug build on the machine this was checked on, and fail the same
  way on the untouched Monolith 8.1.0 source: two speed limits (`aqua`, `finish`) and three that need
  an ffmpeg with the webp encoder and a given `ffmpeg` version (`ff`, `wconvert` x2). The Python ones:
  `python3 parallax/tools/test_terminal.py` (and the other `parallax/tools/test_*.py`).

## The command

| Command | What it does |
|---|---|
| `parallax start` / `stop` / `restart` | run / stop / restart the shell (`start --login`: also the startup apps) |
| `parallax msg toggle <menu>` | open or close a menu (what the keybinds call): `launcher`, `system`, `settings`, `network`, `volume`, `music`, `clipboard`, `wallpaper`, `calendar`, `switcher`, `cheatsheet`, `tools`, `wellbeing`, `emoji`, `power`, `autohide` |
| `parallax settings [section]`, `search`, `lock` | open Settings, the launcher, lock the screen |
| `parallax store [updates\|installed\|settings\|app <id>]` | the Parallax Store ([docs/STORE.md](docs/STORE.md)) |
| `parallax screenshot`, `record-menu`, `capture-in`, `edit-image`, `pin-image` | the capture menu |
| `parallax wallpaper [next]`, `profile [name]`, `widgets`, `dock`, `zoom`, `brightness`, `timer`, `whiteboard`, `phone` | the rest of the shell's verbs |
| `parallax set <setting> <json>` / `get <setting>` | change or read a setting, e.g. `parallax set bar.position '"bottom"'` |
| `parallax umbriel on` / `off` / `keys parallax\|own` | set Parallax up as Umbriel's shell (backs up `~/.config/umbriel`) / put your config back / which key layout |
| `parallax umbriel check\|update\|rollback\|status` | Umbriel itself: **not written yet** |
| `parallax session` | start Umbriel from a text console |
| `parallax install [--update]` / `remove` | the installer / take Parallax off this computer (asks first) |
| `parallax login-theme` | the login screen theme for the SDDM that is here |
| `parallax version` | the version installed |

The keys are Parallax's niri-format key map (`config/niri/config/keybinds.kdl`, translated to
Umbriel's actions by `install/modules/umbriel_keys.py`); `Mod+P` lists them in the shell.

## Repository layout

| Path | Contents |
|---|---|
| `parallax/native/bar/` | the shell: the Rust program `parallax-bar` (`src/`, `CHANGELOG.md`, Wayland protocol files, logos, icon fonts); the Store is `src/store/` (backend), `src/storeui.rs` (window) and `src/storewin.rs` (panel and threads) |
| `parallax/native/store-helper/` | the Store's root helper `parallax-store-helper` (no dependencies; tests with a fake forge) |
| `store/` | the Store's curated list (`curated.json`, signed to `curated.json.sig` by `scripts/sign-store-curated.sh`) |
| `packaging/polkit/` | the polkit action of the Store's helper |
| `parallax/bin/parallax` | the command |
| `parallax/shell/` | what the shell uses at run time: `scripts/` (helpers it runs), `themes/`, `core/`, `i18n/` (17 languages), `sounds/`, `fonts/`, `assets/` |
| `parallax/fonts`, `parallax/tools`, `parallax/dev` | fonts for the font picker; generators (sounds, emoji list) and the translation checker; translating notes |
| `install/` | the installer: `install.sh`, `uninstall.sh`, `preview.sh`, `tui.py` (full-screen pages), `i18n/` (installer languages, `check.py`), `modules/` |
| `config/` | the key map, default `settings.json`, terminal configs, the bundled icon pack, the session entry |
| `sddm/themes/parallax` | the login screen theme |
| `debian/`, `scripts/` | the Debian package, and the scripts that build and release it (`build-deb.sh`, `make-release.sh`) |
| `docs/` | design documents |

Translations: `python3 parallax/tools/i18n_check.py` (the shell) and `python3 install/i18n/check.py`
(the installer); `cargo test i18n` runs the same checks as tests. See
`parallax/dev/TRANSLATING.md`.

## License

The shell (`parallax/`) is under the [GNU GPL-3.0](parallax/LICENSE). The installer and the rest of
the repository are under the [GNU AGPL-3.0](LICENSE). Both are Monolith's licences, unchanged.

Copyright (C) 2026 apolloKapa, for the Monolith code this is based on. Parallax's own changes are
listed in [NOTICE](NOTICE). Credits for what Monolith itself uses (Serpantinum, YAMIS, Qylock,
gemoji, PP-OCR) are in NOTICE as well.
