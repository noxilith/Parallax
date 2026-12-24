#!/usr/bin/env python3
"""Tests of Parallax's default terminal (foot) and of the colours it gets: the default settings,
Umbriel's key for a terminal, the command's terminal choice, and shell/scripts/app_colours.py writing
foot's config and colours (in a throw-away home, with a fake foot on the PATH; nothing outside the
temp folder is touched, no compositor is started).

    python3 parallax/tools/test_terminal.py
"""
import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
import unittest.mock

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
APP_COLOURS = os.path.join(REPO, "parallax", "shell", "scripts", "app_colours.py")
KEYBINDS = os.path.join(REPO, "config", "niri", "config", "keybinds.kdl")
FOOT_INI = os.path.join(REPO, "config", "foot", "foot.ini")


def slurp(p):
    with open(p, encoding="utf-8") as f:
        return f.read()


def load(name, path):
    sys.path.insert(0, os.path.dirname(path))
    spec = importlib.util.spec_from_file_location(name, path)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


class Settings(unittest.TestCase):
    """the repository's default settings.json and the package's dependencies"""

    def test_the_default_terminal_is_foot(self):
        v = json.loads(slurp(os.path.join(REPO, "config", "parallax", "settings.json")))
        self.assertEqual(v["launcher"]["terminalCommand"], "foot")
        self.assertEqual(v["dock"]["apps"][0]["desktop_id"], "foot")
        self.assertEqual(v["dock"]["apps"][0]["icon"], "foot")
        self.assertNotIn("kitty", json.dumps(v))

    def test_the_package_depends_on_foot_and_only_suggests_kitty(self):
        ctl = slurp(os.path.join(REPO, "debian", "control"))
        stanza = ctl.split("Package: parallax", 1)[1]
        fields = {}
        key = None
        for line in stanza.split("\n"):
            if line.startswith("#"):
                continue
            if line[:1] in " \t" and key:
                fields[key] += "\n" + line
            elif ":" in line:
                key, rest = line.split(":", 1)
                fields[key] = rest
        deps = [d.strip() for d in fields["Depends"].split(",")]
        self.assertIn("foot", deps)
        self.assertNotIn("kitty", fields["Depends"] + fields.get("Recommends", ""))
        self.assertNotIn("foot | kitty", ctl)
        self.assertIn("kitty", fields["Suggests"])

    def test_the_installer_offers_foot_first(self):
        apps = slurp(os.path.join(REPO, "install", "modules", "apps.sh"))
        terminals = re.findall(r'^\s*"terminal;([a-z]+);', apps, re.M)
        self.assertEqual(terminals[:2], ["foot", "kitty"])
        self.assertIn("terminal) app_first terminal foot kitty", apps)
        self.assertIn("foot", slurp(os.path.join(REPO, "install", "modules", "pm", "deb-map.txt")))

    def test_the_bar_defaults_to_foot(self):
        launcher = slurp(os.path.join(REPO, "parallax", "native", "bar", "src", "launcher.rs"))
        self.assertIn('DEFAULT_TERMINAL: &str = "foot"', launcher)
        prefs = slurp(os.path.join(REPO, "parallax", "native", "bar", "src", "prefs.rs"))
        # (the terminal's colours: on until switched off)
        self.assertRegex(prefs, r'key: "apps\.foot", def: Lit::B\(true\), icon: "terminal", title: "foot"')
        # (kitty's colours: its own row, off, only where kitty is; no row says "Terminal" any more)
        self.assertRegex(prefs, r'key: "apps\.kittyColours", def: Lit::B\(false\)')
        self.assertNotIn('key: "apps.kitty"', prefs)
        self.assertNotIn('title: "Terminal"', prefs)


class UmbrielKeys(unittest.TestCase):
    """Mod+Return: Umbriel's packaged one opens kitty, Parallax's opens the terminal Settings picks"""

    @classmethod
    def setUpClass(cls):
        cls.keys = load("umbriel_keys", os.path.join(REPO, "install", "modules", "umbriel_keys.py"))

    def test_mod_return_runs_the_parallax_terminal(self):
        for mode in ("parallax", "own"):
            with unittest.mock.patch.object(self.keys.shutil, "which", return_value=None):
                out = self.keys.translate(KEYBINDS, "parallax", mode)["keybinds"]
            self.assertEqual(out["Mod+Return"], {"action": "spawn parallax terminal", "repeat": False}, mode)
            self.assertNotIn("kitty", json.dumps(out), mode)

    def test_own_leaves_umbriels_key_where_kitty_is_installed(self):
        with unittest.mock.patch.object(self.keys.shutil, "which", return_value="/usr/bin/kitty"):
            own = self.keys.translate(KEYBINDS, "parallax", "own")["keybinds"]
            ours = self.keys.translate(KEYBINDS, "parallax", "parallax")["keybinds"]
        self.assertNotIn("Mod+Return", own)
        self.assertEqual(ours["Mod+Return"]["action"], "spawn parallax terminal")

    def test_a_key_of_your_own_stays_and_umbriels_packaged_one_does_not(self):
        with tempfile.TemporaryDirectory() as d:
            mine = os.path.join(d, "config.toml")
            with open(mine, "w") as f:
                f.write('[keybinds]\n"Mod+Return" = "spawn alacritty"\n')
            out = self.keys.translate(KEYBINDS, "parallax", "parallax", mine)["keybinds"]
            self.assertNotIn("Mod+Return", out)
            # (a config copied from Umbriel's packaged one has `spawn kitty` there: that is Umbriel's, not yours)
            with open(mine, "w") as f:
                f.write('[keybinds]\n"Mod+Return" = { action = "spawn kitty", repeat = false }\n')
            out = self.keys.translate(KEYBINDS, "parallax", "parallax", mine)["keybinds"]
            self.assertEqual(out["Mod+Return"]["action"], "spawn parallax terminal")

    def test_umbriels_packaged_default_is_still_known_as_kitty(self):
        # (it is how a packaged key is told from one of yours)
        self.assertEqual(self.keys.DEFAULTS["Mod+Return"], "spawn kitty")



class Terminal(unittest.TestCase):
    """`parallax terminal`: the first terminal that is installed, foot before kitty"""

    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.bin = os.path.join(self.tmp, "bin")
        os.makedirs(self.bin)
        text = slurp(os.path.join(REPO, "parallax", "bin", "parallax"))
        m = re.search(r"^terminal_cmd\(\) \{\n.*?^\}\n", text, re.M | re.S)
        self.assertTrue(m, "terminal_cmd is in the command")
        self.fn = m.group(0)

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def fake(self, *names):
        for n in names:
            p = os.path.join(self.bin, n)
            with open(p, "w") as f:
                f.write("#!/bin/sh\nexit 0\n")
            os.chmod(p, 0o755)

    def which(self):
        # (the shell's own program is out of it: nothing chosen in Settings)
        script = "native_bin() { return 1; }\n" + self.fn + "\nterminal_cmd\n"
        r = subprocess.run(["/bin/sh", "-c", script], capture_output=True, text=True, env={"PATH": self.bin})
        return r.stdout.strip()

    def test_foot_comes_before_kitty(self):
        self.fake("foot", "kitty", "xterm")
        self.assertEqual(self.which(), "foot")

    def test_kitty_is_still_found_where_there_is_no_foot(self):
        self.fake("kitty", "xterm")
        self.assertEqual(self.which(), "kitty -e")

    def test_nothing_is_said_when_there_is_none(self):
        self.assertEqual(self.which(), "")


def fake_foot(version="1.25.0"):
    return "#!/bin/sh\necho 'foot version: %s -pgo +ime -graphemes -assertions'\n" % version


FAKE_FOOT = fake_foot()
PALETTE = {"mode": "dark", "colors": {k: {"default": {"color": c}} for k, c in {
    "surface": "#131318", "on_surface": "#e5e1e9", "on_surface_variant": "#c8c5d0", "primary": "#c6bfff", "on_primary": "#2d2a4a",
    "primary_container": "#443f77", "on_primary_container": "#e4dfff", "tertiary": "#eab9d3", "outline": "#928f99",
    "outline_variant": "#47464f", "surface_container": "#1f1f25", "surface_container_highest": "#35343a", "surface_container_low": "#1b1b20",
    "surface_container_lowest": "#0e0e13", "surface_container_high": "#292a2f", "secondary_container": "#474459", "on_secondary_container": "#e4dff9",
    "on_tertiary_container": "#ffd8ec", "error": "#ffb4ab", "on_error": "#690005", "secondary": "#c9c4dd", "tertiary_container": "#5d3c52"}.items()}}


PALETTE_C = {k: v["default"]["color"] for k, v in PALETTE["colors"].items()}


# Vesper's matugen foot template (foreground=on_surface ... bright7=on_surface), run by matugen 4.2.0
# (scheme-neutral from #cc5233, dark) for the roles below: its output was ~/.config/foot/vesper-colors.ini
VESPER = {"surface": "#161312", "on_surface": "#e9e1df", "on_surface_variant": "#ccc5c3", "surface_container_highest": "#383433",
          "outline": "#968f8e", "error": "#ffb4ab", "secondary": "#d8c2bd", "tertiary": "#e7bdb3", "primary": "#e0bfb8",
          "tertiary_container": "#5d4038", "secondary_container": "#534340", "on_tertiary_container": "#ffdad2",
          "on_secondary_container": "#f5ddd8", "primary_container": "#58413c", "on_primary_container": "#fddbd3",
          "on_primary": "#3f2a26", "outline_variant": "#534340", "surface_container": "#1f1b1a", "tertiary_fixed": "#ffdad2"}


class VesperLayout(unittest.TestCase):
    """the terminal's colours are Vesper's foot layout: the same role in every slot, matugen's lighten"""

    m = load("app_colours_vesper", APP_COLOURS)

    def test_dark_is_exactly_what_matugen_wrote_for_vesper(self):
        bg, fg, norm, bright = self.m.terminal_colours(VESPER, "dark")
        values = dict(self.m.foot_values(VESPER, bg, fg, norm, bright))
        want = {"foreground": "e9e1df", "background": "161312",
                "regular0": "383433", "regular1": "ffb4ab", "regular2": "d8c2bd", "regular3": "e7bdb3", "regular4": "e0bfb8",
                "regular5": "5d4038", "regular6": "534340", "regular7": "ccc5c3",
                "bright0": "968f8e", "bright1": "ffebe8", "bright2": "efe6e3", "bright3": "f6e5e2", "bright4": "f3e5e3",
                "bright5": "ffdad2", "bright6": "f5ddd8", "bright7": "e9e1df",
                "selection-foreground": "fddbd3", "selection-background": "58413c"}
        for k, v in want.items():
            self.assertEqual(values[k], v, k)

    def test_every_slot_has_its_role(self):
        # (each role a distinct colour, so a slot cannot be filled from the wrong one unnoticed)
        c = {k: "#%02x%02x%02x" % (i * 7 + 20, i * 3 + 40, i * 5 + 60) for i, k in enumerate(VESPER)}
        c["surface"] = "#101010"
        _, _, norm, bright = self.m.terminal_colours(c, "dark")
        self.assertEqual(norm, [c[k] for k in ("surface_container_highest", "error", "secondary", "tertiary", "primary",
                                               "tertiary_container", "secondary_container", "on_surface_variant")])
        self.assertEqual([bright[0], bright[5], bright[6], bright[7]], [c["outline"], c["on_tertiary_container"], c["on_secondary_container"], c["on_surface"]])
        self.assertEqual(bright[1:5], [self.m.hsl_lighten(c[k], 12) for k in ("error", "secondary", "tertiary", "primary")])

    def test_lighten_is_matugens_hsl_lightness_plus_12_points(self):
        # (values matugen printed for `| lighten: 12`)
        for a, b in (("#ffb4ab", "#ffebe8"), ("#d8c2bd", "#efe6e3"), ("#e7bdb3", "#f6e5e2"), ("#e0bfb8", "#f3e5e3"),
                     ("#d4e6e6", "#fbfdfd"), ("#301400", "#6d2e00")):
            self.assertEqual(self.m.hsl_lighten(a, 12), b)
        self.assertEqual(self.m.hsl_lighten("#ffffff", 12), "#ffffff")
        self.assertEqual(self.m.hsl_lighten("#808080", 12), "#9f9f9f")
        # (grey stays grey, limited at white; darkening is the same maths the other way)
        self.assertEqual(self.m.hsl_lighten("#f5f5f5", 12), "#ffffff")
        self.assertEqual(self.m.hsl_lighten("#ffebe8", -12), "#ffb6ab")
        self.assertEqual(self.m.hsl_lighten("#101010", -12), "#000000")

    def test_light_keeps_the_roles_and_stays_readable(self):
        light = {"surface": "#fff8f6", "on_surface": "#231918", "on_surface_variant": "#534340", "surface_container_highest": "#f1dfdb",
                 "outline": "#857370", "error": "#ba1a1a", "secondary": "#77574f", "tertiary": "#6f5c2e", "primary": "#8c4a3f",
                 "tertiary_container": "#fadfa6", "secondary_container": "#ffdad2", "on_tertiary_container": "#261900",
                 "on_secondary_container": "#2c150f"}
        bg, fg, norm, bright = self.m.terminal_colours(light, "light")
        self.assertEqual((norm[0], norm[7], bright[0], bright[7]), (light["surface_container_highest"], light["on_surface_variant"], light["outline"], light["on_surface"]))
        self.assertEqual((bright[5], bright[6]), (light["on_tertiary_container"], light["on_secondary_container"]))
        for col in norm[1:7] + bright[1:7]:
            self.assertGreaterEqual((self.m.luminance(bg) + 0.05) / (self.m.luminance(col) + 0.05), 4.5, col)
        # (roles that read already are not changed)
        self.assertEqual(norm[1], light["error"])


class AppColours(unittest.TestCase):
    """app_colours.py apply foot (and kittyColours, shelltint), run for real in a throw-away home"""

    foot_version = FAKE_FOOT

    def setUp(self):
        self.home = tempfile.mkdtemp()
        self.bin = os.path.join(self.home, "bin")
        os.makedirs(self.bin)
        os.makedirs(os.path.join(self.home, ".local", "state", "parallax"))
        with open(os.path.join(self.home, ".local", "state", "parallax", "shell-palette.json"), "w") as f:
            json.dump(PALETTE, f)
        self.conf = os.path.join(self.home, ".config")
        os.makedirs(self.conf)
        # (the PATH is this folder alone, so a foot or kitty of this computer isn't found; pkill is
        # what kitty's colours reload with)
        self.install("pkill")

    def tearDown(self):
        shutil.rmtree(self.home, ignore_errors=True)

    def install(self, name):
        p = os.path.join(self.bin, name)
        with open(p, "w") as f:
            f.write(self.foot_version if name == "foot" else "#!/bin/sh\nexit 0\n")
        os.chmod(p, 0o755)

    def run_script(self, cmd, *targets):
        env = {"PATH": self.bin, "HOME": self.home, "PARALLAX_FOOT_LIVE": "0"}
        r = subprocess.run([sys.executable, "-I", APP_COLOURS, cmd] + (list(targets) or ["foot"]), env=env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)

    def run_apply(self, *targets):
        self.run_script("apply", *targets)

    def foot(self, name):
        return os.path.join(self.conf, "foot", name)

    def test_no_foot_ini_is_made_with_parallaxs_and_the_colours_are_written(self):
        self.install("foot")
        self.run_apply()
        self.assertEqual(slurp(self.foot("foot.ini")), slurp(FOOT_INI))
        colours = slurp(self.foot("colors.ini"))
        self.assertTrue(colours.startswith("# Parallax"), colours)
        # (foot.ini(5), foot 1.24 and up: [colors-dark] and [colors-light], RRGGBB with no #)
        self.assertIn("[colors-dark]", colours)
        self.assertIn("[colors-light]", colours)
        self.assertNotIn("[colors]", colours)
        self.assertNotIn("#", colours.split("\n", 1)[1])
        self.assertIn("background=131318", colours)
        self.assertIn("foreground=e5e1e9", colours)
        # (the cursor: the text's colour under it, then its own)
        self.assertIn("cursor=131318 c6bfff", colours)
        self.assertIn("selection-background=443f77", colours)
        self.assertNotIn("alpha", colours)
        for i in range(8):
            self.assertRegex(colours, r"(?m)^regular%d=[0-9a-f]{6}$" % i)
            self.assertRegex(colours, r"(?m)^bright%d=[0-9a-f]{6}$" % i)
        # (the same colours in both sections)
        dark, light = colours.split("[colors-light]")
        self.assertEqual(dark.split("[colors-dark]")[1].strip(), light.strip())
        # (and nothing after the colours that foot would not know: every line is key=value)
        for line in colours.split("\n"):
            self.assertRegex(line, r"^(#.*|\[colors-(dark|light)\]|[a-z0-9-]+=[0-9a-f]{6}( [0-9a-f]{6})?|)$")
        # (kitty isn't here: nothing of it is made)
        self.assertFalse(os.path.exists(os.path.join(self.conf, "kitty")))

    def test_an_older_foot_only_knows_colors(self):
        self.foot_version = fake_foot("1.22.3")
        self.install("foot")
        self.run_apply()
        colours = slurp(self.foot("colors.ini"))
        self.assertIn("[colors]", colours)
        self.assertNotIn("colors-dark", colours)
        self.assertNotIn("colors-light", colours)

    def test_a_foot_ini_of_yours_gets_the_include_at_its_top_and_keeps_the_rest(self):
        self.install("foot")
        os.makedirs(os.path.join(self.conf, "foot"))
        mine = "[main]\nfont=Iosevka:size=11\n\n[colors-dark]\nbackground=000000\n"
        with open(self.foot("foot.ini"), "w") as f:
            f.write(mine)
        self.run_apply()
        text = slurp(self.foot("foot.ini"))
        self.assertRegex(text, r"\A# Added by Parallax: colours from your wallpaper[^\n]*\ninclude=~/.config/foot/colors.ini\n\n\[main\]")
        self.assertTrue(text.endswith(mine))
        # (again: nothing more is added)
        self.run_apply()
        self.assertEqual(slurp(self.foot("foot.ini")), text)

    def test_a_foot_ini_that_already_includes_the_colours_is_left_alone(self):
        self.install("foot")
        os.makedirs(os.path.join(self.conf, "foot"))
        mine = "[main]\ninclude=~/.config/foot/colors.ini\nfont=Iosevka:size=11\n"
        with open(self.foot("foot.ini"), "w") as f:
            f.write(mine)
        self.run_apply()
        self.assertEqual(slurp(self.foot("foot.ini")), mine)
        self.assertIn("[colors-dark]", slurp(self.foot("colors.ini")))

    def test_without_foot_nothing_is_written(self):
        self.run_apply()
        self.assertFalse(os.path.exists(os.path.join(self.conf, "foot")))
        self.assertFalse(os.path.exists(os.path.join(self.conf, "kitty")))

    def test_kitty_gets_its_colours_only_where_it_is(self):
        self.install("foot")
        self.install("kitty")
        # (foot's switch alone: kitty's is another)
        self.run_apply("foot")
        self.assertFalse(os.path.exists(os.path.join(self.conf, "kitty")))
        self.run_apply("kittyColours")
        colours = slurp(os.path.join(self.conf, "kitty", "colors.conf"))
        self.assertIn("background #131318", colours)
        self.assertIn("color15 ", colours)
        self.assertIn("[colors-dark]", slurp(self.foot("colors.ini")))
        # (kitty's own off: its file emptied, foot's colours stay)
        self.run_script("off", "kittyColours")
        self.assertEqual(slurp(os.path.join(self.conf, "kitty", "colors.conf")), "")
        self.assertIn("[colors-dark]", slurp(self.foot("colors.ini")))

    def test_off_empties_foots_colours_but_not_a_file_of_yours(self):
        self.install("foot")
        self.run_apply()
        self.run_script("off", "foot")
        self.assertEqual(slurp(self.foot("colors.ini")), "")
        # (foot.ini still includes it: foot warns about an include that isn't there)
        self.assertIn("include=", slurp(self.foot("foot.ini")))
        with open(self.foot("colors.ini"), "w") as f:
            f.write("[colors-dark]\nbackground=000000\n")
        self.run_script("off", "foot")
        self.assertEqual(slurp(self.foot("colors.ini")), "[colors-dark]\nbackground=000000\n")

    # ── ShellTint (github.com/Jazzmedo/ShellTint): a palette file in its documented "matugen file" format ──

    def cache(self, *p):
        return os.path.join(self.home, ".cache", "shelltint", "sources", *p)

    def test_shelltint_gets_its_palette_file_in_the_documented_format(self):
        self.run_apply("shelltint")
        for name in ("noctalia.json", "parallax.json"):
            data = json.loads(slurp(self.cache(name)))
            self.assertEqual(data["mode"], "dark")
            self.assertIs(data["is_dark"], True)
            colours = data["colors"]
            self.assertEqual(colours["primary"], "#c6bfff")
            self.assertEqual(colours["surface"], "#131318")
            self.assertEqual(colours["on_surface"], "#e5e1e9")
            self.assertEqual(len(colours), len(PALETTE["colors"]))
            for k, v in colours.items():
                self.assertRegex(k, r"^[a-z][a-z0-9_]*$")
                self.assertRegex(v, r"^#[0-9a-f]{6}$")
        # (no foot is installed here: switching ShellTint on does not make foot's files)
        self.assertFalse(os.path.exists(os.path.join(self.conf, "foot")))
        # (nothing half-written is left beside them)
        self.assertEqual(sorted(os.listdir(self.cache())), ["noctalia.json", "parallax.json"])

    def test_shelltint_off_takes_away_what_was_written_and_nothing_else(self):
        self.run_apply("shelltint")
        os.makedirs(self.cache(), exist_ok=True)
        with open(self.cache("other.json"), "w") as f:
            f.write("{}")
        self.run_script("off", "shelltint")
        self.assertEqual(os.listdir(self.cache()), ["other.json"])
        # (and with none there: no error)
        self.run_script("off", "shelltint")

    def test_a_palette_file_that_is_not_ours_is_left_alone(self):
        # (a real Noctalia template's output, or one made by hand)
        os.makedirs(self.cache())
        mine = '{"mode": "light", "colors": {"primary": "#112233"}}'
        with open(self.cache("noctalia.json"), "w") as f:
            f.write(mine)
        self.run_apply("shelltint")
        self.assertEqual(slurp(self.cache("noctalia.json")), mine)
        self.assertIn("primary", slurp(self.cache("parallax.json")))
        self.run_script("off", "shelltint")
        self.assertEqual(slurp(self.cache("noctalia.json")), mine)
        self.assertFalse(os.path.exists(self.cache("parallax.json")))

    def test_the_file_follows_the_palette_and_its_mode(self):
        self.run_apply("shelltint")
        light = json.loads(json.dumps(PALETTE))
        light["mode"] = "light"
        light["colors"]["surface"] = {"default": {"color": "#fdf8ff"}}
        with open(os.path.join(self.home, ".local", "state", "parallax", "shell-palette.json"), "w") as f:
            json.dump(light, f)
        self.run_apply("shelltint")
        data = json.loads(slurp(self.cache("parallax.json")))
        self.assertEqual((data["mode"], data["is_dark"], data["colors"]["surface"]), ("light", False, "#fdf8ff"))

    def test_shelltint_follows_its_own_cache_folder_setting(self):
        other = os.path.join(self.home, "elsewhere")
        env = {"PATH": self.bin, "HOME": self.home, "SHELLTINT_CACHE": other, "PARALLAX_FOOT_LIVE": "0"}
        r = subprocess.run([sys.executable, "-I", APP_COLOURS, "apply", "shelltint"], env=env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(os.path.isfile(os.path.join(other, "sources", "noctalia.json")))
        self.assertFalse(os.path.exists(os.path.join(self.home, ".cache")))

    def test_a_missing_palette_changes_nothing_and_says_why(self):
        os.remove(os.path.join(self.home, ".local", "state", "parallax", "shell-palette.json"))
        self.install("foot")
        env = {"PATH": self.bin, "HOME": self.home, "PARALLAX_FOOT_LIVE": "0"}
        r = subprocess.run([sys.executable, "-I", APP_COLOURS, "apply", "foot"], env=env, capture_output=True, text=True)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("next-palette.json", r.stderr)
        self.assertFalse(os.path.exists(os.path.join(self.conf, "foot")))

    def test_the_fallback_foot_ini_matches_the_shipped_one(self):
        m = load("app_colours_for_test", APP_COLOURS)
        want = {l for l in slurp(FOOT_INI).split("\n") if l and not l.startswith("#")}
        got = {l for l in m.FOOT_FALLBACK.split("\n") if l and not l.startswith("#")}
        self.assertEqual(want, got)

    def test_what_the_uninstaller_takes_out_of_a_foot_ini(self):
        # (the awk program in install/uninstall.sh, run on a foot.ini the shell added its line to)
        text = slurp(os.path.join(REPO, "install", "uninstall.sh"))
        m = re.search(r"file_through \"\$CONF/foot/foot\.ini\" awk '(.*?)' \|\|", text, re.S)
        self.assertTrue(m, "the uninstaller removes the line")
        mine = "[main]\nfont=Iosevka:size=11\n\n[scrollback]\nlines=5\n"
        added = "# Added by Parallax: colours from your wallpaper\ninclude=~/.config/foot/colors.ini\n\n" + mine
        r = subprocess.run(["awk", m.group(1)], input=added, capture_output=True, text=True)
        self.assertEqual(r.stdout, mine)
        r = subprocess.run(["awk", m.group(1)], input=mine, capture_output=True, text=True)
        self.assertEqual(r.stdout, mine)


class FootLive(unittest.TestCase):
    """windows that are open: the colours sent to their ptys as escape sequences. A fake foot (a script
    named foot, so /proc says it is one) runs a program on a pty of our own, which is read back"""

    @classmethod
    def setUpClass(cls):
        cls.m = load("app_colours_live_test", APP_COLOURS)

    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.procs = []

    def tearDown(self):
        for p in self.procs:
            p.kill()
            p.wait()
        shutil.rmtree(self.tmp, ignore_errors=True)

    def window(self, name="foot"):
        """a foot with one program under it on a pty; the pty's master end to read what is written to it"""
        import pty
        before = len(self.m.foot_ttys(self.mine))
        master, slave = pty.openpty()
        d = os.path.join(self.tmp, name + str(len(self.procs)))
        os.makedirs(d)
        exe = os.path.join(d, name)
        with open(exe, "w") as f:
            # (two commands, so the shell stays and sleep is its child, as a shell is foot's)
            f.write("#!/bin/sh\nsleep 30\ntrue\n")
        os.chmod(exe, 0o755)
        p = subprocess.Popen([exe], stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
        os.close(slave)
        self.procs.append(p)
        self.addCleanup(os.close, master)
        # (until this child is there: with windows already open, "any pty found" is true at once, so wait
        # for one more than before, or a second window is raced and the count is 1)
        import time
        for _ in range(200):
            if len(self.m.foot_ttys(self.mine)) > before:
                break
            time.sleep(0.05)
        return master, None

    def mine(self, pid):
        """only the foots started here: a real foot on this computer is none of the tests' business"""
        return pid in [p.pid for p in self.procs]

    def read(self, master):
        import select
        out = b""
        while select.select([master], [], [], 0.3)[0]:
            out += os.read(master, 4096)
        return out.decode()

    def test_the_ptys_under_a_foot_are_found_and_only_those(self):
        master, _ = self.window()
        ttys = self.m.foot_ttys(self.mine)
        self.assertEqual(len(ttys), 1, ttys)
        self.assertRegex(ttys[0], r"^/dev/pts/\d+$")

    def test_a_terminal_that_is_not_foot_is_not_written_to(self):
        master, _ = self.window("xterm")
        self.assertEqual(self.m.foot_ttys(self.mine), [])
        self.assertEqual(self.m.foot_live("hello", self.mine), 0)
        self.assertEqual(self.read(master), "")

    def test_the_colours_arrive_as_the_sequences_foot_takes(self):
        master, _ = self.window()
        values = self.m.foot_values(PALETTE_C, *self.m.terminal_colours(PALETTE_C, "dark"))
        self.assertEqual(self.m.foot_live(self.m.foot_sequences(values), self.mine), 1)
        got = self.read(master)
        esc = "\033]"
        self.assertIn(esc + "11;rgb:13/13/18\033\\", got)
        self.assertIn(esc + "10;rgb:e5/e1/e9\033\\", got)
        self.assertIn(esc + "12;rgb:c6/bf/ff\033\\", got)
        self.assertIn(esc + "17;rgb:44/3f/77\033\\", got)
        self.assertIn(esc + "19;rgb:e4/df/ff\033\\", got)
        for i in range(16):
            self.assertRegex(got, r"\033\]4;%d;rgb:[0-9a-f]{2}/[0-9a-f]{2}/[0-9a-f]{2}\033\\" % i)
        # (the palette entries of the values: 0..7 regular, 8..15 bright)
        v = dict(values)
        r1, b1 = v["regular1"], v["bright1"]
        self.assertIn("%s4;1;rgb:%s/%s/%s\033\\" % (esc, r1[0:2], r1[2:4], r1[4:6]), got)
        self.assertIn("%s4;9;rgb:%s/%s/%s\033\\" % (esc, b1[0:2], b1[2:4], b1[4:6]), got)

    def test_two_windows_get_them_both_and_off_resets(self):
        a, _ = self.window()
        b, _ = self.window()
        self.assertEqual(len(self.m.foot_ttys(self.mine)), 2)
        self.assertEqual(self.m.foot_live(self.m.FOOT_RESET, self.mine), 2)
        for master in (a, b):
            got = self.read(master)
            for code in (104, 110, 111, 112, 117, 119):
                self.assertIn("\033]%d\033\\" % code, got)


class Packaging(unittest.TestCase):
    def test_the_package_tree_checks_out(self):
        r = subprocess.run([sys.executable, "-I", os.path.join(REPO, "scripts", "check-deb-tree.py")], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout[-800:])


if __name__ == "__main__":
    unittest.main()
