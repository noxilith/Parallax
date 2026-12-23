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
        self.assertRegex(prefs, r'key: "apps\.kitty", def: Lit::B\(true\)')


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


FAKE_FOOT = "#!/bin/sh\necho 'foot version: 1.25.0 -pgo +ime -graphemes -assertions'\n"
PALETTE = {"mode": "dark", "colors": {k: {"default": {"color": c}} for k, c in {
    "surface": "#131318", "on_surface": "#e5e1e9", "on_surface_variant": "#c8c5d0", "primary": "#c6bfff", "on_primary": "#2d2a4a",
    "primary_container": "#443f77", "on_primary_container": "#e4dfff", "tertiary": "#eab9d3", "outline": "#928f99",
    "outline_variant": "#47464f", "surface_container": "#1f1f25", "surface_container_highest": "#35343a", "surface_container_low": "#1b1b20",
    "surface_container_lowest": "#0e0e13", "surface_container_high": "#292a2f", "secondary_container": "#474459", "on_secondary_container": "#e4dff9",
    "error": "#ffb4ab", "on_error": "#690005", "secondary": "#c9c4dd", "tertiary_container": "#5d3c52"}.items()}}


class AppColours(unittest.TestCase):
    """app_colours.py apply kitty, run for real in a throw-away home"""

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
            f.write(FAKE_FOOT if name == "foot" else "#!/bin/sh\nexit 0\n")
        os.chmod(p, 0o755)

    def run_apply(self, *targets):
        env = {"PATH": self.bin, "HOME": self.home}
        r = subprocess.run([sys.executable, "-I", APP_COLOURS, "apply"] + (list(targets) or ["kitty"]), env=env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)

    def foot(self, name):
        return os.path.join(self.conf, "foot", name)

    def test_no_foot_ini_is_made_with_parallaxs_and_the_colours_are_written(self):
        self.install("foot")
        self.run_apply()
        self.assertEqual(slurp(self.foot("foot.ini")), slurp(FOOT_INI))
        colours = slurp(self.foot("colors.ini"))
        self.assertTrue(colours.startswith("# Parallax"), colours)
        self.assertIn("[colors-dark]", colours)
        self.assertIn("background=131318", colours)
        self.assertIn("foreground=e5e1e9", colours)
        for i in range(8):
            self.assertRegex(colours, r"(?m)^regular%d=[0-9a-f]{6}$" % i)
            self.assertRegex(colours, r"(?m)^bright%d=[0-9a-f]{6}$" % i)
        # (kitty isn't here: nothing of it is made)
        self.assertFalse(os.path.exists(os.path.join(self.conf, "kitty")))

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
        self.run_apply()
        colours = slurp(os.path.join(self.conf, "kitty", "colors.conf"))
        self.assertIn("background #131318", colours)
        self.assertIn("color15 ", colours)
        self.assertIn("[colors-dark]", slurp(self.foot("colors.ini")))

    def test_a_missing_palette_changes_nothing_and_says_why(self):
        os.remove(os.path.join(self.home, ".local", "state", "parallax", "shell-palette.json"))
        self.install("foot")
        env = {"PATH": self.bin, "HOME": self.home}
        r = subprocess.run([sys.executable, "-I", APP_COLOURS, "apply", "kitty"], env=env, capture_output=True, text=True)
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


class Packaging(unittest.TestCase):
    def test_the_package_tree_checks_out(self):
        r = subprocess.run([sys.executable, "-I", os.path.join(REPO, "scripts", "check-deb-tree.py")], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout[-800:])


if __name__ == "__main__":
    unittest.main()
