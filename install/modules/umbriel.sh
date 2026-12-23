#!/usr/bin/env bash
# Parallax as the shell on Umbriel, only when chosen (the installer, or `parallax umbriel on`;
# `parallax umbriel off` undoes it). Umbriel reads one config, and a config of yours replaces the one
# it comes with and wins over anything it includes, so Parallax makes ~/.config/umbriel/config.toml
# (scripts/umbriel_conf.py) from yours, which it keeps as it was in ~/.config/umbriel/parallax/my-config.toml,
# the one to edit from then on. The whole folder is backed up first (~/.config/umbriel.before-parallax).
#
# Keys, two ways (`parallax umbriel keys parallax|own`):
#   parallax  Parallax's layout, the same as on niri, over Umbriel's own (its keys stay where Parallax
#             has nothing on a key). The default.
#   own       Umbriel's keys as they are; Parallax adds only its shell's keys on free ones, and takes
#             over the keys that start Noctalia (the launcher, volume, brightness and media keys).
# Either way a key you bound yourself in my-config.toml wins.

UMB_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/umbriel"
UMB_BACKUP="${XDG_CONFIG_HOME:-$HOME/.config}/umbriel.before-parallax"
UMB_MODULES="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)"
. "$UMB_MODULES/keepsafe.sh"

# Umbriel: Parallax's own copy (the updater's versioned directory: current -> the installed version),
# then the distro image's optional baseline (/opt/parallax/umbriel), then the PATH. The same order as
# `parallax` itself uses (umbriel_exe in bin/parallax, docs/UMBRIEL_UPDATER.md)
umb_bin() {
    local home="${PARALLAX_UMBRIEL_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/parallax/umbriel}"
    local base="${PARALLAX_UMBRIEL_BASELINE:-/opt/parallax/umbriel}"
    if [ -x "$home/current/bin/umbriel" ]; then echo "$home/current/bin/umbriel"
    elif [ -x "$base/current/bin/umbriel" ]; then echo "$base/current/bin/umbriel"
    elif command -v umbriel >/dev/null 2>&1; then command -v umbriel
    else return 1; fi
}
umb_present() { umb_bin >/dev/null 2>&1; }

# Umbriel fetched by the updater, for the installer's Umbriel step when none is here yet:
# `parallax umbriel update --yes` downloads the newest release, checks its signature against the key
# Parallax ships, installs and switches to it, and makes the login screen's entry (sudo) and the
# screen-sharing portal file itself. Its output goes into the install's log. 0 when Umbriel is there
# afterwards; else 1, with UMB_FETCH_WHY the last line it said (no network, no release address,
# nothing published yet ...).
UMB_FETCH_WHY=""
umb_fetch() {
    local cmd="${BIN_DIR:-$HOME/.local/bin}/parallax" out rc
    [ -x "$cmd" ] || cmd="$(command -v parallax 2>/dev/null)" || { UMB_FETCH_WHY="the parallax command isn't there"; return 1; }
    out="$("$cmd" umbriel update --yes 2>&1)"; rc=$?
    [ -z "$out" ] || printf '%s\n' "$out"
    if [ "$rc" -eq 0 ] && umb_present; then UMB_FETCH_WHY=""; return 0; fi
    UMB_FETCH_WHY="$(printf '%s\n' "$out" | sed '/^[[:space:]]*$/d' | tail -n 1 | cut -c1-160)"
    UMB_FETCH_WHY="${UMB_FETCH_WHY:-exit status $rc}"
    return 1
}

# The login screen's entry for the session: /usr/share/wayland-sessions/parallax.desktop (root's, so
# sudo), with Exec= made the full path of the installed `parallax` command (a login manager's PATH
# often lacks ~/.local/bin). `parallax session` then starts Umbriel, which starts the shell from its
# config. Made only when Umbriel is here, and by `parallax umbriel update` after it installs Umbriel
# (docs/UMBRIEL_UPDATER.md). PARALLAX_SESSIONS_DIR: somewhere else to put it, for tests.
UMB_SESSION_MARK="# Made by Parallax (the installer): the login screen's entry for Parallax on Umbriel. \`parallax remove\` takes it out."
umb_session_file() { echo "${PARALLAX_SESSIONS_DIR:-/usr/share/wayland-sessions}/parallax.desktop"; }
_umb_root() { if [ -w "$(dirname "$1")" ] || [ -w "$1" ]; then "${@:2}"; else sudo "${@:2}"; fi; }
umb_session_install() {
    local root="$1" cmd="${2:-$HOME/.local/bin/parallax}" src dst tmp
    src="$root/config/session/parallax.desktop"
    dst="$(umb_session_file)"
    [ -f "$src" ] || { echo "Parallax's session file isn't here ($src)" >&2; return 1; }
    # (an entry of the same name that isn't ours is left alone)
    if [ -e "$dst" ] && ! grep -qsF "# Made by Parallax" "$dst"; then
        echo "$dst isn't Parallax's, so it was left as it is" >&2; return 1
    fi
    tmp="$(mktemp)" || return 1
    { echo "$UMB_SESSION_MARK"; sed "s|^Exec=.*|Exec=$cmd session|; s|^TryExec=.*|TryExec=$cmd|" "$src"; } > "$tmp" \
        && _umb_root "$dst" install -Dm644 "$tmp" "$dst"
    local rc=$?
    rm -f "$tmp"
    return $rc
}
umb_session_installed() { grep -qsF "# Made by Parallax" "$(umb_session_file)"; }
umb_session_remove() {
    local dst; dst="$(umb_session_file)"
    umb_session_installed || return 0
    _umb_root "$dst" rm -f "$dst"
}

umb_switched() { [ -f "$UMB_DIR/parallax/keys" ]; }

# Settings' script for Umbriel (scripts/umbriel_conf.py): the repo's, or the installed copy
_umb_conf() {
    local f
    for f in "$UMB_MODULES/../../parallax/shell/scripts/umbriel_conf.py" "$UMB_MODULES/../../shell/scripts/umbriel_conf.py" "$HOME/.local/share/parallax/shell/scripts/umbriel_conf.py"; do
        [ -f "$f" ] && { echo "$f"; return; }
    done
}

# Umbriel's config made again from yours and Parallax's (at each login too: `parallax start --login`)
umb_build() {
    local src r
    src="$(_umb_conf)"
    [ -n "$src" ] || { KS_WHY="Parallax's files aren't here"; echo "Parallax's umbriel_conf.py isn't here" >&2; return 1; }
    r="$(python3 "$src" build "$@")"
    case "$r" in
        *'"ok": true'*)
            # (a config.toml changed by hand since it was made: kept, and where)
            KS_KEPT="$(printf '%s' "$r" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("kept", ""))' 2>/dev/null)"
            [ -n "$KS_KEPT" ] && ks_warn "{}: config.toml had changes made by hand; they are kept in {}." Umbriel "$(ks_short "$KS_KEPT")"
            return 0 ;;
    esac
    KS_WHY="$(printf '%s' "$r" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("error", "?"))' 2>/dev/null)"
    KS_WHY="${KS_WHY:-${r:-?}}"
    echo "Umbriel refused the config: $KS_WHY" >&2
    return 1
}

# Screen sharing: the portal (xdg-desktop-portal) picks its screen-capture backend from a file named
# after the desktop, umbriel-portals.conf. Without one it takes the general portals.conf (yours, or
# the system's), which names none that works on Umbriel: browsers and Discord then offer no screen
# to share. Umbriel takes wlroots' capture, so xdg-desktop-portal-wlr's. Written in your config
# folder, where it wins over a general portals.conf of yours; the system's own file for Umbriel,
# when it has one, is what's written. A file of your own there is left alone.
UMB_PORTALS_MARK="# Made by Parallax (parallax umbriel on): screen sharing on Umbriel. \`parallax umbriel off\` removes it."
umb_portals() {
    local d="${XDG_CONFIG_HOME:-$HOME/.config}/xdg-desktop-portal" f s sys=""
    f="$d/umbriel-portals.conf"
    if [ -e "$f" ] && ! grep -qsF "# Made by Parallax" "$f"; then return 0; fi
    for s in /etc/xdg/xdg-desktop-portal /etc/xdg-desktop-portal /usr/local/share/xdg-desktop-portal /usr/share/xdg-desktop-portal; do
        [ -f "$s/umbriel-portals.conf" ] && { sys="$s/umbriel-portals.conf"; break; }
    done
    mkdir -p "$d" || return 0
    {
        echo "$UMB_PORTALS_MARK"
        if [ -n "$sys" ]; then
            echo "# (as $sys has it)"
            cat "$sys"
        elif [ -f /usr/share/xdg-desktop-portal/portals/umbriel.portal ] || [ -f /usr/local/share/xdg-desktop-portal/portals/umbriel.portal ]; then
            # (Umbriel's own portal: single windows and apps' global shortcuts too (#66))
            printf '%s\n' "[preferred]" "default=umbriel;gtk" "org.freedesktop.impl.portal.Secret=gnome-keyring"
        else
            printf '%s\n' "[preferred]" "default=gtk" \
                "org.freedesktop.impl.portal.ScreenCast=wlr" "org.freedesktop.impl.portal.Screenshot=wlr" \
                "org.freedesktop.impl.portal.Secret=gnome-keyring" "org.freedesktop.impl.portal.Inhibit=none"
        fi
    } > "$f.parallax-new" && mv "$f.parallax-new" "$f"
}
umb_portals_off() {
    local f="${XDG_CONFIG_HOME:-$HOME/.config}/xdg-desktop-portal/umbriel-portals.conf"
    if grep -qsF "# Made by Parallax" "$f"; then rm -f "$f"; fi
}

umb_switch() {
    local mode="${1:-}"
    if ! umb_present; then
        echo -e "  ${C_YELLOW:-}Umbriel:${RESET:-} Umbriel isn't installed yet: nothing changed."
        echo -e "  It is installed and updated by \`parallax umbriel update\`; then run this again."
        return 1
    fi
    ks_try "$UMB_DIR" _umb_switch "$mode"
}
_umb_switch() {
    local mode="${1:-}"
    mkdir -p "$UMB_DIR" || return 1
    if umb_switched; then
        # (an update: the config made again, so it brings Parallax's fixes)
        umb_build ${mode:+--keys "$mode"} 2>/dev/null || { ks_warn "{}: the new config wasn't accepted, so yours is as it was ({})." Umbriel "$KS_WHY"; return 1; }
        umb_portals
        echo -e "  ${C_CYAN}Umbriel:${RESET} Parallax's config is up to date (${UMB_DIR/#$HOME/\~}/config.toml, yours: parallax/my-config.toml)"
        return 0
    fi
    # the whole folder first (an older backup is kept too)
    ks_backup "$UMB_DIR" "$UMB_BACKUP" \
        || { ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$UMB_DIR")"; return 1; }
    mkdir -p "$UMB_DIR/parallax" || return 1
    # (a my-config.toml from a setup that didn't work out, and a config.toml you changed since: yours
    # as it is now is the one to start from, the older one stays beside it)
    local my="$UMB_DIR/parallax/my-config.toml"
    if [ -f "$my" ] && [ -f "$UMB_DIR/config.toml" ] && ! head -n 1 "$UMB_DIR/config.toml" | grep -q '^# Made by Parallax' \
        && ! ks_same "$my" "$UMB_DIR/config.toml"; then
        mv "$my" "$(ks_free "$my.earlier")" || return 1
    fi
    if [ ! -f "$my" ]; then
        if [ -f "$UMB_DIR/config.toml" ]; then
            ks_copy "$UMB_DIR/config.toml" "$my" || { ks_warn "{} couldn't be backed up, so nothing was changed." "$(ks_short "$UMB_DIR/config.toml")"; return 1; }
        else
            printf '%s\n' "# Your own Umbriel config (same format as config.toml: see docs.noctalia.dev/umbriel)." \
                "# Parallax makes ~/.config/umbriel/config.toml from this file and its own parts; a key bound" \
                "# here wins over Parallax's. Made again at each login, or now with: parallax umbriel on" \
                "# While this file has only comments, the config Umbriel comes with stands in for it." > "$my" || return 1
        fi
    fi
    umb_build --keys "${mode:-parallax}" 2>/dev/null || { ks_warn "{}: the new config wasn't accepted, so yours is as it was ({})." Umbriel "$KS_WHY"; return 1; }
    umb_portals
    # (no D-Bus hint: Umbriel's own start-umbriel starts a session bus when there's none)
    echo -e "  ${C_GREEN}Umbriel:${RESET} Parallax starts there from your next login. Your config is now ${UMB_DIR/#$HOME/\~}/parallax/my-config.toml"
    echo -e "  (edit that one). Keys: $([ "${mode:-parallax}" = own ] && echo "Umbriel's own" || echo "Parallax's") (parallax umbriel keys own|parallax). Backup: ${UMB_BACKUP/#$HOME/\~}. Undo: parallax umbriel off"
}

# put Umbriel's config back as it was before Parallax took over
umb_undo() {
    if [ -d "$UMB_BACKUP" ]; then
        ks_undo "$UMB_DIR" "$UMB_BACKUP" "$UMB_DIR.with-parallax" || { echo "Umbriel's config couldn't be put back; nothing was changed." >&2; return 1; }
        [ -n "$KS_KEPT" ] && echo "(the config as Parallax left it is in $(ks_short "$KS_KEPT"))"
    else
        [ -d "$UMB_DIR/parallax" ] || { echo "Parallax isn't set up as the Umbriel shell."; return 0; }
        # (no backup: yours back from my-config.toml. First what you changed by hand in config.toml,
        # now and earlier, copied out of Parallax's folder: the folder goes)
        local own=() my="$UMB_DIR/parallax/my-config.toml" new="$UMB_DIR/config.toml.parallax-new" src
        src="$(_umb_conf)"
        # (a config.toml that isn't Parallax's: you put your own back, and it stays; my-config.toml is kept)
        if [ -f "$UMB_DIR/config.toml" ] && ! head -n 1 "$UMB_DIR/config.toml" | grep -q '^# Made by Parallax'; then own=("$my"); fi
        { [ -z "$src" ] || python3 "$src" keep-edited >/dev/null 2>&1; } \
            && ks_keep "$UMB_DIR.kept-from-parallax" "$UMB_DIR"/parallax/config.toml.edited* "$UMB_DIR"/parallax/my-config.toml.earlier* "${own[@]}" \
            || { ks_warn "{}: your own changes couldn't be copied out of Parallax's folder, so {} stays." Umbriel "$(ks_short "$UMB_DIR/parallax")" >&2; return 1; }
        [ -n "$KS_KEPT" ] && echo "  Umbriel: your own changes from Parallax's folder are kept in $(ks_short "$KS_KEPT")" >&2
        # (only comments in it: there was no config of yours, Umbriel's own comes back)
        if [ ${#own[@]} -gt 0 ]; then :
        elif ks_has_lines "$my" '#'; then
            rm -f "$new"
            ks_copy "$my" "$new" && mv -f "$new" "$UMB_DIR/config.toml" \
                || { ks_warn "{}: your config couldn't be put back. It is {}." Umbriel "$(ks_short "$my")" >&2; return 1; }
        else rm -f "$UMB_DIR/config.toml"; fi
        rm -rf "$UMB_DIR/parallax"
    fi
    umb_portals_off
    echo "Umbriel's config is back as it was: your old setup starts there again from your next login."
}
