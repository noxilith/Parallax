#!/usr/bin/env python3
"""Tests of the floating workspace's keys (docs/PAN.md): Super+B and the Super+Alt pan on Umbriel, made
by install/modules/umbriel_keys.py, written into config.toml by shell/scripts/umbriel_conf.py, and listed
by shell/scripts/keys.py; and the `parallax floating` / `parallax pan` commands being there. The arithmetic
and the saved file are tested in Rust (native/bar/src/floating.rs: cargo test floating). Nothing here
starts a compositor or touches your config: everything is made in a temp folder.

    python3 parallax/tools/test_floating.py
"""
import importlib.util
import os
import re
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
MODULES = os.path.join(REPO, "install", "modules")
SCRIPTS = os.path.join(REPO, "parallax", "shell", "scripts")
KEYBINDS = os.path.join(REPO, "config", "niri", "config", "keybinds.kdl")
PARALLAX = os.path.join(REPO, "parallax", "bin", "parallax")

sys.path.insert(0, MODULES)
import umbriel_keys  # noqa: E402

OLD_B = 'Mod+B hotkey-overlay-title="Web browser" { spawn "parallax" "browser"; }'
# (what the shipped keymap has now, which an older install's copy does not)
NEW_B = ('Mod+B repeat=false hotkey-overlay-title="Floating workspace (all windows float, or tile again)" { spawn "parallax" "floating" "toggle"; }\n'
         '    Mod+Shift+B hotkey-overlay-title="Web browser" { spawn "parallax" "browser"; }')


def slurp(p):
    with open(p, encoding="utf-8") as f:
        return f.read()


def load(name, path):
    sys.path.insert(0, os.path.dirname(path))
    spec = importlib.util.spec_from_file_location(name, path)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def keymap_with(tmp, line_from=None, line_to=None, extra=""):
    """The shipped niri keymap, one line changed (an older install's copy), a line added."""
    text = slurp(KEYBINDS)
    if line_from:
        assert line_from in text
        text = text.replace(line_from, line_to)
    path = os.path.join(tmp, "keymap.kdl")
    with open(path, "w", encoding="utf-8") as f:
        f.write(text.replace("binds {", "binds {\n" + extra, 1) if extra else text)
    return path


def user_config(tmp, keys):
    path = os.path.join(tmp, "my-config.toml")
    with open(path, "w", encoding="utf-8") as f:
        f.write("[keybinds]\n" + "".join('"%s" = "%s"\n' % kv for kv in keys.items()))
    return path


class Keys(unittest.TestCase):
    def test_super_b_is_the_floating_workspace_and_the_browser_moved(self):
        for mode in ("parallax", "own"):
            k = umbriel_keys.translate(KEYBINDS, "parallax", mode)["keybinds"]
            self.assertIn("floating toggle", umbriel_keys.action_of(k["Mod+B"]), mode)
            self.assertEqual(umbriel_keys.action_of(k["Mod+Shift+B"]), "spawn parallax browser", mode)

    def test_an_older_keymap_with_the_browser_on_super_b_is_given_the_new_key(self):
        with tempfile.TemporaryDirectory() as tmp:
            k = umbriel_keys.translate(keymap_with(tmp, NEW_B, OLD_B), "parallax", "parallax")["keybinds"]
        self.assertEqual(umbriel_keys.action_of(k["Mod+B"]), "spawn parallax floating toggle")
        self.assertEqual(umbriel_keys.action_of(k["Mod+Shift+B"]), "spawn parallax browser")

    def test_a_super_b_of_your_own_stays(self):
        with tempfile.TemporaryDirectory() as tmp:
            mine = user_config(tmp, {"Mod+B": "spawn my-thing"})
            k = umbriel_keys.translate(keymap_with(tmp), "parallax", "parallax", mine)["keybinds"]
        self.assertNotIn("Mod+B", k)

    def test_a_super_b_that_is_something_else_in_the_keymap_stays(self):
        with tempfile.TemporaryDirectory() as tmp:
            text = slurp(KEYBINDS)
            m = re.search(r"^.*Mod\+B repeat=false hotkey-overlay-title.*$", text, flags=re.M)
            path = os.path.join(tmp, "keymap.kdl")
            with open(path, "w", encoding="utf-8") as f:
                f.write(text.replace(m.group(0), '    Mod+B { spawn "parallax" "lock"; }'))
            k = umbriel_keys.translate(path, "parallax", "parallax")["keybinds"]
        self.assertEqual(umbriel_keys.action_of(k["Mod+B"]), "spawn parallax lock")

    def test_the_pan_is_four_binds_that_start_and_stop_it(self):
        k = umbriel_keys.translate(KEYBINDS, "parallax", "parallax")["keybinds"]
        for chord in ("Super+Alt_L", "Super+Alt_R", "Alt+Super_L", "Alt+Super_R"):
            self.assertEqual(k[chord], {"action": "spawn parallax pan start", "release": "spawn parallax pan stop", "repeat": False}, chord)

    def test_a_pan_chord_of_your_own_stays_yours(self):
        with tempfile.TemporaryDirectory() as tmp:
            mine = user_config(tmp, {"Super+Alt_L": "spawn my-thing"})
            k = umbriel_keys.translate(keymap_with(tmp), "parallax", "parallax", mine)["keybinds"]
        self.assertNotIn("Super+Alt_L", k)
        self.assertIn("Super+Alt_R", k)

    def test_the_chords_are_ones_umbriel_reads(self):
        # (Umbriel's parser, src/config/keybind_parse.cpp: modifiers by name, then a key by its XKB name;
        # a modifier-only bind takes no release, so these are keys with a modifier held)
        mods = {"mod", "shift", "ctrl", "control", "alt", "super", "logo", "win"}
        keysyms = {"Alt_L", "Alt_R", "Super_L", "Super_R"}
        for chord in umbriel_keys.PAN_CHORDS:
            *head, last = chord.split("+")
            self.assertTrue(all(h.lower() in mods for h in head), chord)
            self.assertIn(last, keysyms)
            self.assertEqual(len(head), 1)

    def test_the_binds_come_out_as_toml_umbriel_accepts(self):
        conf = load("umbriel_conf", os.path.join(SCRIPTS, "umbriel_conf.py"))
        k = umbriel_keys.translate(KEYBINDS, "parallax", "parallax")["keybinds"]
        text = "\n".join(conf.dump({"keybinds": {c: k[c] for c in ("Mod+B", "Super+Alt_L")}}))
        import tomllib
        got = tomllib.loads(text)["keybinds"]
        self.assertEqual(umbriel_keys.action_of(got["Mod+B"]), "spawn parallax floating toggle")
        self.assertEqual(got["Super+Alt_L"], {"action": "spawn parallax pan start", "release": "spawn parallax pan stop", "repeat": False})

    def test_the_pan_keys_are_not_taken_by_the_shipped_alt_tab_or_super_alt_letters(self):
        k = umbriel_keys.translate(KEYBINDS, "parallax", "parallax")["keybinds"]
        self.assertIn("Alt+Tab", k)
        # Super+Alt+C and the others still do their own (a different chord: Alt_L is the key here, not C)
        self.assertEqual(umbriel_keys.action_of(k["Mod+Alt+C"]), "spawn parallax msg toggle clipboard")


class Settings(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        os.environ["UMBRIEL_SOCKET"] = "/nonexistent"
        cls.keys = load("parallax_keys", os.path.join(SCRIPTS, "keys.py"))

    def test_the_commands_have_names_in_the_shortcuts_list(self):
        d = self.keys.describe_cmd
        self.assertEqual(d("parallax floating toggle"), "Floating workspace")
        self.assertEqual(d("parallax floating home"), "Bring the floating windows back in view")
        self.assertEqual(d("parallax pan start"), "Pan the floating workspace (hold, move the mouse)")

    def test_the_pan_is_listed_as_one_of_parallaxs_own(self):
        self.keys.MODULES = MODULES
        self.keys.TOMLWM = ("Umbriel", os.path.join(tempfile.gettempdir(), "parallax-test-no-umbriel"), "umbriel_conf.py", "umbriel_keys")
        items = self.keys.drift_config_items(None)
        pan = [i for i in items if i["action"] == "pan"]
        self.assertEqual(len(pan), 1)
        self.assertEqual(pan[0]["key"], "Super+Alt")
        self.assertTrue(pan[0]["free"])
        self.assertEqual(self.keys.drift_config_items(True), [i for i in self.keys.drift_config_items(True) if i["action"] != "pan"])


class Commands(unittest.TestCase):
    def test_parallax_knows_the_commands(self):
        text = slurp(PARALLAX)
        self.assertRegex(text, r"(?m)^    floating\)")
        self.assertRegex(text, r"(?m)^    pan\)")
        self.assertEqual(subprocess.run(["sh", "-n", PARALLAX]).returncode, 0)

    def test_pan_asks_for_start_or_stop(self):
        r = subprocess.run(["sh", PARALLAX, "pan", "sideways"], capture_output=True, text=True, env={**os.environ, "HOME": tempfile.gettempdir()})
        self.assertEqual(r.returncode, 2)
        self.assertIn("parallax pan start | stop", r.stderr)

    def test_the_key_is_in_the_shipped_keymap(self):
        text = slurp(KEYBINDS)
        self.assertRegex(text, r'Mod\+B [^\n]*spawn "parallax" "floating" "toggle"')
        self.assertRegex(text, r'Mod\+Shift\+B [^\n]*spawn "parallax" "browser"')


if __name__ == "__main__":
    unittest.main()
