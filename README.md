# Parallax

Parallax is the desktop for [SingularitySYS](https://github.com/noxilith/SingularitySYS): a Wayland compositor and a
shell, both forks of the work of the Noctalia project.

| Part | What it is | Upstream | Directory |
| --- | --- | --- | --- |
| **Umbriel** | Wayland compositor (C++23, wlroots) | [noctalia-dev/umbriel](https://github.com/noctalia-dev/umbriel) | [`umbriel/`](umbriel) |
| **Noctalia Greeter** | greetd login screen, syncs wallpaper and palette from Noctalia | [noctalia-dev/noctalia-greeter](https://github.com/noctalia-dev/noctalia-greeter) | [`noctalia-greeter/`](noctalia-greeter) |
| **Noctalia** | Desktop shell: bar, launcher, control center, settings | [noctalia-dev/noctalia](https://github.com/noctalia-dev/noctalia) | [`noctalia/`](noctalia) |

## Credit

**Parallax would not exist without Noctalia, Umbriel and Noctalia Greeter.** Almost all of the code in this repository is theirs. They are
written and maintained by the [Noctalia](https://github.com/noctalia-dev) authors and contributors, and are released
under the MIT licence. Thank you.

- Noctalia: <https://github.com/noctalia-dev/noctalia> ·  docs: <https://docs.noctalia.dev>
- Umbriel: <https://github.com/noctalia-dev/umbriel>
- Noctalia Greeter: <https://github.com/noctalia-dev/noctalia-greeter>

Parallax is maintained by [noxilith](https://github.com/noxilith), built with the help of Claude (Anthropic), an AI
assistant that wrote and tested much of the SingularitySYS-specific work described below.

This repository is a snapshot of local forks taken from upstream `umbriel` at `e1c3208e`, `noctalia` v5.8.0
(`1da7c408f`) and `noctalia-greeter` at `a04fae5`, with the changes listed below. If you want the real thing, or the latest upstream fixes, go to the
projects above. Each directory keeps its upstream `LICENSE`, `README.md`, `CREDITS.md` and docs.

## What differs from upstream

Umbriel
- A **floating** layout (macOS-style title bars with minimize / maximize / close), per-window positions remembered.
- `workspace-toggle-floating`: float one workspace and go back, keeping window positions.
- Pan every window of a floating workspace with the pointer (`[layout.stacking] pan_modifiers`, cursor locked while
  panning) and workspace **zoom-out** with the wheel (`[layout] zoom_modifiers`, `zoom_out_min_scale`).
- `appearance.title_bar.focus_colors` (title bar colour does not change with focus unless enabled).
- A new default keybind set, see [KEYBINDS.md](KEYBINDS.md).

Noctalia
- SingularitySYS branding: logo, welcome screen, default wallpaper. The startup ping (telemetry) is removed.
- Settings pages for the Umbriel compositor, including **editing Umbriel keybinds** from Settings → Keybinds. Changes
  are saved as overrides and never touch `config.toml`.
- New defaults: full-width translucent bar, control center + dividers + workspaces on the left, 12-hour clock,
  inset workspace style, smart auto-hide dock enabled, wallpaper-based palette.
- New widgets and options: `divider` widget, bar style presets (notched / floating / full width / capsule), battery
  graphic mode with green charging / red low fill, rounded-square album art, icon size and colour changes.
- Icon font patched with Google Material and Phosphor glyphs (licences in `noctalia/CREDITS.md`).


Noctalia Greeter
- Singularity colour scheme and wallpaper by default, logo hidden, fingerprint/face (PAM) starts automatically when the PAM stack has `pam_fprintd` or `pam_howdy`.
- Login screen options (logo, clock, password style, positions, auth) can be set from Noctalia Settings, "Login Screen", and are pushed to the greeter with Sync.
## Status

Experimental. Everything has been run **nested** inside another Wayland session and through Umbriel's headless test
harness. Running Umbriel directly on a TTY (DRM) has not been tested for these changes. Expect rough edges.

## Building

Both projects build with Meson. From each directory:

```sh
meson setup build-release --buildtype=release -Db_lto=false
ninja -C build-release
```

See `umbriel/PACKAGING.md`, `noctalia/BUILDING.md` and the upstream docs for dependencies. Run Umbriel with an
overrides file so Noctalia's settings can save compositor changes:

```sh
umbriel --overrides ~/.local/state/noctalia/umbriel.toml
```

## Install on Debian

Releases carry a `.deb` for **Debian 13 "trixie" amd64**, built by CI (see [RELEASING.md](RELEASING.md)). It installs to
`/opt/parallax`, bundles the libraries trixie ships too old (wlroots 0.20, wayland 1.24, wayland-protocols 1.47,
libinput 1.29, libxkbcommon 1.10, pixman 0.46, libdrm, libdisplay-info) and does not touch the system's own copies.

```sh
v=0.4.1
curl -fLO https://github.com/noxilith/Parallax/releases/download/v$v/parallax_${v}_amd64.deb
curl -fLO https://github.com/noxilith/Parallax/releases/download/v$v/parallax_${v}_amd64.deb.sha256
sha256sum -c parallax_${v}_amd64.deb.sha256
sudo apt install ./parallax_${v}_amd64.deb
```

Log out, pick the **Parallax** session in your login manager (`/usr/share/wayland-sessions/parallax.desktop`) and log
in. The first start seeds `~/.config/umbriel/config.toml` and `~/.config/noctalia/config.toml` (never overwritten);
no terminal is started automatically, so install one (`foot` is recommended). Keybinds: [KEYBINDS.md](KEYBINDS.md).
`umbriel` and `noctalia` are also available on the `PATH`.

## Using this in SingularitySYS V2

V2 currently expects the old python-based Parallax package. With this release, change V2's build as follows
(Parallax's `.deb` now carries everything, so the Umbriel tarball is not needed any more):

1. `.github/workflows/build-iso.yml`, step "Fetch the Parallax desktop package": set `PARALLAX_VERSION` to `0.4.1` and
   `PARALLAX_DEB_SHA256` to the hash in the release's `parallax_0.4.1_amd64.deb.sha256`. The URL pattern stays
   `https://github.com/noxilith/Parallax/releases/download/v${PARALLAX_VERSION}/parallax_${PARALLAX_VERSION}_amd64.deb`
   and the file still goes to `config/packages.chroot/` (apt resolves its `Depends` from trixie; no backports needed).
2. Delete `config/hooks/normal/0300-umbriel.hook.chroot`: Umbriel is part of the package (`/opt/parallax/bin/umbriel`,
   `/usr/bin/umbriel`), nothing is downloaded or updated per user any more.
3. `config/package-lists/desktop-parallax.list.chroot`: drop the libraries the `.deb` now declares itself (the whole
   "what the Umbriel tarball asks the system for" block: `libstdc++6 libgcc-s1 libudev1 libevdev2 libmtdev1t64 libwacom9
   libseat1 libliftoff0 libeis1 libcairo2 libpangocairo-1.0-0 libpango-1.0-0 liblcms2-2 libjemalloc2
   libtomlplusplus3t64 libglib2.0-0t64 libffi8 libgbm1 libegl1 libgles2 libxcb*` and so on; `xwayland`, `xkb-data` are
   Depends/Recommends of the package as well). Keep what you want on the image beyond the `Recommends` (a terminal such
   as `foot`, `pipewire` and `wireplumber`, `polkitd`, `upower`, fonts, icon and cursor themes, portals, `wlsunset`,
   `wf-recorder`, `zenity`, `file`, `psmisc`, `bc`, the Ski helpers). The old python-side tools of the previous package
   (`wl-clipboard`, `grim`, ...) are no longer pulled in by it: list them yourself if you still want them.
4. greetd / `usr/local/bin/singularity-session`: the session script must not call `parallax umbriel on` or
   `parallax session` (they do not exist any more), nor seed `~/.config/parallax/next.json`. Start `/usr/bin/parallax-session`
   instead (`exec parallax-session`): it sets `XDG_CURRENT_DESKTOP=Parallax`, seeds the Umbriel and Noctalia
   configuration on the first run and starts `umbriel --overrides ~/.local/state/noctalia/umbriel.toml -s noctalia`. To
   change the wallpaper or defaults for the live user, ship files in `/etc/xdg/noctalia/*.toml` or the user's
   `~/.config/noctalia/` before the first login. The session name for login managers is `parallax`
   (`/usr/share/wayland-sessions/parallax.desktop`).
5. The binaries `parallax-bar`, `parallax` (the python CLI) and the `/opt/parallax/umbriel/current` layout are gone:
   `umbriel` replaces the old compositor binary and `noctalia` replaces `parallax-bar`.
6. `scripts/ci-boot-test.sh`: wait for and check `noctalia` instead of `parallax-bar` (`pgrep -x noctalia`; the compositor
   process stays `umbriel`), e.g. `pgrep -x umbriel >/dev/null && pgrep -x noctalia >/dev/null && echo DESKTOP-OK`, and
   list `^(umbriel|noctalia|labwc|foot)$`. The state directory to show on failure is `~/.local/state/noctalia`
   (Noctalia logs to `~/.cache/noctalia`).

## Licence

MIT. See [LICENSE](LICENSE) (copyright lines of both upstream projects are kept) and the `LICENSE` file inside each
directory. Icons: Tabler (MIT), Phosphor (MIT), Google Material Icons (Apache-2.0, licence text included). The
SingularitySYS logo and wallpaper belong to the SingularitySYS project.
