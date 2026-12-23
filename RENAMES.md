# What was renamed (Monolith to Parallax)

Done mechanically (a case-preserving replace of `Monolith` / `monolith` / `MONOLITH`, with the
exceptions below), in one commit, so every producer and consumer of a name changed together. The
two names have the same length, so nothing in the interface changed size. Source comments were
renamed with the code: a comment that tells Monolith's version history now says Parallax. The
real history is in `parallax/native/bar/CHANGELOG.md` (entries from 8.1.0 down are Monolith's,
unchanged) and in git.

## User-facing names

| Was | Is |
|---|---|
| the command `monolith` (`monolith/bin/monolith`) | `parallax` (`parallax/bin/parallax`) |
| the program `monolith-bar` (crate, binary, `~/.local/bin/monolith-bar`, `pgrep -x`) | `parallax-bar` |
| `~/.config/monolith` (settings `next.json`, `app-picks`, profiles, `native` flag) | `~/.config/parallax` |
| `~/.local/share/monolith` (shell scripts, data, `install/`), `~/.local/share/monolith-gnubin` | `~/.local/share/parallax`, `...parallax-gnubin` |
| `~/.local/state/monolith` (`shell.log`, `version`, `session`, `desktop`), `~/.cache/monolith` | `~/.local/state/parallax`, `~/.cache/parallax` |
| Umbriel's per-tool folder `~/.config/umbriel/monolith/` (`my-config.toml`, `keys`), backup `~/.config/umbriel.before-monolith` | `~/.config/umbriel/parallax/`, `~/.config/umbriel.before-parallax` |
| the keys modes `monolith` / `own` (`umbriel keys monolith\|own`, the `keys` file) | `parallax` / `own` |
| config-file markers `# Made by Monolith...` | `# Made by Parallax...` |
| PAM service `/etc/pam.d/monolith` (lock screen) | `/etc/pam.d/parallax` |
| login screen theme `sddm/themes/monolith`, `/usr/share/sddm/themes/monolith`, `/var/lib/monolith/login`, SDDM drop-in `10-monolith.conf` | `.../parallax` |
| fastfetch preset `Monolith.jsonc`, `fastfetch/config.jsonc.pre-monolith` | `Parallax.jsonc`, `...pre-parallax` |
| default settings `config/monolith/settings.json` | `config/parallax/settings.json` |
| repository folder `monolith/` (shell: `native/bar`, `shell`, `bin`, `fonts`, `tools`, `dev`, `version.txt`, `LICENSE`) | `parallax/` |
| logo `native/bar/logos/monolith.svg` (the picture is still Monolith's mark: a placeholder) | `parallax.svg` |
| environment variables `MONOLITH_*` (`MONOLITH_NATIVE_BIN`, `MONOLITH_NO_ANIM`, `MONOLITH_BAR_DEBUG`, `MONOLITH_TUI_DEMO`, ...) | `PARALLAX_*` |
| desktop-entry keys `X-Monolith-AppImage`, `X-Monolith-Next`; board MIME `application/x-monolith-board` | `X-Parallax-...`, `application/x-parallax-board` |
| every visible text: window titles, Settings, menus, notifications, the installer's pages, `--help` texts | "Parallax" |
| i18n: the English text is the key, so every catalogue key and value was renamed with the code (`parallax/shell/i18n/*.json`, `install/i18n/*.json`, `install/strings.json`) | same files; both checkers still pass |
| Settings → About card text | "A desktop shell for the Umbriel compositor, based on Monolith by apolloKapa. GPL-3.0. ..." (rewritten; the 16 translations of that one line were cleared) |
| version | `0.1.0` (`parallax/version.txt`), Monolith was 8.1.0 |

## Renamed later (0.1.2)

| Was | Is |
|---|---|
| setting `apps.kitty` (Settings → Appearance → Other apps' colours → "Terminal", on by default; it coloured foot and, where installed, kitty) | `apps.foot` (row "foot", on by default). The old key is moved to the new one when the shell starts (`settings::migrate_keys`), the choice carried over. kitty's colours are now `apps.kittyColours` (row "kitty", off by default, shown where kitty is). `app_colours.py`'s targets are `foot`, `kittyColours`, `gtk`, `qt`, `shelltint` (the target `kitty` is gone) |

## Added with the rename

- `config/session/parallax.desktop`: the login screen's Wayland session entry (name Parallax,
  `DesktopNames=Umbriel`, `Exec=<home>/.local/bin/parallax session`). Installed to
  `/usr/share/wayland-sessions/parallax.desktop` by `install/modules/umbriel.sh`
  (`umb_session_install`) when Umbriel is present; removed by `parallax remove`.
- `NOTICE`, this file, `README.md` (new), `PARALLAX_PLAN.md`, `docs/UMBRIEL_UPDATER.md`.

## Left as Monolith on purpose

| What | Why |
|---|---|
| `LICENSE`, `parallax/LICENSE`, `config/icons/YAMIS/*`, font licence texts | licence texts are not edited |
| `NOTICE`, `README.md` credit and licence lines; the "based on Monolith by apolloKapa" About text; `apolloKapa/monolith` links | attribution |
| `parallax/native/bar/CHANGELOG.md` entries 8.1.0 and below | upstream's history |
| `MonolithSymbols-*.ttf` (the icon fonts and every reference to those file names) | font files are binary; their internal family names say Monolith |
| `.monolith-theme`, `.monolith-share`, `.monolith.json`, `monolith-theme-v1`, `monolith-share-v2`, and the JSON marker key `"monolith": "profile"\|"backup"` (`community.rs`, `community_share.rs`, `community_rules.rs`, `profiles.rs`) | the theme and profile file formats are shared with Monolith's theme gallery, which Parallax still talks to; renaming them would make files from the gallery unreadable |
| `monolith-shell.apollonkapa.workers.dev` and the `X-Monolith: gallery` header | that site belongs to upstream. It is reached only when you click Browse or Publish in Settings. Parallax should have its own or none: open question |
| the old paths and names inside `PARALLAX_PLAN.md` (`monolith/...`, `monolith-bar`) | the plan was written before the rename and says so at the top |
| the compositor backends' names inside the shell (`niri`, `hypr`, `bedrock`, ...) | not renamed because not removed yet (phase 2) |

## Things this rename did NOT do

- No migration of an existing Monolith install: Parallax uses its own folders and does not read
  `~/.config/monolith`. Copy settings over by hand if you want them. Do not run both shells at
  once.
- The Rust identifiers, module names and tests that contained the word were renamed with the
  rest, e.g. `monolith_cmd` became `parallax_cmd`.
