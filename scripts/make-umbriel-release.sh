#!/bin/sh
# Packs a built Umbriel into the release tarball Parallax's updater installs
# (shell/scripts/umbriel_update.py, docs/UMBRIEL_UPDATER.md).
#
#   make-umbriel-release.sh --stage DIR --version 1.1.0 --source DIR --source-url URL --commit SHA \
#       --out DIR [--bundle LIBDIR]... [--licence FILE=NAME]... [--format xz|zst] [--libc-min 2.41] [--no-patchelf]
#
# --stage   the DESTDIR of `meson install`, built with --prefix=$PLACEHOLDER (below)
# --bundle  a folder whose shared libraries Debian doesn't have (wlroots 0.20 …): copied into lib/
#           and found through RUNPATH $ORIGIN/../lib
# --licence a licence file of something bundled, kept under licenses/NAME
# Output: OUT/umbriel-VERSION-ARCH.tar.xz (one folder, umbriel-VERSION/) and OUT/umbriel-VERSION-ARCH.json
# (what make-umbriel-manifest.sh reads: arch, libc_min, format, size, sha256).
# The tarball holds Umbriel's own licence (MIT) and a SOURCE file naming the tag and commit it was
# built from and where its source is, as the licence and good manners ask.
set -eu

# The prefix the build is configured with. Umbriel compiles its data directory in, so it can't be
# moved after the build; the updater replaces this string by the version's real folder at install
# (umbriel_update.py: PLACEHOLDER; tools/test_umbriel_update.py checks they are the same).
PLACEHOLDER="/parallax-umbriel-prefix-_______________________________________________________________________________________________________________________________________________________________________________________________________________________"

stage= version= source= source_url= commit= out= format=xz libc_min= patch=1
bundles="" licences=""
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
        --bundle) bundles="$bundles
$2"; shift 2 ;;
        --licence) licences="$licences
$2"; shift 2 ;;
        --no-patchelf) patch=0; shift ;;
        --print-placeholder) printf '%s\n' "$PLACEHOLDER"; exit 0 ;;
        *) echo "make-umbriel-release.sh: unknown option $1" >&2; exit 2 ;;
    esac
done
for v in stage version source source_url commit out; do
    eval "[ -n \"\$$v\" ]" || { echo "make-umbriel-release.sh: --$(echo $v | tr _ -) is required" >&2; exit 2; }
done
case "$version" in *[!0-9A-Za-z.-]* | "") echo "bad version: $version" >&2; exit 2 ;; esac
case "$format" in xz|zst) ;; *) echo "--format is xz or zst" >&2; exit 2 ;; esac
[ -f "$source/LICENSE" ] || { echo "no LICENSE in $source: refusing to package without Umbriel's licence" >&2; exit 1; }
tree="$stage$PLACEHOLDER"
[ -x "$tree/bin/umbriel" ] || { echo "$tree/bin/umbriel isn't there: was the build configured with --prefix=PLACEHOLDER and installed with DESTDIR?" >&2; exit 1; }

arch=$(uname -m)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
top="umbriel-$version"
cp -a "$tree" "$work/$top"
cd "$work/$top"

# what is bundled, with its licence text
mkdir -p lib licenses
printf '%s\n' "$bundles" | while IFS= read -r d; do
    [ -n "$d" ] || continue
    [ -d "$d" ] || { echo "--bundle $d: not a folder" >&2; exit 1; }
    # (the library files and the links to them, nothing else)
    find "$d" -maxdepth 1 \( -type f -o -type l \) -name '*.so*' -exec cp -a {} lib/ \;
done
printf '%s\n' "$licences" | while IFS= read -r l; do
    [ -n "$l" ] || continue
    f=${l%%=*}; n=${l#*=}
    [ -f "$f" ] || { echo "--licence $f: not a file" >&2; exit 1; }
    cp "$f" "licenses/$n"
done
rmdir lib 2>/dev/null || true
rmdir licenses 2>/dev/null || true

# programs find their libraries next to them (no root, no ld.so.conf)
if [ "$patch" = 1 ]; then
    command -v patchelf >/dev/null || { echo "patchelf is needed (apt install patchelf)" >&2; exit 1; }
    patchelf --set-rpath '$ORIGIN/../lib' --force-rpath bin/umbriel 2>/dev/null || patchelf --set-rpath '$ORIGIN/../lib' bin/umbriel
    if [ -d lib ]; then
        for so in lib/*.so*; do [ -L "$so" ] || patchelf --set-rpath '$ORIGIN' "$so"; done
    fi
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
[ -n "$libc_min" ] || libc_min=$(ldd --version 2>/dev/null | head -1 | grep -o '[0-9][0-9]*\.[0-9][0-9]*$' || true)
cat > "$out/$name.json" <<JSON
{ "version": "$version", "arch": "$arch", "libc": "glibc", "libc_min": "$libc_min", "format": "tar.$format",
  "url": "$file", "size": $size, "sha256": "$sum", "source": "$source_url", "commit": "$commit" }
JSON
echo "$out/$file ($size bytes, sha256 $sum)"
