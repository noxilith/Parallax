# Releasing Parallax

How the Parallax `.deb` and the self-update manifest are built and published to the GitHub releases
of the Parallax repository. Two ways: by hand (sections 5 and 6: the scripts prepare files, a person with
the key uploads them) or by the release workflow (section 5a: a pushed tag `v<version>`, or a manual run,
does the same in a `debian:trixie` container). The scripts never push and never create a repository.

Parallax's own releases are separate from Umbriel's (`docs/UMBRIEL_UPDATER.md`): two products, two
manifests, two signing keys, one machinery.

**Status.** The package, the release scripts and the release workflow are written and statically
checked (`scripts/build-deb.sh --check`, `parallax/tools/test_ci.py`). The release build of the shell, the
real `dpkg-buildpackage` run, the workflow itself and the client that reads the manifest were **not**
run or written yet; section 8 lists what is open.

## 1. What a release is

One GitHub release, tag `v<version>` (the version is `parallax/version.txt`), with four assets:

| File | What |
|---|---|
| `parallax_<version>_<arch>.deb` | the package (`amd64` for SingularitySYS) |
| `parallax-manifest.json` | the self-update manifest (section 4): versions, sizes, sha256 |
| `parallax-manifest.json.sig` | its detached signature, checked with `gpgv` |
| `SHA256SUMS` | the same hashes as plain text, for a person with a shell |

`scripts/make-release.sh` writes all four into `release/<version>/`.

## 2. The release address is a setting, not code

Nothing in the source names a repository. Where Parallax looks for its own releases is
`release_url`, the folder the four files are served from. For the newest release of a GitHub
repository that is

```
https://github.com/noxilith/Parallax/releases/latest/download
```

(GitHub serves `.../releases/latest/download/<file>` from the newest release that is neither a draft nor
a pre-release.) It is read, last one wins, from:

1. `/etc/parallax/update.conf` (`release_url=`), written into the package at build time from
   `PARALLAX_RELEASE_URL` (`debian/conf/update.conf.in`)
2. `~/.config/parallax/update.conf`
3. the environment: `PARALLAX_RELEASE_URL`

Empty everywhere: nothing is fetched from anywhere (as `docs/UMBRIEL_UPDATER.md` says for Umbriel's
address). To build the package for a given repository:

```sh
PARALLAX_RELEASE_URL=https://github.com/noxilith/Parallax/releases/latest/download scripts/build-deb.sh
```

The repository is `noxilith/Parallax`.

### The Store's curated list is not part of a release

The Store (`docs/STORE.md`) reads a signed list of featured apps, collections and hidden apps from
`store_url` (`/etc/parallax/update.conf`, `PARALLAX_STORE_URL` at build time; empty: nothing is fetched). Its two files
are the assets of a rolling GitHub release with a fixed tag, `store-data`, so changing the front page needs no
Parallax release: edit `store/curated.json` (raise `serial`), run `scripts/sign-store-curated.sh --sign KEYID` (it
checks the list, signs it with the same release key as the manifest, and writes `release/store-data/`), and replace the
two assets of `store-data`. A client keeps the highest `serial` it has accepted and refuses a lower one. The package carries
a baseline copy (`/usr/share/parallax/store/`) only when `store/curated.json.sig` is committed next to the list.

## 3. One-time setup

1. **The repository on GitHub**, created by its owner. Add it as a remote
   (`git remote add origin ...`; the `upstream` remote is Monolith and is only there to read).
2. **A signing key** for Parallax's manifests, kept offline (the machine that runs
   `make-release.sh --sign`):
   ```sh
   gpg --quick-generate-key "Parallax releases <you@example>" ed25519 sign 3y
   gpg --export KEYID > packaging/keyrings/parallax-release.gpg     # the PUBLIC key
   ```
   Commit `packaging/keyrings/parallax-release.gpg`. `debian/rules` puts it in the package as
   `/usr/share/parallax/keyrings/parallax-release.gpg`, the only key a client trusts (no
   trust-on-first-use). Two keys may be in the file during a rotation. Umbriel's key goes in
   `packaging/keyrings/umbriel-release.gpg` and travels the same way.
3. **The GitHub settings** the release workflow needs, in Settings -> Secrets and variables -> Actions
   (exact names; nothing else is read):

   | What | Name | Value |
   |---|---|---|
   | secret | `PARALLAX_RELEASE_GPG_KEY` | `gpg --armor --export-secret-keys KEYID` of the Parallax signing key: the one whose public half is the committed `packaging/keyrings/parallax-release.gpg` (`Parallax Releases <releases@parallax.invalid>`, fingerprint `8DD6 7A30 DC7C 4207 E35E  C436 1BA2 09FC 3C2B 1DEF`) |
   | secret | `PARALLAX_RELEASE_GPG_PASSPHRASE` | its passphrase (create it empty for a key without one) |
   | variable (optional) | `PARALLAX_BUILD_IMAGE` | another build image as `debian@sha256:<digest>`; unset: the digest written in the workflow (debian:trixie of 2026-12-20) |

   The Umbriel workflow's secrets are in `UMBRIEL_RELEASES.md`. The workflows state their own permissions
   (`contents: write` only in the job that publishes), so the default token permission may stay read-only;
   Actions must be allowed to run `actions/*`. The secret must be the committed key: the workflow's first job
   imports it, requires its fingerprint to be in the committed keyring and signs and verifies a test file
   with it (`scripts/ci-gpg-setup.sh`), so a wrong key or passphrase fails in the first minute.
4. **A build machine** (only for a build by hand) with Rust 1.89 or newer (1.94 or newer for the default features; 1.100.1 was
   tested), `dpkg-dev`, `debhelper` 13, `gcc`, `pkgconf`, `libpam0g-dev`, `libxkbcommon-dev`.
   On SingularitySYS: `sudo forge install dpkg-dev debhelper gcc pkgconf libpam0g-dev libxkbcommon-dev`
   and rustup for Rust (Debian 13's own is 1.85).

## 4. The manifest (`parallax-manifest.json`, schema 1)

The same shape as Umbriel's, so one client can read both.

```json
{
  "schema": 1,
  "product": "parallax",
  "serial": 7,
  "generated": "2026-12-23T05:34:07Z",
  "channels": { "stable": "0.2.0" },
  "releases": [
    {
      "version": "0.2.0",
      "released": "2026-12-23T05:34:07Z",
      "channel": "stable",
      "requires_distro": "singularity",
      "notes": "What changed, one line.",
      "notes_url": "https://github.com/noxilith/Parallax/releases/tag/v0.2.0",
      "revoked": false,
      "artifacts": [
        { "arch": "amd64", "format": "deb", "url": "parallax_0.2.0_amd64.deb",
          "size": 47123456, "sha256": "<64 hex>" }
      ]
    }
  ]
}
```

Rules, for the client and for whoever edits one by hand:

- `serial` only goes up, by one per release. A client keeps the highest it has seen and refuses a
  validly signed manifest with a lower one (an old, vulnerable index replayed). `make-release.sh
  --previous <last manifest>` does this; without it the serial is 1, which is only right for the
  first release.
- `releases` keeps the newest ten, newest first. `channels` names the newest version of each channel.
- `url` is relative to the folder the manifest was fetched from, or an absolute `https://` address.
  `size` is a hard cap on the download; `sha256` is of the `.deb`. One signature over the manifest
  covers every artifact.
- `revoked: true` (set by editing the manifest of a later release and signing it again): the client
  says "update strongly advised" and never installs that version.
- `requires_distro` is checked against `ID=` in `/etc/os-release`.

Signing: `gpg --detach-sign` makes the binary `.sig` that
`gpgv --keyring /usr/share/parallax/keyrings/parallax-release.gpg parallax-manifest.json.sig parallax-manifest.json`
checks. The script's `--sign KEYID` does it. A release without a signature is not usable by a client
that checks (the script says so).

## 5. A release, step by step

```sh
# 1. the version, in three places that must agree (scripts/check-deb-tree.py checks the first two)
$EDITOR parallax/version.txt debian/changelog parallax/native/bar/CHANGELOG.md
git commit -am "Parallax 0.2.0"

# 2. static checks (anywhere), then the build (a Debian-like machine with the tools of section 3, item 3)
scripts/build-deb.sh --check
PARALLAX_RELEASE_URL=https://github.com/noxilith/Parallax/releases/latest/download scripts/build-deb.sh
#    -> dist/parallax_0.2.0_amd64.deb

# 3. try it, in a VM or a throw-away SingularitySYS, never on the machine you work on first
sudo forge --yes install ./dist/parallax_0.2.0_amd64.deb
#    log in to the "Parallax" session; parallax version; parallax umbriel status

# 4. the release files. The last manifest comes from the last release's assets
curl -fLO https://github.com/noxilith/Parallax/releases/latest/download/parallax-manifest.json
scripts/make-release.sh --previous parallax-manifest.json --notes "One line." \
    --notes-url https://github.com/noxilith/Parallax/releases/tag/v0.2.0 --sign KEYID
#    -> release/0.2.0/{parallax_0.2.0_amd64.deb, parallax-manifest.json, .sig, SHA256SUMS}

# 5. check the signature with the key the package will carry, as a client does
gpgv --keyring ./packaging/keyrings/parallax-release.gpg \
     release/0.2.0/parallax-manifest.json.sig release/0.2.0/parallax-manifest.json

# 6. publish (the owner, from a checkout with the remote)
git tag -a v0.2.0 -m "Parallax 0.2.0" && git push origin parallax v0.2.0
gh release create v0.2.0 release/0.2.0/* --title "Parallax 0.2.0" --notes-file RELEASE_NOTES.md
```

Order matters in one place: **upload the `.deb` before the manifest** (or in one `gh release create`,
as above: GitHub makes the assets visible together). A manifest that names a file not yet served makes
clients fail to download, which they handle, but wastes a check.

A pre-release (`--prerelease`) is not served by `releases/latest`: use it to test a release without
anyone's client seeing it.

## 5a. A release by the workflow

`.github/workflows/parallax-release.yml`. It does steps 2 to 6 above in a `debian:trixie` container pinned
by digest, with the toolchain pinned in `docs/BUILD.md` (Rust 1.100.1, rustup 1.29.4, `rustup-init`'s
sha256 checked), the committed `Cargo.lock` (`--locked`) and the default features, caching cargo's
downloads and the build folder between runs (keyed by the Rust version and `Cargo.lock`).

Order:

1. **Umbriel first** (`UMBRIEL_RELEASES.md` section 4): the installer's Umbriel step needs a published
   Umbriel release. Check it by hand (that document, section 5).
2. Edit the three version places of section 5 step 1, commit, push the branch.
3. **Either** push the tag: `git tag -a v0.2.0 -m "Parallax 0.2.0" && git push origin v0.2.0`
   **or** run Actions -> Parallax release -> Run workflow with `version` `0.2.0` (and a one-line `notes`,
   and `prerelease` to publish as a pre-release that `releases/latest` does not serve). For the manual run
   the tag is made by the release at the commit the workflow ran on. A first release is best a pre-release:
   download and install its `.deb` on a spare machine (step 3 of section 5), then run it again without.

What it does, in three jobs: `check` (the version must equal `parallax/version.txt` and the top of
`debian/changelog`, the packaging's static checks pass, the signing key works); `build` (no secrets,
read-only token: installs the build dependencies, installs the pinned Rust, runs `scripts/build-deb.sh --check`
and then `scripts/build-deb.sh` with `PARALLAX_ALLOW_ROOT=1` (the container is throw-away), runs `lintian`
and prints its report and `dpkg-deb --info` into the job summary **without failing on it**; the
packaging checks of `scripts/check-deb-tree.py` do fail it; uploads the `.deb` as a job artifact);
`release` (on the runner, no build code, the key and a write token: downloads the last release's manifest
to raise the serial, runs `scripts/make-release.sh --sign`, verifies the signature with `gpgv` against the
committed keyring and `SHA256SUMS`, then creates the release `v<version>` with the `.deb`, `SHA256SUMS`,
`parallax-manifest.json.sig` and `parallax-manifest.json` in one go, so nobody sees it half uploaded). A
run for a version whose release exists replaces its files, the manifest last.

The release build (fat LTO, one codegen unit) is the long step; the job's limit is 150 minutes, the
build uses 3 jobs (`JOBS=3` for `build-deb.sh`). Not timed: it was never run.

## 5b. Checking a release by hand

On any machine, with `curl`, `gpgv`, `sha256sum`, `ar`/`dpkg-deb` and this repository for the keyring:

```sh
base=https://github.com/noxilith/Parallax/releases/download/v0.2.0
curl -fLO $base/parallax-manifest.json -O $base/parallax-manifest.json.sig -O $base/SHA256SUMS
curl -fLO $base/parallax_0.2.0_amd64.deb
# 1. the signature, with the key the package itself carries
gpgv --keyring packaging/keyrings/parallax-release.gpg parallax-manifest.json.sig parallax-manifest.json
# 2. the hashes: the .deb against the file's own SHA256SUMS and against the signed manifest
sha256sum -c SHA256SUMS
python3 -c 'import json,hashlib;m=json.load(open("parallax-manifest.json"));r=m["releases"][0];a=r["artifacts"][0];d=open(a["url"],"rb").read();print(m["serial"],r["version"],len(d)==a["size"],hashlib.sha256(d).hexdigest()==a["sha256"])'
# 3. the package: control data, what is inside, no setuid files
dpkg-deb --info parallax_0.2.0_amd64.deb
dpkg-deb --contents parallax_0.2.0_amd64.deb | less
# 4. the same as the client will see: the newest serial, and that `releases/latest` serves these files
curl -fsSL https://github.com/noxilith/Parallax/releases/latest/download/parallax-manifest.json | python3 -m json.tool | head -20
```

Then install it as in section 5 step 3, in a VM or a throw-away SingularitySYS.

## 6. What a client does with it (specified here, not written yet)

1. read `release_url` (section 2); fetch `parallax-manifest.json` and `.sig` (https only, size
   capped); `gpgv` against the pinned keyring; check `schema`, `product`, `serial >= last seen`.
2. pick the newest non-revoked release of the channel whose `requires_distro` matches and that is
   newer than `parallax/version.txt`; pick the artifact for `dpkg --print-architecture`.
3. download it to a cache folder; refuse if `size` or `sha256` differ.
4. install it as root, from the file: `sudo forge --yes install ./parallax_<v>_<arch>.deb`
   (`--yes` is what makes forge hand dpkg `--force-confdef --force-confold`: a changed `/etc` file of
   yours is kept, nothing asks). `forge install` has no `--snapshot` (only `forge update` does), so a
   btrfs snapshot before the install, if wanted, has to be taken another way. **forge never upgrades a
   package that came from a file on its own** (a `.deb` file "stays out of the upgrade path unless a
   repository has it", `docs/GAPS.md` gap 4), so `forge update` does not move Parallax: this client, or
   a person running the command above, is the only way. If SingularitySYS later gets its own repository
   with Parallax in it, `forge update` takes over and this client is not needed.
5. the new shell starts at the next login (`parallax restart` for the impatient); nothing is restarted
   automatically.

`docs/UMBRIEL_UPDATER.md` section 7 describes how the shell shows such status; the same file format
and notice machinery would serve here.

## 7. The package under forge: what was checked

Read, in `~/Projects/forge` (`src/debfile.rs`, `src/index.rs`, `src/commands.rs`, `docs/GAPS.md` gap 4),
how `forge install ./file.deb` works, and the package was checked against it:

- A path ending in `.deb` is a file, not a name. forge reads the `ar` archive itself: `control.tar.*`
  and `data.tar.*` in gzip, xz or zstd; `debian/rules` builds with `-Zxz`. The control file is read as
  `./control` (what `dpkg-deb` writes).
- Its dependencies come from the repositories' lists, solved like any package's: every name in
  `Depends` is a Debian 13 package the installer's own map (`install/modules/pm/deb-map.txt`, checked
  against trixie, testing and unstable) knows, and `scripts/check-deb-tree.py` says so. There is **no
  dependency on Umbriel** and none on a package outside Debian (matugen, satty, wl-clip-persist, ... are
  built by the installer, not named by the package; the shell runs without them: without matugen the
  colours from the wallpaper are made by the shell itself, and PNG and JPEG pictures are read without
  ffmpeg). The terminal, `foot`, **is** in `Depends`: it is the default one (`kitty` is only suggested).
  `Recommends` and `Suggests` are listed for people; forge installs them only with `--with-recommends`
  (its default is off, as on the image): a machine that got the package from forge alone has no
  matugen, ffmpeg, imagemagick, fastfetch or zenity, and the shell has to work that way.
- The file is a repository of its own for that run, at priority 1000: it wins over the same name in a
  list, installs next to the packages it needs, and is unpacked and configured by the real `dpkg`
  (with `--yes`: `--force-confdef --force-confold`, `DEBIAN_FRONTEND=noninteractive`; without it dpkg
  may ask about a changed configuration file). The maintainer scripts print to stderr only and ask
  nothing.
- Files that exist already and belong to no package (a source-tree install's session entry and PAM
  service, made with the same paths) are replaced by dpkg; the one in `/etc` (the PAM service, a
  configuration file) is kept with `--yes`: the content is equivalent either way.
- The package is built as `amd64` (`Architecture: any` in the source), the native architecture of the
  image; forge reads a local file's architecture from its control file.
- A stand-in package with this payload was assembled by hand (ar + `control.tar.xz` + `data.tar.xz`,
  the control file of `debian/control`) and read back the way `debfile.rs` does: it comes to **32 MB
  compressed, 111 MB installed** without the program (fonts 67 MB, icons 21 MB, the shell's data 16 MB, the
  login theme 5 MB). The release binary adds its own size. Splitting the fonts and the icon pack into
  a second package is possible if this is too big.
- Not done: `dpkg-buildpackage`, `lintian`, and an install in a VM. This machine has no dpkg.

## 8. Open

- The GitHub repository and its address (section 2) and the maintainer line in `debian/control` and
  `debian/changelog` (maintainer: noxilith <noxilith@proton.me>) are set. The signing key exists as a public
  keyring in the tree (3.2); its secret half and passphrase still have to be set as repository secrets (3.3).
- The release build has not been run: fat LTO, one codegen unit, so one core and several GB for a long
  stretch of the link. The debug build took 3 min 14 s at `-j1`; plan on a good half hour for the release
  one and run it when nothing else builds.
- CI: `.github/workflows/parallax-release.yml` (section 5a) is written and statically checked but **has not
  run**: nothing here may contact GitHub, and this machine has no container runtime. Not verified: that
  the package builds in a bare `debian:trixie` with the packages the workflow installs (they are
  `debian/control`'s Build-Depends and the checking tools), the time and memory of the release build on
  a standard runner, `lintian`'s verdict on the package, the cache. Things a first run may show: a
  missing build dependency (`apt` or a crate's `build.rs` says which), or `build-deb.sh` finding no `ar`
  (`binutils` is installed for it).
- The client (section 6), and `umbriel.conf`'s keyring (Umbriel's key does not exist yet).
- Whether to name a repository of SingularitySYS's own (`forge` reads `/etc/apt/sources.list.d`) as the
  channel instead of GitHub assets: then `forge update` would carry Parallax and this document shrinks
  to "upload the package".
