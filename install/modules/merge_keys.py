#!/usr/bin/env python3
"""Which start-up commands of another shell Parallax turns off (only `autostart_off` is left).

The installer once merged your own niri and Hyprland keybinds with Parallax's here; those parts
are gone with those desktops. What stays is the test shell/scripts/umbriel_conf.py uses when it
builds Umbriel's config.toml from yours: an `autostart` command that starts another shell or bar
(Noctalia, Waybar, ...) is left out.
"""
import re

# started at login by another shell setup and doing a job Parallax does itself (a shell or bar,
# notifications, the wallpaper, idle locking): turned off, or there'd be two of each (Parallax locks
# and sleeps on idle itself: Settings -> Lock & idle). Helpers (the clipboard
# watcher Parallax's clipboard reads, idle, polkit...) stay.
AUTOSTART_OFF = re.compile(r"""(?ix)
    \b(quickshell|qs\b|inir|serpantinumd?|noctalia|caelestia|dms\s+run|ags\b|astal|eww\b|waybar|hyprpanel|
       nwg-(panel|dock|drawer)|ironbar|yambar|swaync|mako|dunst|fnott|
       hyprpaper|swww(-daemon)?|awww(-daemon)?|swaybg|mpvpaper|wpaperd|waypaper|
       hypridle|swayidle)\b""")


def autostart_off(cmd):
    return bool(cmd) and bool(AUTOSTART_OFF.search(cmd)) and "parallax" not in cmd and "--watch" not in cmd
