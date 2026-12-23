#!/usr/bin/env bash
# `monolith login-theme`: Monolith's login screen theme put in place for the SDDM this computer
# has already (Settings → Lock & idle → Login screen → Set it up). Only the theme: its files and
# fonts, the folder the shell hands your look to, and SDDM told to use it
# (sddm.conf.d/10-monolith.conf). Other display managers, services and the rest of SDDM's settings
# are left as they are, and nothing is removed. Asks before doing anything; sudo asks your password.

INSTALL_DIR="$(dirname "$(realpath "${BASH_SOURCE[0]}")")"
die() { printf '\e[31m[ ERROR ]\e[0m %s\n' "$1" >&2; exit 1; }
ask() { local a; printf '%s [y/N] ' "$1"; read -r a; case "$a" in y | Y | yes | Yes) return 0 ;; esac; return 1; }

[ "$EUID" -eq 0 ] && die "Run it as your normal user, not root (it asks for sudo itself)."
[ -f "$INSTALL_DIR/modules/sddm.sh" ] || die "Monolith's installer files aren't here; run: monolith install"
source "$INSTALL_DIR/modules/sddm.sh"

# (SDDM itself is the system's: installed with its package manager, never here)
sddm_found=false
for b in sddm sddm-greeter-qt6 sddm-greeter; do
    command -v "$b" >/dev/null 2>&1 && { sddm_found=true; break; }
    for d in /usr/bin /usr/sbin /usr/local/bin /usr/local/sbin; do [ -x "$d/$b" ] && { sddm_found=true; break 2; }; done
done
# (MONOLITH_SDDM=yes|no: for tests, as the shell has it)
case "${MONOLITH_SDDM:-}" in yes) sddm_found=true ;; no) sddm_found=false ;; esac
[ "$sddm_found" = true ] || die "SDDM isn't installed. Install it from your distribution first (or pick Login screen in: monolith install)."

# the theme's files: beside this script (a checkout, or the installed Monolith's own copy)
root=""; r="$(dirname "$INSTALL_DIR")"
[ -f "$r/sddm/themes/monolith/Main.qml" ] && root="$r"
[ -n "$root" ] || die "The login theme's files aren't here ($r/sddm). Nothing was changed."

echo "This puts Monolith's login theme in place. Your password is asked once."
echo "SDDM's other settings, your display manager and its services stay as they are."
ask "Continue?" || { echo "Nothing was changed."; exit 0; }

sudo -v || die "No password given. Nothing was changed."
sddm_put_theme "$root" || die "The login theme couldn't be copied. The login screen you have stays as it is."
sddm_theme_conf || die "The theme's files are in place, but SDDM couldn't be told to use it ($SDDM_ETC/sddm.conf.d/10-monolith.conf). The login screen you have stays."

# another file SDDM reads after Monolith's may pick its own theme (KDE's kde_settings.conf,
# sddm.conf): changed only when you say so, a copy kept
win="$(sddm_theme_winner)"
wfile="${win%%	*}"; wtheme="${win#*	}"
if [ -n "$win" ] && [ "$wtheme" != monolith ]; then
    echo
    echo "SDDM reads $wfile after Monolith's settings, and it picks ${wtheme:+the theme }\"${wtheme:-its own theme}\"."
    if ask "Change it to Monolith's there? A copy of the file is kept first."; then
        keep="$(sddm_theme_take_over "$wfile")" && echo "Changed; the old file is kept as $keep" \
            || echo "Couldn't change it: set Current=monolith under [Theme] in $wfile yourself."
    else
        echo "Left as it is: Monolith's theme shows once Current=monolith is set under [Theme] in $wfile."
    fi
fi

# (what SDDM will really show, looked at again)
echo
if ! sddm_theme_active; then
    echo -e "\e[33mMonolith's login theme is copied, but it isn't the one that shows:\e[0m SDDM is still set to another one, as said above."
    exit 1
fi
echo -e "\e[32mMonolith's login theme is in place.\e[0m It shows the next time you log in."
echo "Its settings: Settings → Lock & idle → Login screen."
