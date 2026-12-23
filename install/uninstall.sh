#!/usr/bin/env bash
# Monolith's uninstaller (`monolith remove`): takes Monolith off this computer after asking.
#
# Gone: the shell and the `monolith` command, its state, caches, fonts, icon packs and launcher
# entries, the lines it added to your shell's startup files, its colours in GTK, Qt and kitty, and
# (with your password) its login screen theme and lock screen PAM file.
# Kept: your Umbriel config as it was before Monolith (it comes back as config.toml), your
# wallpapers, your AppImages, the packages it installed (they're yours to remove), Umbriel itself,
# and your settings unless you say otherwise.
#
#   monolith remove          asks before anything is touched
#   monolith remove --yes    no questions: the answers in [brackets] (settings kept)

set -u

YES=false
for a in "$@"; do
    case "$a" in
        -y|--yes) YES=true ;;
        -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "Unknown option: $a (try --help)" >&2; exit 2 ;;
    esac
done

# (careful edits of your files, and the record of the ones Monolith made)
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
SHELL_HOME="$HOME/.local/share/monolith"
SDDM_ETC=/etc; SDDM_SHARE=/usr/share/sddm
SDDM_CONF="$SDDM_ETC/sddm.conf.d/10-monolith.conf"
SDDM_THEME="$SDDM_SHARE/themes/monolith"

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
for p in "$SHELL_HOME" "$BIN/monolith" "$BIN/monolith-bar" "$STATE/monolith" "$HOME/.local/state/monolith"; do [ -e "$p" ] || [ -L "$p" ] && installed=true; done
login_theme=false
{ [ -e "$SDDM_THEME" ] || [ -e "$SDDM_CONF" ] || [ -e /etc/pam.d/monolith ] || [ -d /var/lib/monolith ]; } && login_theme=true
umb_on=false
[ -f "$CONF/umbriel/monolith/keys" ] && umb_on=true

if [ "$installed" = false ] && [ "$login_theme" = false ] && [ "$umb_on" = false ]; then
    echo "Monolith doesn't seem to be installed for $USER (nothing of it in ~/.local or the login screen)."
    exit 0
fi

echo
echo "${B}Monolith uninstaller${X}"
echo
echo "This takes Monolith off this computer:"
echo "  • the shell and the ${B}monolith${X} command (~/.local/bin, ~/.local/share/monolith)"
echo "  • its state, caches, fonts, icon packs and launcher entries"
echo "  • the lines it added to your shell's startup files (PATH, fastfetch in kitty)"
echo "  • its colours in GTK, Qt and kitty (and fastfetch's config from before it, when there is one)"
[ "$login_theme" = true ] && echo "  • its login screen theme and lock screen sign-in file (asks for your password)"
[ "$umb_on" = true ] && echo "  • Umbriel: your own config (monolith/my-config.toml) becomes config.toml again"
echo
echo "Kept: your wallpapers, your AppImages, Umbriel and the packages Monolith installed (kitty, …)."
echo "Your settings (~/.config/monolith) are kept unless you say otherwise below."
if [ -n "${UMBRIEL_SOCKET:-}" ]; then
    if pgrep -u "$(id -u)" -f 'quickshell -p [^ ]*/shell/shell\.qml' >/dev/null 2>&1 || pgrep -u "$(id -u)" -x monolith-bar >/dev/null 2>&1; then
        echo
        warn "You're using Monolith right now: its bar, dock and menus close when it's removed."
        warn "Log out afterwards and pick another desktop (Plasma, GNOME, …) at the login screen."
    fi
fi
echo
# (--yes: that's the answer to this one; the others take their defaults)
[ "$YES" = true ] || ask "Remove Monolith?" n || { echo "Nothing was changed."; exit 0; }
keep_settings=true
if [ -d "$CONF/monolith" ]; then
    ask "Also delete your Monolith settings (~/.config/monolith)?" n && keep_settings=false
fi
echo

# ── the system's part first (needs sudo): if that's declined, the rest still goes ──
if [ "$login_theme" = true ]; then
    echo "${B}Login screen${X}"
    if sudo -v 2>/dev/null; then
        # (SDDM's own settings back as they were, going by the installer's record: sddm.sh)
        . "$(dirname "$0")/modules/sddm.sh"
        sddm_undo
        sudo rm -rf /var/lib/monolith
        [ -e /etc/pam.d/monolith ] && sudo rm -f /etc/pam.d/monolith && done_ "lock screen sign-in file removed (/etc/pam.d/monolith)"
    else
        warn "skipped (no password given): remove these by hand later:"
        note "sudo rm -rf $SDDM_THEME /var/lib/monolith; sudo rm -f $SDDM_CONF /etc/pam.d/monolith"
    fi
    echo
fi

echo "${B}Your desktop${X}"
# Umbriel: your own config back as config.toml, Monolith's folder out (the backup from before
# Monolith stays where it is)
if [ "$umb_on" = true ]; then
    mod=""
    for m in "$SHELL_HOME/install/modules/umbriel.sh" "$(dirname "$0")/modules/umbriel.sh"; do [ -f "$m" ] && { mod="$m"; break; }; done
    if [ -n "$mod" ]; then
        ( C_GREEN=$G; C_YELLOW=$Y; C_RED=$R; C_CYAN=$C; RESET=$X; . "$mod"; UMB_BACKUP="/nonexistent/monolith-keep-current"; umb_undo >/dev/null ) \
            && done_ "Your own Umbriel config is config.toml again" \
            || warn "Umbriel: Monolith's part couldn't be taken out of its config"
        [ -d "$CONF/umbriel.before-monolith" ] && note "your Umbriel config from before Monolith is still in ~/.config/umbriel.before-monolith, if you ever want it"
    else
        warn "Umbriel: your own config is $CONF/umbriel/monolith/my-config.toml; copy it over config.toml"
    fi
fi
echo

echo "${B}Monolith itself${X}"
# (its colours out of the apps it coloured, while its scripts are still here)
if [ -f "$SHELL_HOME/shell/scripts/app_colours.py" ] && command -v python3 >/dev/null; then
    python3 "$SHELL_HOME/shell/scripts/app_colours.py" off gtk qt kitty mode >/dev/null 2>&1 && done_ "its colours taken out of GTK and Qt"
fi
# (your icon pack back: in GTK, Qt and KDE Plasma's own kdeglobals, where Monolith's Settings set
# one. Only where it still shows the one Monolith set, or one of Monolith's packs, which go below:
# a pack you picked since in Plasma stays. Nothing noted (set up before this was kept): a place
# naming one of Monolith's packs goes back to the desktop's own default, not to a missing pack)
packs_used=""
if command -v python3 >/dev/null; then
    said="$(python3 - "$STATE/monolith" "$CONF" "$DATA/icons" 2>/dev/null <<'PY'
import configparser, os, re, shutil, subprocess, sys
st, conf, icons = sys.argv[1:4]
packs = {d for d in (os.listdir(icons) if os.path.isdir(icons) else []) if os.path.isfile(os.path.join(icons, d, ".monolith-icon-pack"))}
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
    # (nothing left but empty sections: the file was Monolith's alone, and goes, with its empty folders)
    if all(not l.strip() or (l.strip().startswith("[") and l.strip().endswith("]")) for l in text.split("\n")):
        os.remove(path)
        for d in (os.path.join(os.path.dirname(path), "colors"), os.path.dirname(path)):
            try: os.rmdir(d)
            except OSError: pass
        return
    at = os.path.realpath(path)
    tmp = at + ".monolith-new"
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
    [ "${said:-0}" -gt 0 ] 2>/dev/null && done_ "your icon pack from before Monolith put back ($said place(s): GTK, Qt, KDE Plasma)"
fi
# (kitty's colours file, when it's Monolith's: emptied, so the include in kitty.conf still finds it)
if head -n 1 "$CONF/kitty/colors.conf" 2>/dev/null | grep -q '^# Monolith'; then
    : > "$CONF/kitty/colors.conf" && done_ "its colours taken out of kitty"
fi
# (and gone, when no kitty.conf takes it in: it was Monolith's alone)
if [ -f "$CONF/kitty/colors.conf" ] && [ ! -s "$CONF/kitty/colors.conf" ] && ! grep -qs 'colors\.conf' "$CONF/kitty/kitty.conf"; then
    rm -f "$CONF/kitty/colors.conf"; rmdir "$CONF/kitty" 2>/dev/null
fi
# (qt6ct/qt5ct folders Monolith made, left empty by the colours taken out above)
for q in qt6ct qt5ct; do rmdir "$CONF/$q/colors" "$CONF/$q" 2>/dev/null; done
# (fastfetch's config, still as Monolith wrote it? Asked while its script and colours are here)
ff_ours="$(python3 "$SHELL_HOME/shell/scripts/fastfetch.py" intact 2>/dev/null)"
# the shell stops (only this user's: the Quickshell one, or the native one)
stopped=false
for p in $(pgrep -u "$(id -u)" -f 'quickshell -p [^ ]*/shell/shell\.qml' 2>/dev/null); do pkill -P "$p" 2>/dev/null; kill "$p" 2>/dev/null && stopped=true; done
# (its keeper first: left running, it took the shell's going for a crash, tried to start a program
# that's no longer there, and opened a terminal saying "the shell keeps stopping" again and again)
pkill -u "$(id -u)" -f '^(/bin/)?sh [^ ]*/monolith native-run$' 2>/dev/null
pkill -u "$(id -u)" -x monolith-bar 2>/dev/null && stopped=true
[ "$stopped" = true ] && done_ "shell stopped"
# a folder of Monolith's shell gone, when that's what it is; what couldn't be moved out of it stays
drop_shell_dir() {
    [ -e "$1" ] || [ -L "$1" ] || return 0
    if ! { [ -e "$1/bin/monolith" ] || [ -f "$1/install/source.env" ] || [ -f "$1/version.txt" ] || [ -d "$1/shell/scripts" ] || [ -d "$1/src/scripts" ]; }; then
        rmdir "$1" 2>/dev/null || warn "$1 doesn't look like Monolith's, so it was left"
        return 0
    fi
    rm -rf "$1"
}
rm -f "$BIN/monolith" "$BIN/monolith-bar" "$BIN/monolithd" "$BIN/monolith-next" "$BIN"/.monolith-bar.*
for d in "$SHELL_HOME" "$SHELL_HOME.old" "$SHELL_HOME.new"; do drop_shell_dir "$d"; done
# (the title bars' plugin of an older install, built in XDG_DATA_HOME)
if [ "$DATA/monolith" != "$SHELL_HOME" ] && [ -d "$DATA/monolith/plugins" ]; then
    rm -f "$DATA/monolith/plugins"/hyprbars.*; rmdir "$DATA/monolith/plugins" "$DATA/monolith" 2>/dev/null
fi
rm -rf "$HOME/.local/share/monolith-next" "$CACHE/monolith" "$CACHE/monolith-installer" "$CACHE/monolith-installer.new"
# (its state folder goes last: what's below still reads its notes)
if [ -e "$BIN/monolith" ] || [ -L "$BIN/monolith" ] || [ -e "$SHELL_HOME/bin" ]; then warn "some of its files couldn't be deleted: look at $BIN/monolith and $SHELL_HOME"
else done_ "shell, command, state and caches removed"; fi
rm -rf "$DATA/fonts/monolith"
command -v fc-cache >/dev/null && fc-cache -f >/dev/null 2>&1
for d in "$DATA"/icons/*/; do
    [ -f "$d/.monolith-icon-pack" ] || continue
    if [ -n "$packs_used" ] && printf '%s\n' "$packs_used" | grep -qxF -e "$(basename "$d")"; then
        warn "the icon pack $(basename "$d") is still set in GTK, Qt or KDE Plasma and couldn't be changed there: kept in $DATA/icons"
    else rm -rf "$d"; fi
done
rm -f "$DATA/applications/monolith-appimages.desktop" "$DATA/applications/monolith-settings.desktop" "$DATA/applications/monolith-theme.desktop" "$DATA/applications/monolith-phone.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA/applications" >/dev/null 2>&1
done_ "fonts, icon packs and launcher entries removed"
# what it added to the shells' startup files: its own files, and only its own marked lines
[ "$(cat "$CONF/environment.d/monolith-qt.conf" 2>/dev/null)" = "QT_QPA_PLATFORMTHEME=qt6ct" ] && rm -f "$CONF/environment.d/monolith-qt.conf"
# (files the installer made: gone when they're still as it made them. drop_made FILE TEXT: TEXT is
# what it writes, for one from before it kept a record)
drop_made() {
    local r=0
    [ -e "$1" ] || [ -L "$1" ] || return 0
    made_same "$1" || r=$?
    if [ "$r" = 0 ] || { [ "$r" = 2 ] && [ "$(cat "$1" 2>/dev/null)" = "$2" ]; }; then rm -f "$1"
    else note "$1 has changes of yours, or was there before Monolith: kept"; fi
}
drop_made "$CONF/environment.d/60-monolith-path.conf" '# Added by the Monolith installer: its command (monolith) lives here
PATH=$HOME/.local/bin:${PATH}'
seen=""
for f in "$CONF/fish/conf.d/monolith.fish" "$HOME/.config/fish/conf.d/monolith.fish"; do
    [ "$f" != "$seen" ] || continue
    seen="$f"
    drop_made "$f" "# added by Monolith: the monolith command
fish_add_path -g $HOME/.local/bin"
done
f="$CONF/fish/conf.d/monolith-fastfetch.fish"; r=0
made_same "$f" || r=$?
# (one of an older version's, which changed over time: fish doesn't read it under the other name)
if [ "$r" = 2 ] && grep -qs '^# Added by the Monolith installer' "$f"; then
    mv -f "$f" "$f.before-uninstall" && note "fish's fastfetch greeting is off; its file is kept as $f.before-uninstall"
else drop_made "$f" ""; fi
# drop_block FILE START END: Monolith's own lines, between its two markers. One of them gone: what's
# yours in there can't be told apart, so nothing is touched
drop_block() {
    local r=0
    marked_block_drop "$1" "$2" "$3" || r=$?
    case "$r" in
        2) warn "$1: Monolith's lines there have lost one of their two marker lines, so the file was left as it is. Take them out by hand: from \"$2 …\" to \"$3\"" ;;
        3) warn "$1 couldn't be written; Monolith's lines are still in it, from \"$2 …\" to \"$3\"" ;;
    esac
    return "$r"
}
for rc in "$HOME/.bashrc" "$HOME/.zshrc"; do
    [ -f "$rc" ] || continue
    if grep -q '# added by Monolith$' "$rc"; then file_through "$rc" sed '/# added by Monolith$/d' || warn "$rc couldn't be written; the lines ending in \"# added by Monolith\" are still in it"; fi
    drop_block "$rc" '# >>> monolith fastfetch' '# <<< monolith fastfetch <<<'
done
done_ "its lines taken out of your shell's startup files"
# foot's config and colours, when they're Monolith's (a foot.ini of your own, or one you changed,
# stays, with the colours it takes in)
if grep -qs '^# foot config from Monolith' "$CONF/foot/foot.ini"; then
    # (one from before the record was kept: the one version there was)
    if ! made_same "$CONF/foot/foot.ini" && [ "$(cksum < "$CONF/foot/foot.ini")" = "2322968640 509" ]; then rm -f "$CONF/foot/foot.ini"; fi
    drop_made "$CONF/foot/foot.ini" ""
fi
if [ -f "$CONF/foot/colors.ini" ] && { [ ! -s "$CONF/foot/colors.ini" ] || grep -q '^# Monolith' "$CONF/foot/colors.ini"; }; then
    grep -qs 'colors.ini' "$CONF/foot/foot.ini" || rm -f "$CONF/foot/colors.ini"
fi
# fastfetch: the config from before Monolith back (older installers kept it as .pre-monolith). Not
# over one you changed since
if [ -f "$CONF/fastfetch/config.jsonc.pre-monolith" ]; then
    if [ "$ff_ours" = yes ] || [ ! -e "$CONF/fastfetch/config.jsonc" ]; then
        mv -f "$CONF/fastfetch/config.jsonc.pre-monolith" "$CONF/fastfetch/config.jsonc" && done_ "fastfetch's config from before Monolith put back"
    else
        note "fastfetch's config was changed since Monolith made it, so it's kept: $CONF/fastfetch/config.jsonc"
        note "the one from before Monolith is next to it: $CONF/fastfetch/config.jsonc.pre-monolith"
    fi
fi
rm -rf "$STATE/monolith" "$HOME/.local/state/monolith"
if [ "$keep_settings" = false ]; then
    rm -rf "$CONF/monolith"
    done_ "settings deleted"
else
    note "settings kept in ~/.config/monolith (delete that folder to remove them too)"
fi
echo

echo "${G}${B}Monolith is removed.${X} Log out and pick another desktop at the login screen."
echo "${D}The packages it installed, and Umbriel, are still there; remove the ones you don't want yourself.${X}"

