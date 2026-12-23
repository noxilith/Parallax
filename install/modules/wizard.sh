#!/usr/bin/env bash
# The installer's full-screen pages. install/tui.py draws them and reads the keys; this file says
# what's on each and what a pick does. One request a line down a named pipe, one answer back:
#
#   ui_send FIELD…          a request (fields joined by \x1f); the answer in UI_PICK, UI_ARG, UI_ARG2
#   row KIND ID LABEL VALUE VKIND DESC EXTRA      a row of the page being built (UI_ROWS)
#   form ID STEP TITLE SUB OPTS                   shows the rows; what was picked in UI_PICK/UI_ARG
#   T "…{}…" VALUE…         a sentence with values in it, so it can be shown in another language
#
# All of it is in English here; tui.py translates what it shows (install/i18n). When python3
# isn't there, the terminal can't do it, or the display stops halfway, the installer goes on with
# the plain menu (ui.sh): wizard_run returns 1, WIZ_ON is false.

WIZ_ON=false
WIZ_DIR=""
WIZ_PID=""
INSTALL_LANG="${INSTALL_LANG:-}"
LANG_PICKED=false
# (true: this sudo can't be asked from a page; the terminal asks instead)
WIZ_PW_PLAIN=${WIZ_PW_PLAIN:-false}
WIZ_MODE=install          # install, update or reinstall (what the last page's button says)
WIZ_STEPS="lang:Language"$'\x1d'"welcome:Welcome"$'\x1d'"setup:Setup"$'\x1d'"packages:Packages"$'\x1d'"review:Review"$'\x1d'"install:Install"$'\x1d'"done:Done"

T() { local IFS=$'\x1e'; printf '%s' "$*"; }
# a T sentence filled in, in English (the plain screens)
tfill() {
    local IFS=$'\x1e' parts out a
    read -r -a parts <<<"$1"
    out=${parts[0]}
    for a in "${parts[@]:1}"; do out=${out/\{\}/"$a"}; done
    printf '%s' "$out"
}

# the language to start in: Parallax's own when it's set, else the system's
wizard_lang_guess() {
    command -v python3 >/dev/null 2>&1 || { echo en; return; }
    python3 - "$HOME/.config/parallax/next.json" "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" 2>/dev/null <<'PY' || echo en
import json, sys
have = ["en", "el", "tr", "es", "cs", "it", "fr", "de", "pt", "pl", "nl", "ro", "uk", "ru", "ja", "ko", "zh-CN"]
lang = ""
try:
    lang = json.load(open(sys.argv[1])).get("general", {}).get("language", "")
except Exception:
    pass
if lang not in have:
    loc = sys.argv[2].split(".")[0].replace("_", "-")
    lang = "zh-CN" if loc.lower().startswith("zh") else loc.split("-")[0].lower()
print(lang if lang in have else "en")
PY
}

# the display started and answering: 0. No python, no terminal for it, PARALLAX_PLAIN or
# PARALLAX_CLASSIC_UI set: 1, and the plain menu is used
wizard_start() {
    [ "$WIZ_ON" = true ] && return 0
    [ -z "${PARALLAX_CLASSIC_UI:-}" ] || return 1
    tui_ok || return 1
    command -v python3 >/dev/null 2>&1 && command -v mkfifo >/dev/null 2>&1 || return 1
    local py="$INSTALL_DIR/tui.py"
    [ -f "$py" ] || return 1
    WIZ_DIR=$(mktemp -d 2>/dev/null) || return 1
    chmod 700 "$WIZ_DIR"
    mkfifo -m 600 "$WIZ_DIR/req" "$WIZ_DIR/rep" 2>/dev/null || { rm -rf "$WIZ_DIR"; return 1; }
    # (read-write on both: opening one end of a pipe alone waits for the other, for ever if the
    # display never starts)
    exec {UI_W}<>"$WIZ_DIR/req" {UI_RD}<>"$WIZ_DIR/rep" || { rm -rf "$WIZ_DIR"; return 1; }
    python3 "$py" --req "$WIZ_DIR/req" --rep "$WIZ_DIR/rep" --i18n "$INSTALL_DIR/i18n" \
        --shell-i18n "$PROJECT_ROOT/parallax/shell/i18n" --ppid $$ < /dev/tty > /dev/tty 2> "$WIZ_DIR/err" &
    WIZ_PID=$!
    WIZ_ON=true
    [ -n "$INSTALL_LANG" ] || INSTALL_LANG="$(wizard_lang_guess)"
    if ! ui_send hello; then return 1; fi
    ui_send init "version=${TARGET_VERSION:-} (${TARGET_COMMIT:-})" "lang=$INSTALL_LANG" "steps=${1:-$WIZ_STEPS}" "intro=${2:-1}" || return 1
    return 0
}

# the display closed and the terminal as it was
wizard_stop() {
    [ "$WIZ_ON" = true ] || return 0
    WIZ_ON=false
    if [ -n "$WIZ_PID" ] && kill -0 "$WIZ_PID" 2>/dev/null; then
        printf 'quit\n' >&"$UI_W" 2>/dev/null
        local i
        for i in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$WIZ_PID" 2>/dev/null || break; sleep 0.05; done
        kill "$WIZ_PID" 2>/dev/null
        wait "$WIZ_PID" 2>/dev/null
    fi
    exec {UI_W}>&- {UI_RD}<&- 2>/dev/null
    # (what it said when it stopped by itself, kept for whoever looks into it)
    if [ -s "$WIZ_DIR/err" ]; then mkdir -p "$HOME/.cache/parallax" 2>/dev/null && cp -f "$WIZ_DIR/err" "$HOME/.cache/parallax/installer-display.log" 2>/dev/null; fi
    [ -n "$WIZ_DIR" ] && rm -rf "$WIZ_DIR"
    WIZ_DIR=""; WIZ_PID=""
    # (whatever state it left the terminal in, should it have stopped by itself)
    printf '\e[0m\e[?7h\e[?25h\e[?1049l' > /dev/tty 2>/dev/null || true
    stty sane 2>/dev/null < /dev/tty || true
}

ui_send() {
    [ "$WIZ_ON" = true ] || return 1
    local IFS=$'\x1f' line
    line="$*"
    line=${line//$'\n'/ }
    printf '%s\n' "$line" >&"$UI_W" 2>/dev/null || { wizard_stop; return 1; }
    UI_REPLY=""
    # (an answer can take as long as someone looks at a page: waited for a second at a time, for
    # as long as the display is alive)
    while ! IFS= read -r -t 1 -u "$UI_RD" UI_REPLY; do
        kill -0 "$WIZ_PID" 2>/dev/null || { wizard_stop; return 1; }
    done
    IFS=$'\x1f' read -r UI_PICK UI_ARG UI_ARG2 <<<"$UI_REPLY"
    [ "$UI_PICK" != error ]
}

UI_ROWS=()
rows_reset() { UI_ROWS=(); }
row() { local IFS=$'\x1d' r; r="$*"; UI_ROWS+=("${r//$'\n'/ }"); }
form() { ui_send form "$1" "$2" "$3" "${4:-}" "${5:-}" "${UI_ROWS[@]}"; }

onoff() { [ "$1" = true ] && echo on || echo off; }

# a choice row's next value (Right, Enter), or the one before (Left: the display sends "back"):
# wiz_next <current> <values…>
wiz_next() {
    local cur=$1 i n; shift; n=$#
    local -a o=("$@")
    for (( i = 0; i < n; i++ )); do [ "${o[$i]}" = "$cur" ] && break; done
    [ "$i" -ge "$n" ] && { echo "${o[0]}"; return; }
    if [ "${UI_ARG2:-}" = back ]; then echo "${o[$(( (i + n - 1) % n ))]}"; else echo "${o[$(( (i + 1) % n ))]}"; fi
}

# leave? 0 when yes (nothing has been changed yet at any point the wizard asks this, but for what
# was needed to show these pages, asked about before them: ui.sh, early_ask)
wiz_leave() {
    local l
    rows_reset
    if [ ${#EARLY_DONE[@]} -gt 0 ]; then
        row text "" "Nothing else has been changed on this PC. This was done before these pages, and stays:"
        for l in "${EARLY_DONE[@]}"; do row text "" "$l"; done
    else row text "" "Nothing has been changed on this PC."; fi
    row btn stay "Stay" "" primary "Back to where you were."
    row btn leave "Leave" "" plain "Close the installer."
    form leave "${1:-welcome}" "Leave the installer?" || return 0
    [ "$UI_PICK" = pick ] && [ "$UI_ARG" = leave ]
}

# --- the pages: 0 on, 2 back, 3 leave, 4 straight to the last page, 1 the display is gone ------
wiz_lang() {
    while true; do
        ui_send langpage "$INSTALL_LANG" || return 1
        case "$UI_PICK" in
            pick)
                local code=$UI_ARG
                [ "$code" = "@next" ] && code=$UI_ARG2
                if [ -n "$code" ] && [ "$code" != "$INSTALL_LANG" ]; then INSTALL_LANG=$code; LANG_PICKED=true; fi
                ui_send lang "$INSTALL_LANG" || return 1
                return 0 ;;
            back) ;;
            quit) return 3 ;;
        esac
    done
}

wiz_welcome() {
    local cpu=${CPU_INFO// Processor/} gpu=${GPU_INFO#Advanced Micro Devices, Inc. } pm=${PM_NAME:-forge}
    # (what's left of the card's id when its name was cut at the colon: " [1002")
    gpu=$(sed -E 's/ *\[[0-9a-f]{4}$//' <<<"$gpu")
    while true; do
        rows_reset
        row text "" "Parallax is a desktop shell: the bar, the menus, the settings, the lock screen and everything around them, running on the Umbriel compositor."
        row gap
        row kv "" "Version" "$TARGET_VERSION ($TARGET_COMMIT)"
        [ -n "$OLD_VERSION" ] && row kv "" "Installed now" "$OLD_VERSION"
        row kv "" "User" "$USER_NAME"
        row kv "" "System" "$OS_NAME"
        row kv "" "Processor" "$cpu"
        row kv "" "Graphics" "$gpu"
        row kv "" "Packages from" "$pm"
        row gap
        if [ ${#EARLY_DONE[@]} -gt 0 ]; then row good "" "Nothing more on this PC is changed until you say so on the last page."
        else row good "" "Nothing on this PC is changed until you say so on the last page."; fi
        if [ "$INSTALL_STATE" = current ]; then
            row btn update "Update" "" primary "Bring Parallax up to date. Your settings and your choices stay as they are."
            row btn setup "Change the setup" "" plain "Go through the choices again: login screen, keybinds, packages."
            row btn reinstall "Reinstall" "" danger "Install again from scratch, with fresh settings. Yours are backed up first."
        else
            row btn start "Start" "" primary "Go through a few choices, then install."
        fi
        row btn exit "Exit" "" plain "Leave without changing anything."
        form welcome welcome "Welcome to Parallax" "The desktop shell for Umbriel" || return 1
        case "$UI_PICK" in
            back) return 2 ;;
            quit) return 3 ;;
            pick) case "$UI_ARG" in
                    start) WIZ_MODE=install; update_plan off; return 0 ;;
                    setup) WIZ_MODE=update; update_plan off; return 0 ;;
                    reinstall) WIZ_MODE=reinstall; update_plan off; IS_REINSTALL=true; return 0 ;;
                    update) WIZ_MODE=update; update_plan on; WIZ_PKG_KEY=""; return 4 ;;
                    exit) return 3 ;;
                esac ;;
        esac
    done
}

wiz_setup() {
    declare -f current_login_manager >/dev/null && current_login_manager
    local dm; dm="$(other_dms_named)"
    while true; do
        sddm_wayland_offered || SDDM_WAYLAND=false
        rows_reset
        row head "" "Umbriel"
        row item umbkeys "Keybinds" "$([ "$UMB_KEYS" = parallax ] && echo "Parallax's" || echo "Umbriel's")" word \
            "$([ "$UMB_KEYS" = parallax ] && echo "Parallax's keys, the same as on niri; Umbriel's own stay where Parallax has none. Keys in your config win." || echo "Umbriel's own keys; Parallax adds its shell's keys where they're free. Keys in your config win.")"
        if compositor_present; then row text "" "$(T "Your {} config is backed up before anything is changed." "Umbriel")"
        else row warn "" "Umbriel isn't installed on this PC. The installer fetches it with \`parallax umbriel update\` (Parallax's release site has to be reachable); Parallax's config for it is made once it is there."; fi
        row gap
        row head "" "Login screen"
        if ! sddm_offered; then
            OPT_SDDM=false
            row text "" "This system has no SDDM: log in on the first text console, and Parallax's desktop starts there."
        else row item sddm "Parallax's login screen" "" "$(onoff "$OPT_SDDM")" \
            "SDDM with Parallax's theme: your wallpaper and colours, a clock, your picture. What you see when the PC starts."; fi
        if [ "$OPT_SDDM" = true ]; then
            if [ -n "$dm" ]; then
                row item rdm "$(T "Turn off {}" "$dm")" "$(replace_dm && echo Yes || echo No)" word \
                    "$(replace_dm && T "Only one login screen can run: {} is switched off so Parallax's can start instead." "$dm" || T "{} stays your login screen. Parallax's theme is put in place for SDDM, which isn't started." "$dm")"
            fi
            local look
            case "$SDDM_LOOK" in mono) look="Monochrome" ;; colours) look="Your colours" ;; black) look="Black" ;; *) look="Your wallpaper" ;; esac
            row item look "Background" "$look" word \
                "Your wallpaper, blurred. Monochrome: it in greys. Your colours: soft light in your theme's colours. Black: a dim glow of your accent."
            row item anim "Moving background" "" "$(onoff "$SDDM_ANIM")" \
                "The background drifts and zooms very slowly. Off: it stays still."
            if ! sddm_wayland_offered; then row text "" "The login screen runs on X11 here (Wayland needs weston, which isn't installed)."
            else row item way "Runs on" "$([ "$SDDM_WAYLAND" = true ] && echo Wayland || echo X11)" word \
                "Wayland is newer and smoother. X11 works on more graphics drivers: pick it if the login screen stays black."; fi
        fi
        row btn next "Next" "" primary "On to the packages."
        row btn back "Back" "" plain "Back to the welcome page."
        form setup setup "Setup" "What else Parallax sets up. Enter changes the one you're on." || return 1
        case "$UI_PICK" in
            back) return 2 ;;
            quit) return 3 ;;
            pick) case "$UI_ARG" in
                    umbkeys) UMB_KEYS=$([ "$UMB_KEYS" = parallax ] && echo own || echo parallax) ;;
                    sddm)
                        OPT_SDDM=$([ "$OPT_SDDM" = true ] && echo false || echo true); WIZ_PKG_KEY=""
                        # (what you picked about the other one stays picked)
                        [ "$OPT_SDDM" = true ] && [ -n "$dm" ] && REPLACE_DM=${REPLACE_DM:-true} ;;
                    rdm) REPLACE_DM=$(replace_dm && echo false || echo true) ;;
                    look) SDDM_LOOK_PICKED=true; SDDM_LOOK=$(wiz_next "$SDDM_LOOK" wallpaper mono colours black) ;;
                    anim) SDDM_ANIM_PICKED=true; SDDM_ANIM=$([ "$SDDM_ANIM" = true ] && echo false || echo true) ;;
                    way) SDDM_WAYLAND=$([ "$SDDM_WAYLAND" = true ] && echo false || echo true) ;;
                    next) return 0 ;;
                    back) return 2 ;;
                esac ;;
        esac
    done
}

# the packages Parallax wants with these choices: WIZ_PKGS (still to install first), which are
# missing (WIZ_MISSING). Worked
# out again only when a choice that changes the list did
WIZ_PKG_KEY=""
declare -A WIZ_MISSING=() WIZ_APP_HERE=()
WIZ_PKGS=()
WIZ_NOPKG=()
wiz_pkg_gather() {
    local key="$DESKTOP $OPT_SDDM $SDDM_WAYLAND ${APP_PICK[*]}"
    [ "$key" = "$WIZ_PKG_KEY" ] && return 0
    ui_send busy "Looking at what's installed" || return 1
    local names=() p missing_raw
    mapfile -t names < <(all_target_packages "$PROJECT_ROOT" | awk '!seen[$0]++')
    # (the ones this system has no package for: said on the last page, not counted as to install)
    if declare -f pkg_drop_unavailable >/dev/null; then pkg_drop_unavailable names; WIZ_NOPKG=("${PKG_UNAVAILABLE[@]}"); fi
    missing_raw=$(pm_missing_pkgs "${names[@]}" 2>/dev/null)
    WIZ_MISSING=(); WIZ_PKGS=()
    while IFS= read -r p; do [[ -n "$p" ]] && WIZ_MISSING["$p"]=1; done <<<"$missing_raw"
    for p in "${names[@]}"; do [[ -n "${WIZ_MISSING[$p]:-}" ]] && WIZ_PKGS+=("$p"); done
    for p in "${names[@]}"; do [[ -z "${WIZ_MISSING[$p]:-}" ]] && WIZ_PKGS+=("$p"); done
    # (which of the apps offered are here already)
    WIZ_APP_HERE=()
    local g o
    for g in "${APP_GROUPS[@]}"; do
        for o in $(app_options "$g"); do app_installed "$g" "$o" && WIZ_APP_HERE["$g;$o"]=1; done
    done
    WIZ_PKG_KEY=$key
}
wiz_packages() {
    wiz_pkg_gather || return 1
    local modes sub p m ok rows=() changed kv g o st S=$'\x1d'
    modes="c=Install,x=Off"
    sub="The apps Parallax's keys open, one of each, then everything else it installs. Off: it isn't installed (what the shell needs can't be turned off)."
    # the apps, one of each group (None: nothing installed, the key opens the one you have)
    for g in "${APP_GROUPS[@]}"; do
        rows+=("H$S$(app_group_title "$g")$S$(app_group_about "$g")")
        for o in $(app_options "$g") none; do
            if [ "$o" = none ]; then st=-; elif [ -n "${WIZ_APP_HERE[$g;$o]:-}" ]; then st=i; else st=m; fi
            rows+=("A$S$g$S$o$S$([ "$o" = none ] && echo "None" || app_name "$g" "$o")$S$st$S$([ "$(app_pick "$g")" = "$o" ] && echo 1 || echo 0)")
        done
    done
    # the packages, by what they're for (the apps' own are their picks above)
    pkg_groups_prepare
    local -A by=()
    for p in "${WIZ_PKGS[@]}"; do pkg_group_r "$p"; [ "$REPLY" = apps ] || by[$REPLY]+="$p "; done
    for g in "${PKG_GROUPS[@]}"; do
        [ -n "${by[$g]:-}" ] || continue
        rows+=("H$S$(pkg_group_title "$g")$S$(pkg_group_about "$g")")
        for p in ${by[$g]}; do
            pick_of_r "$p"; m=$REPLY
            [ "$m" = b ] && m=c
            if pkg_needed "$p"; then ok="!"; else ok="cx"; fi
            rows+=("P$S$p$S$([ -n "${WIZ_MISSING[$p]:-}" ] && echo m || echo i)$S$m$S$ok")
        done
    done
    ui_send pkgs "Packages" "$sub" "$modes" "${rows[@]}" || return 1
    changed=$UI_ARG
    if [ -n "$changed" ] && [ "$UI_PICK" != quit ]; then
        local IFS=$'\x1d' apps_changed=false
        for kv in $changed; do
            p=${kv%%=*}; m=${kv##*=}
            # (an app picked: "@group=option")
            if [ "${p:0:1}" = @ ]; then app_set "${p:1}" "$m"; apps_changed=true; continue; fi
            pkg_needed "$p" && continue
            case $m in c|x) PKG_PICK["$p"]=$m ;; esac
        done
        unset IFS
        # (kept in memory: install.sh saves them once you've said Install)
        # (other apps: their packages and helpers change, the page is made again from them)
        if [ "$apps_changed" = true ] && [ "$UI_PICK" = done ]; then WIZ_PKG_KEY=""; fi
    fi
    case "$UI_PICK" in done) return 0 ;; back) return 2 ;; quit) return 3 ;; esac
    return 0
}

wiz_review() {
    wiz_pkg_gather || return 1
    local p m n_new=0 n_here=0 n_off=0 dname label
    for p in "${WIZ_PKGS[@]}"; do
        pick_of_r "$p"; m=$REPLY
        if [ "$m" = x ] && ! pkg_needed "$p"; then n_off=$(( n_off + 1 ))
        elif [ -n "${WIZ_MISSING[$p]:-}" ]; then n_new=$(( n_new + 1 ))
        else n_here=$(( n_here + 1 )); fi
    done
    dname="$(compositor_name)"
    case "$WIZ_MODE" in update) label="Update" ;; reinstall) label="Reinstall" ;; *) label="Install" ;; esac
    while true; do
        rows_reset
        row kv "" "Parallax" "$TARGET_VERSION ($TARGET_COMMIT)"
        if compositor_present; then row kv "" "Desktop" "$dname"
        else row kv "" "Desktop" "$(T "{} (not installed: \`parallax umbriel update\`)" "$dname")" warn; fi
        row kv "" "Keybinds" "$([ "$UMB_KEYS" = parallax ] && echo "Parallax's" || echo "Umbriel's")"
        row kv "" "Packages" "$(T "{} to install, {} here already, {} off" "$n_new" "$n_here" "$n_off")"
        local g
        for g in "${APP_GROUPS[@]}"; do row kv "" "$(app_group_title "$g")" "$(app_name "$g" "$(app_pick "$g")")"; done
        if [ "$OPT_SDDM" = true ]; then
            local look
            case "$SDDM_LOOK" in mono) look="Monochrome" ;; colours) look="Your colours" ;; black) look="Black" ;; *) look="Your wallpaper" ;; esac
            row kv "" "Login screen" "$(T "{}, on {}" "$look" "$(sddm_way_planned)")"
            [ -n "$OTHER_DMS" ] && row kv "" "$(T "Turn off {}" "$(other_dms_named)")" "$(replace_dm && echo Yes || echo No)"
        elif ! sddm_offered; then row kv "" "Login screen" "The first text console"
        else row kv "" "Login screen" "Off"; fi
        row gap
        if [ "$WIZ_MODE" = reinstall ]; then
            row warn "" "Reinstall: your Parallax settings are backed up, then made fresh."
        elif [ "$WIZ_MODE" = update ]; then
            row good "" "Your settings stay as they are."
        fi
        if [ ${#WIZ_NOPKG[@]} -gt 0 ]; then
            local nopkg; nopkg="$(printf '%s, ' "${WIZ_NOPKG[@]}")"
            row text "" "$(T "Not packaged for {}, so left out: {}. What uses them isn't there or works in a simpler way." "${OS_NAME:-this system}" "${nopkg%, }")"
            [[ " ${WIZ_NOPKG[*]} " == *" matugen "* ]] && row text "" "Without matugen, Parallax makes the colours from your wallpaper itself."
        fi
        row text "" "It asks for your password once, to install packages. Then it runs by itself."
        row btn install "$label" "" primary "Start now."
        row btn back "Back" "" plain "Change something first."
        form review review "Ready" "This is what happens when you go on." || return 1
        case "$UI_PICK" in
            back) return 2 ;;
            quit) return 3 ;;
            pick) case "$UI_ARG" in
                    back) return 2 ;;
                    install)
                        wiz_password; case $? in 0) return 0 ;; 1) return 1 ;; 3) return 3 ;; esac ;;
                esac ;;
        esac
    done
}

# the password, asked on a page of its own and checked there (sudo -S -v): 0 it's in (or none is
# needed), 2 back, 3 leave, 1 the display is gone
wiz_password() {
    [ "$(id -u)" -ne 0 ] && command -v sudo >/dev/null 2>&1 || return 0
    sudo -n true 2>/dev/null && return 0
    [ "$WIZ_PW_PLAIN" = true ] && return 0
    local title="Your password" text="Parallax needs it once, to install its packages and set up the login screen. It goes to sudo and nowhere else."
    ui_send auth "$title" "$text" || return 1
    # (plain: this sudo can't be asked from a page; the terminal asks, install.sh)
    case "$UI_PICK" in ok) return 0 ;; plain) WIZ_PW_PLAIN=true; return 0 ;; quit) return 3 ;; *) return 2 ;; esac
}

# The wizard: 0 with every choice made (install.sh goes on), 1 when the display is gone (the plain
# menu takes over); leaving closes the installer here
wizard_run() {
    local pages=(lang welcome setup packages review) i=0 quick=false
    while (( i < ${#pages[@]} )); do
        "wiz_${pages[$i]}"
        case $? in
            0) i=$(( i + 1 )); [ "${pages[$i]:-}" = review ] || quick=false ;;
            2) if [ "$quick" = true ]; then i=1; quick=false; elif (( i > 0 )); then i=$(( i - 1 )); fi ;;
            4) i=4; quick=true ;;
            3) if wiz_leave "${pages[$i]}"; then wizard_stop; early_said; exit 0; fi
               [ "$WIZ_ON" = true ] || return 1 ;;
            *) return 1 ;;
        esac
    done
    ui_send busy "Starting" || return 1
    return 0
}

# --- while it installs, and after --------------------------------------------------------------
# what the finish page says: DONE_KIND (text, warn, good) and DONE_TEXT (T sentences), the same
# for the full-screen page and the plain one
completion_msgs() {
    DONE_KIND=(); DONE_TEXT=()
    local k
    msg() { DONE_KIND+=("$1"); DONE_TEXT+=("$2"); }
    # (running on the desktop that was set up, or on the one you're logged in to now: STARTED_ON)
    local started=false here=""
    if [ "$PARALLAX_STARTED" = true ]; then
        if [ "${STARTED_ON:-$DESKTOP}" = "$DESKTOP" ]; then started=true
        else here=$(DESKTOP=$STARTED_ON; compositor_name); fi
    fi
    if [ ${#FAILED_PKGS[@]} -gt 0 ]; then
        msg warn "$(T "These packages failed to install: {}" "${FAILED_PKGS[*]}")"
    fi
    for k in "${INSTALL_WARNINGS[@]}"; do msg warn "$k"; done
    # (Umbriel here, but its config couldn't be made or was refused: why is in the warnings above)
    local unset_here=false
    for k in "${SETUP_FAILED[@]}"; do
        msg warn "$(T "Parallax couldn't be set up on {} (what went wrong is above). To try again: {}" "Umbriel" "parallax umbriel on")"
        unset_here=true
    done
    [ -n "$here" ] && msg good "$(T "Parallax is running again here, on {}." "$here")"
    [ -n "${SETTINGS_BACKUP:-}" ] && msg text "$(T "Your settings from before are in {}. To have them back: Settings → Profiles → Bring back from a file, and pick next.json there." "${SETTINGS_BACKUP/#$HOME/\~}")"
    if [ "$UPDATE_ONLY" = true ]; then
        msg text "A restart makes sure everything (keybinds, login screen, services) uses the new version."
    elif [ "$unset_here" = true ]; then :
    elif [ "$started" = true ]; then
        msg good "Parallax is running again on Umbriel, updated."
        msg text "Your keys are in the welcome tour (parallax welcome). \`parallax umbriel off\` puts your old config back."
    elif umb_present; then
        msg text "Log out and pick Umbriel on the login screen: Parallax starts there."
        msg text "Your Umbriel config is now ~/.config/umbriel/parallax/my-config.toml: edit that one. \`parallax umbriel off\` undoes the switch."
    else
        msg warn "Umbriel isn't installed on this PC (the installer couldn't fetch it: the warnings above say why). \`parallax umbriel update\` installs it; then run \`parallax umbriel on\`."
    fi
    # Umbriel can't draw without a GPU: a black screen at login (a VM without 3D acceleration)
    if ! gpu_node_here; then
        if vm_here; then
            msg warn "This virtual machine has no 3D acceleration: Umbriel needs it, and logging in shows a black screen without it. Turn on 3D acceleration in the VM's settings."
        else
            msg warn "No graphics driver found (nothing in /dev/dri): Umbriel needs one, and logging in shows a black screen without it. Install your GPU's driver, then restart."
        fi
    elif vm_here; then
        msg text "In a virtual machine: if Umbriel shows a black screen, turn on 3D acceleration in the VM's settings."
    fi
    [ "$UPDATE_ONLY" = true ] || msg text "Run \`parallax install\` any time to update or change these choices."
    unset -f msg
}

# the finish page in the full-screen display: 0 with DONE_PICK later or reboot; 1 when it couldn't
wizard_done() {
    [ "$WIZ_ON" = true ] || return 1
    completion_msgs
    local i title sub
    if [ "$UPDATE_ONLY" = true ]; then title="Parallax is up to date"; else title="Parallax is installed"; fi
    sub="$TARGET_VERSION ($TARGET_COMMIT)"
    ui_send endprogress || return 1
    rows_reset
    for i in "${!DONE_TEXT[@]}"; do row "${DONE_KIND[$i]}" "" "${DONE_TEXT[$i]}"; row gap; done
    row btn later "Later" "" primary "Close the installer and keep going. Restart whenever you like."
    row btn reboot "Restart now" "" plain "Restart the computer now, so everything starts with the new version."
    while true; do
        form done done "$title" "$sub" "cursor=later" || return 1
        case "$UI_PICK" in
            pick) case "$UI_ARG" in later|reboot) DONE_PICK=$UI_ARG; return 0 ;; esac ;;
            quit) DONE_PICK=later; return 0 ;;
        esac
    done
}

# the install stopped: said on a page (the lines given), closed with a key; then the plain text
wizard_failed() {
    [ "$WIZ_ON" = true ] || return 1
    ui_send endprogress fail || return 1
    rows_reset
    local l
    for l in "$@"; do row warn "" "$l"; row gap; done
    row btn close "Close" "" primary "Close the installer."
    form failed done "Parallax wasn't installed" "" || return 1
    return 0
}

# the language picked, into Parallax's settings (general.language): the shell speaks it from its
# first start. Only when one was picked here, or the settings have none yet
wizard_save_language() {
    [ -n "$INSTALL_LANG" ] || return 0
    command -v python3 >/dev/null 2>&1 || return 0
    local f="$HOME/.config/parallax/next.json"
    mkdir -p "$(dirname "$f")"
    python3 - "$f" "$INSTALL_LANG" "$LANG_PICKED" <<'PY' || { [ $? = 3 ] && next_json_unreadable; true; }
import json, os, sys
path, lang, picked = sys.argv[1:4]
try:
    data = json.load(open(path))
except FileNotFoundError:
    data = {}
except (OSError, ValueError):
    data = None
if not isinstance(data, dict):
    sys.exit(3)  # (can't be read: left as it is, and said)
general = data.get("general") if isinstance(data.get("general"), dict) else {}
if picked == "true" or "language" not in general:
    # (English on a system in English: left to follow the system, as the shell's own default)
    if not (picked != "true" and lang == "en"):
        general["language"] = lang
        data["general"] = general
        tmp = path + ".tmp"
        with open(tmp, "w") as f:
            json.dump(data, f, indent=2)
            f.write("\n")
        os.replace(tmp, path)
PY
}
