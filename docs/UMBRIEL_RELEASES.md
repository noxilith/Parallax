# Making Umbriel releases for Parallax

What the owner of the distro does so `parallax umbriel update` has something to install. The updater
is described in `UMBRIEL_UPDATER.md`; this is the producing side. The release workflow is
`.github/workflows/umbriel-release.yml`; **it has not been run** (nothing in this repository may contact
GitHub, and the machine it was written on has no container runtime): section 7 says what was checked and
what the first run has to prove.

## 1. What is published

One GitHub release of this repository, tagged `umbriel-releases`, holds every file the updater reads:

    manifest.json                  the list of releases: versions, channels, each tarball's sha256 and size
    manifest.json.sig              its detached gpg signature
    umbriel-1.1.0-x86_64.tar.xz    one tarball per version and CPU
    umbriel-1.1.0-x86_64.json      (the packer's note on it; the manifest has the same facts)

The updater's `release_url` is `https://github.com/noxilith/Parallax/releases/download/umbriel-releases`
(`DEFAULT_RELEASE_URL` in `parallax/shell/scripts/umbriel_update.py`, or `release_url` in the package's
`/etc/parallax/umbriel.conf`).

## 2. The tarball

`umbriel-<version>/` with `bin/umbriel`, `bin/start-umbriel`, `share/`, `lib/` (the libraries Debian 13
has too old, below), `share/libinput/` (libinput's quirks files), `LICENSE` (Umbriel's: MIT, "Copyright (c)
2026 Umbriel Authors", copied from the tag), `SOURCE` (the project's address, the tag, the commit, and the
glibc and libstdc++ versions the files ask for), `licenses/` (the bundled libraries' own, and
`DEPENDENCIES.txt`: each library's version, source address and sha256). Umbriel is MIT licensed
(<https://github.com/noctalia-dev/umbriel/blob/main/LICENSE>); the bundled libraries are MIT too
(wayland, wayland-protocols, libdrm, libxkbcommon, libinput, libdisplay-info, wlroots), and their notices
travel with the copies.

### Why libraries are bundled, and which

Umbriel 1.1.0's `meson.build` asks for newer versions than Debian 13 (trixie) has:

| Library | Umbriel asks | trixie has | In the tarball |
|---|---|---|---|
| wayland (server, client) | >= 1.24 | 1.23.1 | built, 1.24.0 |
| wayland-protocols | >= 1.47 | 1.44 | built (headers and `wayland-scanner` input only, no `.so`) |
| wlroots | >= 0.20.1, < 0.21 | 0.18.2 | built, 0.20.1 |
| libxkbcommon | >= 1.10.0 | 1.7.0 | built, 1.10.0 |
| libinput | >= 1.29 | 1.28.1 | built, 1.29.2 |
| libdrm | >= 2.4.129 | 2.4.124 | built, 2.4.129 |
| libdisplay-info | >= 0.3.0 | 0.2.0 | built, 0.3.0 |
| pixman | >= 0.43 (Umbriel), **>= 0.46** (wlroots' own `render/pixman`) | 0.44.0 | built, 0.46.4 |
| libeis >= 1.3, libseat >= 0.2, libliftoff >= 0.4, libevdev >= 1.10, libwacom >= 0.27, mtdev >= 1.1, xcb-xfixes >= 1.15, gbm >= 21.1, cairo, pango, tomlplusplus, nlohmann_json, lcms2, jemalloc, xcb-* | | new enough (libei 1.3.901, seatd 0.9.1, libliftoff 0.5.0, ...) | no: the system's |

The floors in this table are those of Umbriel's `meson.build` **and of every library built here**, read from each one's own `meson.build` at its pinned tag (the first workflow run stopped on pixman, which only wlroots' pixman renderer wants at 0.46). `parallax/tools/test_umbriel_pack.py` holds the complete list, including the ones trixie meets. `packaging/umbriel-deps.lock` lists the eight with the exact source archive and its sha256;
`scripts/build-umbriel-deps.sh` builds them, in that order, into one prefix, `/opt/umbriel-deps`.
`parallax/tools/test_umbriel_pack.py` checks the lock against these floors, so a new Umbriel that raises
one is not packed by accident (the workflow also reads the floors from the tag's own `meson.build`:
`scripts/check-umbriel-libs.py`). Only the `.so` files Umbriel needs, directly or through each other
(read from the files' own `NEEDED` entries), go into `lib/`: `libwayland-server`, `libwayland-client`,
`libwlroots-0.20`, `libxkbcommon`, `libinput`, `libdrm`, `libdisplay-info`, `libpixman-1`.

glibc, libstdc++ and every other library are **the system's**: the build is on Debian 13, so the
tarball needs a glibc and a libstdc++ at least as new as Debian 13's. `libc_min` in the manifest is the
newest `GLIBC_x.y` any file asks for (the updater compares it with the system's), and `SOURCE` also says
which libstdc++ version is asked. What the system must provide at run time (Debian 13 names; the list is
from what the build links and has **not** been checked with `ldd` on a real tarball, the first release
does that in the workflow's check step and in the updater's smoke test):

    libstdc++6 libgcc-s1 libc6 libudev1 libevdev2 libmtdev1t64 libwacom9 libseat1 libliftoff0
    libeis1 libcairo2 libpangocairo-1.0-0 libpango-1.0-0 liblcms2-2 libjemalloc2 libgbm1 libegl1 libgles2
    libxcb1 libxcb-icccm4 libxcb-ewmh2 libxcb-shape0 libxcb-randr0 libxcb-render0 libxcb-xfixes0
    libxcb-composite0 libxcb-res0 xwayland xkb-data

### Relocation: the placeholder prefix, and the library search path

Umbriel compiles its data directory (`<prefix>/share`) into the binary and its PACKAGING.md says not to
relocate. So the build is configured with a fixed 240-character placeholder prefix (`PLACEHOLDER` in
`scripts/make-umbriel-release.sh`, the same string as in `umbriel_update.py`); at install the updater
replaces the placeholder with the version's real folder: text files by a plain replace, programs by
rewriting the NUL-terminated C string in place. Three things follow:

1. **Library search path.** The libraries are found through `RUNPATH`, never `DT_RPATH`, and only
   `$ORIGIN`-relative entries: `$ORIGIN/../lib` for `bin/*` and `$ORIGIN` for `lib/*.so`. An entry that
   contains no prefix is untouched by the relocation, and moves with the tree (a rollback, another
   folder). The packer sets them with `patchelf --set-rpath` (which turns a `DT_RPATH` into a
   `DT_RUNPATH`) and then **checks every ELF file**: no `DT_RPATH`, no absolute entry, and a library of
   `lib/` that nothing's path leads to is an error. Nothing is packed if the check fails.
2. **Compiled-in data paths of the bundled libraries.** libinput reads its quirks files from a folder
   compiled in. It is built with `--datadir=<placeholder>/share`, so the compiled-in string starts with
   the placeholder and the updater rewrites it with Umbriel's own; the files are collected in
   `bundled-data/` by the deps script and put in the tarball as `share/libinput/`. libxkbcommon is
   pointed at the system's `/usr/share/X11/xkb`, `/usr/share/X11/locale` and `/etc/xkb`, wlroots' cursor
   search at `/usr/share/icons`, libinput's override file at `/etc/libinput`: the system's, not ours.
3. **Nothing of the build folder may be left.** The packer takes `--forbid /opt/umbriel-deps` and fails
   if that string is in any file. The workflow then moves `/opt/umbriel-deps` away and runs
   `parallax/tools/check_umbriel_tarball.py`: it unpacks with the updater's own extractor, moves the tree
   to a folder that is not where it was built, calls the updater's own `relocate()`, runs
   `bin/umbriel --version` there, and checks with `ldd` that every file of `lib/` is the one the program
   loads (not a system library of the same name), and lists every compiled-in path into the tree,
   warning for one that does not exist.

`parallax/tools/test_umbriel_pack.py` does the same with a small program and two small libraries built
with the C compiler (run, moved, build folder deleted, no `LD_LIBRARY_PATH`), so the mechanism is tested
without the real build.

## 3. What to set in GitHub

The exact names, in the repository's Settings -> Secrets and variables -> Actions:

| What | Name | Value |
|---|---|---|
| secret | `UMBRIEL_RELEASE_GPG_KEY` | `gpg --armor --export-secret-keys <KEYID>` of the Umbriel signing key (below) |
| secret | `UMBRIEL_RELEASE_GPG_PASSPHRASE` | its passphrase (create the secret with an empty value for a key without one) |
| variable (optional) | `UMBRIEL_BUILD_IMAGE` | another build image, `debian@sha256:<digest>`; unset: the digest written in the workflow (debian:trixie of 2026-12-20) |

The Parallax release's two secrets are in `RELEASING.md`. There is **no** `UMBRIEL_WLROOTS_SHA256` any
more (the checksums are in `packaging/umbriel-deps.lock`). Nothing else: the workflows declare the
permissions they need (`contents: write` only in the job that publishes), so the repository's default
token permission can stay read-only. Actions must be allowed to use `actions/*` (they are pinned to
commit SHAs). The runner is `ubuntu-24.04`. A public repository's standard runner is free; on a private
repository the build uses the account's Actions minutes (its length has not been measured: the seven
libraries and Umbriel are a C/C++ build of some minutes each, not the Parallax shell's hour).

### The signing key

Already made: the **public** key is committed, `packaging/keyrings/umbriel-release.gpg`
(`Parallax Umbriel Builds <releases@parallax.invalid>`, fingerprint
`AC0A DA39 D76F D5E6 082B  301B 7028 1E69 8C5C D686`), and is what Parallax's package installs as
`/usr/share/parallax/keyrings/umbriel-release.gpg` (a file gpgv reads: `gpg --export`, not armored). The
**secret** half belongs in the secret above and nowhere else in the repository. A new key, if ever:

    gpg --quick-generate-key "Parallax Umbriel releases <you@example.org>" ed25519 sign 5y
    gpg --armor --export-secret-keys <KEYID>   > umbriel-release-secret.asc   # the secret; keep a copy offline
    gpg --export <KEYID>                       > packaging/keyrings/umbriel-release.gpg

The keyring may hold two keys during a rotation: ship the new one in a Parallax package before the old
key is retired. Anything signed by another key is refused by the updater.

The workflow's first job checks, before anything is built, that the secret is that key: it imports it into
a private `GNUPGHOME`, requires its fingerprint to be in the committed keyring, signs a test file with
the passphrase and verifies it with `gpgv` (`scripts/ci-gpg-setup.sh`). A wrong secret or passphrase
fails in the first minute. The publish job checks the finished `manifest.json.sig` against the committed
keyring again before it uploads.

## 4. Making a release

Order of things, from nothing:

1. Set the secrets (section 3). Commit and push the repository with the workflows.
2. **Umbriel first.** Actions -> **Umbriel release** -> Run workflow with the Umbriel tag (`v1.1.0`) and a
   one-line note. It
   1. (preflight) checks the signing key as above;
   2. (build, in the pinned `debian:trixie` container, no secrets, read-only token) installs the build
      tools, runs the packaging self-tests, fetches the tag and checks it is signed by one of Umbriel's
      two maintainers (fingerprints pinned in the workflow, from its `MAINTAINERS.md`) and that `VERSION`
      matches, builds the eight libraries from `packaging/umbriel-deps.lock`, checks every version
      floor of the tag's `meson.build` against what pkg-config sees, builds Umbriel (`-Dinit=none`, tests
      off, jemalloc and lcms2 on), packs the tarball and checks it as in section 2;
   3. (publish, on the runner, write token and the key) writes the next manifest from the last published
      one (the serial goes up, older releases stay, last 10 kept), signs it and verifies it with `gpgv`
      against the committed keyring, then uploads the tarball first, the `.sig` next and `manifest.json`
      last. A version with a `-` (`1.2.0-rc1`) is on the `beta` channel.
3. Then Parallax: `RELEASING.md` section 5 (tag `v<version>`). Parallax's package does not depend on a
   particular Umbriel; the installer's Umbriel step runs `parallax umbriel update` and needs the release
   above to exist, so do the Umbriel one first.

To withdraw a version: run `scripts/make-umbriel-manifest.sh --dir <dir> --previous manifest.json --revoke 1.1.0 --key <KEYID>`
and upload the new `manifest.json` and `.sig`: `check` then says the installed version is withdrawn and
`update` refuses to install it.

To change a bundled library: edit `packaging/umbriel-deps.lock` (version, url and sha256 together), run
`scripts/build-umbriel-deps.sh --verify-only` (downloads and checks, builds nothing), then
`python3 parallax/tools/test_umbriel_pack.py`. How each checksum was obtained is written in the lock file.

## 5. Checking a release by hand

On any Linux machine with `curl`, `gpgv` (or `gpg`), `sha256sum`, `tar`, `xz` and `python3`:

    base=https://github.com/noxilith/Parallax/releases/download/umbriel-releases
    curl -fLO $base/manifest.json -O $base/manifest.json.sig
    # 1. the signature, with the key the Parallax package carries (take it from this repository)
    gpgv --keyring packaging/keyrings/umbriel-release.gpg manifest.json.sig manifest.json
    # 2. what the manifest says about a version; the size and sha256 of its tarball
    python3 -c 'import json;m=json.load(open("manifest.json"));print(m["serial"],m["channels"]);[print(r["version"],r["channel"],r["revoked"],a["url"],a["size"],a["sha256"],a["libc_min"]) for r in m["releases"] for a in r["artifacts"]]'
    # 3. the tarball
    curl -fLO $base/umbriel-1.1.0-x86_64.tar.xz
    sha256sum umbriel-1.1.0-x86_64.tar.xz            # = the sha256 above
    # 4. what is in it: the licences, the source note, the libraries, the run paths
    tar -tJf umbriel-1.1.0-x86_64.tar.xz | head -50
    tar -xJOf umbriel-1.1.0-x86_64.tar.xz umbriel-1.1.0/SOURCE
    mkdir x && tar -xJf umbriel-1.1.0-x86_64.tar.xz -C x
    readelf -d x/umbriel-1.1.0/bin/umbriel | grep -E 'RPATH|RUNPATH'        # RUNPATH [$ORIGIN/../lib], no RPATH
    for f in x/umbriel-1.1.0/lib/*.so*; do readelf -d $f | grep -E 'RUNPATH'; done   # [$ORIGIN]
    # 5. the same checks the workflow and the updater make, with the updater's own code
    python3 -I parallax/tools/check_umbriel_tarball.py umbriel-1.1.0-x86_64.tar.xz 1.1.0
    # 6. or just let the updater do all of it
    parallax umbriel check && parallax umbriel update --no-switch

The source of each bundled library is the archive named, with its sha256, in `licenses/DEPENDENCIES.txt`
inside the tarball, and in `packaging/umbriel-deps.lock`.

## 6. Known limits

- Debian's package set drifts between builds (the image is pinned by digest, but `apt-get install` takes
  trixie's current versions of the other libraries, which may carry security fixes). The libraries that
  matter for the bundled ones are pinned by checksum; the tarball is therefore reproducible in its
  bundled part and in its packing (sorted, fixed owners, the commit's own time as mtime), not byte for
  byte across a Debian point release. Snapshot.debian.org pinning would close this and was not done.
- libxkbcommon's and libinput's pins are of archives the forges generate for a tag (those projects publish
  no release tarball): if the forge ever changes how it makes them, the build stops at the checksum.
- The compiled-in-path rewriting (section 2) is by the updater's own scheme; libinput's quirks directory is
  the one library data path found that needed it. A path in another library that is not under the
  placeholder prefix and is not the system's would be found by the workflow's check step only as a
  warning ("names ... which is not in the tree") or a failure of the `--forbid` string.

## 7. What was checked, and what has not run

Checked on the machine this was written on (no container runtime, no GitHub access): the workflows parse
as YAML, every `run:` block passes `bash -n` and holds no `${{ }}` expression, actions are pinned to commit
SHAs, secrets appear only in the jobs that check or use the key, the options the workflows give the scripts
exist (`parallax/tools/test_ci.py`); the scripts have unit tests with a fake `meson` and with small C
programs (`parallax/tools/test_umbriel_pack.py`: closure bundling, run path checks, relocation, libc_min,
the leak check, the lock against the version floors), and the signing set-up runs with throw-away keys.
**Not run**: the container build, any of the library builds (their Meson option names were read from each
library's own option files at its pinned tag), `patchelf` (its test is skipped where it is not installed;
the workflow's self-test step runs it in the container), Umbriel's build, and the whole of the publishing.
The first real run is the test; it stops, with a message, at the first thing that is wrong.
