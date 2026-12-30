# Releasing the Debian package

The `.deb` is built only by CI: `.github/workflows/release-deb.yml` (nothing is built locally). It runs in a
`debian:trixie` container, so the package links against trixie's libraries and is meant for Debian 13 amd64.

## What the build does (`packaging/build-deb.sh`)

1. Builds the libraries trixie has too old, or not at all, from pinned release tarballs (sha256 checked) into the
   prefix `/opt/parallax`: wayland 1.24.0, wayland-protocols 1.47, libdrm 2.4.129 (only `libdrm.so.2`), libxkbcommon 1.10.0,
   libinput 1.29.0, libdisplay-info 0.3.0, pixman 0.46.4 and wlroots 0.20.1. Everything else comes from trixie `-dev`
   packages (listed in the workflow).
2. Builds Umbriel and Noctalia (`--buildtype=release --prefix=/opt/parallax`; Umbriel with `-Db_lto=false -Dwerror=false
   -Dinit=none`) with an RPATH of `/opt/parallax/lib`, and installs them into a staging tree.
3. Copies the bundled libraries into `/opt/parallax/lib`, adds the session files, licences and shell completions, computes
   `Depends` with `dpkg-shlibdeps` (minus the bundled libraries) and builds the package with `dpkg-deb`.
4. `smoke` job: installs the `.deb` in a clean `debian:trixie` container (dependencies from trixie), checks `--version`,
   `ldd`, `umbriel config validate`, and tries a headless start (best effort, does not block the release).

## Cutting a release

1. Bump nothing in the sources: the version is the tag (`v0.4.1` gives package version `0.4.1`).
2. Test the build without releasing: Actions, "release-deb", "Run workflow", version `0.4.1`, release off (or
   `gh workflow run release-deb.yml -f version=0.4.1`). Both jobs must be green; the `.deb` and its `.sha256` are
   attached to the run as the artifact `parallax-deb`.
3. Release: push the tag, which builds again and creates the GitHub release with both files and the sha256 in the notes:

   ```sh
   git tag v0.4.1 && git push origin v0.4.1
   ```

   (Or run the workflow with `release` on; it then creates the tag `v<version>` itself on the current commit.)
4. Consumers pin the download by the sha256 in `parallax_<version>_amd64.deb.sha256`; see "Using this in
   SingularitySYS V2" in the README.

## Updating a bundled library

Change the version, URL and sha256 in `packaging/build-deb.sh` (compute with `sha256sum` on the tarball you
verified), add its licence note to `packaging/copyright`, and rerun the workflow.
