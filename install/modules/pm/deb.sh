#!/usr/bin/env bash
# What every Debian-family backend shares (pm.sh sources this, then the engine: forge.sh, the one
# SingularitySYS has, or apt.sh). The rest of the installer speaks Arch package names; deb-map.txt
# turns them into Debian's. What Debian doesn't package comes the way its own project offers it: Rust
# and C tools built from their source (crates.io, GitHub) into /usr/local, LibreWolf, Brave and
# Mission Center from Flathub. Umbriel is not built here: it is installed and updated by its own
# updater. No repository is added, no backports are switched on, and nothing is installed that takes
# another package out: the engine is asked what it would do first.
#
# What the engine file has to define (the rest is here):
#   DEB_ENGINE            "forge" or "apt" (said to the user)
#   DEB_INSTALL_CMD       how a person installs a package by hand: "sudo forge install"
#   DEB_REFRESH_CMD       how a person refreshes the lists by hand: "sudo forge update"
#   deb_lists_here        are there package lists at all
#   deb_policy_read NAME... fills DEB_AVAIL (1 or 0) for those names (or for all: DEB_ALL_READ says so)
#   deb_update            the lists fetched anew; 1: they couldn't be
#   deb_try PKG...        would these go in without taking anything out? DEB_WHY says why not
#   deb_run install PKG...  install, no questions
#   deb_upgrade_all       everything brought up to date, short of taking a package out
#   deb_engine_whole      engine-specific "is the package database whole" checks (may stop)
#   deb_engine_stop_fix   the command that finishes an interrupted run

DEB_MAP_FILE="$PM_MODULES_DIR/deb-map.txt"

PM_BOOTSTRAP_TOOLS=(fzf jq curl git pciutils unzip fontconfig python)   # (python: the full-screen installer, tui.py)
PM_EXTRA_PKGS=(dbus polkit)
PM_SDDM_EXTRA_PKGS=()

declare -gA DEB_MAP=()
while read -r _name _rest; do
    [ -n "$_name" ] && DEB_MAP["$_name"]="$_rest"
done < <(sed -e 's/#.*//' "$DEB_MAP_FILE" | awk 'NF>1{n=$1; $1=""; sub(/^ /,""); print n, $0}')
unset _name _rest

# this release's name, for what's said
deb_distro() { local n; n="$(sed -n 's/^PRETTY_NAME=//p' "$OS_RELEASE" 2>/dev/null | tr -d "\"'")"; echo "${n:-Debian}"; }

# --- what the repositories have, and what's installed --------------------------------------------
# has a repository a package of this name? Every name in the map asked for at once, the first time
# (looking up one takes as long as all); another one on its own. A name that only other packages
# provide or ask for is "not available". With no package lists here at all yet: taken as there
declare -gA DEB_AVAIL=()
DEB_AVAIL_READ=false
DEB_ALL_READ=false      # (the engine read every package's name in one go: nothing more to ask)
deb_available() {
    if [ "$DEB_AVAIL_READ" != true ]; then
        deb_lists_here || return 0
        DEB_AVAIL_READ=true
        local all
        mapfile -t all < <(printf '%s\n' "${DEB_MAP[@]}" | tr ' |' '\n\n' | grep -vE '^$|^-$|^none$|:' | sort -u)
        deb_policy_read "${all[@]}"
    fi
    if [[ ! -v DEB_AVAIL["$1"] ]]; then DEB_AVAIL["$1"]=0; deb_policy_read "$1"; fi
    [ "${DEB_AVAIL[$1]}" = 1 ]
}
# (asked again: after the lists were fetched)
deb_avail_forget() { DEB_AVAIL=(); DEB_AVAIL_READ=false; DEB_ALL_READ=false; }

# (fully installed: not one that's only unpacked, or taken out with its settings left)
deb_installed() { dpkg-query -W -f='${db:Status-Status}\n' "$1" 2>/dev/null | grep -qx installed; }

# one word of a spec: a package, or "a|b" (any of them installed)
deb_word_installed() {
    local alt
    local IFS='|'
    for alt in $1; do deb_installed "$alt" && return 0; done
    return 1
}

# Arch name -> what Debian calls it ("" nothing to install; "src:x", "flatpak:id", "none";
# "unknown:x" when the map doesn't know it)
deb_spec() {
    local name="$1" v first
    if [[ ! -v DEB_MAP["$name"] ]]; then printf 'unknown:%s' "$name"; return; fi
    v="${DEB_MAP[$name]}"
    if [[ "$v" == *"||"* ]]; then
        first="${v%% *}"
        if deb_word_installed "$first" || deb_available "${first%%|*}"; then v="${v%%||*}"; v="${v% }"; else v="${v##*||}"; fi
    fi
    [ "$v" = "-" ] && v=""
    printf '%s' "$v"
}

# a built tool: on the PATH, or in /usr/local/bin where Parallax puts it
deb_src_installed() { command -v "$1" &>/dev/null || [ -x "/usr/local/bin/$1" ]; }

deb_flatpak_installed() { command -v flatpak &>/dev/null && flatpak info "$1" &>/dev/null; }

pm_has_pkg() { local s; s="$(deb_spec "$1")"; [[ "$s" != unknown:* && "$s" != none ]]; }

pm_is_installed() {
    local spec w
    spec="$(deb_spec "$1")"
    case "$spec" in
        unknown:* | none) return 1 ;;
        "") return 0 ;;
        src:*) deb_src_installed "${spec#src:}"; return ;;
        flatpak:*) deb_flatpak_installed "${spec#flatpak:}"; return ;;
    esac
    for w in $spec; do deb_word_installed "$w" || return 1; done
    return 0
}

# 1: the list of what's installed can't be read (dpkg doesn't even find itself), so everything is asked for
pm_missing_pkgs() {
    local p
    if ! deb_installed dpkg; then echo "dpkg's list of installed packages can't be read" >&2; printf '%s\n' "$@"; return 1; fi
    deb_available dpkg || true
    for p in "$@"; do pm_is_installed "$p" || echo "$p"; done
}

deb_pick() {
    local w="$1" alt alts
    [[ "$w" == *"|"* ]] || { echo "$w"; return; }
    IFS='|' read -ra alts <<< "$w"
    for alt in "${alts[@]}"; do deb_available "$alt" && { echo "$alt"; return; }; done
    echo "${w%%|*}"
}

# what these package names come to: Debian packages (DEB_DEBS), tools to build (DEB_SRCS), Flathub
# apps (DEB_FLATPAKS); what it can't have at all (DEB_NONE)
deb_split() {
    DEB_DEBS=(); DEB_SRCS=(); DEB_FLATPAKS=(); DEB_NONE=()
    local p spec w
    for p in "$@"; do
        spec="$(deb_spec "$p")"
        case "$spec" in
            "" | unknown:*) ;;
            none) DEB_NONE+=("$p") ;;
            src:*) DEB_SRCS+=("${spec#src:}") ;;
            flatpak:*) DEB_FLATPAKS+=("${spec#flatpak:}") ;;
            *)
                for w in $spec; do
                    deb_word_installed "$w" && continue
                    w="$(deb_pick "$w")"
                    [[ " ${DEB_DEBS[*]} " == *" $w "* ]] || DEB_DEBS+=("$w")
                done
                ;;
        esac
    done
}

# --- the package manager, in general -----------------------------------------------------------
deb_warn() { echo -e "\e[33m[ WARN ]\e[0m $*"; }

# is another program (Software's updater, unattended-upgrades, forge or apt in another terminal) at
# the packages now? By the kernel's list of locks: the lock files themselves are root's
deb_busy() {
    local f n
    for f in /var/lib/dpkg/lock-frontend /var/lib/dpkg/lock "${FORGE_STATE_DIR:-/var/lib/forge}/lock"; do
        n="$(stat -c %i "$f" 2>/dev/null)" || continue
        grep -qE "^[0-9]+: [^>]*:$n [0-9]" /proc/locks 2>/dev/null && return 0
    done
    return 1
}
# waited for, five minutes at most. 1: still at it
deb_wait() {
    local n=0
    while deb_busy; do
        [ $n -gt 0 ] || echo "  Another program is installing packages (often the system's own updates): waiting for it to finish..."
        n=$((n + 1)); [ $n -le 150 ] || return 1
        sleep 2
    done
    return 0
}

# the environment a package's own setup script runs in: no questions, no pager, and needrestart
# would restart your services by itself when nobody answers it
DEB_ENV=(DEBIAN_FRONTEND=noninteractive APT_LISTCHANGES_FRONTEND=none NEEDRESTART_SUSPEND=1)

# would these go in without taking anything out? (a try that changes nothing, in deb_try.) DEB_WHY: why not
DEB_WHY=""

# all of them in one go. A name that isn't there, or one that would take another package out, stops
# the package manager as a whole: those are left out first, each with its reason, so the rest still goes in. 1: not all
deb_install() {
    local p rc=0 keep=() safe=()
    for p in "$@"; do
        deb_installed "$p" && continue
        if deb_available "$p"; then keep+=("$p"); else deb_warn "$p isn't in $(deb_distro)'s repositories here"; rc=1; fi
    done
    [ ${#keep[@]} -gt 0 ] || return $rc
    if ! deb_try "${keep[@]}"; then
        for p in "${keep[@]}"; do
            if deb_try "${safe[@]}" "$p"; then safe+=("$p"); else deb_warn "$p isn't installed: $DEB_WHY"; rc=1; fi
        done
        keep=("${safe[@]}")
        [ ${#keep[@]} -gt 0 ] || return 1
    fi
    deb_run install "${keep[@]}" && return $rc
    # (a download that broke off, a package whose own setup failed: each on its own)
    [ ${#keep[@]} -gt 1 ] || return 1
    for p in "${keep[@]}"; do
        deb_installed "$p" && continue
        deb_run install "$p" || { deb_warn "couldn't install $p"; rc=1; }
    done
    return $rc
}

# --- is this system ready for it? ------------------------------------------------------------------
deb_stop() { printf '\n\e[31m[ ERROR ]\e[0m %s\n' "$1" >&2; exit 1; }

# sudo there, and yours to use? A Debian installed with a password for root has it for nobody, often
# without the program itself. How to change that is said: it's root's to do
# (SingularitySYS has sudo in its base)
deb_sudo_ready() {
    local me a=""
    [ "$(id -u)" -ne 0 ] || return 0
    me="$(id -un)"
    command -v sudo >/dev/null 2>&1 || deb_stop "Parallax installs its packages with sudo, which isn't here (Debian leaves it out when root gets a password). Set it up once, as root:
  su -
  ${DEB_INSTALL_CMD#sudo } sudo
  /usr/sbin/usermod -aG sudo $me
  exit
Then log out and in again, and run this again."
    [[ " $(id -nG) " =~ \ (sudo|admin|wheel|root)\  ]] && return 0
    sudo -n true 2>/dev/null && return 0
    if getent group sudo | cut -d: -f4 | tr ',' '\n' | grep -qxF -- "$me"; then
        deb_stop "You were given sudo ($me is in the group sudo), but not yet in this session: log out and in again, then run this again."
    fi
    printf '\n\e[33m[ WARN ]\e[0m %s\n' "$me isn't in the group sudo, so sudo will probably refuse. To be allowed, once, as root:
  su -
  /usr/sbin/usermod -aG sudo $me
  exit
Then log out and in again, and run this again."
    { : < /dev/tty; } 2>/dev/null || deb_stop "Nothing was changed."
    printf 'You have sudo another way (a rule of your own)? Go on anyway? [y/N] '
    read -r a < /dev/tty || exit 1
    case "$a" in [Yy]*) return 0 ;; esac
    echo "Nothing was changed."
    exit 0
}

# packages left half installed (a power cut, a closed terminal): the package manager does nothing
# before that's put right, and what it would do to do so is yours to see
deb_whole() {
    deb_wait || deb_stop "Another program has been installing packages for five minutes. Let it finish (or restart the PC), then run this again."
    if compgen -G '/var/lib/dpkg/updates/[0-9]*' >/dev/null || [ -n "$(dpkg --audit 2>/dev/null)" ]; then
        dpkg --audit 2>/dev/null | head -n 12 >&2
        deb_stop "An earlier install of packages was interrupted, and $DEB_ENGINE installs nothing until it's finished. Finish it, look at what it says, then run this again:
  $DEB_FIX_CMD"
    fi
    deb_engine_whole
}

pm_prepare_repos() {
    local p missing=()
    deb_sudo_ready
    deb_whole
    # (the lists: fetched when there are none, or when the menus' own tools have to be installed; else
    # once your choices are made, pm_prepare_desktop)
    mapfile -t missing < <(bootstrap_missing)
    if ! deb_lists_here || [ ${#missing[@]} -gt 0 ]; then
        echo "  Fetching the package lists ($DEB_REFRESH_CMD)..."
        deb_update || true
    fi
    deb_available dpkg || true
    # (installed from a disc and never told about Debian's servers: the disc has none of the desktop)
    # (two a desktop from the disc doesn't have itself: installed counts as known)
    if deb_lists_here; then for p in cliphist grim; do deb_available "$p" && return 0; done; fi
    deb_stop "$DEB_ENGINE here doesn't know the packages Parallax needs: Debian's own repository isn't among its sources (a Debian installed from its disc, without a network mirror), or it couldn't be reached. Check /etc/apt/sources.list (or sources.list.d; $DEB_ENGINE reads the same files): a line like this has to be in it, then run '$DEB_REFRESH_CMD' and this again:
  deb http://deb.debian.org/debian $(sed -n 's/^VERSION_CODENAME=//p' "$OS_RELEASE") main"
}
# (at the start of the install)
pm_prepare_desktop() {
    deb_update || deb_warn "The package lists couldn't be brought up to date (why is above): going on with the ones here"
    deb_firmware_hint
}
# the graphics card's own firmware, which Debian keeps apart from the rest (non-free-firmware) and its
# installer puts in: without it an AMD or a newer Intel card draws slowly or not at all. Only said
DEB_FIRMWARE_DIR="${PARALLAX_FIRMWARE_DIR:-/lib/firmware}"
deb_firmware_hint() {
    local id dir pkg
    # (Ubuntu's comes with its kernel)
    grep -qs '^ID=ubuntu' "$OS_RELEASE" && return 0
    while read -r id; do
        case "$id" in
            1002) dir=amdgpu pkg=firmware-amd-graphics ;;
            8086) dir=i915 pkg=firmware-intel-graphics ;;
            10de) [ -d /proc/driver/nvidia ] && continue; dir=nvidia pkg=firmware-nvidia-graphics ;;
            *) continue ;;
        esac
        compgen -G "$DEB_FIRMWARE_DIR/$dir/*" >/dev/null && continue
        install_warn "$(T "Your graphics card's firmware ({}) isn't installed, so it may draw slowly or not at all. It's in Debian's non-free-firmware part: add that word after main in the package sources (/etc/apt/sources.list, or debian.sources in sources.list.d), then: {}" "$pkg" "$DEB_REFRESH_CMD && $DEB_INSTALL_CMD $pkg")"
    done < <(lspci -n 2>/dev/null | sed -n 's/^[^ ]* 03[0-9a-f]*: \([0-9a-f]*\):.*/\1/p' | sort -u)
}

pm_bootstrap_install() {
    local p
    for p in "$@"; do pm_has_pkg "$p" || deb_warn "$p isn't in the package map (deb-map.txt): not installed"; done
    deb_split "$@"
    deb_install "${DEB_DEBS[@]}"
}

# no AUR helper here
pm_bootstrap_helper() { return 0; }

# everything brought up to date, short of what would take a package out (`full-upgrade`'s job: yours)
pm_full_upgrade() {
    echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.syncing" "cmd=$DEB_UPGRADE_CMD")"
    deb_upgrade_all || true
}

# --- installing -----------------------------------------------------------------------------------
# everything the package manager installs in one go, then what's built and what comes from Flathub.
# PM_BATCH_LEFT: what's still missing
PM_BATCH_LEFT=()
pm_install_batch() {
    deb_split "$@"
    local srcs=("${DEB_SRCS[@]}") flatpaks=("${DEB_FLATPAKS[@]}") s
    if [ ${#DEB_DEBS[@]} -gt 0 ]; then
        echo -e "\e[36m[ INFO ]\e[0m Installing ${#DEB_DEBS[@]} packages with $DEB_ENGINE\n"
        deb_install "${DEB_DEBS[@]}" || true
    fi
    for s in "${DEB_NONE[@]}"; do deb_warn "$s isn't available for $(deb_distro)"; done
    for s in "${srcs[@]}"; do deb_src_installed "$s" || deb_build_src "$s" "${SAFE_JOBS:-2}" || true; done
    for s in "${flatpaks[@]}"; do deb_flatpak "$s" || true; done
    # (what there's no package for was said above, once: not tried again and called a failure)
    local left=() p
    for p in $(pm_missing_pkgs "$@"); do [ "$(deb_spec "$p")" = none ] || left+=("$p"); done
    PM_BATCH_LEFT=("${left[@]}")
}

pm_install_pkg() {
    local spec
    # (Rust: one that's there and too old isn't taken out for the newer one)
    spec="$(deb_spec "$1")"
    case "$spec" in
        "") return 0 ;;
        none) echo "$1 isn't available for $(deb_distro)"; return 1 ;;
        unknown:*) echo "No Debian package known for $1"; return 1 ;;
        src:*) deb_build_src "${spec#src:}" "${2:-2}" ;;
        flatpak:*) deb_flatpak "${spec#flatpak:}" ;;
        *) deb_split "$1"; deb_install "${DEB_DEBS[@]}" && pm_is_installed "$1" ;;
    esac
}

# a Flathub app, for you (pm.sh)
deb_flatpak() {
    deb_flatpak_installed "$1" && return 0
    command -v flatpak &>/dev/null || deb_install flatpak || return 1
    pm_flatpak_user "$1"
}

# Rust there, but older than what's being built needs (1.N, $1: 89 for the shell,
# nothing else; Debian 13's own is 1.85)? 1: too old, and what to do
# is said: the newer one Debian packages takes the old one's place, which isn't done unasked
pm_rust_ready() {
    local min="${1:-89}" minor
    minor="$(cargo --version 2>/dev/null | sed -n 's/^cargo 1\.\([0-9]*\).*/\1/p')"
    [ -n "$minor" ] && [ "$minor" -lt "$min" ] || return 0
    echo "  Rust here is 1.$minor; building this needs 1.$min or newer."
    if deb_installed cargo && deb_available cargo-web; then
        echo "  Debian packages a newer one, which takes its place. To switch, then run this again: $DEB_INSTALL_CMD rustc-web cargo-web"
    elif command -v rustup >/dev/null 2>&1; then echo "  To bring it up to date, then run this again: rustup update stable"
    else echo "  A newer one comes with rustup, which takes its place: $DEB_INSTALL_CMD rustup, then: rustup default stable"; fi
    return 1
}

# Rust's cargo, from rustup's folder, or installed; one that runs, and new enough
deb_need_cargo() {
    if ! command -v cargo >/dev/null 2>&1; then
        [ -x "$HOME/.cargo/bin/cargo" ] && PATH="$HOME/.cargo/bin:$PATH"
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        echo "  Rust is needed to build it; installing it"
        pm_install_pkg rust || return 1
        hash -r
    fi
    if cargo --version >/dev/null 2>&1; then pm_rust_ready; return; fi
    # (rustup there with no toolchain chosen: its cargo is only a stub that fails; stable it is)
    if command -v rustup >/dev/null 2>&1; then
        rustup default stable >/dev/null 2>&1 || rustup toolchain install stable --profile minimal
        cargo --version >/dev/null 2>&1 && return 0
    fi
    echo "  Rust's cargo doesn't run here ($(command -v cargo || echo "not found")): $(cargo --version 2>&1 | head -n 1)"
    return 1
}

# --- what Debian doesn't package, built from its source and put in /usr/local/bin ------------------
# (/usr/local/bin is on every PATH, the shell's own spawns and the login screen's sessions too; the
# build itself runs as you, in ~/.cache)
deb_build_src() {
    local name="$1" jobs="${2:-2}" build root rc=1
    build="${XDG_CACHE_HOME:-$HOME/.cache}/parallax-src/$name"
    root="$build/root"
    rm -rf "$build" && mkdir -p "$root/bin" || return 1
    case "$name" in
        matugen | wl-clip-persist | wl-gammarelay-rs | satty)
            local deps=(gcc pkgconf) from=("$name") tag
            # (satty is a GTK 4 / libadwaita app drawing with OpenGL)
            [ "$name" = satty ] && deps+=(libgtk-4-dev libadwaita-1-dev libepoxy-dev libfontconfig-dev)
            # (wl-clip-persist isn't on crates.io: its newest release from GitHub)
            if [ "$name" = wl-clip-persist ]; then
                tag=$(git ls-remote --tags --refs https://github.com/Linus789/wl-clip-persist.git 2>/dev/null \
                    | sed -n 's|.*refs/tags/\(v[0-9][0-9.]*\)$|\1|p' | sort -V | tail -n 1)
                from=(--git https://github.com/Linus789/wl-clip-persist.git ${tag:+--tag "$tag"} wl-clip-persist)
            fi
            # (your own Rust, rustup's, when that's what is here: deb_need_cargo)
            deb_install "${deps[@]}" >/dev/null && deb_need_cargo || { rm -rf "$build"; return 1; }
            env CARGO_BUILD_JOBS="$jobs" CARGO_TARGET_DIR="$build/target" \
                cargo install --locked --root "$root" "${from[@]}" && rc=0
            ;;
        wooz)
            deb_install gcc git meson ninja-build pkgconf libwayland-dev libwayland-bin wayland-protocols >/dev/null || return 1
            git clone --depth 1 https://github.com/negrel/wooz.git "$build/src" \
                && meson setup "$build/build" "$build/src" --prefix "$root" --bindir bin --buildtype release \
                && ninja -C "$build/build" && ninja -C "$build/build" install && rc=0
            ;;
        *) rm -rf "$build"; return 1 ;;
    esac
    [ $rc = 0 ] && [ -x "$root/bin/$name" ] && sudo install -m 755 "$root/bin/$name" "/usr/local/bin/$name" || rc=1
    rm -rf "$build"
    return $rc
}

# Taking out another login manager: that package alone, and only when nothing else needs it (dpkg
# refuses then; switched off is enough). Its settings stay
pm_remove_pkg() {
    local spec w
    spec="$(deb_spec "$1")"
    case "$spec" in "" | none | unknown:* | src:* | flatpak:*) return 0 ;; esac
    for w in $spec; do
        w="${w%%|*}"
        deb_installed "$w" && sudo env DEBIAN_FRONTEND=noninteractive dpkg -r "$w" >/dev/null 2>&1 || true
    done
}

# (a package another would conflict with: an AUR thing; nothing like it here)
pm_remove_conflicting_pkg() { return 0; }
