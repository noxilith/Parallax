# Umbriel updater: design

Status: **implemented** (phase 2B). `parallax umbriel check|update|rollback|status` run
`parallax/shell/scripts/umbriel_update.py`; the shell side is `native/bar/src/umbriel_update.rs`; the
release side is `scripts/make-umbriel-release.sh`, `scripts/make-umbriel-manifest.sh` and
`.github/workflows/umbriel-release.yml` (how to run it: `docs/UMBRIEL_RELEASES.md`). Tests:
`python3 parallax/tools/test_umbriel_update.py` (41, temp folders and a fake release site, no network)
and `cargo test umbriel_update`. What differs from the design below is in "As built" at the end.

Parallax installs, checks, updates and rolls back the Umbriel compositor itself. Umbriel is not an
apt package and is not built by the installer. Updates are prebuilt tarballs from the distro owner's
own release URL: download, verify, install into a versioned directory, switch a `current` symlink,
keep the previous version for rollback. No step of an update needs root.

## 1. Pieces that already exist and are reused

| Piece | Where | Use |
|---|---|---|
| `PARALLAX_UMBRIEL_HOME` (default `~/.local/share/parallax/umbriel`), `current/bin/umbriel` lookup | `install/modules/umbriel.sh` (`umb_bin`, `umb_present`), `install/modules/deps.sh` (`compositor_present`, `umbriel_bin`), `umbriel_exe` in the command | the layout below is what these already look for |
| `parallax umbriel on\|off\|keys` | `install/modules/umbriel.sh`, `shell/scripts/umbriel_conf.py` | Umbriel's **config** (backed up, merged, validated). Untouched; the updater manages the **program** |
| `parallax session` | `parallax/bin/parallax` | starts Umbriel from a console (`start-umbriel` next to the binary, else `dbus-run-session -- umbriel`) |
| `umb_session_install` / `umb_session_remove` | `install/modules/umbriel.sh` | the login screen entry; the updater calls it after the first install |
| `umb_portals` | `install/modules/umbriel.sh` | screen-sharing portal config; re-run after an update |
| `ks_*` (safe copy, compare, undo) | `install/modules/keepsafe.sh` | for any config the updater must rewrite |
| the shell's update notice (island text, bar icon, About card, "said once") | `parallax/native/bar/src/updates.rs`, `pages.rs` | section 7 |
| the master switch "no internet lookups" | `crate::net::off()` | the background check honours it |
| PATH lookups of `umbriel` | `shutil.which("umbriel")` in `umbriel_conf.py` (twice), `Command::new("umbriel")` in the shell (twice), `umbriel workspaces`/`outputs` in the command | solved by the shims in 2.2 instead of editing each caller |

## 2. Version layout

### 2.1 Directories

```
~/.local/share/parallax/umbriel/          = $PARALLAX_UMBRIEL_HOME (per user; the updater writes only here)
  versions/
    1.4.2/                                  one directory per installed version, never modified after install
      bin/umbriel
      bin/start-umbriel                     launcher (resolves paths relative to itself)
      lib/                                  libraries Umbriel needs that Debian does not give (rpath $ORIGIN/../lib)
      share/                                 umbriel's data, example config, xdg-desktop-portal file
      RELEASE.json                           copy of this release's manifest entry (what was verified)
      FILES.sha256                           every file's hash, written at install, used by `status --verify`
    1.5.0/
  current  -> versions/1.5.0                 relative symlink: what a new session runs
  previous -> versions/1.4.2                 relative symlink: the rollback target
  state.json                                 updater state (2.3)
  lock                                       flock(2) file: one updater at a time
  staging/                                   downloads and extraction; emptied at the start of every run
~/.local/bin/umbriel        -> ../share/parallax/umbriel/current/bin/umbriel         (shim)
~/.local/bin/start-umbriel  -> ../share/parallax/umbriel/current/bin/start-umbriel   (shim)
~/.local/state/parallax/umbriel/status.json   written for the shell (section 7)

/opt/parallax/umbriel/                        OPTIONAL baseline, same layout, root-owned, shipped by the distro image
```

- **Lookup order** (the command's `umbriel_exe`, `umb_bin`): user `current`, then
  `/opt/parallax/umbriel/current`, then whatever `umbriel` is on `PATH`. The baseline lets a fresh
  system start Umbriel offline; the first `update` puts a newer version in the user root, which then
  wins. The updater never writes under `/opt` (it needs root and is the image's business).
- The two shims keep every existing caller working unchanged. They are created by the installer
  and `update` (a shim that already exists and is not a symlink into this tree is left alone and
  reported). They are symlinks to `current`, so a switch moves them too.
- A version directory is complete or absent: it is built in `staging/` and moved into `versions/`
  with `rename(2)` (same filesystem), only after verification.
- Disk budget: `current` + `previous` + the one being installed. Older ones are pruned after a
  successful switch; a version listed in `state.json` as `pinned` is kept.

### 2.2 The switch

1. Create `current.new` pointing at `versions/<new>`; then `rename("current.new", "current")` (atomic;
   a reader sees the old or the new target, never none).
2. `previous.new` -> the old target; rename over `previous`. (Rolling back swaps the two, so a
   second `rollback` undoes the first.)
3. Update `state.json`, `status.json`.
4. A running compositor keeps running the old, still-present version (its files are not removed:
   pruning skips the version in `status.running`). **The new version starts at the next login.** The
   shell says "restart your session to use 1.5.0" (section 7). Parallax never restarts the
   compositor itself: that closes every window.

### 2.3 `state.json` (owned by the updater, user-writable, not a trust boundary)

```json
{ "schema": 1, "installed": "1.5.0", "previous": "1.4.2", "channel": "stable",
  "last_serial": 41, "last_check": "2026-12-22T12:00:00Z", "last_result": "update-available",
  "available": "1.5.1", "pinned": [], "failed": ["1.5.0"],
  "probation": { "version": "1.5.0", "since": "2026-12-22T12:05:00Z", "bad_starts": 0 } }
```

## 3. Release manifest and artifacts

Everything is under the release base URL (`release_url`, https only):

```
<release_url>/manifest.json           the signed index
<release_url>/manifest.json.sig       detached signature of manifest.json (gpgv, see 4)
<release_url>/<artifact url>          tarballs; the manifest gives each one's URL relative to the base
```

### 3.1 `manifest.json`

```json
{
  "schema": 1,
  "product": "umbriel",
  "serial": 41,
  "generated": "2026-12-22T11:58:00Z",
  "channels": { "stable": "1.5.1", "beta": "1.6.0-rc2" },
  "releases": [
    {
      "version": "1.5.1",
      "released": "2026-12-20T09:00:00Z",
      "channel": "stable",
      "requires_parallax": ">=0.1.0",
      "notes": "Fixes a crash with two outputs.",
      "notes_url": "https://example.invalid/umbriel/1.5.1",
      "revoked": false,
      "artifacts": [
        { "arch": "x86_64", "libc": "glibc", "libc_min": "2.41",
          "format": "tar.zst", "url": "umbriel-1.5.1-x86_64.tar.zst",
          "size": 18349201, "sha256": "<64 hex>" }
      ]
    }
  ]
}
```

Rules:

- `schema`: the updater refuses a higher one than it knows, with a message to update Parallax.
- `serial` only goes up. The updater stores the highest it has seen (`state.last_serial`) and rejects
  a validly signed manifest with a lower one (replay of an old, vulnerable index).
- `channels` maps a channel to its newest version; `releases` holds the last N (the updater needs
  the installed one's neighbours to explain a rollback). The default channel is `stable`.
- `requires_parallax`: a range over `parallax/version.txt`. A release the installed Parallax cannot
  drive is skipped, and `check` says "a newer Umbriel exists but needs Parallax >= X". Parallax
  also ships the reverse, `umbriel_compat` (a range such as `>=1.4,<2`) in its own data, because the
  shell's IPC code (`native/bar/src/umbriel.rs`) is written against Umbriel's protocol: a release
  outside it is offered only with `--force`.
- `revoked: true` on a version: `check` flags an installed revoked version as "update strongly
  advised", and `update`/`rollback --to` refuse to install it.
- `artifacts`: chosen by `uname -m` and the system's glibc (`ldd --version`) >= `libc_min`. None
  matches: `check` says so and exits 2 (not "up to date").
- `size` is a hard cap on the download and the unpacked size is capped at 8x.

### 3.2 The tarball

- Format: `tar.zst` (or `tar.xz`), one top directory named `umbriel-<version>/` containing exactly the
  tree in 2.1's version directory (`bin/ lib/ share/`) plus `FILES.sha256`.
- Relocatable: no absolute paths; `bin/umbriel` uses `RUNPATH=$ORIGIN/../lib`; `start-umbriel`
  and the portal file are rewritten at install only where they must name a path.
- No setuid/setgid bits, no device nodes, no hard links outside the tree, no absolute or `..` symlink
  targets. The extractor enforces this (4.3); the build is expected to produce it.
- The release scripts (`scripts/make-umbriel-release.sh`, `scripts/make-umbriel-manifest.sh`, driven by
  `.github/workflows/umbriel-release.yml`; see `UMBRIEL_RELEASES.md`) produce the tarballs, the manifest and
  the signature, and use the updater's own code to read what they wrote, so the owner's CI and the updater
  agree by construction. The packer refuses a tree whose libraries are not found through `$ORIGIN`-relative
  `RUNPATH` entries, and `parallax/tools/check_umbriel_tarball.py` unpacks, relocates and runs a tarball
  with the updater's own functions.

## 4. Verification

### 4.1 Trust root

A pinned public keyring shipped by the Parallax package: `/usr/share/parallax/keyrings/umbriel-release.gpg`
(not a file the updater downloads). The manifest is signed with the matching private key, offline.
Verification uses **`gpgv`** (it is a dependency of apt, so present on every Debian-based system, and
needs no network and no user keyring):

```
gpgv --keyring /usr/share/parallax/keyrings/umbriel-release.gpg manifest.json.sig manifest.json
```

Alternative if the owner prefers it: minisign (small, ed25519), one more apt package. The format and
the rest of the flow do not change; only this command does. Key rotation: the keyring may hold two
keys at once; a new Parallax package ships the new one before the old is retired. A manifest signed
by an unknown key is rejected, never "trusted on first use".

Artifacts are not signed one by one: the signed manifest carries each artifact's sha256 and size, so
one signature covers all.

### 4.2 `update` step by step

1. Take `lock`; empty `staging/`; check free space >= 3x the artifact size.
2. Download `manifest.json` and `.sig` with `curl --fail --proto =https --proto-redir =https
   --max-time 30 --max-filesize 1M` (the shell already requires curl). Verify the signature. Parse;
   check `schema`, `product`, `serial >= last_serial`.
3. Pick the release (newest on the channel allowed by `requires_parallax`/`umbriel_compat`, or
   `--version`). Equal to `current`: report "up to date", exit 0. Revoked: refuse.
4. Download the artifact to `staging/` (`--max-filesize` = manifest `size`). Compare `size` and
   `sha256`. Any mismatch: delete, exit 3, nothing else touched.
5. Extract (4.3) into `staging/umbriel-<version>/`; write `FILES.sha256` if absent.
6. Smoke tests, run with a sanitised environment (no `WAYLAND_DISPLAY`, no `UMBRIEL_SOCKET`),
   2 s timeout, stdout/stderr captured:
   - `bin/umbriel --version` prints the manifest's version;
   - no `not found` in `ldd bin/umbriel`: the missing libraries are listed with the apt package the
     installer's `apt-map.txt` knows for each (the user installs them; the updater never calls apt);
   - `bin/umbriel config validate` against the user's current `~/.config/umbriel/config.toml` (Umbriel
     has this command; `umbriel_conf.py` already uses it). A failure here means the new version rejects
     the user's config: the version is installed but not switched; the error is shown; `update
     --force` switches anyway.
7. Move the directory into `versions/` (`rename`), record `RELEASE.json`.
8. Switch (2.2). Refresh shims and the session entry (`umb_session_install`) and portal config
   (`umb_portals`). Prune. Write `state.json` and `status.json`. Release the lock.

Any failure before step 7 leaves the system exactly as it was; between 7 and 8 the new directory is
present but unused and is cleaned by the next run. The updater never edits files inside a version
directory after step 7.

### 4.3 Safe extraction

The tar is read with Python's `tarfile` (data filter semantics, written explicitly so it does not
depend on the Python version): reject absolute names, `..` components, names outside the top
directory, device/fifo members, setuid/setgid/sticky bits, symlinks or hard links whose target
leaves the tree, duplicate names, and more than N members or total size above the cap. Files are
created `0755` or `0644`.

### 4.4 `status --verify`

Re-hashes `current` against its `FILES.sha256`. Nothing in the normal flow trusts the disk after
install, so this is the answer to "did something modify my compositor" and the first step of a bug
report.

## 5. Rollback

- `parallax umbriel rollback` switches `current` to `previous` (2.2, swapped) and marks the version it
  left as `failed` (so a background check will not push it again until a newer one exists).
  `rollback --to <version>` picks any version still in `versions/`.
- **Probation, automatic**: after a switch, `state.probation` is set. `parallax session` (and the
  login entry, which runs it) records each Umbriel start; if the new version exits non-zero within
  20 s of starting twice in a row, the next `parallax session` runs `previous` instead, marks the new one
  `failed`, and leaves a note in the shell log and `status.json` (`last_result: "auto-rolled-back"`).
  A start that lives past 20 s clears probation. This is the only case where rollback happens
  without being asked, and it only changes which already-installed version starts.
- Rollback does not touch Umbriel's config. A config written for a newer Umbriel that an older one
  rejects is reported by the same `config validate` check as in 4.2 step 6.
- No `previous` (first install): `rollback` says so and exits 1.

## 6. CLI

All subcommands live under `parallax umbriel` next to the existing `on|off|keys`. They run as the user and
write only under `$PARALLAX_UMBRIEL_HOME`, `~/.local/state/parallax/umbriel` and the shims.

| Command | Does | Exit codes |
|---|---|---|
| `parallax umbriel check [--channel C] [--json] [--quiet]` | fetch and verify the manifest, compare with `current`, update `status.json`. No download of tarballs, nothing installed | 0 up to date; 10 update available; 2 could not check (offline, no matching artifact); 3 verification failed (signature, serial, schema) |
| `parallax umbriel update [--version V] [--channel C] [--force] [--no-switch] [--yes]` | check, then 4.2 steps 3-8. `--no-switch`: install but keep `current` (shows as "ready, not active"). Asks before switching unless `--yes` | 0 done or already current; 1 refused (revoked, config rejected without `--force`); 2 could not fetch; 3 verification failed; 4 smoke test failed |
| `parallax umbriel rollback [--to V]` | section 5 | 0 done; 1 nothing to roll back to |
| `parallax umbriel status [--json] [--verify]` | installed, previous, active root (user, `/opt`, or PATH), running version (the compositor's `/proc/<pid>/exe` when `UMBRIEL_SOCKET` is set), channel, last check and result, available, failed list, probation | 0 |
| `parallax umbriel on\|off\|keys ...` | existing: Umbriel's config, unchanged | as before |

`--json` output is the `status.json` object below, so the shell and scripts share one format.
Configuration, read in this order (later wins): `/etc/parallax/umbriel.conf` (distro defaults:
`release_url`, `channel`), `~/.config/parallax/umbriel.conf`, environment (`PARALLAX_UMBRIEL_RELEASE_URL`,
`PARALLAX_UMBRIEL_CHANNEL`, `PARALLAX_UMBRIEL_HOME`). `release_url` has **no built-in default**: with
none set, `check` and `update` say how to set it and exit 2 (no silent call to anybody's server).
Implementation: one Python 3 stdlib script, `parallax/shell/scripts/umbriel_update.py` (Python is already
a run-time dependency of the shell's helper scripts), called by the `umbriel)` arm of the command.

## 7. How the shell shows update status

The updater writes `~/.local/state/parallax/umbriel/status.json` after every check, update or rollback
(atomic rename, so the shell never reads a half file):

```json
{ "schema": 1, "checked": "2026-12-22T12:00:00Z", "channel": "stable",
  "installed": "1.5.0", "previous": "1.4.2", "running": "1.4.2",
  "available": "1.5.1", "needs_restart": true, "root": "user",
  "state": "update-available",
  "notes": "Fixes a crash with two outputs.",
  "problem": null }
```

`state` is one of `up-to-date`, `update-available`, `ready` (installed, not active), `restart-needed`
(`running != installed`), `checking`, `offline`, `verify-failed`, `auto-rolled-back`, `no-release-url`,
`not-installed`.

Shell side (Rust, new `native/bar/src/umbriel_update.rs`, small, modelled on `updates.rs`):

- **Reading**: a file stat each minute (mtime), parse on change. No network in the shell itself.
- **Background check**: once after start and then every `umbriel.update.interval` hours (default 24,
  jittered), the shell runs `parallax umbriel check --quiet` as a child, only when
  `umbriel.update.check` is on (default on) **and `crate::net::off()` is false** (the existing master
  switch for every lookup on the internet).
- **Bar/island**: the existing update icon and island line get a second source: `update-available`
  shows "Umbriel 1.5.1" (distinct text from the shell's own update), `restart-needed` shows "Restart
  to use Umbriel 1.5.1", `auto-rolled-back` and `verify-failed` show once as a notification with the
  reason. Each version is announced once (`umbriel.update.announced`, as `updates.announced`).
- **Settings → General → Updates & about**: a new card "Umbriel" with installed / running / available
  versions, channel, last check, the notes, and buttons **Check**, **Update**, **Roll back**,
  each run in the user's terminal (the pattern the removed Extras page used:
  `launcher::terminal_argv()` + `parallax umbriel ...`) so progress, the switch prompt and errors are
  visible. A "restart your session" line, never an automatic restart.
- **New settings** (`prefs_data.rs` rows): `umbriel.update.check` (toggle), `umbriel.update.interval`
  (hours), `umbriel.update.channel` (stable/beta). `umbriel.update.auto` (download and install without
  asking, switch at next login) is left out of phase 1: switching a compositor unattended is a
  decision for the distro owner.
- Every string goes through `i18n::tr` and the catalogues (`parallax/tools/i18n_check.py --extract`).

## 8. Installer and distro integration

- The installer's Umbriel step (today a note when Umbriel is missing) becomes: if no `current` and no
  `/opt` baseline, run `parallax umbriel update --yes` (it needs `release_url`, from
  `/etc/parallax/umbriel.conf`); then `umb_switch` and `umb_session_install` as now.
- The Parallax package (the distro's) ships: `/etc/parallax/umbriel.conf`, the keyring in 4.1, the
  login entry, and optionally the `/opt/parallax/umbriel` baseline. It does not ship Umbriel's
  libraries (apt does); what the tarball needs from apt is the distro's dependency list. Phase 1
  only holds a placeholder list in `install/modules/deps.sh` (`compositor_packages`, inherited from
  the old Bedrock library list): it has to be checked against the real Umbriel binary with `ldd`.
- Uninstall (`parallax remove`) removes the shims and the session entry and leaves
  `~/.local/share/parallax/umbriel/` (it is big and the user's), saying so; today's behaviour is "Umbriel
  itself is kept".
- Screen sharing: Umbriel's own `umbriel.portal` normally lives in `/usr/share/xdg-desktop-portal/portals/`
  (root). The tarball may carry it under `share/`; making xdg-desktop-portal see it without root
  needs a user-level portals directory (supported by recent xdg-desktop-portal through
  `XDG_DATA_DIRS`) or the distro package installing it. Open question (section 9).

## 9. Failure behaviour

| Situation | Result |
|---|---|
| offline, DNS or TLS failure | `check`: exit 2, `state: offline`, last known `available` kept; no notification spam (announced once) |
| signature invalid, key unknown, manifest from a lower `serial` | exit 3, nothing downloaded or written, `verify-failed` shown once; the old install is untouched |
| sha256 or size mismatch | download deleted, exit 3 |
| extraction rejects a member | staging deleted, exit 3 |
| smoke test fails | version not installed (deleted), exit 4 |
| `config validate` fails | installed, not switched (`ready`), exit 1; `--force` switches |
| disk full | before downloading (space check) or at extraction; staging deleted, exit 2 |
| two updaters at once | the second waits 30 s for `lock`, then exits 1 "another update is running" |
| power loss mid-update | `current` is either the old or the new target (atomic rename); `staging/` is wiped next run |
| user deletes `current` | `status` says `not-installed`; `umbriel_exe` falls back to `/opt` then PATH |

## 10. Open questions for the owner

1. The release base URL, the channel names, and whether `beta` exists.
2. Signing: `gpgv` keyring (as designed) or minisign; who holds the private key; rotation policy.
3. Architectures to build (x86_64 only?) and the oldest glibc to support (`libc_min`).
4. Does the distro image ship a `/opt/parallax/umbriel` baseline, or is the first boot online?
5. Should the tarball carry Umbriel's screen-sharing portal, and how does it reach xdg-desktop-portal
   without root (section 8)?
6. Auto-update policy: always ask (as designed), or "install in background, switch at next login".
7. The list of apt packages the Umbriel build needs at run time (`ldd`), for the installer and the
   package's dependencies.
8. Whether `requires_parallax` / `umbriel_compat` ranges are enough, or Umbriel's IPC needs an explicit
   protocol number in `umbriel --version --json`.

## 11. As built (differences from the design above)

- **Where the release site is.** `DEFAULT_RELEASE_URL` at the top of `umbriel_update.py` is a constant,
  empty until the owner sets it (the owner's GitHub name wasn't known); `release_url` in
  `/etc/parallax/umbriel.conf`, `~/.config/parallax/umbriel.conf` or `PARALLAX_UMBRIEL_RELEASE_URL`
  overrides it. Empty: `check`/`update` say so and exit 2 (state `no-release-url`). With GitHub
  releases it is `https://github.com/noxilith/Parallax/releases/download/umbriel-releases`: the workflow
  keeps every Umbriel build and the manifest as assets of that one release.
- **Archive format.** `tar.xz` by default (Python reads it with no helper); `tar.zst` is read too
  (through `zstd -dc`). `make-umbriel-release.sh --format zst` makes one.
- **Relocation.** Umbriel compiles its data directory (`<prefix>/share`) into the binary and
  `start-umbriel` names the program by absolute path (its PACKAGING.md: "do not relocate"). The release
  is built with the fixed 240-character placeholder prefix `PLACEHOLDER`; at install the updater
  replaces it by the version's real folder (text files: a replace; programs: the NUL-padded C string is
  rewritten in place, so the real path must be shorter than 240 characters). The binary patch is
  covered by tests with a fake program; it has **not** been tried on a real Umbriel build (open
  question 11 below).
- **Smoke tests** run the program at its final place (it is moved into `versions/` first, and removed
  again if a test fails). `umbriel config validate -c ~/.config/umbriel/config.toml --json` is the
  config check (what `umbriel_conf.py` uses).
- **Signature.** `gpgv --keyring /usr/share/parallax/keyrings/umbriel-release.gpg` (`PARALLAX_UMBRIEL_KEYRING`
  overrides it); where gpgv is missing, `gpg` with a private empty home and the same keyring does the
  same check. A key not in the keyring is never trusted.
- **Probation** is `session-pick` / `session-record` of the same script, called by `parallax session`
  (it runs `current/bin/start-umbriel` as a child instead of `exec`, and records its exit code and
  lifetime): two non-zero exits within 20 s in a row make the next start use `previous`.
- **Shell.** Settings -> General -> Updates & about has the Umbriel card and three rows
  (`umbriel.update.check`, `.interval` in hours, `.channel`); the bar's update icon lights for
  `update-available`, `restart-needed`, `ready`. The card's Check and Update are not offered while
  Internet lookups are off (`net::off()`), and the background check does not run then. New strings
  are not in the translation catalogues yet (they fall back to English).
- `umbriel_compat` is the constant `UMBRIEL_COMPAT` (`>=1.1,<2`) in the script.
- `status --verify` re-hashes `current` against `FILES.sha256`; `rollback` marks the version it left as
  failed; pruning keeps current, previous, pinned and the running one.

### Open questions that are still open

1. The release site address, the channel names (`stable`, `beta`) and who holds the signing key
   (`docs/UMBRIEL_RELEASES.md` says how to make it and where its public half goes).
2. Whether Umbriel's compiled-in data directory can really be rewritten after the build (item
   above); the alternative is to ask upstream for a runtime override.
3. Debian trixie's libraries are older than Umbriel 1.1 asks for. Answered: the workflow builds seven of
   them (wayland, wayland-protocols, libdrm, libxkbcommon, libinput, libdisplay-info, wlroots 0.20.1) from
   pinned archives and bundles the ones Umbriel needs (`UMBRIEL_RELEASES.md` section 2). Still open: the
   workflow has not run, and the tarball has not been seen on a real machine.
4. The old questions 3 to 8 of section 10 are unchanged.
