#!/usr/bin/env bash

REQUIRED_PKGS=(
    "cava" "zbar" "tesseract" "tesseract-data-eng" "songrec" "pavucontrol" "alsa-utils"
    "wl-clipboard" "fd" "ripgrep"
    "cliphist" "wl-clip-persist" "jq" "socat" "inotify-tools" "pamixer" "brightnessctl" "ddcutil" "acpi" "iw"
    "bluez" "bluez-utils" "libnotify" "networkmanager" "lm_sensors" "bc" "matugen"
    "pipewire" "wireplumber" "pipewire-pulse" "pipewire-alsa" "libpulse" "python"
    "imagemagick" "wget" "file" "git" "psmisc"
    "procps-ng"          # pgrep, pkill: the installer and the parallax command find the shell with them (a minimal Fedora has none)
    "ttf-jetbrains-mono" # a font the shell can write with, whatever the system's own default is (a Type 1 or
                         # bitmap default sans left the whole shell without a word in it); the terminal's font too
    "fontconfig"         # fc-match, fc-list: how the shell finds fonts
    # (ffmpeg: run for one picture at a time, a video's still or a WebP. Off on the Packages page,
    # only those go (#77))
    "ffmpeg" "unzip" "python-websockets" "python-jeepney" "python-pillow"
    "mpv"                # libmpv: live wallpapers played on the graphics card (about 1% of a core; ffmpeg's way without it)
    "grim" "playerctl" "satty" "xdg-desktop-portal-gtk" "slurp" "wmctrl" "power-profiles-daemon" "easyeffects" "lsp-plugins-lv2" "qt5-wayland" "qt5-quickcontrols" "qt5-quickcontrols2" "qt5-graphicaleffects" "qt6-wayland"
    "qt5ct" "qt6ct" "adwaita-icon-theme" "gpu-screen-recorder" "wf-recorder" "adw-gtk-theme" "wl-gammarelay-rs"
    "wlsunset" "upower"   # night light, and batteries (the battery widgets, a mouse's or headset's)
    "fastfetch" "nano"   # Theme -> Fastfetchlings: the presets, and an editor to write them in
    "zenity"             # the file pickers (a picture for a widget or a fastfetch preset, adding wallpapers, importing a profile)
    "qadwaitadecorations-qt6"   # Desktop mode: Adwaita-like title bars on Qt apps (Qt's own are plain blue)
    "xdg-utils"          # xdg-open / xdg-mime: links, folders and files opened, default apps
    "curl"               # the weather, lyrics, the GitHub widget, downloads (in Arch's base; not everywhere)
    "gpgv"               # the Parallax Store checks its signed featured list, and Debian's app data, with it
    "flatpak"            # the Parallax Store installs Flathub apps with it, for the user alone (the package only Recommends it)
)

# what the Parallax keybinds/autostart call ("a|b": use a from the repos, else b). The apps the
# keys open (terminal, browser, file manager, task manager) are picked: apps.sh
KEYBIND_PKGS=(
    "jq" "cliphist" "wl-clipboard" "playerctl" "brightnessctl"
    "grim" "slurp" "swaylock" "wireplumber"
    "wooz|wooz-git"
    "noto-fonts-cjk" "breeze"
)

# the desktop is Umbriel, always. Umbriel is not installed by the package manager nor by this installer: it is
# fetched, verified and updated by `parallax umbriel update` (the installer's Umbriel step runs it)

# a virtual machine (the CPU says so: works with or without systemd)
vm_here() {
    grep -qw hypervisor /proc/cpuinfo 2>/dev/null
}
# a GPU the compositor can draw with (a render node). Without one (a VM with no 3D acceleration, QXL)
# it can't start its session: a black screen at login
gpu_node_here() {
    compgen -G "/dev/dri/renderD*" >/dev/null
}

# Umbriel: Parallax's own copy (the updater's versioned directory), then the distro image's optional
# baseline, then the PATH (the same order as umb_bin in umbriel.sh and umbriel_exe in bin/parallax)
UMBRIEL_HOME="${PARALLAX_UMBRIEL_HOME:-$HOME/.local/share/parallax/umbriel}"
UMBRIEL_BASELINE="${PARALLAX_UMBRIEL_BASELINE:-/opt/parallax/umbriel}"
umbriel_bin() {
    if [ -x "$UMBRIEL_HOME/current/bin/umbriel" ]; then echo "$UMBRIEL_HOME/current/bin/umbriel"
    elif [ -x "$UMBRIEL_BASELINE/current/bin/umbriel" ]; then echo "$UMBRIEL_BASELINE/current/bin/umbriel"
    elif command -v umbriel >/dev/null 2>&1; then command -v umbriel
    else return 1; fi
}
compositor_present() { umbriel_bin >/dev/null 2>&1; }
compositor_name() { echo Umbriel; }
# (what a prebuilt Umbriel runs on, Xwayland, and xdg-desktop-portal-wlr: screen sharing there, see
# umb_portals in umbriel.sh. Not umbriel itself.)
# The release tarball bundles wayland, libxkbcommon, libinput, libdrm, libdisplay-info and wlroots
# (docs/UMBRIEL_RELEASES.md): not here. What it links from the system is, by what its build links
# (not checked with ldd on a real tarball yet: the first release's smoke test does): seatd (libseat),
# mesa (gbm, EGL, GLES), pixman, libliftoff, libei, libevdev, mtdev, libwacom, lcms2, jemalloc, cairo,
# pango, the xcb libraries. libinput stays for the udev rules and callouts its package ships, xkeyboard-config
# for the keyboard layouts the bundled libxkbcommon reads from /usr/share/X11/xkb.
compositor_packages() { echo "seatd libinput mesa pixman libliftoff libei libevdev mtdev libwacom lcms2 jemalloc cairo pango libxcb xcb-util-wm xkeyboard-config xorg-xwayland xdg-desktop-portal-wlr "; }
desktop_packages() { compositor_packages | tr -s ' \t' '\n' | sed '/^$/d'; }
guess_desktop() { echo umbriel; }

FAILED_PKGS=()
PM_BATCH_TRIED=false
# what this system's map says of a package
pkg_map_spec() { deb_spec "$1"; }
# a package this system has only as a build from its source ("src:" in its map)
pkg_is_src() { [[ "$(pkg_map_spec "$1")" == src:* ]]; }
# the ones this system can't have at all ("none" in its map) out of the array named $1, into
# PKG_UNAVAILABLE: nothing to install, and no failure either
PKG_UNAVAILABLE=()
pkg_drop_unavailable() {
    local -n _list="$1"
    local _p _keep=()
    PKG_UNAVAILABLE=()
    for _p in "${_list[@]}"; do
        if [ "$(pkg_map_spec "$_p")" = none ]; then PKG_UNAVAILABLE+=("$_p"); else _keep+=("$_p"); fi
    done
    _list=("${_keep[@]}")
}

# reads a package list file (one per line, # comments allowed)
read_pkg_list() {
    [ -f "$1" ] || return 0
    sed -e 's/#.*//' -e 's/[[:space:]]//g' "$1" | grep -v '^$'
}

# resolves "a|b" alternatives to one real package name
resolve_pkg() {
    local spec="$1"
    [[ "$spec" == *"|"* ]] || { echo "$spec"; return; }
    local repo="${spec%%|*}" aur="${spec##*|}"
    if pm_has_pkg "$repo" || pm_is_installed "$repo"; then echo "$repo"; else echo "$aur"; fi
}

# the full list for the current menu choices
# ── how each package is installed (Packages overview): c compile / install, b binary (Gentoo:
# its prebuilt package from Gentoo's binhost when one matches, else it's compiled), x off (not
# installed by Parallax). Kept in ~/.config/parallax/package-picks, a line per package changed
PKG_PICKS_FILE="${XDG_CONFIG_HOME:-$HOME/.config}/parallax/package-picks"
declare -gA PKG_PICK=()
picks_load() {
    PKG_PICK=()
    [ -f "$PKG_PICKS_FILE" ] || return 0
    local name mode
    while read -r name mode; do
        [[ -n "$name" && "$mode" =~ ^[cbx]$ ]] && PKG_PICK["$name"]="$mode"
    done < "$PKG_PICKS_FILE"
}
picks_save() {
    mkdir -p "$(dirname "$PKG_PICKS_FILE")"
    local name
    {
        echo "# how Parallax installs these (the installer's Packages overview): c compile, b binary, x off"
        for name in "${!PKG_PICK[@]}"; do
            [ "${PKG_PICK[$name]}" != c ] && echo "$name ${PKG_PICK[$name]}"
        done | sort
    } > "$PKG_PICKS_FILE"
}
# pick_of_r NAME sets REPLY (no subshell: the overview asks it for every package on every
# redraw); pick_of NAME prints it
pick_of_r() {
    # (the important ones: always installed, and on Gentoo always as binaries)
    if pkg_needed "$1"; then REPLY=c; return; fi
    REPLY="${PKG_PICK[$1]:-c}"; [ "$REPLY" = b ] && REPLY=c
    return 0
}
pick_of() { pick_of_r "$1"; echo "$REPLY"; }
# the important ones: what the shell needs to come up working the first time (the scripts'
# python, the palette's matugen, the audio, the clipboard; Qt's Wayland module for your Qt apps).
# Never off. (The shell itself is one program: modules/native.sh)
# (the list worked out once per desktop choice: this is asked many times, and a subshell each
# time made the overview slow to redraw)
PKG_NEEDED_LIST=""; PKG_NEEDED_FOR="-"
pkg_needed() {
    if [ "$PKG_NEEDED_FOR" != "${DESKTOP:-}" ]; then
        PKG_NEEDED_FOR="${DESKTOP:-}"
        PKG_NEEDED_LIST=" qt6-wayland python matugen jq git wl-clipboard pipewire wireplumber grim procps-ng "
        PKG_NEEDED_LIST+="$(compositor_packages)"
    fi
    [[ "$PKG_NEEDED_LIST" == *" $1 "* ]]
}
picks_load

# every package Parallax wants, whatever its pick (the overview lists these)
all_target_packages() {
    local project_root="$1" p
    for p in "${REQUIRED_PKGS[@]}"; do echo "$p"; done
    for p in "${KEYBIND_PKGS[@]}"; do resolve_pkg "$p"; done
    # (Umbriel's helpers: the wlroots portal for screen sharing, Xwayland. Umbriel itself is not
    # a package: the updater installs it)
    compositor_packages | tr ' ' '\n' | sed '/^$/d'
    if [ "$OPT_SDDM" = true ]; then sddm_packages; fi
    # (the apps picked for the keys, and their helpers: apps.sh)
    declare -f app_packages >/dev/null && app_packages
    for p in "${PM_EXTRA_PKGS[@]}"; do echo "$p"; done
}

# the group a package is shown in on the Packages page (what it's for). The ones the shell needs
# first; the apps picked are shown as the picks (apps), their helpers on their own (helpers)
# (pkg_group_r sets REPLY, no subshell: the page asks it for each package; pkg_groups_prepare first)
PKG_LOGIN_LIST=" "
pkg_groups_prepare() {
    PKG_LOGIN_LIST=" "
    [ "${OPT_SDDM:-false}" = true ] && PKG_LOGIN_LIST=" $(sddm_packages | tr '\n' ' ') "
    return 0
}
pkg_group() { pkg_group_r "$1"; echo "$REPLY"; }
pkg_group_r() {
    local p="$1"
    if pkg_needed "$p"; then REPLY=needed; return; fi
    if declare -f app_package_of >/dev/null && app_package_of "$p"; then REPLY=apps; return; fi
    case "$p" in
        tumbler | ffmpegthumbnailer) REPLY=helpers; return ;;
    esac
    [[ "$PKG_LOGIN_LIST" == *" $p "* ]] && { REPLY=login; return; }
    REPLY=other
    case "$p" in
        xdg-desktop-portal* | swaylock | wooz* | wmctrl | qt5-wayland | qt6-wayland | qadwaitadecorations-qt6 \
            | xorg-xwayland | xwayland | libinput | mesa* | pixman | libliftoff | libei | libevdev | mtdev | libwacom \
            | lcms2 | jemalloc | cairo | pango | libxcb | xcb-util-wm | xkeyboard-config) REPLY=desktop ;;
        polkit* | dbus* | seatd | elogind) REPLY=system ;;
        pipewire* | wireplumber | libpulse | pavucontrol | alsa-utils | pamixer | easyeffects | lsp-plugins-lv2 \
            | cava | songrec | playerctl | mpv) REPLY=sound ;;
        grim | slurp | satty | gpu-screen-recorder | wf-recorder | cliphist | wl-clip-persist | wl-clipboard \
            | zbar | tesseract*) REPLY=screen ;;
        networkmanager | bluez* | iw | power-profiles-daemon | upower | acpi | brightnessctl | ddcutil \
            | lm_sensors | wl-gammarelay-rs | wlsunset) REPLY=hardware ;;
        ttf-* | fontconfig | noto-fonts* | adwaita-icon-theme | adw-gtk-theme | qt5ct | qt6ct | breeze \
            | matugen | qt5-* | qt6-*) REPLY=looks ;;
        jq | socat | inotify-tools | bc | fd | ripgrep | file | psmisc | procps-ng | wget | curl | git | python \
            | python-* | imagemagick | ffmpeg | unzip | libnotify | xdg-utils | zenity | fastfetch | nano | gpgv | flatpak) REPLY=tools ;;
        *) REPLY=other ;;
    esac
}
# the groups, in the page's order, with their titles and what they're for
PKG_GROUPS=(needed helpers desktop sound screen hardware looks tools system login other)
pkg_group_title() {
    case "$1" in
        needed) echo "Needed" ;; helpers) echo "For the apps you picked" ;; desktop) echo "Desktop" ;; sound) echo "Sound and media" ;;
        screen) echo "Screenshots and clipboard" ;; hardware) echo "Network, Bluetooth and power" ;;
        looks) echo "Fonts and looks" ;; tools) echo "Tools the shell uses" ;; login) echo "Login screen" ;;
        system) echo "System services" ;;
        *) echo "Other" ;;
    esac
}
pkg_group_about() {
    case "$1" in
        needed) echo "The shell can't start without these, so they're always installed." ;;
        helpers) echo "Previews, archives, PDFs and drives in the file manager." ;;
        desktop) echo "The desktop Parallax runs on, and what it needs." ;;
        sound) echo "Volume, the sound panel, music controls and song recognition." ;;
        screen) echo "Screenshots, recording, the clipboard history, text from the screen." ;;
        hardware) echo "Wi-Fi, Bluetooth, batteries, brightness, night light." ;;
        looks) echo "Fonts, icons, and your colours on GTK and Qt apps." ;;
        tools) echo "Small programs the shell's widgets and scripts run." ;;
        login) echo "Parallax's login screen." ;;
        system) echo "Background services: the admin password prompt (polkit), D-Bus, seatd." ;;
        *) echo "Anything else Parallax uses that fits none of the groups above." ;;
    esac
}

# the ones to install: those not set to Off (what Parallax needs stays in)
target_packages() {
    local p
    while IFS= read -r p; do
        # (an app picked for the keys is installed: it's left out by picking None)
        [ "$(pick_of "$p")" = x ] && ! pkg_needed "$p" && ! { declare -f app_package_of >/dev/null && app_package_of "$p"; } && continue
        echo "$p"
    done < <(all_target_packages "$@")
}

suppress_tty_sleep() {
    setterm -blank 0 -powerdown 0 2>/dev/null || true
    printf '\033[9;0]' 2>/dev/null || true
}

bootstrap_installer_deps() {
    suppress_tty_sleep
    pm_prepare_repos

    local missing=()
    mapfile -t missing < <(bootstrap_missing)
    [ ${#missing[@]} -gt 0 ] && pm_bootstrap_install "${missing[@]}"
    pm_bootstrap_helper

    # (looked for again, whatever the package manager answered)
    mapfile -t missing < <(bootstrap_missing)
    [ ${#missing[@]} -gt 0 ] || return 0
    printf '\n\e[33m[ WARN ]\e[0m %s\n' "These couldn't be installed (why is above): ${missing[*]}. They're tried again with the other packages."
    if ! command -v python3 &>/dev/null; then
        echo "         Without Python the installer's full-screen pages can't be shown: its plain menu is, with the same choices."
    fi
    # (time to read it, before the menu takes the screen)
    if [ "${UPDATE_ONLY:-false}" != true ] && [ -t 0 ]; then read -r -t 30 -p "         Enter goes on, Ctrl+C stops here: " || true; echo; fi
    return 1
}

# the bootstrap tools that aren't here, one a line. PM_BOOTSTRAP_TOOLS mixes commands and packages
# (pciutils, fontconfig), so each is looked for the
# right way instead of `command -v` on a package name
bootstrap_missing() {
    local tool cmd
    for tool in "${PM_BOOTSTRAP_TOOLS[@]}"; do
        cmd="$tool"
        case "$tool" in
            pciutils) cmd=lspci ;;
            fontconfig) cmd=fc-cache ;;
            python) cmd=python3 ;;
        esac
        command -v "$cmd" &>/dev/null || echo "$tool"
    done
}

# the font's main styles, in both its families: is the set in folder $1 a whole one?
iosevka_whole() {
    local fam st
    for fam in IosevkaNerdFont IosevkaNerdFontPropo; do
        for st in Regular Bold Italic BoldItalic; do [ -s "$1/$fam-$st.ttf" ] || return 1; done
    done
}
# here, all of it: marked by the install that put every file in. One from before the mark (54 files)
# counts by its main styles and how many there are, and is marked
iosevka_here() {
    local dir="$1" n
    n=$(find "$dir" -name '*.ttf' 2>/dev/null | wc -l)
    [ "$n" -gt 0 ] && [ -f "$dir/.parallax-complete" ] && return 0
    [ "$n" -ge 50 ] && iosevka_whole "$dir" && : > "$dir/.parallax-complete"
}

install_fonts() {
    local target_fonts_dir="$HOME/.local/share/fonts/IosevkaNerdFont"
    if ! iosevka_here "$target_fonts_dir"; then
        local font_cache="${XDG_CACHE_HOME:-"$HOME/.cache"}/parallax-fonts"
        rm -rf "${font_cache:?}"
        mkdir -p "$font_cache/new"
        echo -e "\n\e[36m[ INFO ]\e[0m Downloading Iosevka Nerd Font..."
        if ! curl -f -# -L --connect-timeout 15 --retry 3 "https://github.com/ryanoasis/nerd-fonts/releases/latest/download/Iosevka.zip" -o "$font_cache/Iosevka.zip"; then
            echo -e "\e[33m[ WARN ]\e[0m Failed to download fonts, skipping..."
        else
            echo -e "\e[36m[ INFO ]\e[0m Unpacking fonts..."
            # (unpacked whole here, then moved: marked only once every file is in, so one stopped
            # halfway is done again. Only these files' permissions are set, not your other fonts')
            if unzip -qo "$font_cache/Iosevka.zip" -d "$font_cache/new" -x '*Mono*' \
                && iosevka_whole "$font_cache/new" && chmod 644 "$font_cache"/new/*.ttf \
                && mkdir -p "$target_fonts_dir" && chmod 755 "$target_fonts_dir" \
                && mv -f "$font_cache"/new/*.ttf "$target_fonts_dir/" && : > "$target_fonts_dir/.parallax-complete"; then
                sudo mkdir -p /usr/share/fonts/IosevkaNerdFont
                sudo cp -r "$target_fonts_dir"/*.ttf /usr/share/fonts/IosevkaNerdFont/ 2>/dev/null || true
            else
                install_warn "The Iosevka font couldn't be unpacked whole (a broken download, or no room left). The next install or update tries again."
            fi
        fi
        rm -rf "${font_cache:?}"
    fi

    if command -v fc-cache &>/dev/null; then
        fc-cache -f "$HOME/.local/share/fonts" >/dev/null 2>&1 || true
    fi
}

configure_qt_icon_theme() {
    local icon_theme="Adwaita"
    local config_home="${XDG_CONFIG_HOME:-$HOME/.config}"
    local qtct

    for qtct in qt5ct qt6ct; do
        local conf="$config_home/$qtct/$qtct.conf"
        [ -d "$config_home/$qtct" ] || mkdir -p "$config_home/$qtct" 2>/dev/null || continue
        if [ ! -f "$conf" ]; then
            printf '[Appearance]\nicon_theme=%s\n' "$icon_theme" > "$conf"
        elif grep -q '^icon_theme=.\+' "$conf"; then
            continue
        elif grep -q '^icon_theme=' "$conf"; then
            sed -i "s|^icon_theme=.*|icon_theme=$icon_theme|" "$conf"
        elif grep -q '^\[Appearance\]' "$conf"; then
            sed -i "/^\[Appearance\]/a icon_theme=$icon_theme" "$conf"
        else
            printf '\n[Appearance]\nicon_theme=%s\n' "$icon_theme" >> "$conf"
        fi
    done

    # (Qt apps follow qt6ct only in Parallax's sessions: Umbriel's config sets it, and
    # `parallax start`. Older installs set it for every login in environment.d, which took KDE
    # Plasma's and others' own theming away: that file of Parallax's taken out, when it's still as
    # Parallax wrote it)
    local old_env="$config_home/environment.d/parallax-qt.conf"
    if [ -f "$old_env" ] && [ "$(cat "$old_env")" = "QT_QPA_PLATFORMTHEME=qt6ct" ]; then
        rm -f "$old_env"
    fi
}

find_sddm_binary() {
    local name="$1" dir
    local IFS=:
    for dir in ${SDDM_SEARCH_PATH:-/usr/local/bin:/usr/bin:/bin}; do
        if [ -x "$dir/$name" ]; then
            echo "$dir/$name"
            return 0
        fi
    done
    return 1
}

sddm_has_xorg() {
    find_sddm_binary Xorg >/dev/null || find_sddm_binary X >/dev/null
}

sddm_packages() {
    printf '%s\n' sddm qt6-declarative qt6-svg "${PM_SDDM_EXTRA_PKGS[@]}"
    # (Xorg being there is no reason to leave it out: the login screen then ran on X11, picked or not)
    if [ "$SDDM_WAYLAND" = true ] \
        && ! find_sddm_binary kwin_wayland >/dev/null \
        && ! find_sddm_binary weston >/dev/null; then
        echo weston
    fi
}

install_dependencies() {
    local project_root="$1"
    local install_state="$2"

    # (the package lists brought up to date, and the graphics firmware hint)
    pm_prepare_desktop || true

    local target_list=() pkg
    mapfile -t target_list < <(target_packages "$project_root" | awk '!seen[$0]++')
    pkg_drop_unavailable target_list
    [ ${#PKG_UNAVAILABLE[@]} -gt 0 ] && echo -e "\e[36m[ INFO ]\e[0m Not available for ${OS_NAME:-this system}, so left out: ${PKG_UNAVAILABLE[*]}"

    if [[ "$install_state" == "fresh" ]]; then
        pm_full_upgrade
    fi

    local missing_raw
    if ! missing_raw=$(pm_missing_pkgs "${target_list[@]}"); then
        install_warn "What's installed here already couldn't be looked up, so every package was asked for again. The package manager's own error is in the install log."
    fi

    local MISSING_PKGS=()
    while IFS= read -r pkg; do
        [[ -n "$pkg" ]] && MISSING_PKGS+=("$pkg")
    done <<< "$missing_raw"

    FAILED_PKGS=()

    if [ ${#MISSING_PKGS[@]} -eq 0 ]; then
        echo -e "\n\e[32m  $(t "installer.deps.all_installed")\e[0m\n"
    else
        echo -e "\n\e[33m  $(t "installer.deps.missing_count" "count=${#MISSING_PKGS[@]}")\e[0m"
        echo -e "\n\e[36m[ INFO ]\e[0m $(t "installer.deps.installing_title")\n"

        local SAFE_JOBS=$(( $(nproc) / 2 ))
        [[ $SAFE_JOBS -lt 1 ]] && SAFE_JOBS=1
        [[ $SAFE_JOBS -gt 4 ]] && SAFE_JOBS=4

        if declare -f pm_install_batch >/dev/null; then
            pm_install_batch "${MISSING_PKGS[@]}"
            MISSING_PKGS=("${PM_BATCH_LEFT[@]}")
            PM_BATCH_TRIED=true
        fi

        for pkg in "${MISSING_PKGS[@]}"; do
            echo -e "\n\e[36m=================================================================\e[0m"
            echo -e "\e[34m::\e[0m \e[1m$(t "installer.deps.installing_pkg" "pkg=$pkg")\e[0m"
            echo -e "\e[36m=================================================================\e[0m"

            # (a program built from its source was tried in the batch already: a second build would
            # take as long and fail the same way)
            if [ "$PM_BATCH_TRIED" = true ] && pkg_is_src "$pkg"; then
                echo -e "\n\e[31m[ FAILED ] $(t "installer.deps.install_failed" "pkg=$pkg")\e[0m"
                FAILED_PKGS+=("$pkg")
                continue
            fi
            if pm_install_pkg "$pkg" "$SAFE_JOBS"; then
                echo -e "\n\e[32m[ OK ] $(t "installer.deps.install_ok" "pkg=$pkg")\e[0m"
            else
                echo -e "\n\e[31m[ FAILED ] $(t "installer.deps.install_failed" "pkg=$pkg")\e[0m"
                FAILED_PKGS+=("$pkg")
            fi
            sleep 0.2
        done
    fi

    install_fonts
    configure_qt_icon_theme
}
