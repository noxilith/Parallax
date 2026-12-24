#!/usr/bin/env bash
# Parallax's uninstaller (`parallax remove`): takes Parallax off this computer after asking.
#
# Gone: the shell and the `parallax` command, its state, caches, fonts, icon packs and launcher
# entries, the lines it added to your shell's startup files, its colours in GTK, Qt, foot and kitty, and
# (with your password) its login screen theme and lock screen PAM file.
# Kept: your Umbriel config as it was before Parallax (it comes back as config.toml), your
# wallpapers, your AppImages, the packages it installed (they're yours to remove), Umbriel itself,
# and your settings unless you say otherwise.
#
#   parallax remove          asks before anything is touched
#   parallax remove --yes    no questions: the answers in [brackets] (settings kept)

set -u

YES=false
for a in "$@"; do
    case "$a" in
        -y|--yes) YES=true ;;
        -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "Unknown option: $a (try --help)" >&2; exit 2 ;;
    esac
done

# (careful edits of your files, and the record of the ones Parallax made)
[ -f "$(dirname "$0")/modules/edit.sh" ] || { echo "The uninstaller's other files aren't next to it ($(dirname "$0")/modules). Nothing was changed." >&2; exit 1; }
. "$(dirname "$0")/modules/edit.sh"

B=$'\e[1m'; G=$'\e[32m'; Y=$'\e[33m'; R=$'\e[31m'; C=$'\e[36m'; D=$'\e[2m'; X=$'\e[0m'
[ -t 1 ] || { B=; G=; Y=; R=; C=; D=; X=; }

CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
STATE="${XDG_STATE_HOME:-$HOME/.local/state}"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}"
BIN="$HOME/.local/bin"
# (the installer always puts the shell there, whatever XDG_DATA_HOME says)
SHELL_HOME="$HOME/.local/share/parallax"
SDDM_ETC=/etc; SDDM_SHARE=/usr/share/sddm
SDDM_CONF="$SDDM_ETC/sddm.conf.d/10-parallax.conf"
SDDM_THEME="$SDDM_SHARE/themes/parallax"

# a yes/no question; $2 is the answer when Enter alone is pressed (or with --yes)
ask() {
    local q="$1" def="$2" a hint
    [ "$def" = y ] && hint="[Y/n]" || hint="[y/N]"
    if [ "$YES" = true ] || [ ! -t 0 ]; then
        [ "$YES" = true ] || { echo "$q $hint: no terminal to ask in; run it in one, or with --yes" >&2; exit 1; }
        [ "$def" = y ]; return
    fi
    while true; do
        read -r -p "$q $hint " a || exit 1
        a="${a,,}"
        [ -z "$a" ] && a="$def"
        case "$a" in y|yes) return 0 ;; n|no) return 1 ;; esac
    done
}

done_() { echo "  ${G}✓${X} $*"; }
note() { echo "  ${C}·${X} $*"; }
warn() { echo "  ${Y}!${X} $*"; }

# what's there to take off (so the list says only what applies)
installed=false
for p in "$BIN/parallax" "$BIN/parallax-bar" "$STATE/parallax" "$HOME/.local/state/parallax"; do [ -e "$p" ] || [ -L "$p" ] && installed=true; done
# (the shell's folder: but not when all that is left of it is Umbriel's own folder, which is kept)
[ -n "$(find "$SHELL_HOME" -mindepth 1 -maxdepth 1 ! -name umbriel -print -quit 2>/dev/null)" ] && installed=true
login_theme=false
{ [ -e "$SDDM_THEME" ] || [ -e "$SDDM_CONF" ] || [ -e /etc/pam.d/parallax ] || [ -d /var/lib/parallax ]; } && login_theme=true
umb_on=false
[ -f "$CONF/umbriel/parallax/keys" ] && umb_on=true

if [ "$installed" = false ] && [ "$login_theme" = false ] && [ "$umb_on" = false ]; then
    echo "Parallax doesn't seem to be installed for $USER (nothing of it in ~/.local or the login screen)."
    exit 0
fi

echo
echo "${B}Parallax uninstaller${X}"
echo
echo "This takes Parallax off this computer:"
echo "  • the shell and the ${B}parallax${X} command (~/.local/bin, ~/.local/share/parallax)"
echo "  • its state, caches, fonts, icon packs and launcher entries"
echo "  • the lines it added to your shell's startup files (PATH, fastfetch in foot)"
echo "  • its colours in GTK, Qt, foot and kitty (and fastfetch's config from before it, when there is one)"
[ "$login_theme" = true ] && echo "  • its login screen theme and lock screen sign-in file (asks for your password)"
[ "$umb_on" = true ] && echo "  • Umbriel: your own config (parallax/my-config.toml) becomes config.toml again"
echo
echo "Kept: your wallpapers, your AppImages, Umbriel and the packages Parallax installed (foot, …)."
echo "Your settings (~/.config/parallax) are kept unless you say otherwise below."
if [ -n "${UMBRIEL_SOCKET:-}" ]; then
    if pgrep -u "$(id -u)" -f 'quickshell -p [^ ]*/shell/shell\.qml' >/dev/null 2>&1 || pgrep -u "$(id -u)" -x parallax-bar >/dev/null 2>&1; then
        echo
        warn "You're using Parallax right now: its bar, dock and menus close when it's removed."
        warn "Log out afterwards and pick another desktop (Plasma, GNOME, …) at the login screen."
    fi
fi
echo
# (--yes: that's the answer to this one; the others take their defaults)
[ "$YES" = true ] || ask "Remove Parallax?" n || { echo "Nothing was changed."; exit 0; }
keep_settings=true
if [ -d "$CONF/parallax" ]; then
    ask "Also delete your Parallax settings (~/.config/parallax)?" n && keep_settings=false
fi
echo

# ── the system's part first (needs sudo): if that's declined, the rest still goes ──
if [ "$login_theme" = true ]; then
    echo "${B}Login screen${X}"
    if sudo -v 2>/dev/null; then
        # (SDDM's own settings back as they were, going by the installer's record: sddm.sh)
        . "$(dirname "$0")/modules/sddm.sh"
        sddm_undo
        sudo rm -rf /var/lib/parallax
        [ -e /etc/pam.d/parallax ] && sudo rm -f /etc/pam.d/parallax && done_ "lock screen sign-in file removed (/etc/pam.d/parallax)"
    else
        warn "skipped (no password given): remove these by hand later:"
        note "sudo rm -rf $SDDM_THEME /var/lib/parallax; sudo rm -f $SDDM_CONF /etc/pam.d/parallax"
    fi
    echo
fi

# ── the login screen's session entry (root's; sudo) ──
. "$(dirname "$0")/modules/umbriel.sh" 2>/dev/null
if declare -F umb_session_installed >/dev/null && umb_session_installed; then
    if umb_session_remove; then done_ "login screen entry removed ($(umb_session_file))"
    else warn "skipped: remove it by hand later: sudo rm -f $(umb_session_file)"; fi
    echo
fi

echo "${B}Your desktop${X}"
# Umbriel: your own config back as config.toml, Parallax's folder out (the backup from before
# Parallax stays where it is)
if [ "$umb_on" = true ]; then
    mod=""
    for m in "$SHELL_HOME/install/modules/umbriel.sh" "$(dirname "$0")/modules/umbriel.sh"; do [ -f "$m" ] && { mod="$m"; break; }; done
    if [ -n "$mod" ]; then
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; UMB_BACKUP="/nonexistent/parallax-keep-current"; umb_undo >/dev/null ) \
            && done_ "Your own Umbriel config is config.toml again" \
            || warn "Umbriel: Parallax's part couldn't be taken out of its config"
        [ -d "$CONF/umbriel.before-parallax" ] && note "your Umbriel config from before Parallax is still in ~/.config/umbriel.before-parallax, if you ever want it"
    else
        warn "Umbriel: your own config is $CONF/umbriel/parallax/my-config.toml; copy it over config.toml"
    fi
fi
echo

echo "${B}Parallax itself${X}"
# (its colours out of the apps it coloured, while its scripts are still here)
if [ -f "$SHELL_HOME/shell/scripts/app_colours.py" ] && command -v python3 >/dev/null; then
    python3 "$SHELL_HOME/shell/scripts/app_colours.py" off gtk qt foot kittyColours shelltint mode >/dev/null 2>&1 && done_ "its colours taken out of GTK, Qt, foot, kitty and ShellTint"
fi
# (your icon pack back: in GTK, Qt and KDE Plasma's own kdeglobals, where Parallax's Settings set
# one. Only where it still shows the one Parallax set, or one of Parallax's packs, which go below:
# a pack you picked since in Plasma stays. Nothing noted (set up before this was kept): a place
# naming one of Parallax's packs goes back to the desktop's own default, not to a missing pack)
packs_used=""
if command -v python3 >/dev/null; then
    said="$(python3 - "$STATE/parallax" "$CONF" "$DATA/icons" 2>/dev/null <<'PY'
import configparser, os, re, shutil, subprocess, sys
st, conf, icons = sys.argv[1:4]
packs = {d for d in (os.listdir(icons) if os.path.isdir(icons) else []) if os.path.isfile(os.path.join(icons, d, ".parallax-icon-pack"))}
def read(p):
    try: return dict(l.rstrip("\n").split("\t", 1) for l in open(p) if "\t" in l)
    except OSError: return {}
before = read(os.path.join(st, "icons-before"))
try: last = open(os.path.join(st, "icons-set")).read().strip()
except OSError: last = ""
mine = packs | ({last} if last else set())
places = {"gsettings": None, "qt6ct": (conf + "/qt6ct/qt6ct.conf", "Appearance", "icon_theme"), "qt5ct": (conf + "/qt5ct/qt5ct.conf", "Appearance", "icon_theme"),
          "gtk-3.0": (conf + "/gtk-3.0/settings.ini", "Settings", "gtk-icon-theme-name"), "gtk-4.0": (conf + "/gtk-4.0/settings.ini", "Settings", "gtk-icon-theme-name"),
          "kdeglobals": (conf + "/kdeglobals", "Icons", "Theme")}
def ini_now(path, sec, key):
    # (as the reader sees it: spaces around the "=", the last one when there are several. None: it
    # can't be read)
    cp = configparser.RawConfigParser(strict=False); cp.optionxform = str
    try:
        with open(path, encoding="utf-8", errors="surrogateescape") as f: cp.read_file(f)
    except (configparser.Error, OSError): return None
    return cp.get(sec, key) if cp.has_option(sec, key) else ""
def ini_edit(path, sec, key, val):
    # (only that setting changed or taken out, every line that sets it: the rest of the file as it is)
    lines = open(path, encoding="utf-8", errors="surrogateescape").read().split("\n")
    out, in_s, done = [], False, False
    for l in lines:
        t = l.strip()
        if t.startswith("[") and t.endswith("]"):
            in_s = t == "[%s]" % sec
        elif in_s and re.match(re.escape(key) + r"[ \t]*[=:]", t):
            if val and not done: out.append("%s=%s" % (key, val))
            done = True
            continue
        out.append(l)
    text = "\n".join(out)
    # (nothing left but empty sections: the file was Parallax's alone, and goes, with its empty folders)
    if all(not l.strip() or (l.strip().startswith("[") and l.strip().endswith("]")) for l in text.split("\n")):
        os.remove(path)
        for d in (os.path.join(os.path.dirname(path), "colors"), os.path.dirname(path)):
            try: os.rmdir(d)
            except OSError: pass
        return
    at = os.path.realpath(path)
    tmp = at + ".parallax-new"
    open(tmp, "w", encoding="utf-8", errors="surrogateescape").write(text)
    shutil.copymode(at, tmp)
    os.replace(tmp, at)
used = set()
n = 0
for name, where in places.items():
    if where is None:
        try: now = subprocess.run(["gsettings", "get", "org.gnome.desktop.interface", "icon-theme"], capture_output=True, text=True).stdout.strip().strip("'")
        except OSError: continue
    else:
        path, sec, key = where
        if not os.path.isfile(path): continue
        now = ini_now(path, sec, key)
    if not now or now not in mine: continue
    old = before.get(name, "")
    if old in packs: old = ""
    if where is None:
        subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "icon-theme", old] if old else ["gsettings", "reset", "org.gnome.desktop.interface", "icon-theme"], stderr=subprocess.DEVNULL)
    else:
        try: ini_edit(path, sec, key, old)
        except OSError: pass
        # (looked at again: one that still names it isn't put back, and its pack stays)
        if os.path.isfile(path) and ini_now(path, sec, key) == now != old:
            if now in packs: used.add(now)
            continue
    n += 1
print(n)
print("\n".join(sorted(used)))
PY
)"
    packs_used="$(printf '%s\n' "$said" | sed 1d)"; said="$(printf '%s\n' "$said" | head -n 1)"
    [ "${said:-0}" -gt 0 ] 2>/dev/null && done_ "your icon pack from before Parallax put back ($said place(s): GTK, Qt, KDE Plasma)"
fi
# (kitty's colours file, when it's Parallax's: emptied, so the include in kitty.conf still finds it)
if head -n 1 "$CONF/kitty/colors.conf" 2>/dev/null | grep -q '^# Parallax'; then
    : > "$CONF/kitty/colors.conf" && done_ "its colours taken out of kitty"
fi
# (and gone, when no kitty.conf takes it in: it was Parallax's alone)
if [ -f "$CONF/kitty/colors.conf" ] && [ ! -s "$CONF/kitty/colors.conf" ] && ! grep -qs 'colors\.conf' "$CONF/kitty/kitty.conf"; then
    rm -f "$CONF/kitty/colors.conf"; rmdir "$CONF/kitty" 2>/dev/null
fi
# (qt6ct/qt5ct folders Parallax made, left empty by the colours taken out above)
for q in qt6ct qt5ct; do rmdir "$CONF/$q/colors" "$CONF/$q" 2>/dev/null; done
# (fastfetch's config, still as Parallax wrote it? Asked while its script and colours are here)
ff_ours="$(python3 "$SHELL_HOME/shell/scripts/fastfetch.py" intact 2>/dev/null)"
# the shell stops (only this user's: the Quickshell one, or the native one)
stopped=false
for p in $(pgrep -u "$(id -u)" -f 'quickshell -p [^ ]*/shell/shell\.qml' 2>/dev/null); do pkill -P "$p" 2>/dev/null; kill "$p" 2>/dev/null && stopped=true; done
# (its keeper first: left running, it took the shell's going for a crash, tried to start a program
# that's no longer there, and opened a terminal saying "the shell keeps stopping" again and again)
pkill -u "$(id -u)" -f '^(/bin/)?sh [^ ]*/parallax native-run$' 2>/dev/null
pkill -u "$(id -u)" -x parallax-bar 2>/dev/null && stopped=true
[ "$stopped" = true ] && done_ "shell stopped"
# a folder of Parallax's shell gone, when that's what it is; what couldn't be moved out of it stays.
# Umbriel itself, which the updater keeps in a folder of its own inside the shell's (umbriel/: its
# versions and state), is not taken with it: the program stays, as the list above says. So do its
# shims, ~/.local/bin/umbriel and ~/.local/bin/start-umbriel (links into that folder)
drop_shell_dir() {
    [ -e "$1" ] || [ -L "$1" ] || return 0
    local keep_umbriel=false
    [ "$1" = "$SHELL_HOME" ] && [ -d "$1/umbriel" ] && keep_umbriel=true
    # (nothing else left in it: nothing to do, and nothing to warn about)
    if [ "$keep_umbriel" = true ] && [ -z "$(find "$1" -mindepth 1 -maxdepth 1 ! -name umbriel -print -quit)" ]; then return 0; fi
    if ! { [ -e "$1/bin/parallax" ] || [ -f "$1/install/source.env" ] || [ -f "$1/version.txt" ] || [ -d "$1/shell/scripts" ] || [ -d "$1/src/scripts" ]; }; then
        rmdir "$1" 2>/dev/null || warn "$1 doesn't look like Parallax's, so it was left"
        return 0
    fi
    if [ "$keep_umbriel" = true ]; then
        find "$1" -mindepth 1 -maxdepth 1 ! -name umbriel -exec rm -rf {} +
        return 0
    fi
    rm -rf "$1"
}
rm -f "$BIN/parallax" "$BIN/parallax-bar" "$BIN/parallaxd" "$BIN/parallax-next" "$BIN"/.parallax-bar.*
for d in "$SHELL_HOME" "$SHELL_HOME.old" "$SHELL_HOME.new"; do drop_shell_dir "$d"; done
rm -rf "$HOME/.local/share/parallax-next" "$CACHE/parallax" "$CACHE/parallax-installer" "$CACHE/parallax-installer.new"
# (its state folder goes last: what's below still reads its notes)
if [ -e "$BIN/parallax" ] || [ -L "$BIN/parallax" ] || [ -e "$SHELL_HOME/bin" ]; then warn "some of its files couldn't be deleted: look at $BIN/parallax and $SHELL_HOME"
else done_ "shell, command, state and caches removed"; fi
rm -rf "$DATA/fonts/parallax"
command -v fc-cache >/dev/null && fc-cache -f >/dev/null 2>&1
for d in "$DATA"/icons/*/; do
    [ -f "$d/.parallax-icon-pack" ] || continue
    if [ -n "$packs_used" ] && printf '%s\n' "$packs_used" | grep -qxF -e "$(basename "$d")"; then
        warn "the icon pack $(basename "$d") is still set in GTK, Qt or KDE Plasma and couldn't be changed there: kept in $DATA/icons"
    else rm -rf "$d"; fi
done
rm -f "$DATA/applications/parallax-appimages.desktop" "$DATA/applications/parallax-store.desktop" "$DATA/applications/parallax-settings.desktop" "$DATA/applications/monolith-theme.desktop" "$DATA/applications/parallax-phone.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA/applications" >/dev/null 2>&1
done_ "fonts, icon packs and launcher entries removed"
# what it added to the shells' startup files: its own files, and only its own marked lines
[ "$(cat "$CONF/environment.d/parallax-qt.conf" 2>/dev/null)" = "QT_QPA_PLATFORMTHEME=qt6ct" ] && rm -f "$CONF/environment.d/parallax-qt.conf"
# (files the installer made: gone when they're still as it made them. drop_made FILE TEXT: TEXT is
# what it writes, for one from before it kept a record)
drop_made() {
    local r=0
    [ -e "$1" ] || [ -L "$1" ] || return 0
    made_same "$1" || r=$?
    if [ "$r" = 0 ] || { [ "$r" = 2 ] && [ "$(cat "$1" 2>/dev/null)" = "$2" ]; }; then rm -f "$1"
    else note "$1 has changes of yours, or was there before Parallax: kept"; fi
}
drop_made "$CONF/environment.d/60-parallax-path.conf" '# Added by the Parallax installer: its command (parallax) lives here
PATH=$HOME/.local/bin:${PATH}'
seen=""
for f in "$CONF/fish/conf.d/parallax.fish" "$HOME/.config/fish/conf.d/parallax.fish"; do
    [ "$f" != "$seen" ] || continue
    seen="$f"
    drop_made "$f" "# added by Parallax: the parallax command
fish_add_path -g $HOME/.local/bin"
done
f="$CONF/fish/conf.d/parallax-fastfetch.fish"; r=0
made_same "$f" || r=$?
# (one of an older version's, which changed over time: fish doesn't read it under the other name)
if [ "$r" = 2 ] && grep -qs '^# Added by the Parallax installer' "$f"; then
    mv -f "$f" "$f.before-uninstall" && note "fish's fastfetch greeting is off; its file is kept as $f.before-uninstall"
else drop_made "$f" ""; fi
# drop_block FILE START END: Parallax's own lines, between its two markers. One of them gone: what's
# yours in there can't be told apart, so nothing is touched
drop_block() {
    local r=0
    marked_block_drop "$1" "$2" "$3" || r=$?
    case "$r" in
        2) warn "$1: Parallax's lines there have lost one of their two marker lines, so the file was left as it is. Take them out by hand: from \"$2 …\" to \"$3\"" ;;
        3) warn "$1 couldn't be written; Parallax's lines are still in it, from \"$2 …\" to \"$3\"" ;;
    esac
    return "$r"
}
for rc in "$HOME/.bashrc" "$HOME/.zshrc"; do
    [ -f "$rc" ] || continue
    if grep -q '# added by Parallax$' "$rc"; then file_through "$rc" sed '/# added by Parallax$/d' || warn "$rc couldn't be written; the lines ending in \"# added by Parallax\" are still in it"; fi
    drop_block "$rc" '# >>> parallax fastfetch' '# <<< parallax fastfetch <<<'
done
done_ "its lines taken out of your shell's startup files"
# foot's config and colours, when they're Parallax's (a foot.ini of your own, or one you changed,
# stays, with the colours it takes in)
if grep -qs '^# foot config from Parallax' "$CONF/foot/foot.ini"; then
    # (one from before the record was kept: the one version there was)
    # (or the one the shell made itself the first time it wrote foot's colours: config/foot/foot.ini as it is)
    if ! made_same "$CONF/foot/foot.ini" && { [ "$(cksum < "$CONF/foot/foot.ini")" = "2322968640 509" ] || [ "$(cksum < "$CONF/foot/foot.ini")" = "1257084285 563" ]; }; then rm -f "$CONF/foot/foot.ini"; fi
    drop_made "$CONF/foot/foot.ini" ""
fi
# (the line the shell put at the top of a foot.ini of yours, with its comment: taken out again)
if grep -qs '^# Added by Parallax: colours from your wallpaper' "$CONF/foot/foot.ini"; then
    file_through "$CONF/foot/foot.ini" awk '
        skip == 1 && /^include=/ { skip = 2; next }
        skip == 2 && /^$/ { skip = 0; next }
        { skip = 0 }
        /^# Added by Parallax: colours from your wallpaper/ { skip = 1; next }
        { print }' || warn "$CONF/foot/foot.ini couldn't be written; the colours line Parallax added to it is still there"
fi
if [ -f "$CONF/foot/colors.ini" ] && { [ ! -s "$CONF/foot/colors.ini" ] || grep -q '^# Parallax' "$CONF/foot/colors.ini"; }; then
    grep -qs 'colors.ini' "$CONF/foot/foot.ini" || rm -f "$CONF/foot/colors.ini"
fi
# fastfetch: the config from before Parallax back (older installers kept it as .pre-parallax). Not
# over one you changed since
if [ -f "$CONF/fastfetch/config.jsonc.pre-parallax" ]; then
    if [ "$ff_ours" = yes ] || [ ! -e "$CONF/fastfetch/config.jsonc" ]; then
        mv -f "$CONF/fastfetch/config.jsonc.pre-parallax" "$CONF/fastfetch/config.jsonc" && done_ "fastfetch's config from before Parallax put back"
    else
        note "fastfetch's config was changed since Parallax made it, so it's kept: $CONF/fastfetch/config.jsonc"
        note "the one from before Parallax is next to it: $CONF/fastfetch/config.jsonc.pre-parallax"
    fi
fi
rm -rf "$STATE/parallax" "$HOME/.local/state/parallax"
if [ "$keep_settings" = false ]; then
    rm -rf "$CONF/parallax"
    done_ "settings deleted"
else
    note "settings kept in ~/.config/parallax (delete that folder to remove them too)"
fi
echo

echo "${G}${B}Parallax is removed.${X} Log out and pick another desktop at the login screen."
echo "${D}The packages it installed, and Umbriel, are still there; remove the ones you don't want yourself.${X}"
[ -d "$SHELL_HOME/umbriel" ] && echo "${D}Umbriel is in ~/.local/share/parallax/umbriel (its links: ~/.local/bin/umbriel, start-umbriel); delete those to remove it too.${X}"

