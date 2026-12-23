# Parallax: phase 1 plan

Parallax is the desktop shell of a custom Debian-based distro, running over the
[Umbriel](https://github.com/noctalia-dev/umbriel) compositor. It is a hard fork of
[Monolith](https://github.com/apolloKapa/monolith) 8.1.0 (upstream commit `6fd665b`), kept
local. This file says what each part of Monolith is, what Parallax keeps or deletes, and why.
It was written from the code, before any deletion. Paths and names in this file are as they were
then; step 3 renamed the repository folder `monolith/` to `parallax/` and `monolith-bar` to
`parallax-bar` (see `RENAMES.md`).

Phase 1 goal: shell + Umbriel only, Debian only, rebranded, building and passing its tests,
with the Umbriel updater designed (`docs/UMBRIEL_UPDATER.md`) but not written.

## 1. What Monolith is

| Part | What it does |
|---|---|
| `monolith/native/bar` (crate `monolith-bar`, ~118k lines of Rust) | **The shell.** One Wayland client that draws the bar, dock, hub/menus, Settings, desktop widgets, notifications, lock screen (PAM), wallpaper, OSD, polkit agent, capture/OCR, wellbeing, and so on, straight into shared memory. It talks to the compositor through one small backend per compositor (`niri.rs`, `hypr*.rs`, `mango*.rs`, `drift.rs`, `sway.rs`, `umbriel.rs`) and detects which one it is on at run time (`UMBRIEL_SOCKET` / `XDG_CURRENT_DESKTOP=Umbriel` for Umbriel). |
| `monolith/shell` | What the shell reads at run time: `scripts/` (Python/shell helpers it spawns: config writers per compositor, theme and icon helpers, `updates.sh`, `keys.py`), `themes/` (124 colour themes), `core/` (`styles.js`, `emoji.js`), `i18n/` (17 language catalogues, English text is the key), `sounds/`, `fonts/`, `assets/`. |
| `monolith/bin/monolith` | The user-facing command (a 1,683-line POSIX sh script): `start/stop/restart`, `msg toggle ...` (what keybinds call), `umbriel on/off/keys`, `session`, `install`, `remove`, `strata ...`, `vessel ...`, `new wm`, `niri-config`, and many more. |
| `monolith/native/bedrock` | Monolith's own Wayland compositor (Rust, vendored Anvil/Smithay code). Not needed: Parallax runs on Umbriel. |
| `monolith/native/strata` | A file manager (egui). See section 3. |
| `monolith/native/vessel` | A game/app launcher (egui, MIT). See section 3. |
| `monolith/native/{freebsd,openbsd}` | C set-uid password helpers for the BSD lock screen. |
| `monolith/patches` | niri / aquamarine / xwayland-satellite patches (HDMI scaling, minimise buttons). |
| `monolith/fonts` (65 MB), `monolith/tools`, `monolith/dev`, `monolith/SPEC.md` | Fonts the installer copies for the font picker; generators for sounds and the emoji list; dev notes (translating, settings inventory); the pre-Rust design notes. |
| `install/` (~16k lines) | A multi-distro installer: `install.sh`, a full-screen Python TUI (`tui.py`) with a plain-text fallback (`ui.sh`, `wizard.sh`), 17 installer language files plus `i18n/check.py`, and `modules/` with one package-manager backend per distro (`pm/*.sh`, 10 of them), one setup module per compositor, per-compositor key translators, SDDM theme setup, PAM setup, wallpaper download, other-shell removal, HDMI/niri patch builds, and `new-wm.sh` ("Monolith on my other desktops too"). |
| `config/` | niri config (7 files), default `settings.json`, foot and kitty configs, the YAMIS icon pack (GPL-3.0, ships unchanged). |
| `sddm/themes/monolith` | The login screen theme (based on Qylock, GPL-3.0). |
| `bin/` | Five niri-specific window helper scripts (`focuswin`, `snap`, ...). |
| `nix/`, `flake.nix` | NixOS packaging. |
| `.github/workflows/native.yml` | Upstream release CI (builds and attaches binaries to GitHub releases). |

## 2. Decisions

Rule used throughout: **delete what nothing that stays can reach; keep what the shell or the
Umbriel path calls; do not edit the shell's compositor backends in phase 1** (reason below).

### Keep

- **`monolith/native/bar`** (the shell crate), whole. It already supports Umbriel
  (`umbriel.rs`, `prefs.rs`, `still.rs`, `winlook.rs`, ... check `crate::umbriel::real()`).
- **Umbriel support**, as is: `install/modules/umbriel.sh` (backup, config merge, portal file,
  undo), `install/modules/umbriel_keys.py` (Monolith's niri keys translated to Umbriel
  actions), `monolith/shell/scripts/umbriel_conf.py` (builds `~/.config/umbriel/config.toml`),
  the `umbriel` verb of the command, README "Running on Umbriel".
- **What the Umbriel key translation imports**: `install/modules/hypr_keys.py` (its
  `niri_binds`/`command_of` parse the key map), `install/modules/merge_keys.py` (lazily imported
  by `umbriel_conf.py`), and `config/niri/config/keybinds.kdl` (the key map is the single source
  of Monolith's keybinds; Umbriel's are derived from it). The rest of `config/niri/` goes.
  These keep their names for now; they are a *key-map format* dependency, not a niri one.
- **The Debian install path**: `install.sh` and `install/install.sh` cut down to apt, the TUI
  (`tui.py`, `wizard.sh`, `ui.sh`, `preview.sh`) cut down to the pages that still exist, the
  installer language files and `i18n/check.py`, and the modules the Debian path calls:
  `pm.sh` + `pm/apt.sh` + `pm/apt-map.txt`, `deps.sh`, `deploy.sh`, `edit.sh`, `keepsafe.sh`,
  `native.sh`, `service.sh` (systemd only), `pam.sh`, `sddm.sh`, `apps.sh`, `strings.sh`,
  `umbriel.sh`, `umbriel_keys.py`, `hypr_keys.py`, `merge_keys.py`, `login-theme.sh`,
  `uninstall.sh`.
- **Shell runtime data**: `monolith/shell/*` (themes, i18n, sounds, fonts, core, assets, and the
  helper scripts the shell spawns), `monolith/fonts`, `monolith/tools` (sound and emoji
  generators), `monolith/dev/TRANSLATING.md`, `settings-inventory.md`, `dev/sounds`.
- **i18n tooling**: `install/i18n/check.py`, `monolith/tools/i18n_check.py` (its Strata mode is
  removed with Strata), `cargo test i18n`. Baseline before changes: installer catalogues 264/264
  in all 16 languages; shell catalogues 94.2 % with 0-2 "problems" per language.
- **Licence files**: `LICENSE` (AGPL-3.0), `monolith/LICENSE` (GPL-3.0), `config/icons/YAMIS/*`,
  font OFL texts. Plus a new `NOTICE`.
- `sddm/themes/monolith` (renamed), `config/monolith/settings.json` (renamed),
  `config/foot`, `config/kitty` (terminal configs the installer deploys).

### Delete

| Path | Why |
|---|---|
| `monolith/native/bedrock` | Another compositor. Parallax is Umbriel only. |
| `monolith/native/freebsd`, `openbsd`, `install/modules/pm/{apk,dnf,fbsd,pacman,pkg,portage,xbps,zypper}.sh` and their `*-map.txt` | BSD and non-Debian package managers. |
| `monolith/patches/`, `install/modules/{niripatches,hdmi}.sh`, `install/modules/patches/` | Patch and rebuild niri / aquamarine / DriftWM. |
| `install/modules/{bedrock,drift,hyprland,mango,niri,sway}.sh`, `{bedrock,drift,mango,sway}_keys.py`, `sway_conf.py`, `niri_fit.py` | Setup and key translation for the other compositors. (`hypr_keys.py` stays: see above.) |
| `install/modules/wmsrc.sh` | Builds Umbriel (and DriftWM, niri) from source. Umbriel is no longer built by the installer; the updater (design in `docs/UMBRIEL_UPDATER.md`) installs prebuilt tarballs. |
| `install/new-wm.sh` | "Monolith on my other desktops". Only one desktop now. |
| `install/modules/{migrate,replace}.sh`, `monolith/shell/scripts/other_shells.py` | Removing or coexisting with Waybar, Noctalia, Serpantinum. A custom distro ships no other shell. |
| `install/modules/wallpapers.sh` | Downloads wallpapers from upstream's GitHub repo. The distro ships its own; the shell still reads `~/Pictures/Wallpapers`. |
| `install/modules/files.sh`, `install/modules/vessel.sh`, `monolith/native/{strata,vessel}` | See section 3. |
| `install/get.sh` | One-command curl-pipe installer that clones upstream from GitHub. |
| `config/niri/` (all but `keybinds.kdl`), `bin/` | niri config; niri-only window helper scripts. |
| `nix/`, `flake.nix`, `.github/` | NixOS packaging; upstream's release CI. |
| `monolith/dev/nested.sh`, `monolith/SPEC.md` | Nested niri runner (starts a compositor); SPEC is the pre-Rust design history, with stale references (kept in git history, summarised here). |
| `docs/media/*.jpg` | Upstream screenshots of Monolith. |
| Command verbs in `monolith/bin/monolith`: `strata`, `vessel`, `new wm`, `niri-config`, `migrate`, `hyprland`, `sway`, `driftwm`, `mango`; `session` reduced to Umbriel (`pokes` stays) | Same reasons as above. |
| Shell settings page **Extras** (Strata, Vessel, "Monolith on the other desktops"), its `monolith strata/vessel/new-wm` buttons and the `strata`/`vessel` logos | Targets are deleted. Small, self-contained edit in `pages.rs`, `prefs.rs`, `prefs_order.rs`, `main.rs`. |
| Upstream network endpoints that identify upstream, not Parallax: the theme gallery site and the GitHub update check | Pointing a Parallax install at upstream's server or repository is wrong (an update would replace Parallax with Monolith). They are switched off by default and left as a documented open question; see section 5. |

### Not deleted in phase 1: the other compositors' backends inside the shell

`niri.rs`, `hypr*.rs`, `mango*.rs`, `drift.rs`, `sway.rs`, `bsdsys.rs`, `niriconf.rs`,
`hyprdesk.rs`, `hyprmouse.rs`, `mangoout.rs` and the `crate::umbriel::bedrock()` branches
(Bedrock answers Umbriel's protocol, so the Umbriel backend has Bedrock special cases) are
interleaved with the Umbriel path: several hundred call sites over 42 of the shell's source files, `niri` is
the fallback when no compositor is detected, and the settings pages (`prefs.rs`, `winlook.rs`,
`wsfx.rs`, `still.rs`, `carry.rs`) branch per compositor. Removing them is a refactor of a
118k-line program, not a deletion, and cannot be done safely without running the shell on each
compositor. They are dead code on Umbriel (the detection never selects them). Because
`shell/scripts/{hypr_*,mango_conf,drift_conf,niri_*,hyprbars*,desk-windows.lua,underscan,
workspaces}` are what those backends spawn, those scripts stay too, so no remaining file
points at a deleted one.

**Proposed phase 2**: make `umbriel` the only backend (`enum Compositor` collapse), delete the
backends and their scripts, drop the `hyprland-*` protocol XML and the `wayland-protocols-wlr`
output-power use if Umbriel does not need it, and drop the niri-format key map in favour of an
Umbriel-native one.

### Step 2 addendum: what was cut beyond the table, and what was found

- `monolith/bin/monolith` (the command): the verbs `strata`, `vessel`, `new wm`, `niri-config`,
  `migrate`, `hyprland`, `mango`, `driftwm`, `sway` are gone, with their helpers and the
  NixOS-only first-login machinery (`packaged`, `niri_first`, `system_settings`,
  `seed_wallpapers`, `first_login`, `login_once`, `login_wait`), the "stop other shells" loop
  (`other_shells.py`) and the Bedrock key step. `session` starts Umbriel only. `native on` no
  longer downloads from GitHub. New: `umbriel_exe` helper, and `umbriel check|update|rollback|status`
  as stubs that say they are not written (design: `docs/UMBRIEL_UPDATER.md`).
- `shell/scripts/updates.sh`: the GitHub update source is gone (an install has no source; a git
  checkout still follows its upstream branch if it has one). `pages.rs` no longer fetches
  upstream's changelog from GitHub.
- The Settings **Extras** category (Strata, Vessel, other desktops) is removed from the shell
  (`prefs_data.rs`, `prefs_order.rs`, `prefs.rs`, `pages.rs`, `main.rs`), with the two logos.
  The `onefont.rs` test that compared the file with Bedrock's copy is removed.
- `tools/i18n_check.py` lost its Strata mode; the installer lost 90 unused i18n keys.
- Kept on purpose, dead on Umbriel, for the phase 2 backend removal: `carry.rs` and the
  `new wm` settings hand-over in `main.rs` (it stays harmless: nothing triggers a save any
  more), `keys.py`'s mango/DriftWM key writers (they `isfile`-guard the deleted modules),
  `profiles.rs::bedrock_rekey` (Bedrock only), `underscan.py` and its niri/aquamarine patch
  comments.
- **Left alone, flagged**: the shell's community **theme gallery** talks to upstream's website
  (`monolith-shell.apollonkapa.workers.dev`: browse, open a theme link, publish). It only runs
  when the user clicks. It is not switched off in phase 1 (it needs the gallery's profile
  format, `{"monolith": "profile"}`, left unrenamed on purpose) but Parallax should not publish
  users' themes to somebody else's server: open question, phase 2.

## 3. Strata and Vessel: read, decided

- **Strata** (`native/strata`, ~41k lines, GPL-3.0-or-later): a stand-alone egui/eframe file
  manager with a converter, trash, MTP, archive browsing, and a copy of the shell's style
  painters (`src/skin`) so it can wear the shell's theme. The shell does **not** depend on it:
  the only coupling is an Extras settings page (install/open/remove buttons that run
  `monolith strata ...`), the installer's "File manager" choice, and a `strata.desktop`
  default-app tweak. Mod+E runs `monolith files`, which opens whatever the default file
  manager is. It brings its own dependency tree (eframe, wgpu in tests, zbus, wayland) and its
  own release pipeline. **Decision: delete.** The distro picks its file manager.
- **Vessel** (`native/vessel`, ~18k lines, MIT): a Proton/Wine game launcher. Entirely
  unrelated to the shell; the shell only has the same Extras buttons and a logo. **Decision:
  delete.** (MIT text is not carried over because no Vessel code remains.)

Nothing the shell needs on Umbriel lives in either. If the distro wants a file manager that wears
the shell's theme, it can be revived from git history as a separate package.

## 4. Order of work

1. This plan. Commit.
2. Deletions above; prune installer, command and Extras page; reference check (every `source`,
   path, script name, include and `Cargo` path that remains resolves; `bash -n`/`py_compile`).
3. Rebrand user-facing names to Parallax (`RENAMES.md` lists every rename and what was left
   alone); `NOTICE`; new README. i18n catalogues renamed together with the English keys so
   both i18n tools still pass.
4. Build the shell (`CARGO_TARGET_DIR=~/.cache/parallax_target`, `nice -n 19 cargo build -j2`),
   fix, test.
5. Write `docs/UMBRIEL_UPDATER.md`. Not implemented.

## 5. Licence handling

- `LICENSE` (AGPL-3.0, whole repo apart from the shell) and `monolith/LICENSE` (GPL-3.0, the
  shell) stay unchanged. Note the user-stated "Monolith is AGPL-3.0" is only partly right: the
  README says the shell (`monolith/`) is GPL-3.0 and the installer/rest AGPL-3.0, and the shell
  crate has no per-file headers. NOTICE records both. Monolith's earlier versions came from
  Serpantinum (ilyamiro, AGPL-3.0); that credit is kept as well.
- `NOTICE` credits apolloKapa/monolith, Serpantinum, YAMIS, Qylock, gemoji, PP-OCR, the fonts,
  and states that this is a modified version (prominent notice, with date and base commit).
- Upstream copyright lines are not removed; the README's licence section is kept with a
  Parallax preface.
- New Parallax files: the shell directory's are GPL-3.0-only (as the directory), others
  AGPL-3.0. Open question for the owner.

## 6. Risks and things phase 1 cannot verify

- The installer cannot be run here (rules), so pruning it is checked statically (`bash -n`,
  undefined function and missing file scans) and by the installer's own demo mode
  (`install/preview.sh`, which changes nothing) if it still works.
- The shell cannot be run against Umbriel here (no compositor on the host session).
  Compile and unit tests only.
- Debian-derivative detection: upstream refuses derivatives of Debian. Parallax's distro is
  one, so the detection is relaxed to `ID` or `ID_LIKE` containing `debian`.
