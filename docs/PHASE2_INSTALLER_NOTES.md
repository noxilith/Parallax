# Phase 2: what the installer side has to change

**Status (phase 3A, `install/`)**: the items below are applied except where marked "left". What was done:
`uninstall.sh` no longer removes the Hyprland plugin and keeps Umbriel's own folder
(`~/.local/share/parallax/umbriel`) and its shims when it removes the shell; the "not written yet"
messages are gone (`umbriel.sh`, `deps.sh`, `install.sh`, `ui.sh`, `wizard.sh`); the installer's Umbriel step
runs `parallax umbriel update --yes` when there is no Umbriel in the updater's folder, in the distro image's
`/opt/parallax/umbriel` or on the PATH (`umb_fetch` in `umbriel.sh`; a failure is a warning, not an
error); `umb_bin` and `deps.sh` look in the same three places as `bin/parallax`; `compositor_packages` and
`pm/deb-map.txt` name what the release tarball links from the system (wayland, libxkbcommon, libinput's
library, libdrm and libdisplay-info are bundled in it now; `docs/UMBRIEL_RELEASES.md` has the list; **not**
checked with `ldd` on a real tarball, there is none yet). The wizard page that was called Extras is
called Setup (see "The Extras step" at the end).

Written by the backend-collapse and updater work (branch `parallax-b`), which did not touch `install/`,
`debian/`, the logos or the README. Each item says what and why.

## Left over from the backend collapse

- `install/uninstall.sh:268` removes `$DATA/parallax/plugins/hyprbars.*`: the Hyprland plugin is gone.
- `install/modules/umbriel.sh` still says in two messages that `parallax umbriel update` is "not written yet"
  (`umb_switch`, and the header of `umb_session_install`'s comment): it is.
- (left: renaming these needs the shell scripts that import them changed too; `umbriel_conf.py` imports
  `umbriel_keys` and `merge_keys`) `install/modules/umbriel_keys.py`, `hypr_keys.py`, `merge_keys.py`, `config/niri/config/keybinds.kdl`: the
  key map is still read through the niri-format importer. Nothing in the shell reads them any more except
  `shell/scripts/umbriel_conf.py` (`SEED`, which imports an old niri config's settings once) and
  `shell/scripts/niri_conf.py` (its reader; `native/bar/src/helper.rs` finds the shell folder by this
  file as its marker, so it stays until the marker is changed).
- Scripts still named by the installer's deploy step that were deleted: none found (`deploy.sh` copies
  `shell/scripts` as a folder). `parallax/shell/scripts/keys.py` still has the Hyprland, mango and DriftWM
  modes (`HYPR`, `MANGO`, `DRIFT`) behind flags that are never set on Umbriel.

## For the Umbriel updater

- The package must ship `/usr/share/parallax/keyrings/umbriel-release.gpg` (the public half of the signing
  key, see `UMBRIEL_RELEASES.md`) and `/etc/parallax/umbriel.conf` with `release_url = ...` (and `channel`).
- Dependencies of the command: `python3` (3.9+), `curl`, `gpgv` (or `gpg`), `ldd` (libc-bin), `tar`/`xz` for
  `tar.xz`. Not needed unless `.tar.zst` releases are made: `zstd`.
- The installer's Umbriel step (design section 8): when there is no `~/.local/share/parallax/umbriel/current`
  and no `/opt/parallax/umbriel`, run `parallax umbriel update --yes`; the command itself then makes the
  login entry (`umb_session_install`, which needs sudo) and the portal config (`umb_portals`) after a
  successful update. `parallax remove` should leave `~/.local/share/parallax/umbriel` and the shims
  `~/.local/bin/umbriel`, `~/.local/bin/start-umbriel` (symlinks into it) alone or remove the shims only.
- `deps.sh` `compositor_packages` is still the placeholder list: check it against `ldd` of a real build.
- Writing under `~/.local/state/parallax/umbriel/` (status.json) and `$PARALLAX_UMBRIEL_HOME`
  (`state.json`, `lock`, `versions/`, `staging/`, `current`, `previous`) only.

## The Extras step

The installer's wizard step called **Extras** was not about Strata, Vessel or other desktops (those went
in phase 1, with the shell's Settings page of that name). It held the two choices that are still live:
Umbriel's keybinds (Parallax's layout or Umbriel's own) and the login screen (SDDM: on or off, replace
another login manager, background, animation, Wayland or X11). Deleting the page would have decided those
silently, including switching off another login manager, so the page stays with the name **Setup**
(`wiz_setup` in `wizard.sh`, step id `setup`, the i18n key "Extras" became "Setup" in all 17 catalogues,
the plain menu's "Extras" group became part of its "Setup" group). To remove the choices as well, delete
the rows in `wiz_setup` and decide the defaults (`UMB_KEYS`, `OPT_SDDM`) in `install.sh`.
