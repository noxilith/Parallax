# Releasing Parallax

How the Parallax `.deb` and the self-update manifest are built and published to the GitHub releases
of the Parallax repository. Nothing here is automatic: the scripts prepare files, a person with the
repository's keys uploads them. The scripts never push and never create a repository.

Parallax's own releases are separate from Umbriel's (`docs/UMBRIEL_UPDATER.md`): two products, two
manifests, two signing keys, one machinery.

**Status.** The package and the release scripts are written and statically checked
(`scripts/build-deb.sh --check`). The release build of the shell, the real `dpkg-buildpackage` run and
the client that reads the manifest were **not** run or written yet; section 8 lists what is open.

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
https://github.com/<owner>/<repo>/releases/latest/download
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
PARALLAX_RELEASE_URL=https://github.com/OWNER/REPO/releases/latest/download scripts/build-deb.sh
```

`OWNER/REPO` is the owner's to fill in: this repository has no GitHub remote of its own yet.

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
3. **A build machine** with Rust 1.89 or newer (1.94 or newer for the default features; 1.100.1 was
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
      "notes_url": "https://github.com/OWNER/REPO/releases/tag/v0.2.0",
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
PARALLAX_RELEASE_URL=https://github.com/OWNER/REPO/releases/latest/download scripts/build-deb.sh
#    -> dist/parallax_0.2.0_amd64.deb

# 3. try it, in a VM or a throw-away SingularitySYS, never on the machine you work on first
sudo forge --yes install ./dist/parallax_0.2.0_amd64.deb
#    log in to the "Parallax" session; parallax version; parallax umbriel status

# 4. the release files. The last manifest comes from the last release's assets
curl -fLO https://github.com/OWNER/REPO/releases/latest/download/parallax-manifest.json
scripts/make-release.sh --previous parallax-manifest.json --notes "One line." \
    --notes-url https://github.com/OWNER/REPO/releases/tag/v0.2.0 --sign KEYID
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
  built by the installer, not named by the package; the shell runs without them).
  `Recommends` and `Suggests` are listed for people; forge installs them only with `--with-recommends`
  (its default is off, as on the image).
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

- The GitHub repository and its address (section 2), the signing key (3.2), and the maintainer line in
  `debian/control` and `debian/changelog` (`parallax@singularitysys.invalid` is a placeholder).
- The release build has not been run: fat LTO, one codegen unit, so one core and several GB for a long
  stretch of the link. The debug build took 3 min 14 s at `-j1`; plan on a good half hour for the release
  one and run it when nothing else builds.
- CI: a GitHub Actions workflow that does steps 2 to 4 of section 5 in a `debian:trixie` container with rustup would
  make a release a tag push. Not written; the upstream workflow was removed in phase 1.
- The client (section 6), and `umbriel.conf`'s keyring (Umbriel's key does not exist yet).
- Whether to name a repository of SingularitySYS's own (`forge` reads `/etc/apt/sources.list.d`) as the
  channel instead of GitHub assets: then `forge update` would carry Parallax and this document shrinks
  to "upload the package".
