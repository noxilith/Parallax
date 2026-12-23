# Making Umbriel releases for Parallax

What the owner of the distro does so `parallax umbriel update` has something to install. The updater
is described in `UMBRIEL_UPDATER.md`; this is the producing side.

## What is published

One GitHub release of this repository, tagged `umbriel-releases`, holds every file the updater reads:

    manifest.json                  the list of releases: versions, channels, each tarball's sha256 and size
    manifest.json.sig              its detached gpg signature
    umbriel-1.1.0-x86_64.tar.xz    one tarball per version and CPU
    umbriel-1.1.0-x86_64.json      (the packer's note on it; the manifest has the same facts)

The updater's `release_url` is `https://github.com/noxilith/Parallax/releases/download/umbriel-releases`.
Set it in `DEFAULT_RELEASE_URL` (`parallax/shell/scripts/umbriel_update.py`) before releasing Parallax, or
in the package's `/etc/parallax/umbriel.conf`.

## The tarball

`umbriel-<version>/` with `bin/umbriel`, `bin/start-umbriel`, `share/`, `lib/` (wlroots 0.20, which Debian
doesn't have, and anything else bundled), `LICENSE` (Umbriel's: MIT, "Copyright (c) 2026 Umbriel Authors",
copied from the tag), `SOURCE` (the project's address, the tag and the commit it was built from),
`licenses/` (the bundled libraries' own). It is built by `scripts/make-umbriel-release.sh` from a
`meson install` with `DESTDIR` and `--prefix=<placeholder>`; the updater replaces the placeholder with the
install folder.

Umbriel is MIT licensed (<https://github.com/noctalia-dev/umbriel/blob/main/LICENSE>), which allows this
as long as the notice stays with the copies: it does. Bundled wlroots is MIT too.

## The signing key (once)

    gpg --quick-generate-key "Parallax Umbriel releases <you@example.org>" ed25519 sign 5y
    gpg --armor --export-secret-keys <KEYID>   > umbriel-release-secret.asc   # the secret; keep it offline too
    gpg --export <KEYID>                       > umbriel-release.gpg           # the public keyring

- The **secret** goes to the repository's Actions secrets as `UMBRIEL_RELEASE_GPG_KEY`
  (its passphrase, if it has one, as `UMBRIEL_RELEASE_GPG_PASSPHRASE`). The workflow imports it into a
  private GNUPGHOME for the one signing step and never prints it.
- The **public** keyring is what Parallax's package installs as
  `/usr/share/parallax/keyrings/umbriel-release.gpg` (a file gpgv reads, so `gpg --export`, not armored).
  It may hold two keys during a rotation: ship the new one in a Parallax package before the old key
  is retired. Anything signed by another key is refused.

## Repository settings the workflow needs

| What | Name | Value |
|---|---|---|
| secret | `UMBRIEL_RELEASE_GPG_KEY` | the armored secret key above |
| secret | `UMBRIEL_RELEASE_GPG_PASSPHRASE` | its passphrase (empty if none) |
| variable | `UMBRIEL_BUILD_IMAGE` | `debian@sha256:<digest of debian:trixie>` so the build image is pinned |
| variable | `UMBRIEL_WLROOTS_SHA256` | sha256 of the wlroots 0.20.1 tarball named in the workflow |

## Making a release

Actions -> **Umbriel release** -> Run workflow with the Umbriel tag (`v1.1.0`) and a one-line note. It
(1) fetches the tag and checks it is signed by one of Umbriel's two maintainers (fingerprints pinned in
the workflow, from its `MAINTAINERS.md`) and that `VERSION` matches; (2) checks the libraries' versions;
(3) builds wlroots 0.20.1 from the pinned tarball; (4) builds Umbriel (`-Dinit=none`, tests off);
(5) packs the tarball; (6) writes the next manifest from the last published one (the serial goes up,
older releases stay, last 10 kept) and signs it, then verifies the signature with `gpgv` against the
public key alone; (7) uploads the tarball first and the manifest and its signature last. A version with
a `-` (`1.2.0-rc1`) is on the `beta` channel.

To withdraw a version: run `scripts/make-umbriel-manifest.sh --dir <dir> --previous manifest.json --revoke 1.1.0 --key <KEYID>`
and upload the new `manifest.json` and `.sig`: `check` then says the installed version is withdrawn and
`update` refuses to install it.

The workflow has not been run (nothing here may contact GitHub); the package names in its first step
and the library versions are from Umbriel's `PACKAGING.md` and are unchecked against trixie.
