#!/usr/bin/env bash
# Builds the shell in release mode and the Debian package `parallax` from it.
#
#   scripts/build-deb.sh              build the shell (release), then the .deb into dist/
#   scripts/build-deb.sh --check      only look: shell syntax, the packaging's static checks. Builds
#                                     nothing, needs no dpkg or debhelper, runs anywhere
#   scripts/build-deb.sh --no-build   use the release binary already built (same target dir)
#
# Settings, by environment:
#   PARALLAX_NATIVE_BIN=/path    a shell binary built elsewhere: no cargo here at all
#   PARALLAX_RELEASE_URL=https://github.com/noxilith/Parallax/releases/latest/download
#                                where Parallax looks for its own releases (written into
#                                /etc/parallax/update.conf of the package; empty: nothing is fetched)
#   PARALLAX_STORE_HELPER_BIN=/path
#                                the Store's root helper built elsewhere (default: built here with the shell)
#   PARALLAX_STORE_URL=https://github.com/noxilith/Parallax/releases/download/store-data
#                                where the Store fetches its curated list (written into /etc/parallax/update.conf;
#                                empty: nothing is fetched, the list in the package is used; docs/STORE.md)
#   CARGO_TARGET_DIR             default ~/.cache/parallax_target_release
#   PARALLAX_ALLOW_ROOT=1        let the build run as root. Only for a throw-away container such as the
#                                release workflow's (.github/workflows/parallax-release.yml), where there is
#                                no other user; never on a machine whose files matter
#   JOBS                         cargo's -j, default 1 (the release profile is fat LTO, one codegen
#                                unit: it uses one core for most of the time and several GB of memory;
#                                a heavier setting has crashed this machine's session before)
#
# The release build has not been timed on the machine this was written on (docs/BUILD.md has the
# debug build: 3 min 14 s at -j1). Expect a good half hour at -j1 and 6 GB or more of memory in the
# link-time optimisation step; run it when nothing else is building. Never run as root, except in a
# throw-away container (the release workflow's) with PARALLAX_ALLOW_ROOT=1.
#
# Needs for the package step (not for --check): dpkg-dev and debhelper (13); gcc, pkgconf,
# libpam0g-dev and libxkbcommon-dev only when cargo builds the shell here. No fakeroot: the package
# says Rules-Requires-Root: no. On SingularitySYS:
#   sudo forge install dpkg-dev debhelper gcc pkgconf libpam0g-dev libxkbcommon-dev
set -u
cd "$(dirname "$(realpath "$0")")/.." || exit 1
ROOT=$PWD

mode=build
for a in "$@"; do
    case "$a" in
        --check) mode=check ;;
        --no-build) mode=nobuild ;;
        -h | --help) sed -n '2,/^set -u/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown option: $a (try --help)" >&2; exit 2 ;;
    esac
done

say() { printf '\e[36m[ build-deb ]\e[0m %s\n' "$*"; }
die() { printf '\e[31m[ build-deb ]\e[0m %s\n' "$*" >&2; exit 1; }

# --- the static checks: always -----------------------------------------------------------------------
say "shell syntax"
for f in scripts/build-deb.sh scripts/make-release.sh debian/parallax.postinst debian/parallax.prerm debian/parallax.postrm; do
    [ -f "$f" ] || continue
    case "$(head -n 1 "$f")" in *bash*) bash -n "$f" || die "$f: syntax" ;; *) sh -n "$f" || die "$f: syntax" ;; esac
done
# (debian/rules is a makefile: read, and one harmless target worked out)
if command -v make >/dev/null 2>&1; then
    make -s -n -f debian/rules override_dh_auto_clean >/dev/null || die "debian/rules: doesn't parse"
else
    say "make isn't here: debian/rules was not parsed"
fi
say "the packaging's own checks"
python3 -I scripts/check-deb-tree.py || die "the packaging has problems (above)"
[ "$mode" = check ] && { say "checked. Nothing was built."; exit 0; }

[ "$(id -u)" -ne 0 ] || [ "${PARALLAX_ALLOW_ROOT:-}" = 1 ] || die "do not run this as root (in a throw-away container only: PARALLAX_ALLOW_ROOT=1)"

# --- the toolchain ---------------------------------------------------------------------------------------
case ":$PATH:" in *":$HOME/.cargo/bin:"*) ;; *) [ -d "$HOME/.cargo/bin" ] && PATH="$HOME/.cargo/bin:$PATH" ;; esac
export PATH
for t in dpkg-buildpackage dh; do
    command -v "$t" >/dev/null 2>&1 || die "$t is missing. Needed for the package: sudo forge install dpkg-dev debhelper"
done

BIN="${PARALLAX_NATIVE_BIN:-}"
if [ -z "$BIN" ]; then
    command -v cargo >/dev/null 2>&1 || die "cargo is missing (rustup; Debian 13's own Rust, 1.85, is too old)"
    minor="$(cargo --version | sed -n 's/^cargo 1\.\([0-9]*\).*/\1/p')"
    [ -n "$minor" ] && [ "$minor" -ge 89 ] || die "Rust 1.89 or newer is needed (Cargo.lock); this is: $(cargo --version). With 1.94 or newer the capture menu's text reader is built in (default features)."
    export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/parallax_target_release}"
    export CARGO_HTTP_MULTIPLEXING=false
    BIN="$CARGO_TARGET_DIR/release/parallax-bar"
    if [ "$mode" = build ]; then
        say "building the shell: release, --locked, default features, -j${JOBS:-1}, lowest priority (see the header of this script for the time)"
        (cd parallax/native/bar && nice -n 19 cargo build --release --locked -j"${JOBS:-1}") || die "the build failed"
        say "building the Store's root helper (no dependencies: a few seconds)"
        (cd parallax/native/store-helper && nice -n 19 cargo build --release --locked -j"${JOBS:-1}") || die "the helper's build failed"
        export PARALLAX_STORE_HELPER_BIN="$CARGO_TARGET_DIR/release/parallax-store-helper"
    else
        say "using the build there is: $BIN"
    fi
fi
[ -x "$BIN" ] || die "no shell binary at $BIN"
# (the installer asks the same of a binary it is given: 0 or 1 is the program's own answer, more is it failing)
"$BIN" check --json >/dev/null 2>&1; rc=$?
[ "$rc" -le 1 ] || die "$BIN doesn't run here (check --json answered $rc)"
say "shell: $BIN ($(du -h "$BIN" | cut -f1))"

# --- licences of the crates inside it -------------------------------------------------------------------------
if [ -z "${PARALLAX_NATIVE_BIN:-}" ]; then
    python3 -I scripts/crate-licenses.py || say "the crates' licence list couldn't be made (not fatal: the package then lacks third-party-crates.txt)"
fi

# --- the package ----------------------------------------------------------------------------------------------
version="$(tr -d '[:space:]' < parallax/version.txt)"
say "the package: parallax $version"
export PARALLAX_NATIVE_BIN="$BIN"
export PARALLAX_RELEASE_URL="${PARALLAX_RELEASE_URL:-https://github.com/noxilith/Parallax/releases/latest/download}"
# (the Store's curated list: empty unless the packager says; docs/STORE.md section 6.3)
export PARALLAX_STORE_URL="${PARALLAX_STORE_URL:-}"
[ -n "$PARALLAX_RELEASE_URL" ] || say "PARALLAX_RELEASE_URL is not set: the package will not know where its own updates are"
# (-d: the build dependencies are for building the shell, which was done above; -b: the binary package only)
dpkg-buildpackage -b -us -uc -d >/dev/null || die "dpkg-buildpackage failed (run it without >/dev/null to see why)"
# (dpkg-buildpackage leaves the .deb in the folder above the tree)
mkdir -p dist
deb="$(ls -t ../parallax_"${version}"_*.deb 2>/dev/null | head -n 1)"
[ -n "$deb" ] || die "no .deb was made"
mv -f "$deb" dist/ && deb="dist/$(basename "$deb")"
mv -f ../parallax_"${version}"_*.buildinfo ../parallax_"${version}"_*.changes dist/ 2>/dev/null || true
say "made $deb ($(du -h "$deb" | cut -f1))"
sha256sum "$deb"
say "control:"; dpkg-deb -I "$deb" | sed -n '/^ Package:/,/^ Description:/p' | head -n 30
say "members: $(ar t "$deb" | tr '\n' ' ')"
say "to publish it: docs/RELEASING.md (scripts/make-release.sh writes the manifest). To try it on SingularitySYS:  sudo forge --yes install ./$deb"
