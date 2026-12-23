#!/bin/sh
# Packs a built Umbriel into the release tarball Parallax's updater installs
# (shell/scripts/umbriel_update.py, docs/UMBRIEL_UPDATER.md).
#
#   make-umbriel-release.sh --stage DIR --version 1.1.0 --source DIR --source-url URL --commit SHA \
#       --out DIR [--bundle-needed LIBDIR]... [--bundle LIBDIR]... [--bundle-data SRC=DEST]...
#       [--licence FILE=NAME]... [--licence-dir DIR] [--forbid STRING]...
#       [--format xz|zst] [--libc-min 2.41] [--no-patchelf] [--no-strip]
#
# --stage          the DESTDIR of `meson install`, built with --prefix=$PLACEHOLDER (below)
# --bundle-needed  a folder holding libraries Debian doesn't have (wlroots 0.20, libinput 1.29 ...):
#                  only the ones bin/umbriel needs, directly or through each other (the NEEDED entries
#                  of the ELF files, looked up in these folders), are copied into lib/
# --bundle         the same, but every shared library of the folder, needed or not
# --bundle-data    a folder or file copied into the tree at DEST (relative), for data a bundled library
#                  compiled a path to (libinput's quirks files); the path in the library is under the
#                  placeholder prefix, so the updater's relocation rewrites it with the rest
# --licence        a licence file of something bundled, kept under licenses/NAME
# --licence-dir    every file of this folder is kept under licenses/
# --forbid         a string that must not occur in any file of the tarball (the build's own prefix, for
#                  one): the packing fails if it does
# --no-strip      keep debug info and symbol tables (the default strips them, `strip --strip-unneeded`, from every
#                  ELF file that has any: a build path is often only there)
# (folders and strings given to the options above must not contain spaces)
#
# Programs and libraries find the bundled libraries through RUNPATH (never DT_RPATH) made only of
# $ORIGIN-relative entries: $ORIGIN/../lib for bin/*, $ORIGIN for lib/*. That survives the relocation,
# which only rewrites the placeholder prefix, because such an entry contains no prefix at all. The
# packing checks it on every ELF file and refuses: an absolute entry, a DT_RPATH, a library of lib/ that
# nothing can find, a --forbid string left in a file.
#
# Output: OUT/umbriel-VERSION-ARCH.tar.xz (one folder, umbriel-VERSION/) and OUT/umbriel-VERSION-ARCH.json
# (what make-umbriel-manifest.sh reads: arch, libc_min, format, size, sha256). libc_min is the newest
# GLIBC_x.y symbol version any file asks for, unless --libc-min says otherwise.
# The tarball holds Umbriel's own licence (MIT) and a SOURCE file naming the tag and commit it was
# built from and where its source is, as the licence and good manners ask.
set -eu

# The prefix the build is configured with. Umbriel compiles its data directory in, so it can't be
# moved after the build; the updater replaces this string by the version's real folder at install
# (umbriel_update.py: PLACEHOLDER; tools/test_umbriel_update.py checks they are the same).
PLACEHOLDER="/parallax-umbriel-prefix-_______________________________________________________________________________________________________________________________________________________________________________________________________________________"

stage='' version='' source='' source_url='' commit='' out='' format=xz libc_min='' patch=1 licence_dir='' strip=1
bundles="" needed_dirs="" licences="" datas="" forbids=""
while [ $# -gt 0 ]; do
    case "$1" in
        --stage) stage=$2; shift 2 ;;
        --version) version=$2; shift 2 ;;
        --source) source=$2; shift 2 ;;
        --source-url) source_url=$2; shift 2 ;;
        --commit) commit=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        --format) format=$2; shift 2 ;;
        --libc-min) libc_min=$2; shift 2 ;;
        --bundle) bundles="$bundles $2"; shift 2 ;;
        --bundle-needed) needed_dirs="$needed_dirs $2"; shift 2 ;;
        --bundle-data) datas="$datas $2"; shift 2 ;;
        --licence) licences="$licences $2"; shift 2 ;;
        --licence-dir) licence_dir=$2; shift 2 ;;
        --forbid) forbids="$forbids $2"; shift 2 ;;
        --no-patchelf) patch=0; shift ;;
        --no-strip) strip=0; shift ;;
        --print-placeholder) printf '%s\n' "$PLACEHOLDER"; exit 0 ;;
        *) echo "make-umbriel-release.sh: unknown option $1" >&2; exit 2 ;;
    esac
done
for v in stage version source source_url commit out; do
    eval "[ -n \"\$$v\" ]" || { echo "make-umbriel-release.sh: --$(echo $v | tr _ -) is required" >&2; exit 2; }
done
case "$version" in *[!0-9A-Za-z.-]* | "") echo "bad version: $version" >&2; exit 2 ;; esac
case "$format" in xz|zst) ;; *) echo "--format is xz or zst" >&2; exit 2 ;; esac
fail() { echo "make-umbriel-release.sh: $*" >&2; exit 1; }
[ -f "$source/LICENSE" ] || fail "no LICENSE in $source: refusing to package without Umbriel's licence"
source=$(cd "$source" && pwd)   # (absolute: the script changes directory below)
mkdir -p "$out"; out=$(cd "$out" && pwd)
[ -z "$licence_dir" ] || { [ -d "$licence_dir" ] || fail "--licence-dir $licence_dir: not a folder"; licence_dir=$(cd "$licence_dir" && pwd); }
tree="$stage$PLACEHOLDER"
[ -x "$tree/bin/umbriel" ] || fail "$tree/bin/umbriel isn't there: was the build configured with --prefix=PLACEHOLDER and installed with DESTDIR?"

here=$(cd "$(dirname "$0")" && pwd)
arch=$(uname -m)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
top="umbriel-$version"
cp -a "$tree" "$work/$top"
cd "$work/$top"

# --- helpers ---------------------------------------------------------------------------------------
is_elf() { [ "$(head -c 4 "$1" 2>/dev/null | od -An -tx1 | tr -d ' \n')" = 7f454c46 ]; }
# the sonames an ELF file lists as NEEDED, one per line
needed_of() { readelf -d "$1" 2>/dev/null | sed -n 's/.*(NEEDED).*\[\(.*\)\].*/\1/p'; }
# the RUNPATH / RPATH entries of an ELF file: lines "RUNPATH a:b:c"
rpath_of() { readelf -d "$1" 2>/dev/null | sed -n 's/.*(\(RPATH\|RUNPATH\)).*\[\(.*\)\].*/\1 \2/p'; }
# the ELF files of bin/ and lib/
elf_files() { find bin lib -maxdepth 1 -type f 2>/dev/null | while read -r f; do is_elf "$f" && echo "$f"; done; }
# where a soname is, among the --bundle-needed folders
find_lib() { for d in $needed_dirs; do [ -e "$d/$1" ] && { echo "$d/$1"; return 0; }; done; return 1; }

# --- what is bundled, with its licence text ------------------------------------------------------------
mkdir -p lib licenses
for d in $bundles; do
    [ -d "$d" ] || fail "--bundle $d: not a folder"
    # (the library files and the links to them, nothing else)
    find "$d" -maxdepth 1 \( -type f -o -type l \) -name '*.so*' -exec cp -a {} lib/ \;
done

if [ -n "$needed_dirs" ]; then
    command -v readelf >/dev/null || fail "readelf is needed (apt install binutils)"
    for d in $needed_dirs; do [ -d "$d" ] || fail "--bundle-needed $d: not a folder"; done
    # (the closure: what the program needs, what those need, ... as far as these folders have the
    # library. A soname they don't have is the system's and is left alone. A library is copied under
    # its soname as a plain file, so no link inside the tree has to point anywhere.)
    changed=1
    while [ "$changed" = 1 ]; do
        changed=0
        for f in $(elf_files); do
            for so in $(needed_of "$f"); do
                [ -e "lib/$so" ] && continue
                src=$(find_lib "$so") || continue
                cp -L "$src" "lib/$so"
                chmod 755 "lib/$so"
                changed=1
            done
        done
    done
fi

for l in $licences; do
    f=${l%%=*}; n=${l#*=}
    [ -f "$f" ] || fail "--licence $f: not a file"
    cp "$f" "licenses/$n"
done
if [ -n "$licence_dir" ]; then
    [ -d "$licence_dir" ] || fail "--licence-dir $licence_dir: not a folder"
    find "$licence_dir" -maxdepth 1 -type f -exec cp {} licenses/ \;
fi
for l in $datas; do
    f=${l%%=*}; n=${l#*=}
    case "$n" in /* | *..*) fail "--bundle-data $l: DEST must be relative and stay inside the tree" ;; esac
    [ -e "$f" ] || fail "--bundle-data $f: not there"
    mkdir -p "$(dirname "$n")"
    cp -a "$f" "$n"
done
rmdir lib 2>/dev/null || true
rmdir licenses 2>/dev/null || true

# debug info and symbol tables out: they carry the build's paths (DW_AT_comp_dir, file names) and nobody
# debugs a release with them. Only what has some, so a stripped file is not touched.
if [ "$strip" = 1 ] && command -v readelf >/dev/null; then
    command -v strip >/dev/null || fail "strip is needed (apt install binutils), or pass --no-strip"
    for f in bin/* lib/*.so*; do
        [ -f "$f" ] && [ ! -L "$f" ] && is_elf "$f" || continue
        if readelf -S -W "$f" 2>/dev/null | grep -qE '\.(debug_|symtab)'; then strip --strip-unneeded "$f"; fi
    done
fi

# programs find their libraries next to them (no root, no ld.so.conf): RUNPATH, $ORIGIN-relative.
# (patchelf turns a DT_RPATH into DT_RUNPATH unless told otherwise.)
if [ "$patch" = 1 ]; then
    command -v patchelf >/dev/null || fail "patchelf is needed (apt install patchelf)"
    for f in bin/*; do
        if [ -f "$f" ] && [ ! -L "$f" ] && is_elf "$f"; then patchelf --set-rpath '$ORIGIN/../lib' "$f"; fi
    done
    if [ -d lib ]; then
        for so in lib/*.so*; do
            if [ ! -L "$so" ] && is_elf "$so"; then patchelf --set-rpath '$ORIGIN' "$so"; fi
        done
    fi
fi

# patchelf writes a new run path and leaves the old one's text in .dynstr, unreferenced: the build prefix is
# then in the file though nothing uses it. Those dead bytes are cleared (scripts/elf-strings.py touches nothing
# that a dynamic entry or symbol names).
if [ -n "$forbids" ] && command -v python3 >/dev/null; then
    for s in $forbids; do
        for f in $(elf_files); do python3 -I "$here/elf-strings.py" scrub "$s" "$f"; done
    done
fi

# --- check what there is: it must survive being moved ---------------------------------------------------
# every ELF file: no DT_RPATH, only $ORIGIN-relative entries, and if it needs a library that is in lib/,
# one of its entries leads there; and none of the strings that must not be left
root=$(pwd -P)
problems=0
bad() { echo "make-umbriel-release.sh: $*" >&2; problems=1; }
files=$(find . -type f | sed 's,^\./,,')
elfs=""
for f in $files; do is_elf "$f" && elfs="$elfs $f"; done
if [ -n "$elfs" ]; then
    command -v readelf >/dev/null || fail "readelf is needed to check the files (apt install binutils)"
    for f in $elfs; do
        entries=$(rpath_of "$f")
        case "$entries" in RPATH*) bad "$f: has DT_RPATH (a RUNPATH is wanted)" ;; esac
        leads=0
        for e in $(printf '%s\n' "$entries" | sed -n 's/^[A-Z]* //p' | tr ':' ' '); do
            case "$e" in
                '$ORIGIN' | '$ORIGIN/'* | '${ORIGIN}' | '${ORIGIN}/'*)
                    rel=${e#'$ORIGIN'}; rel=${rel#'${ORIGIN}'}
                    here=$(cd "$(dirname "$f")$rel" 2>/dev/null && pwd -P) || here=""
                    [ "$here" = "$root/lib" ] && leads=1 ;;
                *) bad "$f: its run path has an entry that is not relative to \$ORIGIN: $e" ;;
            esac
        done
        for so in $(needed_of "$f"); do
            if [ -e "lib/$so" ] && [ "$leads" = 0 ]; then
                bad "$f needs lib/$so but no \$ORIGIN-relative entry of its run path leads to lib/"
                break
            fi
        done
    done
fi
for s in $forbids; do
    hits=$(grep -rlaF -e "$s" . | tr '\n' ' ' || true)
    if [ -n "$hits" ]; then
        bad "the forbidden string $s is in: $hits"
        # (what the next person needs: where in each file, what is around it, and the run path)
        for h in $hits; do
            if is_elf "$h" && command -v python3 >/dev/null; then
                python3 -I "$here/elf-strings.py" explain "$s" "$h" >&2
                echo "  readelf -d $h:" >&2
                readelf -d "$h" 2>/dev/null | grep -E 'RPATH|RUNPATH|NEEDED|SONAME' >&2 || true
            else
                echo "  $h (not an ELF file):" >&2
                grep -aF -e "$s" "$h" | head -n 5 | cut -c1-200 >&2 || true
            fi
        done
    fi
done
[ "$problems" = 0 ] || fail "the tree would not survive being moved (see above); nothing was packed"

# the glibc and libstdc++ versions the files ask for: the manifest says the least glibc that runs it
glibc_need="" glibcxx_need=""
if [ -n "$elfs" ]; then
    syms=$(for f in $elfs; do readelf --dyn-syms -W "$f" 2>/dev/null; done)
    max_ver() { printf '%s\n' "$syms" | grep -o "$1_[0-9][0-9.]*" | sed "s/^$1_//" | sort -t. -k1,1n -k2,2n -k3,3n -u | tail -n 1; }
    glibc_need=$(max_ver GLIBC)
    glibcxx_need=$(max_ver GLIBCXX)
fi

cp "$source/LICENSE" LICENSE
cat > SOURCE <<TXT
Umbriel $version, the Wayland compositor by the Umbriel Authors (noctalia-dev), MIT licence (LICENSE).

Source:  $source_url
Tag:     v$version
Commit:  $commit

This is Umbriel built unchanged from that commit for Parallax, by $(uname -srm) in a Debian
container (Parallax's repository has the release workflow, .github/workflows/umbriel-release.yml,
and scripts/make-umbriel-release.sh, which say how).
The build prefix is a placeholder: Parallax's updater replaces it by this folder's own path when it
installs the release.
Needs at least glibc ${glibc_need:-unknown} and libstdc++ (GLIBCXX) ${glibcxx_need:-unknown} on the system.
lib/ holds the libraries that Debian 13 has too old (licenses/DEPENDENCIES.txt names them, with the
checksums of their sources); everything else is the system's.
TXT

# no setuid bits, no absolute links that leave the tree (the updater refuses both)
find . \( -perm -4000 -o -perm -2000 -o -perm -1000 \) -print | while read -r f; do echo "refusing a set-id file: $f" >&2; exit 1; done
find . -type l | while read -r l; do
    case "$(readlink "$l")" in /*) echo "refusing an absolute link: $l" >&2; exit 1 ;; esac
done

cd "$work"
mkdir -p "$out"
epoch=${SOURCE_DATE_EPOCH:-$(date +%s)}
name="umbriel-$version-$arch"
if [ "$format" = xz ]; then
    tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$epoch" --format=posix --pax-option=delete=atime,delete=ctime -cf - "$top" | xz -9e -T1 > "$out/$name.tar.xz"
    file="$name.tar.xz"
else
    tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$epoch" --format=posix --pax-option=delete=atime,delete=ctime -cf - "$top" | zstd -19 -T1 -q -o "$out/$name.tar.zst"
    file="$name.tar.zst"
fi
size=$(wc -c < "$out/$file" | tr -d ' ')
sum=$(sha256sum "$out/$file" | cut -d' ' -f1)
[ -n "$libc_min" ] || libc_min=$glibc_need
[ -n "$libc_min" ] || libc_min=$(ldd --version 2>/dev/null | head -1 | grep -o '[0-9][0-9]*\.[0-9][0-9]*$' || true)
cat > "$out/$name.json" <<JSON
{ "version": "$version", "arch": "$arch", "libc": "glibc", "libc_min": "$libc_min", "format": "tar.$format",
  "url": "$file", "size": $size, "sha256": "$sum", "source": "$source_url", "commit": "$commit" }
JSON
echo "$out/$file ($size bytes, sha256 $sum, needs glibc >= ${libc_min:-?}, GLIBCXX >= ${glibcxx_need:-?})"
