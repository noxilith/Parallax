#!/usr/bin/env bash
# A look at the installer's full-screen pages with made-up data. It installs nothing, changes
# nothing and asks nothing of the system: the password page takes the word "demo", the install is
# a few sleeps.
#
#   bash install/preview.sh            the whole wizard, as on a PC without Parallax
#   bash install/preview.sh current    as on a PC that has Parallax (Update / Change / Reinstall)
#   bash install/preview.sh fail       the install stopping halfway
#   PARALLAX_NO_ANIM=1 …               without the animations; --lang CODE starts in a language
INSTALL_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$INSTALL_DIR")"
export PARALLAX_TUI_DEMO=1
KIND=install
while [ $# -gt 0 ]; do
    case "$1" in --lang) INSTALL_LANG=$2; shift ;; *) KIND=$1 ;; esac
    shift
done

BOLD=$'\e[1m'; RESET=$'\e[0m'
tui_ok() { [ -t 0 ] && [ -t 1 ] && [ "${TERM:-dumb}" != dumb ]; }
source "$INSTALL_DIR/modules/wizard.sh"
# (the apps to pick: their names and texts; nothing in it runs anything)
BIN_DIR=/nonexistent
source "$INSTALL_DIR/modules/deps.sh"
source "$INSTALL_DIR/modules/sddm.sh"
APP_PICKS_FILE=/nonexistent/app-picks
source "$INSTALL_DIR/modules/apps.sh"
app_installed() { case "$2" in kitty | firefox | thunar) return 0 ;; esac; return 1; }
trap 'wizard_stop' EXIT
trap 'wizard_stop; exit 130' INT TERM

# --- made-up data ----------------------------------------------------------------------------
TARGET_VERSION="$(cat "$PROJECT_ROOT/parallax/version.txt" 2>/dev/null || echo 0.0.0)"; TARGET_COMMIT=preview
OLD_VERSION=""; INSTALL_STATE=new
[ "$KIND" = current ] && { INSTALL_STATE=current; OLD_VERSION="7.4.0"; }
USER_NAME=you; OS_NAME="Example Linux"; CPU_INFO="Example CPU 8-Core"; GPU_INFO="Example Graphics"
PM_NAME=forge
pm_has_pkg() { return 0; }; APP_AVAIL=(); apps_load
DESKTOP=umbriel; UMB_KEYS=parallax
OPT_SDDM=true; REPLACE_DM=""; SDDM_LOOK=wallpaper; SDDM_ANIM=true; SDDM_WAYLAND=true
IS_REINSTALL=false; UPDATE_ONLY=false; PARALLAX_STARTED=false
FAILED_PKGS=(); SETUP_FAILED=()
CURRENT_DM=gdm; OTHER_DMS=gdm; EARLY_DONE=()
current_login_manager() { :; }
update_plan() { IS_REINSTALL=false; if [ "$1" = on ]; then OPT_SDDM=false; else OPT_SDDM=true; fi; }
compositor_present() { return 1; }   # (Umbriel isn't installed: its note is shown)
umb_present() { return 1; }
deb_spec() { :; }   # (the real one reads deb-map.txt)
gpu_node_here() { return 0; }; vm_here() { return 1; }
compositor_name() { echo Umbriel; }
compositor_packages() { echo "xdg-desktop-portal-wlr xwayland "; }
PKGS=(xwayland xdg-desktop-portal-wlr qt6-wayland python matugen jq git wl-clipboard pipewire wireplumber grim procps-ng
      slurp cliphist brightnessctl playerctl ffmpeg mpv imagemagick networkmanager bluez upower power-profiles-daemon
      fontconfig noto-fonts noto-fonts-cjk noto-fonts-emoji kitty librewolf 7zip poppler udisks2 mission-center sddm qt6-svg
      qt6-multimedia xdg-desktop-portal-gtk wf-recorder cava ddcutil libnotify polkit unzip curl)
declare -A PKG_PICK=()
all_target_packages() { printf '%s\n' $(compositor_packages) "${PKGS[@]:2}"; }
pm_missing_pkgs() { local p i=0; for p in "$@"; do i=$(( i + 1 )); (( i % 3 == 0 )) && echo "$p"; done; sleep 0.6; }
pick_of_r() { REPLY=${PKG_PICK[$1]:-c}; }
pkg_needed() { [[ " qt6-wayland python matugen jq git wl-clipboard pipewire wireplumber grim procps-ng $(compositor_packages)" == *" $1 "* ]]; }
picks_save() { :; }
# (the real one asks sudo whether a password is needed: here the page is always shown)
wiz_password() {
    ui_send auth "Your password" "Parallax needs it once, to install its packages and set up the login screen. It goes to sudo and nowhere else. (Preview: type demo.)" || return 1
    case "$UI_PICK" in ok) return 0 ;; quit) return 3 ;; *) return 2 ;; esac
}

if ! wizard_start; then echo "The full-screen display can't start here (python3 and a real terminal are needed)."; exit 1; fi
wizard_run || { wizard_stop; echo "The display stopped."; cat "${WIZ_DIR:-/dev/null}/err" 2>/dev/null; exit 1; }

# --- a made-up install ------------------------------------------------------------------------
LOG=$(mktemp); trap 'wizard_stop; rm -f "$LOG"' EXIT
STEP_PLAN=("Packages")
STEP_PLAN+=("Parallax shell" "Apps" "$(compositor_name)")
[ "$OPT_SDDM" = true ] && STEP_PLAN+=("Login screen")
STEP_PLAN+=("Settings" "Services")
ui_send progress "$(T "Installing Parallax {}" "$TARGET_VERSION")" "$LOG" "" "$(IFS=$'\x1d'; printf '%s' "${STEP_PLAN[*]}")" || exit 1
n=0
for s in "${STEP_PLAN[@]}"; do
    ui_send step "$s" || exit 1
    printf '\n==> %s\n' "$s" >> "$LOG"
    for i in 1 2 3 4 5 6 7 8; do
        n=$(( n + 1 ))
        case $s in
            Packages) printf '(%d/8) installing %s\n' "$i" "${PKGS[$(( n % ${#PKGS[@]} ))]}" >> "$LOG" ;;
            "Parallax shell") printf 'copying shell files … %d%%\n' $(( i * 12 )) >> "$LOG" ;;
            *) printf '%s: part %d done\n' "$s" "$i" >> "$LOG" ;;
        esac
        sleep "${PREVIEW_PACE:-0.18}"
        if [ "$KIND" = fail ] && [ "$s" = "Parallax shell" ] && [ "$i" = 5 ]; then
            echo "error: the download stopped (made up)" >> "$LOG"
            wizard_failed "Its new shell could not be downloaded or built. The shell you have stays as it was." \
                "$(T "What went wrong is in {}" "$LOG")" "Try again later with: parallax install --update"
            wizard_stop
            echo "Preview over (the failed install). Nothing was installed or changed."
            exit 0
        fi
    done
done
wizard_done
wizard_stop
echo "Preview over (picked: ${DONE_PICK:-nothing}). Nothing was installed or changed."
