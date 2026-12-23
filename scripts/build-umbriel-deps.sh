#!/usr/bin/env bash
# Builds, from pinned source archives, the libraries Umbriel needs that Debian 13 (trixie) has too
# old (packaging/umbriel-deps.lock says which and why) into ONE prefix, so the release workflow can
# build Umbriel against them and bundle the .so files it needs in the tarball.
#
#   scripts/build-umbriel-deps.sh [--prefix /opt/umbriel-deps] [--work DIR] [--licences DIR]
#                                 [--lock FILE] [--only NAME[,NAME...]]
#                                 [--list | --dry-run | --verify-only]
#
#   --prefix       where everything is installed (default /opt/umbriel-deps; libraries go to lib/,
#                  pkg-config files to lib/pkgconfig and share/pkgconfig)
#   --work         scratch folder for downloads, sources and builds (default: a new temporary one)
#   --licences     copy each library's licence text here (as NAME-VERSION-FILE), plus DEPENDENCIES.txt
#                  (what was built, from which archive, with which sha256): the packer puts them into
#                  the tarball's licenses/ (make-umbriel-release.sh --licence-dir)
#   --list         print the lock file's entries and exit
#   --dry-run      print what would be fetched and with which Meson options; touch nothing
#   --verify-only  download every archive and check its sha256; build nothing
#
# Every archive is fetched over https only and its sha256 is checked against the lock file BEFORE it
# is unpacked: a mismatch stops the build. Nothing is built from a branch, a "latest" or a submodule,
# and Meson is told not to download anything (--wrap-mode=nodownload).
#
# The relocation problem (docs/UMBRIEL_RELEASES.md): the tarball is unpacked at a folder the user's
# updater chooses, so nothing built here may keep a path into this prefix. The libraries carry no
# rpath of their own that matters (the packer sets $ORIGIN-relative runpaths and checks them). The
# one library that compiles in a data directory, libinput (its device quirks files), is configured
# with the build's placeholder prefix for that directory, so the updater's relocation rewrites it
# like Umbriel's own; its quirks files are collected under PREFIX/bundled-data/ for the packer
# (--bundle-data). The others that name paths are pointed at the system's: libxkbcommon at
# /usr/share/X11/xkb, /usr/share/X11/locale and /etc/xkb, wlroots' cursor search at /usr/share/icons.
#
# Needs: bash, curl, tar, sha256sum, meson, ninja, a C compiler, and the -dev packages of what these
# libraries need from Debian (the workflow's first step installs them).
set -euo pipefail
export LC_ALL=C

here=$(cd "$(dirname "$0")" && pwd)
lock="$here/../packaging/umbriel-deps.lock"
prefix=/opt/umbriel-deps
work="" licences="" only="" mode=build

die() { printf 'build-umbriel-deps: %s\n' "$*" >&2; exit 1; }
say() { printf '\n== %s\n' "$*"; }

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix) prefix=${2:?}; shift 2 ;;
        --work) work=${2:?}; shift 2 ;;
        --licences) licences=${2:?}; shift 2 ;;
        --lock) lock=${2:?}; shift 2 ;;
        --only) only=${2:?}; shift 2 ;;
        --list) mode=list; shift ;;
        --dry-run) mode=dry; shift ;;
        --verify-only) mode=verify; shift ;;
        -h | --help) sed -n '2,/^set -euo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) die "unknown option: $1 (try --help)" ;;
    esac
done
[ -f "$lock" ] || die "no lock file: $lock"
case "$prefix" in /*) ;; *) die "--prefix must be an absolute path" ;; esac

placeholder=$(sh "$here/make-umbriel-release.sh" --print-placeholder)
[ -n "$placeholder" ] || die "could not read the placeholder prefix from make-umbriel-release.sh"

# --- the lock file ---------------------------------------------------------------------------------
NAMES=() VERSIONS=() SHAS=() URLS=() LICS=()
while read -r name version sha url lic extra; do
    case "$name" in "" | "#"*) continue ;; esac
    [ -z "${extra:-}" ] && [ -n "$lic" ] || die "$lock: bad line for '$name' (want: name version sha256 url licence-file)"
    case "$name" in *[!a-z0-9-]*) die "$lock: bad name '$name'" ;; esac
    case "$version" in *[!0-9A-Za-z.]* | "") die "$lock: bad version '$version' for $name" ;; esac
    [[ "$sha" =~ ^[0-9a-f]{64}$ ]] || die "$lock: $name's sha256 is not 64 lower-case hex digits: '$sha'"
    case "$url" in https://*) ;; *) [ "${DEPS_CURL_PROTO:-=https}" = "=https" ] && die "$lock: $name's url is not https: $url" ;; esac
    case "$url" in *[[:space:]]*) die "$lock: $name's url has a space" ;; esac
    NAMES+=("$name"); VERSIONS+=("$version"); SHAS+=("$sha"); URLS+=("$url"); LICS+=("$lic")
done < "$lock"
[ "${#NAMES[@]}" -gt 0 ] || die "$lock has no entries"

wanted() { # is $1 selected by --only?
    [ -z "$only" ] && return 0
    case ",$only," in *",$1,"*) return 0 ;; esac
    return 1
}

if [ "$mode" = list ]; then
    for i in "${!NAMES[@]}"; do printf '%-18s %-9s %s  %s\n' "${NAMES[$i]}" "${VERSIONS[$i]}" "${SHAS[$i]}" "${URLS[$i]}"; done
    exit 0
fi

# --- what each library is configured with --------------------------------------------------------------
# (the common options are in build_one; OPTS is this library's own, as one Meson argument per element)
OPTS=()
options_for() {
    OPTS=()
    case "$1" in
        wayland)
            # (icon_directory: libwayland-cursor compiles in prefix/share/icons otherwise; the system's is meant)
            OPTS=(-Dlibraries=true -Dscanner=true -Dtests=false -Ddocumentation=false -Ddtd_validation=false
                  -Dicon_directory=/usr/share/icons) ;;
        wayland-protocols)
            OPTS=(-Dtests=false) ;;
        libdrm)
            # (only the core library: the vendor ones Mesa has its own copies of, on the user's system)
            OPTS=(-Dintel=disabled -Dradeon=disabled -Damdgpu=disabled -Dnouveau=disabled -Dvmwgfx=disabled
                  -Dfreedreno=disabled -Dvc4=disabled -Detnaviv=disabled -Dexynos=disabled -Domap=disabled -Dtegra=disabled
                  -Dcairo-tests=disabled -Dman-pages=disabled -Dvalgrind=disabled -Dtests=false -Dinstall-test-programs=false -Dudev=false) ;;
        pixman)
            # (no OpenMP: it would add libgomp to what the system must have; no demos or tests)
            OPTS=(-Dopenmp=disabled -Dlibpng=disabled -Dgtk=disabled -Dtests=disabled -Ddemos=disabled) ;;
        libxkbcommon)
            # (the keymap data is the system's, not ours: these paths are compiled in)
            OPTS=(-Denable-tools=false -Denable-x11=false -Denable-wayland=false -Denable-xkbregistry=false -Denable-docs=false
                  -Denable-bash-completion=false
                  -Dxkb-config-root=/usr/share/X11/xkb -Dxkb-config-extra-path=/etc/xkb -Dx-locale-root=/usr/share/X11/locale) ;;
        libinput)
            # (datadir is the placeholder-prefixed folder the quirks files are read from: see the header.
            # sysconfdir is the system's /etc, where a user's local-overrides.quirks belongs)
            OPTS=(-Dlibwacom=true -Dmtdev=true -Ddebug-gui=false -Dtests=false -Dinstall-tests=false -Ddocumentation=false
                  "--datadir=$placeholder/share" --sysconfdir=/etc) ;;
        libdisplay-info)
            OPTS=() ;;
        wlroots)
            # (the same set Umbriel's PACKAGING.md asks of it: session, libinput, DRM and Xwayland; the GLES2 renderer)
            # (the commas are inside Meson array values, not array separators)
            # shellcheck disable=SC2054
            OPTS=(-Dexamples=false -Dwerror=false -Dbackends=drm,libinput -Dxwayland=enabled -Drenderers=gles2
                  -Dallocators=gbm,udmabuf -Dsession=enabled -Dcolor-management=enabled -Dlibliftoff=enabled
                  -Dxcb-errors=disabled -Dicon_directory=/usr/share/icons) ;;
        *) die "no build recipe for '$1': add one to options_for in $0" ;;
    esac
}

# --- steps ---------------------------------------------------------------------------------------------
fetch() { # url, destination
    local proto="${DEPS_CURL_PROTO:-=https}"   # (=https always; the tests of this script say =file)
    curl --fail --silent --show-error --location --retry 3 --retry-delay 5 \
         --proto "$proto" --proto-redir "$proto" --output "$2" "$1"
}

check_sha() { # file, expected, name
    local got
    got=$(sha256sum "$1" | cut -d' ' -f1)
    [ "$got" = "$2" ] || die "$3: the downloaded archive's sha256 is $got, the lock file says $2. Not building. (Either the source changed, which needs a person to look at it, or the pin is stale.)"
}

take_licence() { # source tree, spec, name, version
    local src=$1 spec=$2 name=$3 version=$4 out
    [ -n "$licences" ] || return 0
    mkdir -p "$licences"
    case "$spec" in
        @*)
            out="$licences/$name-$version-LICENSE.txt"
            [ -f "$src/${spec#@}" ] || die "$name: no ${spec#@} to take the licence from"
            # (the second comment block of the file: the permission notice, the comment marks removed)
            awk '/^\/\*/ { n++ } n == 2 { print } n == 2 && /\*\// { exit }' "$src/${spec#@}" \
                | sed -e 's,^/\*[*]*,,' -e 's,^ \*/$,,' -e 's,^ \* ,,' -e 's,^ \*$,,' > "$out"
            [ -s "$out" ] || die "$name: ${spec#@} has no second comment block for the licence"
            ;;
        *)
            [ -f "$src/$spec" ] || die "$name: no $spec in the archive (the lock file names it as the licence)"
            cp "$src/$spec" "$licences/$name-$version-$(basename "$spec")"
            ;;
    esac
}

build_one() { # index
    local i=$1 name version sha url lic tarball src bld stage
    name=${NAMES[$i]} version=${VERSIONS[$i]} sha=${SHAS[$i]} url=${URLS[$i]} lic=${LICS[$i]}
    say "$name $version"
    tarball="$work/dl/$name-$version.archive"
    mkdir -p "$work/dl"
    if [ ! -f "$tarball" ]; then
        fetch "$url" "$tarball.part" || die "$name: could not fetch $url"
        mv "$tarball.part" "$tarball"
    fi
    check_sha "$tarball" "$sha" "$name"
    echo "sha256 ok: $sha"
    [ "$mode" = verify ] && return 0

    src="$work/src/$name-$version"
    rm -rf "$src"; mkdir -p "$src"
    tar -xf "$tarball" -C "$src" --strip-components=1
    take_licence "$src" "$lic" "$name" "$version"

    options_for "$name"
    bld="$work/build/$name"
    stage="$work/stage/$name"
    rm -rf "$bld" "$stage"; mkdir -p "$stage"
    # (no build path in what is built: file names in __FILE__ and in debug info are made relative, the prefix
    # is named by a fixed word, and what is installed is stripped; the packer strips again and checks)
    local pm="-ffile-prefix-map=$src=. -ffile-prefix-map=$bld=. -ffile-prefix-map=$prefix=/umbriel-deps-prefix"
    CFLAGS="$pm ${CFLAGS:-}" CXXFLAGS="$pm ${CXXFLAGS:-}" \
    meson setup "$bld" "$src" --buildtype=release "--prefix=$prefix" --libdir=lib --wrap-mode=nodownload \
        -Dwarning_level=0 -Dstrip=true "${OPTS[@]}"
    meson compile -C "$bld"
    DESTDIR="$stage" meson install -C "$bld" --no-rebuild

    # (what went under the prefix is merged into it; what a library put at the placeholder prefix is
    # data for the tarball, kept apart under bundled-data/)
    [ -d "$stage$prefix" ] || die "$name installed nothing under $prefix"
    mkdir -p "$prefix"
    cp -a "$stage$prefix/." "$prefix/"
    if [ -d "$stage$placeholder" ]; then
        mkdir -p "$prefix/bundled-data"
        cp -a "$stage$placeholder/." "$prefix/bundled-data/"
    fi
    # (collected whole and cut with bash: a `| head` here dies of SIGPIPE under pipefail exactly when there are many)
    strays=()
    mapfile -t strays < <(cd "$stage" && find . \( -type f -o -type l \) ! -path ".$prefix/*" ! -path ".$placeholder/*")
    if [ "${#strays[@]}" -gt 0 ]; then
        echo "  (installed outside the prefix and dropped: ${#strays[@]} file(s), the first 20: ${strays[*]:0:20})"
    fi
    printf '%s %s %s %s\n' "$name" "$version" "$sha" "$url" >> "$work/DEPENDENCIES.txt"
}

# --- run ------------------------------------------------------------------------------------------------
if [ "$mode" = dry ]; then
    echo "prefix:      $prefix"
    echo "placeholder: $placeholder"
    for i in "${!NAMES[@]}"; do
        wanted "${NAMES[$i]}" || continue
        options_for "${NAMES[$i]}"
        printf '\n%s %s\n  fetch  %s\n  sha256 %s\n  licence %s\n  meson  --buildtype=release --prefix=%s --libdir=lib --wrap-mode=nodownload -Dwarning_level=0' \
            "${NAMES[$i]}" "${VERSIONS[$i]}" "${URLS[$i]}" "${SHAS[$i]}" "${LICS[$i]}" "$prefix"
        printf ' %s' "${OPTS[@]}"
        printf '\n'
    done
    exit 0
fi

command -v curl >/dev/null || die "curl is missing"
command -v sha256sum >/dev/null || die "sha256sum is missing"
if [ "$mode" = build ]; then
    command -v meson >/dev/null || die "meson is missing"
    command -v ninja >/dev/null || die "ninja is missing"
fi
if [ -z "$work" ]; then work=$(mktemp -d); fi
mkdir -p "$work"
: > "$work/DEPENDENCIES.txt"

# the libraries built so far are found by the ones after them
export PKG_CONFIG_PATH="$prefix/lib/pkgconfig:$prefix/share/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
export PATH="$prefix/bin:$PATH"
export LD_LIBRARY_PATH="$prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

for i in "${!NAMES[@]}"; do
    wanted "${NAMES[$i]}" || continue
    build_one "$i"
done

if [ "$mode" = build ] && [ -n "$licences" ]; then
    mkdir -p "$licences"
    {
        echo "Libraries built from source for this Umbriel release (scripts/build-umbriel-deps.sh,"
        echo "packaging/umbriel-deps.lock): name, version, sha256 of the source archive, where it came from."
        cat "$work/DEPENDENCIES.txt"
    } > "$licences/DEPENDENCIES.txt"
fi
say "done ($mode): ${#NAMES[@]} entries in $lock, prefix $prefix"
