#!/bin/sh
# Builds the parallax .deb inside a debian:trixie container (see .github/workflows/release-deb.yml).
#   usage: packaging/build-deb.sh <version>      (run as root, from the repository root)
# Everything lands under /opt/parallax: trixie's wayland, wayland-protocols, libdrm, libxkbcommon, libinput and
# libdisplay-info are too old for Umbriel 1.1, and wlroots 0.20 is not packaged at all, so they are built from pinned
# release tarballs into the same prefix and bundled in /opt/parallax/lib (found through an RPATH).
set -eu

VERSION=${1:?usage: build-deb.sh <version>}
PREFIX=/opt/parallax
ROOT=$(pwd)
WORK=${WORK:-/tmp/parallax-build}
STAGE=$WORK/stage
OUT=${OUT:-$ROOT/dist}
JOBS=$(nproc)
DEB=parallax_${VERSION}_amd64.deb

rm -rf "$WORK" "$OUT"
mkdir -p "$WORK/src" "$STAGE" "$OUT"

export PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig:$PREFIX/share/pkgconfig"
export PATH="$PREFIX/bin:$PATH"
export LDFLAGS="-Wl,-rpath,$PREFIX/lib"
export CC=gcc CXX=g++

# ---------------------------------------------------------------------------------------------------------------------
# Bundled dependencies: name, version, URL, sha256 (checked), strip-components handled by tar --strip-components=1
fetch() { # name url sha256
    f=$WORK/src/$1.tar
    curl -fsSL --retry 3 -o "$f" "$2"
    echo "$3  $f" | sha256sum -c -
    mkdir -p "$WORK/src/$1"
    tar -xf "$f" -C "$WORK/src/$1" --strip-components=1
    # keep the license texts for the package
    mkdir -p "$STAGE/usr/share/doc/parallax/licenses/$1"
    for l in COPYING LICENSE LICENSE.md LICENSE.txt; do
        [ -f "$WORK/src/$1/$l" ] && cp "$WORK/src/$1/$l" "$STAGE/usr/share/doc/parallax/licenses/$1/$l"
    done
    return 0
}

mbuild() { # name meson-args...
    name=$1; shift
    meson setup "$WORK/build-$name" "$WORK/src/$name" --prefix="$PREFIX" --libdir=lib --buildtype=release "$@"
    ninja -C "$WORK/build-$name" -j"$JOBS"
    ninja -C "$WORK/build-$name" install
}

fetch wayland-1.24.0 https://gitlab.freedesktop.org/wayland/wayland/-/releases/1.24.0/downloads/wayland-1.24.0.tar.xz \
    82892487a01ad67b334eca83b54317a7c86a03a89cfadacfef5211f11a5d0536
mbuild wayland-1.24.0 -Ddocumentation=false -Dtests=false -Ddtd_validation=false

fetch wayland-protocols-1.47 https://gitlab.freedesktop.org/wayland/wayland-protocols/-/releases/1.47/downloads/wayland-protocols-1.47.tar.xz \
    5fd4349bcbc9bab9a46f8cf77d1f434296a7a052c87440a094f63fcf62a58e20
mbuild wayland-protocols-1.47 -Dtests=false

fetch libdrm-2.4.129 https://dri.freedesktop.org/libdrm/libdrm-2.4.129.tar.xz \
    5978183f978d697e26a50ba066174964efb0ab97caa1ecaa1b861fbe5ddf77dc
# only libdrm.so.2 itself: the GPU-specific helper libraries come from the system's mesa
mbuild libdrm-2.4.129 -Dintel=disabled -Dradeon=disabled -Damdgpu=disabled -Dnouveau=disabled -Dvmwgfx=disabled \
    -Dfreedreno=disabled -Dvc4=disabled -Detnaviv=disabled -Dexynos=disabled -Domap=disabled -Dtegra=disabled \
    -Dcairo-tests=disabled -Dman-pages=disabled -Dvalgrind=disabled -Dtests=false

fetch libxkbcommon-1.10.0 https://github.com/xkbcommon/libxkbcommon/archive/refs/tags/xkbcommon-1.10.0.tar.gz \
    0427585a4d6ca17c9fc1ac4b539bf303348e9080af70c5ea402503bc370a9631
mbuild libxkbcommon-1.10.0 -Denable-docs=false -Denable-tools=false -Denable-x11=false -Denable-wayland=false \
    -Denable-xkbregistry=false -Denable-bash-completion=false

fetch libinput-1.29.0 https://gitlab.freedesktop.org/libinput/libinput/-/archive/1.29.0/libinput-1.29.0.tar.gz \
    ec71f6ec6632108a62756f49d86e864494108e70cf670e85f8b7579e970e152c
mbuild libinput-1.29.0 -Dlibwacom=true -Ddebug-gui=false -Dtests=false -Ddocumentation=false

fetch libdisplay-info-0.3.0 https://gitlab.freedesktop.org/emersion/libdisplay-info/-/releases/0.3.0/downloads/libdisplay-info-0.3.0.tar.xz \
    6ae77cd937f9cf7d1321d35c116062c4911e8447010a6a713ac4286f7a9d5987
mbuild libdisplay-info-0.3.0

fetch pixman-0.46.4 https://xorg.freedesktop.org/releases/individual/lib/pixman-0.46.4.tar.xz \
    a098c33924754ad43f981b740f6d576c70f9ed1006e12221b1845431ebce1239
mbuild pixman-0.46.4 -Dtests=disabled -Ddemos=disabled -Dgtk=disabled -Dlibpng=disabled

fetch wlroots-0.20.1 https://gitlab.freedesktop.org/wlroots/wlroots/-/releases/0.20.1/downloads/wlroots-0.20.1.tar.gz \
    a8541187baecaa2620938afacde88266cb7efa5928cb09d579d8efb07bc4901b
mbuild wlroots-0.20.1 -Dexamples=false -Dxwayland=enabled -Drenderers=gles2

# ---------------------------------------------------------------------------------------------------------------------
# Umbriel and Noctalia, installed straight to their final prefix (their data directories are compiled in)
meson setup "$WORK/build-umbriel" "$ROOT/umbriel" --prefix="$PREFIX" --libdir=lib --buildtype=release \
    -Db_lto=false -Dwerror=false -Dinit=none -Dtests=disabled
ninja -C "$WORK/build-umbriel" -j"$JOBS"
DESTDIR="$STAGE" meson install -C "$WORK/build-umbriel" --no-rebuild

meson setup "$WORK/build-noctalia" "$ROOT/noctalia" --prefix="$PREFIX" --libdir=lib --buildtype=release \
    -Db_lto=false -Dtests=disabled
ninja -C "$WORK/build-noctalia" -j"$JOBS"
DESTDIR="$STAGE" meson install -C "$WORK/build-noctalia" --no-rebuild

meson setup "$WORK/build-greeter" "$ROOT/noctalia-greeter" --prefix="$PREFIX" --libdir=lib --buildtype=release \
    -Db_lto=false
ninja -C "$WORK/build-greeter" -j"$JOBS"
DESTDIR="$STAGE" meson install -C "$WORK/build-greeter" --no-rebuild

# bundled runtime libraries (the dependencies above; development files stay out of the package)
mkdir -p "$STAGE$PREFIX/lib"
cp -a "$PREFIX"/lib/*.so* "$STAGE$PREFIX/lib/"

# ---------------------------------------------------------------------------------------------------------------------
# Parallax files
install -D -m 0644 "$ROOT/umbriel/examples/config.toml" "$WORK/umbriel.toml.in"
awk '
    /^\[include.optional\]/ { opt = 1 }
    opt && /^files = \[\]/ { print "files = [\"noctalia.toml\"]"; opt = 0; done = 1; next }
    { print }
    END { if (!done) exit 1 }
' "$WORK/umbriel.toml.in" > "$WORK/umbriel.toml"
install -D -m 0644 "$WORK/umbriel.toml" "$STAGE$PREFIX/share/parallax/umbriel.toml"
install -D -m 0755 "$ROOT/packaging/parallax-session" "$STAGE/usr/bin/parallax-session"
install -D -m 0644 "$ROOT/packaging/parallax.desktop" "$STAGE/usr/share/wayland-sessions/parallax.desktop"
install -D -m 0644 "$ROOT/packaging/README.Debian" "$STAGE/usr/share/doc/parallax/README.Debian"
install -D -m 0644 "$ROOT/packaging/copyright" "$STAGE/usr/share/doc/parallax/copyright"
install -D -m 0644 "$ROOT/umbriel/LICENSE" "$STAGE/usr/share/doc/parallax/licenses/umbriel/LICENSE"
install -D -m 0644 "$ROOT/umbriel/umbrielfx/LICENSE" "$STAGE/usr/share/doc/parallax/licenses/umbrielfx/LICENSE"
install -D -m 0644 "$ROOT/noctalia/LICENSE" "$STAGE/usr/share/doc/parallax/licenses/noctalia/LICENSE"
install -D -m 0644 "$ROOT/noctalia/CREDITS.md" "$STAGE/usr/share/doc/parallax/licenses/noctalia/CREDITS.md"
install -D -m 0644 "$ROOT/noctalia/third_party/luau/LICENSE.txt" "$STAGE/usr/share/doc/parallax/licenses/luau/LICENSE.txt"
install -D -m 0644 "$ROOT/noctalia/lib/third_party/wuffs/LICENSE-MIT" "$STAGE/usr/share/doc/parallax/licenses/wuffs/LICENSE-MIT"
install -D -m 0644 "$ROOT/noctalia/lib/third_party/wuffs/LICENSE-APACHE" "$STAGE/usr/share/doc/parallax/licenses/wuffs/LICENSE-APACHE"
for f in "$ROOT"/noctalia/lib/assets/fonts/*-license.txt; do
    install -D -m 0644 "$f" "$STAGE/usr/share/doc/parallax/licenses/icons/$(basename "$f")"
done
install -D -m 0644 "$ROOT/noctalia-greeter/LICENSE" "$STAGE/usr/share/doc/parallax/licenses/noctalia-greeter/LICENSE"
install -D -m 0644 "$ROOT/LICENSE" "$STAGE/usr/share/doc/parallax/licenses/parallax/LICENSE"
install -D -m 0644 "$ROOT/KEYBINDS.md" "$STAGE/usr/share/doc/parallax/KEYBINDS.md"

# command-line entry points and the launcher entries Noctalia ships
mkdir -p "$STAGE/usr/bin"
ln -s "$PREFIX/bin/umbriel" "$STAGE/usr/bin/umbriel"
ln -s "$PREFIX/bin/noctalia" "$STAGE/usr/bin/noctalia"
# login screen (greetd command: /usr/bin/noctalia-greeter-session) and the files the system looks up outside /opt
for b in noctalia-greeter noctalia-greeter-session noctalia-greeter-apply-appearance noctalia-greeter-print-greetd-config; do
    [ -e "$STAGE$PREFIX/bin/$b" ] && ln -s "$PREFIX/bin/$b" "$STAGE/usr/bin/$b"
done
for f in "$STAGE$PREFIX"/share/polkit-1/actions/*; do
    [ -e "$f" ] || continue
    mkdir -p "$STAGE/usr/share/polkit-1/actions"
    ln -s "$PREFIX/share/polkit-1/actions/$(basename "$f")" "$STAGE/usr/share/polkit-1/actions/$(basename "$f")"
done
for f in "$STAGE$PREFIX"/lib/tmpfiles.d/*; do
    [ -e "$f" ] || continue
    mkdir -p "$STAGE/usr/lib/tmpfiles.d"
    ln -s "$PREFIX/lib/tmpfiles.d/$(basename "$f")" "$STAGE/usr/lib/tmpfiles.d/$(basename "$f")"
done
if [ -f "$STAGE$PREFIX/share/applications/dev.noctalia.Noctalia.desktop" ]; then
    mkdir -p "$STAGE/usr/share/applications"
    for d in "$STAGE$PREFIX"/share/applications/*.desktop; do
        ln -s "$PREFIX/share/applications/$(basename "$d")" "$STAGE/usr/share/applications/$(basename "$d")"
    done
fi
if [ -f "$STAGE$PREFIX/share/icons/hicolor/scalable/apps/noctalia.svg" ]; then
    mkdir -p "$STAGE/usr/share/icons/hicolor/scalable/apps"
    ln -s "$PREFIX/share/icons/hicolor/scalable/apps/noctalia.svg" "$STAGE/usr/share/icons/hicolor/scalable/apps/noctalia.svg"
fi
if [ -f "$STAGE$PREFIX/share/icons/hicolor/scalable/apps/parallax.svg" ]; then
    mkdir -p "$STAGE/usr/share/icons/hicolor/scalable/apps"
    ln -s "$PREFIX/share/icons/hicolor/scalable/apps/parallax.svg" "$STAGE/usr/share/icons/hicolor/scalable/apps/parallax.svg"
fi

# shell completions, generated from the freshly built binaries (they run here: the libraries are installed in $PREFIX)
umb=$STAGE$PREFIX/bin/umbriel
noc=$STAGE$PREFIX/bin/noctalia
for sh_dir in bash:share/bash-completion/completions zsh:share/zsh/vendor-completions fish:share/fish/vendor_completions.d; do
    s=${sh_dir%%:*}; d=${sh_dir#*:}
    case $s in bash) un=umbriel; nn=noctalia;; zsh) un=_umbriel; nn=_noctalia;; fish) un=umbriel.fish; nn=noctalia.fish;; esac
    mkdir -p "$STAGE/usr/$d"
    "$umb" completions "$s" > "$STAGE/usr/$d/$un" || { echo "warning: umbriel completions $s failed"; rm -f "$STAGE/usr/$d/$un"; }
    "$noc" completions "$s" > "$STAGE/usr/$d/$nn" || { echo "warning: noctalia completions $s failed"; rm -f "$STAGE/usr/$d/$nn"; }
done

# ---------------------------------------------------------------------------------------------------------------------
# Sanity: every ELF finds its libraries; RPATH points at the bundle
find "$STAGE$PREFIX" -type f \( -name '*.so*' -o -perm -u+x \) | while read -r f; do
    file -b "$f" | grep -q '^ELF' || continue
    strip --strip-unneeded "$f" 2>/dev/null || true
done
for b in "$umb" "$noc"; do
    readelf -d "$b" | grep -E 'RPATH|RUNPATH' | grep -q "$PREFIX/lib" || { echo "no rpath in $b"; exit 1; }
    if ldd "$b" | grep 'not found'; then echo "unresolved libraries in $b"; exit 1; fi
done
echo "--- libraries resolved from $PREFIX/lib:"; ldd "$umb" "$noc" | grep "$PREFIX/lib" | sort -u

# ---------------------------------------------------------------------------------------------------------------------
# Runtime dependencies from the binaries and bundled libraries, minus the bundled libraries themselves
mkdir -p "$WORK/shl/debian"
: > "$WORK/shl/debian/control"
elfs=""
for f in $(find "$STAGE$PREFIX" -type f \( -name '*.so*' -o -perm -u+x \)); do
    file -b "$f" | grep -q '^ELF' && elfs="$elfs -e$f"
done
shl=$(cd "$WORK/shl" && dpkg-shlibdeps -O --ignore-missing-info $elfs 2>"$WORK/shlibdeps.log" | sed -n 's/^shlibs:Depends=//p') || { cat "$WORK/shlibdeps.log"; exit 1; }
cat "$WORK/shlibdeps.log" || true
[ -n "$shl" ] || { echo "dpkg-shlibdeps produced nothing"; exit 1; }
echo "shlibs: $shl"

depends="$shl, xkb-data, fontconfig, default-dbus-session-bus | dbus-session-bus, libpam-runtime"
recommends="greetd, kitty, fprintd, libpam-fprintd, xwayland, pipewire, pipewire-pulse, wireplumber, foot, polkitd, xdg-desktop-portal, xdg-desktop-portal-gtk, xdg-desktop-portal-wlr, fonts-dejavu-core, fonts-noto-color-emoji, adwaita-icon-theme, librsvg2-common, libgl1-mesa-dri, libheif1, git, upower, power-profiles-daemon, sound-theme-freedesktop, gnome-keyring, dbus-user-session, wl-clipboard"

mkdir -p "$STAGE/DEBIAN"
isize=$(du -sk "$STAGE" | cut -f1)
cat > "$STAGE/DEBIAN/control" <<CTL
Package: parallax
Version: $VERSION
Architecture: amd64
Maintainer: noxilith <noreply@users.noreply.github.com>
Section: x11
Priority: optional
Installed-Size: $isize
Depends: $depends
Recommends: $recommends
Homepage: https://github.com/noxilith/Parallax
Description: Parallax desktop: Umbriel Wayland compositor and Noctalia shell
 Parallax is the desktop of SingularitySYS: the Umbriel Wayland compositor
 (built on wlroots) and the Noctalia desktop shell (bar, launcher, control
 center, notifications, lock screen), with a floating window layout and
 compositor settings in the shell, and the Noctalia Greeter login screen for
 greetd (noctalia-greeter-session). All three are forks of work by the Noctalia
 project (MIT licence).
 .
 Installs to /opt/parallax together with the newer libraries it needs
 (wlroots 0.20, wayland 1.24, wayland-protocols 1.47, libinput 1.29,
 libxkbcommon 1.10, libdrm, libdisplay-info) and adds a "Parallax" Wayland
 session (parallax-session) for greetd, gdm, sddm and other login managers.
CTL
(cd "$STAGE" && find . -type f ! -path './DEBIAN/*' -printf '%P\0' | sort -z | xargs -0 md5sum) > "$STAGE/DEBIAN/md5sums"

find "$STAGE" -type d -exec chmod 0755 {} +
find "$STAGE" -type f ! -perm -u+x -exec chmod 0644 {} +
find "$STAGE" -type f -perm -u+x -exec chmod 0755 {} +
chmod 0644 "$STAGE/DEBIAN/control" "$STAGE/DEBIAN/md5sums"

dpkg-deb --root-owner-group -Zxz -b "$STAGE" "$OUT/$DEB"
dpkg-deb -I "$OUT/$DEB"
dpkg-deb -c "$OUT/$DEB" | grep -v '/licenses/' | head -n 80
(cd "$OUT" && sha256sum "$DEB" > "$DEB.sha256" && cat "$DEB.sha256")
