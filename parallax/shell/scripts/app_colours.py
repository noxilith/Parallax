#!/usr/bin/env python3
"""App colours (Settings -> App colours): apps take the shell's colours (as the shell shows them).

    app_colours.py apply TARGET...   write the colours for these targets: foot kittyColours gtk qt
                                     shelltint
    app_colours.py off TARGET...     take them away again (your own settings stay); `off mode`
                                     puts your dark/light settings back (see mode)
    app_colours.py mode dark|light [--palette-qt]
                                     dark or light for every app (Appearance → Apps follow dark or
                                     light), even with the colours above off: GTK 3 apps get
                                     adw-gtk3(-dark) and the prefer-dark flag, GTK 4 the colour
                                     scheme, Qt apps a plain dark or light qt6ct/qt5ct palette (with
                                     the accent for selections). --palette-qt: Qt has the shell's
                                     colours already (the qt target), so it's left alone.

foot:  the default terminal. ~/.config/foot/colors.ini, read as each window opens ([colors-dark] and
       [colors-light] with foot 1.24 or newer, [colors] before: foot.ini(5)). Without a foot.ini one
       is made (Parallax's: font, size, the include); one of yours gets the include line at its top,
       which is where foot reads settings that aren't in a section. foot never reads its config
       again while it runs (SIGUSR1 and SIGUSR2 only switch between the dark and light colours it
       already has), so windows that are open are recoloured the way pywal does it: the terminal's
       own colour escape sequences (OSC 4, 10, 11, 12, 17, 19), written to the ptys of foot's
       windows (PARALLAX_FOOT_LIVE=0 in the environment: not). A foot server (`foot --server`) reads its config once, when it starts: restart it
       for new windows to get new colours. Nothing is written where foot isn't installed.
kittyColours: where kitty is installed (or has a folder): ~/.config/kitty/colors.conf (kitty.conf
       includes it), reloaded in open windows. Nothing is written for a terminal that isn't there.
shelltint: ShellTint (github.com/Jazzmedo/ShellTint, a browser extension and its helper, which
       Parallax does not ship) takes a palette file in the "matugen file" format its documentation
       gives: {"mode": "dark", "colors": {"primary": "#rrggbb", ...}}. Written to
       ~/.cache/shelltint/sources/noctalia.json, the file ShellTint's own Auto source reads before
       GNOME, KDE, pywal and the matugen file (no setting to make in the browser), and to
       parallax.json beside it, for choosing "Matugen file" by hand. `off` takes both away.
gtk:   GTK 3 (Thunar, …): a theme of our own, adw-gtk3 in the shell's colours, in
       ~/.local/share/themes/Parallax-a and Parallax-b. Each change goes into the one not in use and
       the GTK theme is switched to it: GTK 3 apps re-read their theme when its name changes (they
       never re-read gtk.css), so open windows, and Thunar's daemon, recolour at once. (Plain
       Adwaita ignores most colour names: that's why Thunar stayed grey.)
       GTK 4 / libadwaita: a marked block in ~/.config/gtk-4.0/gtk.css (colour names and the CSS
       variables libadwaita 1.6+ reads); the rest of that file is yours. Apps read it as they start.
qt:    a qt6ct/qt5ct colour scheme, picked in their config (apps need QT_QPA_PLATFORMTHEME=qt6ct).
The palette is the shell's own (~/.local/state/parallax/shell-palette.json: the wallpaper's or a
colour theme's), else the wallpaper's (next-palette.json); the mode the shell's.
"""
import configparser
import json
import os
import re
import shutil
import subprocess
import sys

HOME = os.path.expanduser("~")
CONF = os.environ.get("XDG_CONFIG_HOME") or HOME + "/.config"
# (the shell's settings: always here, whatever XDG_CONFIG_HOME says)
NEXT_JSON = HOME + "/.config/parallax/next.json"
STATE = (os.environ.get("XDG_STATE_HOME") or HOME + "/.local/state") + "/parallax"
START, END = "/* parallax colours: start (Settings -> App colours writes this block) */", "/* parallax colours: end */"


def palette():
    try:
        mode = json.load(open(NEXT_JSON)).get("theme", {}).get("mode", "dark")
    except (OSError, ValueError):
        mode = "dark"
    src = STATE + "/shell-palette.json"
    data = json.load(open(src if os.path.exists(src) else STATE + "/next-palette.json"))
    roles = data.get("colors", {})
    # a colour theme's palette says itself whether it's dark or light (Twilight: light apps)
    if data.get("mode") in ("dark", "light"):
        mode = data["mode"]
    out = {}
    for k, v in roles.items():
        pick = v.get(mode) or v.get("default") or {}
        if isinstance(pick, dict) and pick.get("color"):
            out[k] = pick["color"]
    return out, mode


def mix(a, b, t):
    pa = [int(a[i:i + 2], 16) for i in (1, 3, 5)]
    pb = [int(b[i:i + 2], 16) for i in (1, 3, 5)]
    return "#%02x%02x%02x" % tuple(round(x + (y - x) * t) for x, y in zip(pa, pb))


def luminance(h):
    v = [int(h[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    v = [x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in v]
    return 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]


def readable(col, bg, ratio=4.5):
    """col darkened just enough to be read on a light background (WCAG contrast ratio)."""
    lb = luminance(bg)
    for i in range(21):
        out = mix(col, "#000000", i * 0.05)
        if (lb + 0.05) / (luminance(out) + 0.05) >= ratio:
            return out
    return out


def hsl_lighten(col, amount=12):
    """matugen's `lighten: 12` filter, as matugen 4 does it: the colour in HSL, the lightness
    raised by `amount` percentage points (limited to 100%), the hue and saturation as they were;
    a negative amount darkens. Rounded half up to 8 bits. (Checked against matugen on thousands of
    palette colours: equal but for a rounding tie now and then, one step in one channel.)"""
    r, g, b = [int(col[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    hi, lo = max(r, g, b), min(r, g, b)
    d, l = hi - lo, (hi + lo) / 2
    if d == 0:
        h = s = 0.0
    else:
        s = d / (hi + lo if l <= 0.5 else 2 - hi - lo)
        h = ((g - b) / d) % 6 if hi == r else (b - r) / d + 2 if hi == g else (r - g) / d + 4
    l = min(1.0, max(0.0, l + amount / 100))
    if s == 0:
        out = [l, l, l]
    else:
        t2 = l * (1 + s) if l < 0.5 else l + s - l * s
        t1 = 2 * l - t2

        def chan(t):
            t %= 1.0
            if t * 6 < 1:
                return t1 + (t2 - t1) * 6 * t
            if t * 2 < 1:
                return t2
            if t * 3 < 2:
                return t1 + (t2 - t1) * (2 / 3 - t) * 6
            return t1
        out = [chan(h / 6 + 1 / 3), chan(h / 6), chan(h / 6 - 1 / 3)]
    return "#%02x%02x%02x" % tuple(min(255, max(0, int(x * 255 + 0.5 + 1e-9))) for x in out)


def terminal_colours(c, mode):
    """the terminal's background, text and 16 colours, from the palette's roles as Vesper's matugen
    foot template had them (the same role in each slot): (bg, fg, the 8 normal, the 8 bright).
    Dark: exactly that template, `lighten: 12` and all. Light: the same roles, the four bright
    colours darkened by 12 instead (lightening would fade them into the paper) and the ANSI
    colours 1-6 darkened just until they read on the background"""
    bg, fg = c["surface"], c["on_surface"]
    norm = [c["surface_container_highest"], c["error"], c["secondary"], c["tertiary"], c["primary"],
            c["tertiary_container"], c["secondary_container"], c["on_surface_variant"]]
    step = 12 if mode == "dark" else -12
    bright = [c["outline"]] + [hsl_lighten(c[k], step) for k in ("error", "secondary", "tertiary", "primary")] \
        + [c["on_tertiary_container"], c["on_secondary_container"], c["on_surface"]]
    if mode != "dark":
        for i in range(1, 7):
            norm[i], bright[i] = readable(norm[i], bg), readable(bright[i], bg)
    return bg, fg, norm, bright


def have_kitty():
    """kitty is here: on the PATH, or with a folder of its own in the config"""
    return shutil.which("kitty") is not None or os.path.isdir(CONF + "/kitty")


def kitty(c, mode):
    """kitty's colours, where kitty is"""
    bg, fg, norm, bright = terminal_colours(c, mode)
    if not have_kitty():
        return
    lines = ["# Parallax: the shell's colours (Settings -> App colours). Rewritten on every change.",
             "background " + bg, "foreground " + fg, "cursor " + c["primary"], "cursor_text_color " + bg,
             "selection_background " + c["primary_container"], "selection_foreground " + c["on_primary_container"],
             "url_color " + c["tertiary"], "active_border_color " + c["primary"], "inactive_border_color " + c["outline_variant"],
             "active_tab_background " + c["primary"], "active_tab_foreground " + c["on_primary"],
             "inactive_tab_background " + c["surface_container"], "inactive_tab_foreground " + c["on_surface_variant"]]
    lines += ["color%d %s" % (i, v) for i, v in enumerate(norm + bright)]
    os.makedirs(CONF + "/kitty", exist_ok=True)
    open(CONF + "/kitty/colors.conf", "w").write("\n".join(lines) + "\n")
    conf = CONF + "/kitty/kitty.conf"
    # (the whole name: "include colors.conf.old" is another file)
    if os.path.exists(conf) and not re.search(r"^[ \t]*include[ \t]+(\./|~/\.config/kitty/|%s/kitty/)?colors\.conf[ \t\r]*$" % re.escape(CONF), open(conf).read(), re.M):
        open(conf, "a").write("\n# Parallax's colours (Settings -> App colours)\ninclude colors.conf\n")
    subprocess.run(["pkill", "-USR1", "-x", "kitty"], stderr=subprocess.DEVNULL)


def foot_sections():
    """the sections foot reads colours from. foot 1.24 renamed [colors] to [colors-dark] and added
    [colors-light] (which one is used: initial-color-theme, default dark, and what SIGUSR1/2 or
    a key switch to): both get the colours, so whichever is in use shows them. Older foot only
    knows [colors]"""
    try:
        out = subprocess.run(["foot", "--version"], capture_output=True, text=True, timeout=5).stdout
        m = re.search(r"(\d+)\.(\d+)", out)
        return ["colors-dark", "colors-light"] if m and (int(m.group(1)), int(m.group(2))) >= (1, 24) else ["colors"]
    except (OSError, subprocess.SubprocessError):
        return ["colors"]


def foot_template():
    """Parallax's own foot.ini (config/foot/foot.ini): from the checkout this script is in, the
    package's data folder, or its examples; None when none is there"""
    here = os.path.dirname(os.path.abspath(__file__))
    for p in (os.path.join(here, "..", "..", "..", "config", "foot", "foot.ini"), "/usr/share/parallax/config/foot/foot.ini",
              "/usr/share/doc/parallax/examples/foot.ini"):
        try:
            return open(p, encoding="utf-8").read()
        except OSError:
            pass
    return None


# (what a foot.ini made here starts with when no template is found: the same settings)
FOOT_FALLBACK = """# foot config from Parallax. Made when you had no foot.ini; updates never overwrite it, so change
# anything you like. foot reads it as each window opens.

[main]
font=JetBrains Mono:size=14
pad=4x4
include=~/.config/foot/colors.ini

[scrollback]
lines=10000

[bell]
urgent=no
notify=no
"""
FOOT_INCLUDE_MARK = "# Added by Parallax: colours from your wallpaper (Settings -> App colours)"


def foot_here():
    """foot is installed (on the PATH) or has a folder in the config"""
    return shutil.which("foot") is not None or os.path.isdir(CONF + "/foot")


def foot_config():
    """foot.ini ready for the colours file: made when there is none, one of yours given the include
    line at its top (where foot reads settings that are in no section yet). True when foot.ini
    includes colors.ini now"""
    d = CONF + "/foot"
    conf, colours = d + "/foot.ini", d + "/colors.ini"
    os.makedirs(d, exist_ok=True)
    try:
        text = open(conf, encoding="utf-8").read()
    except FileNotFoundError:
        text = None
    except OSError:
        return False
    # (foot warns in every window about an include that isn't there)
    if not os.path.exists(colours):
        open(colours, "w").write("")
    # (the folder foot.ini's own template says, unless the config is somewhere else)
    line = "include=~/.config/foot/colors.ini" if CONF == HOME + "/.config" else "include=" + colours
    if text is None:
        text = (foot_template() or FOOT_FALLBACK).replace("include=~/.config/foot/colors.ini", line)
        open(conf, "w", encoding="utf-8").write(text)
        return True
    if re.search(r"^[ \t]*include[ \t]*=[ \t]*(~/\.config/foot/|%s/foot/|\./)?colors\.ini[ \t]*$" % re.escape(CONF), text, re.M):
        return True
    open(conf, "w", encoding="utf-8").write(FOOT_INCLUDE_MARK + "\n" + line + "\n\n" + text)
    return True


def foot_values(c, bg, fg, norm, bright):
    """foot's colour keys (foot.ini(5), [colors-dark]): RRGGBB, no #; `cursor` is the colour of
    the text under the cursor and then the cursor's own. No alpha: a window's opacity is the
    user's (`alpha` in foot.ini)"""
    h = lambda v: v.lstrip("#")[:6].lower()
    out = [("background", h(bg)), ("foreground", h(fg)), ("cursor", "%s %s" % (h(bg), h(c["primary"]))),
           ("selection-background", h(c["primary_container"])), ("selection-foreground", h(c["on_primary_container"])),
           ("urls", h(c["tertiary"]))]
    out += [("regular%d" % i, h(v)) for i, v in enumerate(norm)]
    out += [("bright%d" % i, h(v)) for i, v in enumerate(bright)]
    return out


def foot_text(values):
    """colors.ini: the sections foot reads, each with the colours"""
    lines = ["# Parallax: the shell's colours (Settings -> App colours). Rewritten on every change."]
    for sec in foot_sections():
        lines.append("[" + sec + "]")
        lines += ["%s=%s" % kv for kv in values]
    return "\n".join(lines) + "\n"


def osc(code, *args):
    return "\033]%s\033\\" % ";".join([str(code)] + [str(a) for a in args])


def rgb(h):
    h = h.lstrip("#")
    return "rgb:%s/%s/%s" % (h[0:2], h[2:4], h[4:6])


def foot_sequences(values):
    """what a running foot takes to change its colours (xterm's OSC 4, 10, 11, 12, 17, 19: foot has
    them all); the same colours as colors.ini gives a new window"""
    v = dict(values)
    seq = [osc(4, i, rgb(v["regular%d" % i])) for i in range(8)] + [osc(4, 8 + i, rgb(v["bright%d" % i])) for i in range(8)]
    seq += [osc(10, rgb(v["foreground"])), osc(11, rgb(v["background"])), osc(12, rgb(v["cursor"].split()[1])),
            osc(17, rgb(v["selection-background"])), osc(19, rgb(v["selection-foreground"]))]
    return "".join(seq)


# (back to the colours the window was started with: foot's reset codes for all of the above)
FOOT_RESET = "".join(osc(c) for c in (104, 110, 111, 112, 117, 119))


def foot_ttys(accept=lambda pid: True):
    """the ptys of this user's foot windows: those of the programs under a foot process (foot, or
    `foot --server`: the shells it starts), found in /proc. A pty is written to only if it is ours.
    `accept` picks which foot processes count (the tests', and not the real foot's of whoever runs them)"""
    me = os.getuid()
    kids, roots = {}, []
    for pid in os.listdir("/proc"):
        if not pid.isdigit():
            continue
        try:
            with open("/proc/%s/stat" % pid) as f:
                st = f.read()
            if os.stat("/proc/" + pid).st_uid != me:
                continue
        except OSError:
            continue
        name, rest = st[st.index("(") + 1:st.rindex(")")], st[st.rindex(")") + 2:].split()
        kids.setdefault(int(rest[1]), []).append(int(pid))
        if name == "foot" and accept(int(pid)):
            roots.append(int(pid))
    seen, todo, ttys = set(roots), list(roots), set()
    while todo:
        for k in kids.get(todo.pop(), []):
            if k in seen:
                continue
            seen.add(k)
            todo.append(k)
            for fd in (0, 1, 2):
                try:
                    t = os.readlink("/proc/%d/fd/%d" % (k, fd))
                except OSError:
                    continue
                if re.fullmatch(r"/dev/pts/\d+", t):
                    try:
                        if os.stat(t).st_uid == me:
                            ttys.add(t)
                    except OSError:
                        pass
    return sorted(ttys)


def foot_live(text, accept=lambda pid: True):
    """text (escape sequences) written to every open foot window; how many took it. Not at all with
    PARALLAX_FOOT_LIVE=0 in the environment: new windows read colors.ini, open ones are left as they are"""
    n = 0
    if os.environ.get("PARALLAX_FOOT_LIVE") == "0":
        return n
    for t in foot_ttys(accept):
        try:
            fd = os.open(t, os.O_WRONLY | os.O_NOCTTY | os.O_NONBLOCK)
        except OSError:
            continue
        try:
            os.write(fd, text.encode())
            n += 1
        except OSError:
            pass
        finally:
            os.close(fd)
    return n


def foot(c, mode):
    """foot, the default terminal: the colours in ~/.config/foot/colors.ini (foot.ini includes it),
    read as a window opens, and sent to the windows that are open. Only where foot is installed"""
    if not foot_here() or not foot_config():
        return
    values = foot_values(c, *terminal_colours(c, mode))
    text = foot_text(values)
    write_if_changed(CONF + "/foot/colors.ini", text)
    foot_live(foot_sequences(values))


def write_if_changed(path, text):
    try:
        if open(path, encoding="utf-8").read() == text:
            return
    except OSError:
        pass
    open(path, "w", encoding="utf-8").write(text)


def shelltint_dir():
    """where ShellTint looks for palette files it is given: its cache folder (SHELLTINT_CACHE, else
    XDG_CACHE_HOME or ~/.cache, then shelltint), in sources/"""
    own = os.environ.get("SHELLTINT_CACHE", "")
    base = own if os.path.isabs(own) else (os.environ.get("XDG_CACHE_HOME") if os.path.isabs(os.environ.get("XDG_CACHE_HOME", "")) else HOME + "/.cache") + "/shelltint"
    return base + "/sources"


# the files: noctalia.json is the one ShellTint's Auto source reads, parallax.json is for "Matugen file"
SHELLTINT_FILES = ("noctalia.json", "parallax.json")
SHELLTINT_MARK = "Parallax (Settings -> App colours)"


def shelltint(c, mode):
    """ShellTint's palette file, as its documentation gives the matugen format: "mode", "is_dark"
    and "colors" with one #rrggbb per Material role (the names are the ones Parallax's own palette
    has: primary, on_surface, surface_container_high, ...; ShellTint ignores any it doesn't know).
    Written whole and moved into place, so ShellTint, which watches the file, never reads half of it"""
    colours = {k: v.lower() for k, v in sorted(c.items()) if re.fullmatch(r"[a-z][a-z0-9_]*", k) and isinstance(v, str) and re.fullmatch(r"#[0-9a-fA-F]{6}", v)}
    if not all(k in colours for k in ("primary", "surface", "on_surface")):
        sys.stderr.write("app_colours.py: the palette has no primary, surface or on_surface: ShellTint's file not written\n")
        return
    text = json.dumps({"_generator": SHELLTINT_MARK, "mode": mode, "is_dark": mode == "dark", "colors": colours}, indent=2) + "\n"
    d = shelltint_dir()
    os.makedirs(d, exist_ok=True)
    for name in SHELLTINT_FILES:
        path = d + "/" + name
        # (a file that isn't ours, a real Noctalia template's, is not replaced)
        if os.path.exists(path) and not ours(path):
            continue
        tmp = "%s.parallax-%d" % (path, os.getpid())
        with open(tmp, "w", encoding="utf-8") as f:
            f.write(text)
        os.replace(tmp, path)


def ours(path):
    try:
        return json.load(open(path, encoding="utf-8")).get("_generator") == SHELLTINT_MARK
    except (OSError, ValueError, AttributeError):
        return False


def shelltint_off():
    for name in SHELLTINT_FILES:
        path = shelltint_dir() + "/" + name
        if ours(path):
            os.remove(path)


def foot_off():
    """foot's colours taken away: colors.ini emptied (foot.ini still includes it, and foot warns
    about an include that isn't there); windows that are open go back to the colours they were
    started with"""
    fp = CONF + "/foot/colors.ini"
    try:
        if open(fp).read().startswith("# Parallax"):
            open(fp, "w").write("")
            foot_live(FOOT_RESET)
    except OSError:
        pass


def kitty_off():
    p = CONF + "/kitty/colors.conf"
    if os.path.exists(p) and open(p).read().startswith("# Parallax"):
        open(p, "w").write("")
        subprocess.run(["pkill", "-USR1", "-x", "kitty"], stderr=subprocess.DEVNULL)


def gtk_colours(c):
    """libadwaita's (and adw-gtk3's) colour names, and GTK 3's own, in the shell's colours"""
    dark = luminance(c["surface"]) < 0.2
    shade = "rgba(0,0,0,0.36)" if dark else "rgba(0,0,0,0.07)"
    border = c.get("outline_variant", c["surface_container_highest"])
    tint = mix(c["surface_container_low"], c["on_surface"], 0.5) if grey_selection() else c["primary"]
    sel = mix(c["surface_container_low"], tint, 0.32)
    sel_off = mix(c["surface_container_low"], tint, 0.2)
    return {
        "accent_color": c["primary"], "accent_bg_color": c["primary"], "accent_fg_color": c["on_primary"],
        "window_bg_color": c["surface"], "window_fg_color": c["on_surface"],
        "view_bg_color": c["surface_container_low"], "view_fg_color": c["on_surface"],
        "headerbar_bg_color": c["surface_container"], "headerbar_fg_color": c["on_surface"],
        "headerbar_border_color": border, "headerbar_backdrop_color": c["surface"],
        "headerbar_shade_color": shade, "headerbar_darker_shade_color": shade,
        "sidebar_bg_color": c["surface_container_low"], "sidebar_fg_color": c["on_surface"],
        "sidebar_backdrop_color": c["surface_container_lowest"], "sidebar_border_color": border, "sidebar_shade_color": shade,
        "secondary_sidebar_bg_color": c["surface_container"], "secondary_sidebar_fg_color": c["on_surface"],
        "card_bg_color": c["surface_container"], "card_fg_color": c["on_surface"], "card_shade_color": shade,
        "popover_bg_color": c["surface_container_high"], "popover_fg_color": c["on_surface"], "popover_shade_color": shade,
        "dialog_bg_color": c["surface_container_high"], "dialog_fg_color": c["on_surface"],
        "thumbnail_bg_color": c["surface_container_high"], "thumbnail_fg_color": c["on_surface"],
        "panel_bg_color": c["surface_container"], "panel_fg_color": c["on_surface"],
        "destructive_color": c["error"], "destructive_bg_color": c["error"], "destructive_fg_color": c["on_error"],
        "error_color": c["error"], "error_bg_color": c["error"], "error_fg_color": c["on_error"],
        "shade_color": shade, "scrollbar_outline_color": c["surface_container_lowest"],
        # GTK 3's own names (adw-gtk3 and Adwaita read these too)
        "theme_bg_color": c["surface"], "theme_fg_color": c["on_surface"], "theme_base_color": c["surface_container_low"],
        # (the selection apps paint themselves with this, keeping their own text colour: Thunar's
        # icons, with white names on it. The full accent made a white box with white text on a
        # light accent, so it's the accent tinted into the view instead, like libadwaita's own)
        "theme_text_color": c["on_surface"], "theme_selected_bg_color": sel, "theme_selected_fg_color": c["on_surface"],
        "theme_unfocused_bg_color": c["surface"], "theme_unfocused_fg_color": c["on_surface"],
        "theme_unfocused_base_color": c["surface_container_low"], "theme_unfocused_text_color": c["on_surface"],
        "theme_unfocused_selected_bg_color": sel_off, "theme_unfocused_selected_fg_color": c["on_surface"],
        "insensitive_bg_color": c["surface_container"], "insensitive_fg_color": c.get("on_surface_variant", c["on_surface"]),
        "insensitive_base_color": c["surface_container_low"], "borders": border, "unfocused_borders": border,
        "content_view_bg": c["surface_container_low"], "text_view_bg": c["surface_container_low"],
    }


def gtk_block(c):
    pairs = gtk_colours(c)
    lines = ["@define-color %s %s;" % kv for kv in pairs.items()]
    # (libadwaita 1.6+ styles from CSS variables, made from the names above inside its own sheet:
    # set them too, so it doesn't matter which one an app's libadwaita reads)
    lines.append(":root { " + " ".join("--%s: %s;" % (k.replace("_", "-"), v) for k, v in pairs.items()
                                      if not k.startswith(("theme_", "insensitive_", "borders", "unfocused_", "content_", "text_view"))) + " }")
    return START + "\n" + "\n".join(lines) + "\n" + END


THEMES = HOME + "/.local/share/themes"
SLOTS = ("Parallax-a", "Parallax-b")


def theme_dir(name):
    for d in (HOME + "/.local/share/themes", HOME + "/.themes", "/usr/local/share/themes", "/usr/share/themes"):
        if os.path.isdir(d + "/" + name):
            return d + "/" + name
    return None


def gtk_theme_now():
    try:
        return subprocess.run(["gsettings", "get", "org.gnome.desktop.interface", "gtk-theme"],
                              capture_output=True, text=True).stdout.strip().strip("'")
    except OSError:
        return ""


def set_gtk_theme(name):
    # (the theme before Parallax's own, the first time one of its slots goes on)
    if name in SLOTS and gtk_theme_now() not in SLOTS:
        before_note("gtk-theme", gtk_theme_now())
        for v in ("gtk-3.0", "gtk-4.0"):
            before_note("gtk-ini-" + v, ini_get(CONF + "/" + v + "/settings.ini", "Settings", "gtk-theme-name"))
    subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "gtk-theme", name], stderr=subprocess.DEVNULL)
    for v in ("gtk-3.0", "gtk-4.0"):
        ini_set(CONF + "/" + v + "/settings.ini", "Settings", "gtk-theme-name", name)


def gtk3_theme(c, mode):
    """adw-gtk3 in the shell's colours, as a theme of our own; switched to (see the top)"""
    dark = mode != "light"
    base = theme_dir("adw-gtk3-dark" if dark else "adw-gtk3")
    defs = "\n".join("@define-color %s %s;" % kv for kv in gtk_colours(c).items())
    files = {}
    for v in ("gtk-3.0", "gtk-4.0"):
        if base and os.path.exists(base + "/" + v + "/gtk.css"):
            imp = '@import url("file://%s/%s/gtk.css");' % (base, v)
        elif v == "gtk-3.0":
            # (no adw-gtk3: GTK's built-in Adwaita, which takes fewer of the colours)
            imp = '@import url("resource:///org/gtk/libgtk/theme/Adwaita/gtk-contained%s.css");' % ("-dark" if dark else "")
        else:
            continue
        files[v] = "/* Parallax: adw-gtk3 in the shell's colours (Settings -> App colours). Rewritten on every change. */\n" + imp + "\n" + defs + "\n"
    now = gtk_theme_now()
    # same colours as the theme in use: nothing to do (switching would only make apps redraw)
    if now in SLOTS:
        try:
            if all(open("%s/%s/%s/gtk.css" % (THEMES, now, v)).read() == t for v, t in files.items()):
                return
        except OSError:
            pass
    slot = SLOTS[1] if now == SLOTS[0] else SLOTS[0]
    d = THEMES + "/" + slot
    for v, text in files.items():
        os.makedirs(d + "/" + v, exist_ok=True)
        # (adw-gtk3's pictures: checkboxes, radio buttons… found next to the theme's gtk.css)
        if base and os.path.isdir(base + "/" + v + "/assets") and not os.path.exists(d + "/" + v + "/assets"):
            os.symlink(base + "/" + v + "/assets", d + "/" + v + "/assets")
        open(d + "/" + v + "/gtk.css", "w").write(text)
    open(d + "/index.theme", "w").write("[Desktop Entry]\nType=X-GNOME-Metatheme\nName=%s\nComment=Parallax: the shell's colours\n"
                                        "Encoding=UTF-8\n\n[X-GNOME-Metatheme]\nGtkTheme=%s\n" % (slot, slot))
    set_gtk_theme(slot)


def set_block(path, block):
    # (nothing to write and no file: none made)
    if not block and not os.path.exists(path):
        return
    os.makedirs(os.path.dirname(path), exist_ok=True)
    was = open(path).read() if os.path.exists(path) else ""
    text = re.sub(re.escape(START) + r".*?" + re.escape(END) + r"\n?", "", was, flags=re.S)
    # the block the earlier shell wrote, replaced the same way
    text = re.sub(r"/\* >>> Parallax colours.*?/\* <<< Parallax colours <<< \*/\n?", "", text, flags=re.S)
    if block:
        text = block + "\n" + text
    elif not text.strip() and text != was:
        # (only Parallax's block was in it: the file goes)
        os.remove(path)
        return
    if text != was:
        open(path, "w").write(text)


def gtk(c, mode, on=True):
    # GTK 3: the theme (the block that used to go in its gtk.css comes out: user CSS outranks the
    # theme, so it held the old colours over every new theme)
    set_block(CONF + "/gtk-3.0/gtk.css", "")
    set_block(CONF + "/gtk-4.0/gtk.css", gtk_block(c) if on else "")
    if on:
        gtk3_theme(c, mode)
    elif gtk_theme_now() in SLOTS:
        had, name = before_take("gtk-theme")
        if had and name and name not in SLOTS:
            # (yours from before, as it was: the desktop setting and each settings.ini)
            subprocess.run(["gsettings", "set", "org.gnome.desktop.interface", "gtk-theme", name], stderr=subprocess.DEVNULL)
            for v in ("gtk-3.0", "gtk-4.0"):
                had_ini, old = before_take("gtk-ini-" + v)
                path = CONF + "/" + v + "/settings.ini"
                if not had_ini:
                    continue
                if old is None:
                    ini_unset(path, "Settings", "gtk-theme-name")
                else:
                    ini_set(path, "Settings", "gtk-theme-name", old)
        else:
            # (none noted: set up before this was kept) back to plain adw-gtk3 (or Adwaita) in the mode
            base = "adw-gtk3" if theme_dir("adw-gtk3") else "Adwaita"
            set_gtk_theme(base + ("-dark" if mode != "light" else ""))


def grey_selection():
    """Settings → Colours → Grey selections: what's picked or under the pointer in apps a soft grey,
    not the accent (#35: a pink hover in Luciole)"""
    try:
        return json.load(open(NEXT_JSON)).get("apps", {}).get("greySelection") is True
    except (OSError, ValueError, AttributeError):
        return False


def qt(c, on=True):
    if not on:
        # (taking it away needs no colours: the palette may be gone by then)
        luciole_safe(c, False)
        for app in ("qt6ct", "qt5ct"):
            d = CONF + "/" + app
            scheme = d + "/colors/Parallax.conf"
            cfg_path = d + "/" + app + ".conf"
            if os.path.exists(scheme):
                os.remove(scheme)
            # (qt6ct's palette as it was before: it pointed at the file just deleted)
            if ini_get(cfg_path, "Appearance", "color_scheme_path") == scheme:
                for k in ("color_scheme_path", "custom_palette"):
                    had, old = before_take(app + ":" + k)
                    if had and old is not None:
                        ini_set(cfg_path, "Appearance", k, old)
                    else:
                        ini_unset(cfg_path, "Appearance", k)
        return
    luciole_safe(c)
    link = c["primary"]
    if grey_selection():
        c = dict(c)
        dark = luminance(c["surface"]) < 0.2
        c["primary"] = mix(c["surface_container_highest"], c["on_surface"], 0.12 if dark else 0.06)
        c["on_primary"] = c["on_surface"]
    # QPalette roles, in the order qt6ct/qt5ct expect
    roles = [c["on_surface"], c["surface_container_high"], c["surface_container_highest"], c["surface_container_high"],
             c["surface_container_lowest"], c["surface_container"], c["on_surface"], "#ffffff", c["on_surface"],
             c["surface_container_low"], c["surface"], "#000000", c["primary"], c["on_primary"], link,
             c["tertiary"], c["surface_container"], "#000000", c["surface_container_highest"], c["on_surface"], c["outline"]]
    disabled = [mix(x, c["surface"], 0.5) for x in roles]
    for app in ("qt6ct", "qt5ct"):
        d = CONF + "/" + app
        scheme = d + "/colors/Parallax.conf"
        cfg_path = d + "/" + app + ".conf"
        if os.path.exists(cfg_path) and ini_get(cfg_path, "Appearance", "color_scheme_path") != scheme:
            for k in ("color_scheme_path", "custom_palette"):
                before_note(app + ":" + k, ini_get(cfg_path, "Appearance", k))
        os.makedirs(d + "/colors", exist_ok=True)
        open(scheme, "w").write("[ColorScheme]\nactive_colors=%s\ndisabled_colors=%s\ninactive_colors=%s\n"
                                % (", ".join(roles), ", ".join(disabled), ", ".join(roles)))
        cp = configparser.RawConfigParser()
        cp.optionxform = str
        if os.path.exists(cfg_path):
            cp.read(cfg_path)
        if not cp.has_section("Appearance"):
            cp.add_section("Appearance")
        cp.set("Appearance", "color_scheme_path", scheme)
        cp.set("Appearance", "custom_palette", "true")
        with open(cfg_path, "w") as f:
            write_ini(cp, f)


# Luciole (Noctalia's file manager): neither GTK nor Qt, it reads its own palette file and saves
# a change in it live. With none it used its built-in one, whose hover is a strong pink (#35, #46)
LUCIOLE_ROLES = ["primary", "on_primary", "primary_container", "on_primary_container", "secondary", "on_secondary",
                 "secondary_container", "on_secondary_container", "tertiary", "on_tertiary", "tertiary_container",
                 "on_tertiary_container", "error", "on_error", "error_container", "on_error_container", "surface",
                 "surface_container_low", "surface_container", "surface_container_high", "surface_container_highest",
                 "on_surface", "on_surface_variant", "outline_variant", "shadow", "scrim"]
LUCIOLE_MARK = "# Parallax: the shell's colours (Settings → Colours). Written again when they change."


def luciole_files():
    """the palette files of the Lucioles installed: the usual one, and a Snap's own config"""
    import shutil
    out = []
    if shutil.which("luciole") or os.path.isdir(CONF + "/luciole"):
        out.append(CONF + "/luciole/colors.toml")
    snap = HOME + "/snap/luciole/current/.config/luciole"
    if os.path.isdir(snap):
        out.append(snap + "/colors.toml")
    return out


def luciole_safe(c, on=True):
    """luciole(), its failure kept to itself: a folder it can't write (a read-only Nix or
    home-manager link) stopped every Qt app getting its colours, and turning them off too"""
    try:
        luciole(c, on)
    except Exception as e:
        print(f"Luciole colours not written: {e}", file=sys.stderr)


def luciole(c, on=True):
    """~/.config/luciole/colors.toml in the shell's colours; under the pointer a soft grey with Grey
    selections, else a light wash of the accent. A file of your own is kept beside it and put back
    when this goes"""
    for path in luciole_files():
        keep = path + ".before-parallax"
        mine = os.path.exists(path) and open(path, errors="replace").read().startswith(LUCIOLE_MARK)
        if not on:
            if mine:
                os.remove(path)
                if os.path.exists(keep):
                    os.rename(keep, path)
            continue
        if not c.get("surface") or not c.get("on_surface"):
            continue
        dark = luminance(c["surface"]) < 0.4
        acc = c.get("primary", c["on_surface"])
        full = dict(c)
        # (the roles a plain palette hasn't, from the ones it has)
        full.setdefault("on_primary", "#000000" if luminance(acc) > 0.4 else "#ffffff")
        for k in ("secondary", "tertiary"):
            full.setdefault(k, acc)
            full.setdefault("on_" + k, full["on_primary"])
        for k in ("primary", "secondary", "tertiary"):
            full.setdefault(k + "_container", mix(c["surface_container_high"], full[k], 0.35))
            full.setdefault("on_" + k + "_container", c["on_surface"])
        full.setdefault("error", "#ffb4ab" if dark else "#ba1a1a")
        full.setdefault("on_error", "#690005" if dark else "#ffffff")
        full.setdefault("error_container", "#93000a" if dark else "#ffdad6")
        full.setdefault("on_error_container", "#ffdad6" if dark else "#410002")
        full.setdefault("on_surface_variant", mix(c["on_surface"], c["surface"], 0.25))
        full.setdefault("outline_variant", mix(c.get("outline", c["on_surface"]), c["surface"], 0.5))
        full.setdefault("shadow", "#000000")
        full.setdefault("scrim", "#000000")
        if grey_selection():
            hover = mix(c["surface_container_highest"], c["on_surface"], 0.12 if dark else 0.06)
        else:
            hover = mix(c["surface_container_high"], acc, 0.22)
        lines = [LUCIOLE_MARK, "[colors]"] + ['%s = "%s"' % (k, full[k]) for k in LUCIOLE_ROLES if full.get(k)]
        lines += ['hover = "%s"' % hover, 'on_hover = "%s"' % c["on_surface"]]
        body = "\n".join(lines[2:]) + "\n"
        text = "\n".join(lines[:2]) + "\n" + body + "\n[dark]\n" + body + "\n[light]\n" + body
        os.makedirs(os.path.dirname(path), exist_ok=True)
        if os.path.exists(path) and not mine and not os.path.exists(keep):
            os.rename(path, keep)
        if not (mine and open(path).read() == text):
            tmp = path + ".parallax-tmp"
            open(tmp, "w").write(text)
            os.rename(tmp, path)


# plain greys for Qt in either mode (only the accent comes from the palette)
GREYS = {
    "dark": {"surface": "#1e1f22", "surface_container_lowest": "#141517", "surface_container_low": "#1a1b1e",
             "surface_container": "#232428", "surface_container_high": "#2b2c31", "surface_container_highest": "#36373d",
             "on_surface": "#e6e6e9", "outline": "#80828a"},
    # (light: the bevel's light edge white and its dark edge grey, the other way round from dark)
    "light": {"surface": "#fafafb", "surface_container_lowest": "#c4c4ca", "surface_container_low": "#f4f4f6",
              "surface_container": "#d9d9de", "surface_container_high": "#ececf0", "surface_container_highest": "#ffffff",
              "on_surface": "#1b1b1f", "outline": "#777981"},
}


# what was there before Parallax's colours took over (your GTK theme, qt6ct's palette): noted the
# first time, put back exactly when they're switched off (Settings, or `parallax remove`). They were
# set to plain adw-gtk3 / Adwaita instead, on every desktop (KDE's GTK apps too), and qt6ct was left
# pointing at a deleted colour file
BEFORE = STATE + "/colours-before.json"


def before_load():
    try:
        return json.load(open(BEFORE))
    except (OSError, ValueError):
        return {}


def before_note(key, value):
    b = before_load()
    if key in b:
        return
    b[key] = value
    os.makedirs(STATE, exist_ok=True)
    json.dump(b, open(BEFORE, "w"))


def before_take(key):
    """the value noted, and forgotten (absent: (False, None))"""
    b = before_load()
    if key not in b:
        return False, None
    v = b.pop(key)
    json.dump(b, open(BEFORE, "w"))
    return True, v


def write_ini(cp, f):
    """configparser's text without the blank line it ends a file with: a file of yours is left as it was"""
    import io
    buf = io.StringIO()
    cp.write(buf, space_around_delimiters=False)
    f.write(buf.getvalue().rstrip("\n") + "\n")


def ini_get(path, section, key):
    cp = configparser.RawConfigParser()
    cp.optionxform = str
    try:
        cp.read(path)
        return cp.get(section, key) if cp.has_option(section, key) else None
    except configparser.Error:
        return None


def ini_unset(path, section, key):
    cp = configparser.RawConfigParser()
    cp.optionxform = str
    if not os.path.exists(path):
        return
    try:
        cp.read(path)
    except configparser.Error:
        return
    if cp.has_option(section, key):
        cp.remove_option(section, key)
        if not cp.has_section(section) or not cp.options(section):
            cp.remove_section(section)
        # (nothing left: the file Parallax made goes too)
        if not cp.sections():
            os.remove(path)
            return
        with open(path, "w") as f:
            write_ini(cp, f)


def ini_set(path, section, key, value):
    cp = configparser.RawConfigParser()
    cp.optionxform = str
    if os.path.exists(path):
        try:
            cp.read(path)
        except configparser.Error:
            return
    if not cp.has_section(section):
        cp.add_section(section)
    cp.set(section, key, value)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        write_ini(cp, f)


def gs_get(key):
    try:
        return subprocess.run(["gsettings", "get", "org.gnome.desktop.interface", key], capture_output=True, text=True).stdout.strip().strip("'")
    except OSError:
        return ""


def mine_set(key, value):
    """what Parallax set last (always rewritten): `off mode` puts yours back only where it's still this"""
    b = before_load()
    b["mine-" + key] = value
    os.makedirs(STATE, exist_ok=True)
    json.dump(b, open(BEFORE, "w"))


def follow(mode, palette_qt, own_gtk=False):
    dark = mode != "light"
    gs = ["gsettings", "set", "org.gnome.desktop.interface"]
    # (yours from before, noted once: `parallax remove` and switching this off put them back.
    # GTK apps on every desktop read these, KDE Plasma's too)
    before_note("color-scheme", gs_get("color-scheme"))
    for v in ("gtk-3.0", "gtk-4.0"):
        before_note("gtk-dark-" + v, ini_get(CONF + "/" + v + "/settings.ini", "Settings", "gtk-application-prefer-dark-theme"))
    scheme = "prefer-dark" if dark else "prefer-light"
    subprocess.run(gs + ["color-scheme", scheme], stderr=subprocess.DEVNULL)
    mine_set("color-scheme", scheme)
    # GTK 3 only changes with its theme: adw-gtk3 / Adwaita in the right variant (a theme of
    # your own, anything else, is left as it is)
    cur = gtk_theme_now()
    # (the shell's own GTK colours on: its theme already follows the mode, and is left alone. Asked
    # right after `apply` switched to it, gsettings could still say the theme before (dconf writes
    # its file a moment later), and that was set back here: GTK 3 apps such as Thunar kept plain
    # adw-gtk3. settings.ini, written by `apply` at once, says which it is too)
    ini = configparser.ConfigParser()
    try:
        ini.read(CONF + "/gtk-3.0/settings.ini")
        ini_theme = ini.get("Settings", "gtk-theme-name", fallback="")
    except configparser.Error:
        ini_theme = ""
    if ini_theme in SLOTS and cur not in SLOTS:
        cur = ini_theme
    # (our own theme, Parallax-a/-b: App colours rewrites it in the new mode itself. Plain Adwaita
    # becomes adw-gtk3 when that's there: the same look, and it takes the colours)
    base = None if own_gtk else {"adw-gtk3": "adw-gtk3", "adw-gtk3-dark": "adw-gtk3", "Adwaita": "adw-gtk3", "Adwaita-dark": "adw-gtk3", "": "adw-gtk3"}.get(cur)
    if base:
        if base == "adw-gtk3" and not any(os.path.isdir(d + "/adw-gtk3") for d in ("/usr/share/themes", HOME + "/.themes", HOME + "/.local/share/themes")):
            base = "Adwaita"
        set_gtk_theme(base + ("-dark" if dark else ""))
        mine_set("gtk-theme", base + ("-dark" if dark else ""))
    for v in ("gtk-3.0", "gtk-4.0"):
        ini_set(CONF + "/" + v + "/settings.ini", "Settings", "gtk-application-prefer-dark-theme", "1" if dark else "0")
    mine_set("gtk-dark", "1" if dark else "0")
    # Qt: a plain palette in the mode (unless the shell's own colours are already there)
    if not palette_qt:
        try:
            pal, _ = palette()
        except (OSError, ValueError):
            pal = {}
        c = dict(GREYS["dark" if dark else "light"])
        c["primary"] = pal.get("primary", "#7aa2f7" if dark else "#3b5bdb")
        c["on_primary"] = pal.get("on_primary", "#000000" if dark else "#ffffff")
        c["tertiary"] = pal.get("tertiary", c["primary"])
        qt(c)


def unfollow():
    """`off mode`: dark or light set back to yours, where it's still what Parallax set (a change you
    made since, in KDE Plasma's settings or anywhere, stays)"""
    b = before_load()
    def take(key):
        had, v = before_take(key)
        return had, v
    gs = ["gsettings", "set", "org.gnome.desktop.interface"]
    had, old = take("color-scheme")
    if had and old and gs_get("color-scheme") == b.get("mine-color-scheme"):
        subprocess.run(gs + ["color-scheme", old], stderr=subprocess.DEVNULL)
    mine_theme = b.get("mine-gtk-theme")
    if mine_theme and gtk_theme_now() == mine_theme:
        had, name = before_take("gtk-theme")
        if had and name and name not in SLOTS:
            subprocess.run(gs + ["gtk-theme", name], stderr=subprocess.DEVNULL)
            for v in ("gtk-3.0", "gtk-4.0"):
                had_ini, old = before_take("gtk-ini-" + v)
                if not had_ini:
                    continue
                path = CONF + "/" + v + "/settings.ini"
                if old is None:
                    ini_unset(path, "Settings", "gtk-theme-name")
                else:
                    ini_set(path, "Settings", "gtk-theme-name", old)
    for v in ("gtk-3.0", "gtk-4.0"):
        had, old = before_take("gtk-dark-" + v)
        path = CONF + "/" + v + "/settings.ini"
        if not had or ini_get(path, "Settings", "gtk-application-prefer-dark-theme") != b.get("mine-gtk-dark"):
            continue
        if old is None:
            ini_unset(path, "Settings", "gtk-application-prefer-dark-theme")
        else:
            ini_set(path, "Settings", "gtk-application-prefer-dark-theme", old)
    b = before_load()
    for k in [k for k in b if k.startswith("mine-")]:
        b.pop(k)
    json.dump(b, open(BEFORE, "w")) if os.path.exists(BEFORE) else None


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    cmd, targets = sys.argv[1], sys.argv[2:]
    if cmd == "mode":
        follow(targets[0], "--palette-qt" in targets, "--own-gtk" in targets)
        return
    if cmd == "off":
        # (the palette may be gone or broken by now: taking things away doesn't need it)
        try:
            c, mode = palette()
        except (OSError, ValueError, AttributeError):
            c, mode = {}, "dark"
    else:
        c, mode = palette()
    if cmd == "apply":
        for t in targets:
            {"foot": lambda: foot(c, mode), "kittyColours": lambda: kitty(c, mode), "gtk": lambda: gtk(c, mode), "qt": lambda: qt(c),
             "shelltint": lambda: shelltint(c, mode)}.get(t, lambda: None)()
    elif cmd == "off":
        for t in targets:
            if t == "gtk":
                gtk(c, mode, False)
            elif t == "qt":
                qt(c, False)
            elif t == "mode":
                unfollow()
            elif t == "foot":
                foot_off()
            elif t == "kittyColours":
                kitty_off()
            elif t == "shelltint":
                shelltint_off()


if __name__ == "__main__":
    main()
