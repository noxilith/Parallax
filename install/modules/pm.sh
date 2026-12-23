#!/usr/bin/env bash
# Package manager backend: SingularitySYS (forge, pm/forge.sh) and Debian-based distros with apt
# (pm/apt.sh). What they share is pm/deb.sh; install.sh's pm_detect picks PM_NAME.

PM_MODULES_DIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")/pm"
# which distro: /etc/os-release, else /usr/lib/os-release (where the standard says to look next;
# Artix's filesystem package ships only that one)
OS_RELEASE=/etc/os-release
[ -f "$OS_RELEASE" ] || OS_RELEASE=/usr/lib/os-release
# (pm_detect is install.sh's: it has to run before anything else is loaded)
declare -f pm_detect >/dev/null || eval "$(sed -n '/^pm_detect() {/,/^}/p' "$(dirname "$(dirname "$PM_MODULES_DIR")")/install.sh")"
if ! pm_detect; then printf '\e[31m[ ERROR ]\e[0m %s\n' "$PM_WHY" >&2; exit 1; fi

# (when the installer ends, whichever way: ui.sh's and install.sh's exit traps)
pm_cleanup() {
    if declare -f pm_backend_cleanup >/dev/null; then pm_backend_cleanup; fi
}

# a Flathub app (its id), for you alone. When that fails it isn't installed for every account on the
# PC instead: that's yours to say, and how is said
pm_flatpak_user() {
    local id="$1" run=()
    # (it needs a session D-Bus, which an install from a plain console or over ssh hasn't: one of its own)
    if [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ] && [ ! -S "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/bus" ] \
        && command -v dbus-run-session >/dev/null; then run=(dbus-run-session --); fi
    "${run[@]}" flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo \
        && "${run[@]}" flatpak install --user -y --noninteractive flathub "$id" && return 0
    install_warn "$(T "{}, from Flathub, couldn't be installed for you (Flatpak's own error is in the install log). It isn't put on the PC for every account by itself; to do that: sudo flatpak install --system {}" "$id" "https://dl.flathub.org/repo/appstream/$id.flatpakref")"
    return 1
}

PM_EXTRA_PKGS=()
PM_SDDM_EXTRA_PKGS=()
# (the login screen on Wayland to start with (weston, or kwin where it's there))
PM_SDDM_WAYLAND_DEFAULT=true

source "$PM_MODULES_DIR/deb.sh"
source "$PM_MODULES_DIR/$PM_NAME.sh"
