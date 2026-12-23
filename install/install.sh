#!/usr/bin/env bash
# Parallax installer. Run it from a clone of the repo, through install/get.sh, or with
# `parallax install` once Parallax is installed.

setterm -blank 0 -powerdown 0 2>/dev/null || true

# Finish even if the terminal goes away: an update stops the shell, and older versions opened
# the update terminal inside the shell's process group, so stopping the shell closed the
# terminal mid-update (leaving no shell and dead keybinds).
trap '' HUP

# --update: no menu, just bring an existing install up to date from this tree (used by
# Settings -> About -> Update). Keeps your Umbriel config, login screen and settings.
# There is no download: the installer runs from the tree it lives in. (The old --offline and the
# clone of GitHub it belonged to are gone.)
UPDATE_ONLY=false
for arg in "$@"; do
    [ "$arg" = "--update" ] && UPDATE_ONLY=true
done

INSTALL_DIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")"
PROJECT_ROOT="$(dirname "$INSTALL_DIR")"

die() { printf '\e[31m[ ERROR ]\e[0m %s\n' "$1" >&2; exit 1; }

[ "$EUID" -eq 0 ] && die "Run the installer as your normal user, not root (it asks for sudo when needed)."
[ -d "$PROJECT_ROOT/parallax/shell" ] || die "This installer has to run from the repository it is part of (parallax/shell is missing next to it)."

# which package manager is this system's: PM_NAME=forge (SingularitySYS: ID=singularity, no apt) or
# PM_NAME=apt (Debian and distros made from it that still have apt; ID_LIKE says debian). Else 1, and
# why in PM_WHY. No version is checked: Parallax's own distro is a Debian 13 base, and on another
# Debian a package the release doesn't have is left out and said, one by one.
# PARALLAX_PM=forge|apt names the package manager when both are there, or when the system's name is
# none of the above (the tools still have to exist). (modules/pm.sh reads this function from here)
pm_detect() {
    local f=/etc/os-release id="" like="" name="" w known=false
    PM_NAME=""
    PM_WHY="This installer supports SingularitySYS (with forge), and Debian and the distros made from it that have apt."
    [ -f "$f" ] || f=/usr/lib/os-release
    if [ -f "$f" ]; then
        id="$(sed -n 's/^ID=//p' "$f" | tr -d "\"'")"
        like="$(sed -n 's/^ID_LIKE=//p' "$f" | tr -d "\"'")"
        name="$(sed -n 's/^PRETTY_NAME=//p' "$f" | tr -d "\"'")"
    fi
    command -v dpkg >/dev/null || { PM_WHY="This system (${name:-no name in /etc/os-release}) has no dpkg. $PM_WHY"; return 1; }
    for w in "$id" $like; do case "$w" in singularity | debian) known=true ;; esac; done
    if [ -n "${PARALLAX_PM:-}" ]; then known=true; fi
    if [ "$known" != true ]; then
        PM_WHY="This is ${name:-${id:-an unknown system}}, which isn't SingularitySYS or Debian or made from Debian. $PM_WHY"
        return 1
    fi
    case "${PARALLAX_PM:-}" in
        forge) command -v forge >/dev/null && { PM_NAME=forge; return 0; } ;;
        apt) command -v apt-get >/dev/null && { PM_NAME=apt; return 0; } ;;
        "")
            if command -v forge >/dev/null; then PM_NAME=forge; return 0; fi
            if command -v apt-get >/dev/null; then PM_NAME=apt; return 0; fi ;;
    esac
    PM_WHY="This system (${name:-${id:-unknown}}) has neither forge nor apt${PARALLAX_PM:+ (PARALLAX_PM=$PARALLAX_PM asked for ${PARALLAX_PM})}. $PM_WHY"
    return 1
}
pm_detect || die "$PM_WHY"

# (SingularitySYS has sudo in its base; a Debian with a password for root has none for you)
command -v sudo >/dev/null || die "Parallax installs its packages with sudo, which isn't here. As root (su -): $( [ "$PM_NAME" = forge ] && echo "forge install sudo" || echo "apt install sudo" ), then /usr/sbin/usermod -aG sudo $(id -un). Log out and in again, and run this again."

MODULES_DIR="$INSTALL_DIR/modules"

# --- modules ------------------------------------------------------------------------------------
source "$MODULES_DIR/pm.sh"
source "$MODULES_DIR/deps.sh"
source "$MODULES_DIR/service.sh"
source "$MODULES_DIR/deploy.sh"
source "$MODULES_DIR/native.sh"
source "$MODULES_DIR/apps.sh"
source "$MODULES_DIR/pam.sh"
source "$MODULES_DIR/sddm.sh"
source "$MODULES_DIR/umbriel.sh"
source "$MODULES_DIR/ui.sh"
source "$MODULES_DIR/wizard.sh"
source "$MODULES_DIR/strings.sh"

# read the install state first (later steps create the state folder)
INSTALL_STATE="$(detect_install_state)"
OLD_VERSION="$(installed_version)"
TARGET_VERSION="$(repo_version "$PROJECT_ROOT")"
TARGET_COMMIT="$(repo_commit "$PROJECT_ROOT")"

# (what it needs before its menus: said first, ui.sh)
early_ask || { echo "Nothing was changed."; exit 0; }
bootstrap_installer_deps
early_settle
# (python3 may only be here now: your login screen's look read with it)
[ "$SDDM_LOOK_KNOWN" = true ] || sddm_look_load
current_login_manager
DESKTOP=umbriel
# (Umbriel's keys: Parallax's, or its own with Parallax's shell keys added; as last time)
UMB_KEYS="$(cat "${XDG_CONFIG_HOME:-$HOME/.config}/umbriel/parallax/keys" 2>/dev/null)"; case "$UMB_KEYS" in own) ;; *) UMB_KEYS=parallax ;; esac

if [ "$UPDATE_ONLY" = true ]; then
    update_plan on
    # (an update: the full-screen display for its progress and its finish page, no questions)
    if ! wizard_start "install:Update"$'\x1d'"done:Done" 0; then
        printf "\n%sUpdating Parallax%s %s -> %s (%s)\n" "$BOLD" "$RESET" "${OLD_VERSION:-?}" "$TARGET_VERSION" "$TARGET_COMMIT"
    fi
else
    # the full-screen wizard (modules/wizard.sh, tui.py); the plain menu when it can't be shown
    if ! { wizard_start && wizard_run; }; then
        wizard_stop
        run_installer_ui
    fi
    # (what was set to Off or picked there, kept from here on: leaving the menus keeps nothing)
    picks_save
fi

# --- install ------------------------------------------------------------------------------------
# the steps it will take, in order (the install panel's list; the plain bars' count)
STEP_PLAN=("Packages")
STEP_PLAN+=("Parallax shell" "Apps" "Umbriel")
[ "$OPT_SDDM" = true ] && STEP_PLAN+=("Login screen")
STEP_PLAN+=("Settings" "Services")
STEP_TOTAL=${#STEP_PLAN[@]}

# the password once, up front: sudo forgets it after a few minutes, and a long build left the next
# package asking again, halfway through, maybe with no one there. Kept fresh every minute until
# the installer ends
if [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null; then
    # (in the full-screen display the password has its own page; when sudo still wants one after
    # it, or the page was left, it's asked in the plain terminal as before)
    if [ "$WIZ_ON" = true ] && ! sudo -n true 2>/dev/null; then
        wiz_password; _pw=$?
        if [ "$_pw" -eq 2 ] || [ "$_pw" -eq 3 ]; then wizard_stop; early_said "Nothing was changed."; exit 0; fi
        sudo -n true 2>/dev/null || wizard_stop
    fi
    if ! sudo -n true 2>/dev/null; then
        printf '\n%sParallax needs your password once, to install its packages.%s\n' "$BOLD" "$RESET"
    fi
    sudo -v || die "Parallax needs sudo to install its packages."
    ( while kill -0 "$$" 2>/dev/null; do sudo -n true 2>/dev/null; sleep 60; done ) &
    SUDO_KEEPALIVE=$!
    trap 'cleanup_terminal; pm_cleanup; kill "$SUDO_KEEPALIVE" 2>/dev/null' EXIT
fi

# from here on in the panel (progress, the steps, what it's doing), when the terminal can show it
if [ "$UPDATE_ONLY" = true ]; then progress_begin "Updating Parallax ${OLD_VERSION:-?} → $TARGET_VERSION" "$(T "Updating Parallax {} → {}" "${OLD_VERSION:-?}" "$TARGET_VERSION")"
else progress_begin "Installing Parallax $TARGET_VERSION" "$(T "Installing Parallax {}" "$TARGET_VERSION")"; fi
# (the display couldn't take the install over: closed, the plain bars instead)
[ "$PROG_WIZ" = true ] || wizard_stop

step "Packages"
install_dependencies "$PROJECT_ROOT" "$INSTALL_STATE"

step "Parallax shell"
# (its files copied next to the ones in place and checked, before anything is swapped: a full disk
# ends it here, with the Parallax you have as it was)
stage_shell "$PROJECT_ROOT" || deploy_failed
# the new shell first, while the one you have keeps running: nothing of the old one is removed
# until the new one is in place. When the build fails there is no new shell, and the old stays
if ! install_native "$PROJECT_ROOT"; then
    _wiz=$WIZ_ON
    progress_end
    [ "$_wiz" = true ] && wizard_failed "Its new shell could not be downloaded or built. The shell you have stays as it was." \
        "$(T "What went wrong is in {}" "${PROG_LOG/#$HOME/\~}")" "Try again later with: parallax install --update"
    wizard_stop
    declare -f tui_end >/dev/null && tui_end
    printf '\n%s%sParallax was not updated: its new shell could not be built.%s\n' "$BOLD" "$C_RED" "$RESET"
    printf 'The shell you have stays as it was. What went wrong is in %s\n' "${PROG_LOG:-the output above}"
    printf 'Try again later with: parallax install --update\n'
    command -v notify-send >/dev/null 2>&1 && notify-send -a Parallax -u critical "Parallax wasn't updated" "Its new shell couldn't be built; the one you have stays. parallax install --update tries again" 2>/dev/null
    exit 1
fi
SHELL_WAS_RUNNING=false
# the shell (on older installs the Quickshell one, older still the classic one: stopped too, and the
# program started in their place at the end)
pgrep -f 'quickshell -p [^ ]*/shell/shell\.qml' >/dev/null && SHELL_WAS_RUNNING=true
pgrep -f 'quickshell -p [^ ]*/quickshell/Shell\.qml' >/dev/null && SHELL_WAS_RUNNING=true
# the native shell (beta) too: its keeper first, so its going isn't taken for a crash; started
# again at the end, the new build
if native_running; then
    SHELL_WAS_RUNNING=true
    pkill -u "$(id -u)" -f '^(/bin/)?sh [^ ]*/parallax native-run$' 2>/dev/null || true
    pkill -u "$(id -u)" -x parallax-bar 2>/dev/null || true
fi
pkill -f 'quickshell -p [^ ]*/shell/shell\.qml' 2>/dev/null || true
command -v parallaxd >/dev/null 2>&1 && parallaxd stop >/dev/null 2>&1 || true
deploy_shell "$PROJECT_ROOT" || deploy_failed
# (a reinstall starts the settings afresh: before anything picked now is put in them. It was done
# at the end, and the terminal just picked went with them)
[ "$IS_REINSTALL" = true ] && settings_reset
step "Apps"
install_apps "$PROJECT_ROOT"
ensure_local_bin_path
install_desktop_entry "$PROJECT_ROOT"
deploy_dotfiles_extras "$PROJECT_ROOT"
setup_pam_service


# (the desktops whose setup didn't work: the finish page says so, wizard.sh)
SETUP_FAILED=()
# Umbriel itself is not a package and is not built here: Parallax's own updater fetches the release,
# checks its signature and installs it (docs/UMBRIEL_UPDATER.md). When there is none yet (not in the
# updater's folder, not the distro image's /opt/parallax/umbriel, not on the PATH) it is asked to,
# now: `parallax umbriel update --yes`, which also makes the login screen's entry and the
# screen-sharing portal file once it has installed it. An update of Parallax leaves an Umbriel that is
# there alone (Settings -> General -> Updates & about, or `parallax umbriel update`, keep it current).
# Not being able to fetch it (no network, no release published yet) is a warning, not a failure.
# This step then makes Parallax's config for it, when it is there.
step "Umbriel"
if ! umb_present; then
    umb_fetch || install_warn "$(T "Umbriel couldn't be installed now ({}). Try again with: {}" "${UMB_FETCH_WHY:-?}" "parallax umbriel update")"
fi
if umb_present; then
    umb_switch "$UMB_KEYS" || SETUP_FAILED+=(umbriel)
    # (the login screen's entry for it: needs sudo, which the installer has by now. Made again each time,
    # so its path to the parallax command is the one just installed)
    umb_session_install "$PROJECT_ROOT" "$BIN_DIR/parallax" || install_warn "$(T "The login screen's entry for Parallax couldn't be made ({}); {} starts it from a text console." "$(umb_session_file)" "parallax session")"
else
    install_warn "$(T "Umbriel isn't installed on this PC. Install it with {}; then run {}." "parallax umbriel update" "parallax umbriel on")"
fi

if [ "$OPT_SDDM" = true ]; then
    step "Login screen"
    setup_sddm "$PROJECT_ROOT" "$INSTALL_STATE" "$IS_REINSTALL"
# (an update: the login theme's files brought up to date, when it's Parallax's)
elif [ "$INSTALL_STATE" = current ]; then
    sddm_refresh_theme "$PROJECT_ROOT"
fi

step "Settings"
init_settings "$PROJECT_ROOT" "$(get_wallpaper_dir)" || true
# (the dock's first apps: the ones picked)
app_dock
# (the language picked on the installer's first page: Parallax's language too)
wizard_save_language
# (the login screen's background, picked in the installer's menu)
[ "$OPT_SDDM" = true ] && sddm_save_look

step "Services"
setup_services
write_version_state "$PROJECT_ROOT"

# start_shell: started, and looked for until it's there (STARTED_ON: where)
start_shell() {
    local log="$HOME/.cache/parallax/start.log" i
    mkdir -p "${log%/*}"
    "$BIN_DIR/parallax" start > "$log" 2>&1 < /dev/null
    for i in {1..40}; do
        # (there, and still there a moment later: not one that stops at once)
        native_running && sleep 1 && native_running && { PARALLAX_STARTED=true; STARTED_ON="$1"; return 0; }
        sleep 0.25
    done
    [ -s "$log" ] && sed 's/^/  /' "$log"
    install_warn "$(T "Parallax's shell didn't start. Try again with: {}. What went wrong is in {}" "parallax start" "~/.local/state/parallax/shell.log")"
}
# Inside Umbriel with Parallax as its shell: the shell this install stopped comes back straight away.
# Anywhere else it starts at the next login.
if [ -n "${UMBRIEL_SOCKET:-}" ] && [ "$SHELL_WAS_RUNNING" = true ] && umb_switched; then
    start_shell umbriel
fi

_wiz=$PROG_WIZ
progress_end
if [ "$TUI_ON" = true ] || { [ "$_wiz" = true ] && [ "$WIZ_ON" = true ]; }; then
    # (the finish screen in the panel, updates too: Later / Restart now)
    draw_completion_screen
elif [ "$UPDATE_ONLY" = true ]; then
    printf "\n%s%sParallax is up to date (%s).%s\n" "$BOLD" "$C_GREEN" "$TARGET_VERSION" "$RESET"
    if [ ${#FAILED_PKGS[@]} -gt 0 ]; then
        printf "%sThese packages failed to install: %s%s\n" "$C_RED" "${FAILED_PKGS[*]}" "$RESET"
    fi
    printf "A restart makes sure everything (keybinds, login screen, services) uses the new version.\n"
    answer=""
    if { : < /dev/tty; } 2>/dev/null; then
        printf "\n%s%sRestart your computer now?%s\n" "$BOLD" "$C_CYAN" "$RESET"
        read -r -p "  [y] restart now   [n] later: " answer < /dev/tty || true
    elif command -v notify-send >/dev/null 2>&1 && { [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] || [ -S "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/bus" ]; }; then
        # no terminal to ask in: ask with a notification instead
        # (only inside a session, where one can be shown: an update run over ssh or from a timer
        # sat here for the quarter of an hour below)
        # (an answer within a quarter of an hour, else "later": with no notification server to show
        # it, notify-send waited for ever and the update never finished)
        answer=$(timeout 900 notify-send -a "Parallax" -u critical -A "y=Restart now" -A "n=Later" --wait \
            "Parallax updated to $TARGET_VERSION" "Restart now so everything uses the new version?" 2>/dev/null)
    fi
    if [[ "$answer" =~ ^[Yy] ]]; then
        enable_later_services
        systemctl reboot 2>/dev/null || loginctl reboot 2>/dev/null || sudo reboot
    else
        printf "OK, the new version is active; restart whenever you like.\n"
        command -v notify-send >/dev/null 2>&1 && notify-send -a "Parallax" "Parallax updated to $TARGET_VERSION" "Restart later so keybinds, login screen and services pick it up." 2>/dev/null || true
    fi
else
    draw_completion_screen
fi

# (runit: the login screen switched on now that the install is over: switching it on starts it)
enable_later_services
