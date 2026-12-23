#!/usr/bin/env bash

# (ui.sh's and wizard.sh's, which come after this in the installer and take these two's place: for
# what uses this file without them)
declare -f T >/dev/null || T() { local out="$1"; shift; while [ $# -gt 0 ]; do out="${out/\{\}/"$1"}"; shift; done; printf '%s' "$out"; }
declare -f install_warn >/dev/null || install_warn() { printf '  [ WARN ] %s\n' "$1"; }

# systemd only: Debian's init. (The other init systems, and the BSDs' rc, are gone.)
detect_init_system() { echo systemd; }

# kept for the installer's last line: nothing is switched on late with systemd
enable_later_services() { return 0; }

# is there a service of this name to switch on? (one that isn't installed is nothing to report)
unit_here() {
    systemctl cat "$1.service" >/dev/null 2>&1 || [ -e "/usr/lib/systemd/system/$1.service" ] || [ -e "/etc/systemd/system/$1.service" ]
}
# (what a service's command said, for the warnings: SVC, WHAT IT SAID)
svc_warn_boot() { install_warn "$(T "The service {} couldn't be set to start at boot: {}" "$1" "$(head -n 1 <<< "${2:-?}")")"; }
svc_warn_now() { install_warn "$(T "The service {} couldn't be started: {}" "$1" "$(head -n 1 <<< "${2:-?}")")"; }

# (a third argument "later": set to start at boot, not started now. The login screen is: started
# in the middle of the install it took the screen from the installer, which went on unseen)
enable_system_service() {
    local svc="$1" err now=true
    [ "$3" = later ] && now=false
    # (masked: you, or another program (TLP masks power-profiles-daemon), don't want it)
    case "$(systemctl is-enabled "$svc.service" 2>/dev/null)" in masked*) return 0 ;; esac
    if ! sudo systemctl enable "$svc.service" 2>/dev/null && ! err="$(sudo systemctl enable -f "$svc.service" 2>&1)"; then
        unit_here "$svc" || return 0
        svc_warn_boot "$svc" "$err"
    fi
    # (started on its own: a failed start was hidden behind the boot setting that worked. Not where
    # systemd isn't running, a system being set up from a chroot)
    if [ "$now" = true ] && [ -d /run/systemd/system ]; then
        err="$(sudo systemctl start "$svc.service" 2>&1)" || svc_warn_now "$svc" "$err"
    fi
}

# (a third argument "later": from the next boot on, the running one left alone. The login manager
# that SDDM takes over from is: stopped now, the session the installer runs in would end with it)
disable_system_service() {
    local svc="$1" now=true
    [ "$3" = later ] && now=false
    { [ "$now" = true ] && sudo systemctl disable --now "$svc.service" 2>/dev/null; } || sudo systemctl disable "$svc.service" 2>/dev/null || sudo systemctl disable "$svc" 2>/dev/null || true
}

enable_user_service() {
    local svc="$1"
    systemctl --user daemon-reload 2>/dev/null || true
    systemctl --user enable --now "$svc.service" 2>/dev/null || systemctl --user enable "$svc.service" 2>/dev/null || true
}

setup_services() {
    local init_sys=systemd
    systemctl --user enable pipewire.socket pipewire-pulse.socket wireplumber.service 2>/dev/null || true
    systemctl --user start pipewire.socket pipewire-pulse.socket wireplumber.service 2>/dev/null || true

    enable_user_service "easyeffects"
    # (switched off on the Packages page: one that's here already is left as it is, started or not.
    # The same for power profiles and Bluetooth below)
    svc_off() { declare -f pick_of >/dev/null && [ "$(pick_of "$1")" = x ]; }
    if svc_off networkmanager; then
        echo "  NetworkManager is switched off on the Packages page: its service is left as it is"
    else
        setup_network_service
    fi
    if ! svc_off power-profiles-daemon; then
        enable_system_service "power-profiles-daemon" "$init_sys"
    fi
    # Bluetooth (the Bluetooth menu): bluez is installed, but its service is off by default on most
    # systems. Only on a PC with a Bluetooth adapter
    if compgen -G "/sys/class/bluetooth/*" >/dev/null && ! svc_off bluez; then
        enable_system_service bluetooth "$init_sys"
    fi
}

# Debian's own ways to be online, beside NetworkManager (its package starts by itself there):
# connections named in /etc/network/interfaces, which NetworkManager leaves alone (what Debian's
# installer writes when no desktop was picked), and systemd-networkd, which it would fight. Ubuntu's
# NetworkManager keeps off what networkd does by itself. Only said: the connection is yours
NET_IFACES="${MONOLITH_NET_IFACES:-/etc/network/interfaces}"
net_debian_note() {
    local names
    names="$(cat "$NET_IFACES" "$NET_IFACES".d/* 2>/dev/null | awk '$1 == "iface" && $2 != "lo" && !s[$2]++ { printf "%s%s", (n++ ? ", " : ""), $2 }')"
    if [ -n "$names" ]; then
        install_warn "$(T "{} sets up {}, so the network menu can't change that (you stay online). To hand it over: put a # before its lines there, restart the PC, then pick the network in the menu (a Wi-Fi's password is in those lines)." "$NET_IFACES" "$names")"
    elif systemctl is-enabled -q systemd-networkd.service 2>/dev/null && ! grep -qs '^ID=ubuntu' "$OS_RELEASE"; then
        install_warn "$(T "NetworkManager (the network menu's) starts at the next boot, alongside {}: two network services fight over the connection. Take the other one out before you restart: {}" "systemd-networkd" "sudo systemctl disable systemd-networkd")"
    fi
}

setup_network_service() {
    enable_system_service NetworkManager systemd
    net_debian_note
}
