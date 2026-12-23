#!/usr/bin/env python3
"""Tests of the shell's fresh-install defaults: the corner roundness (5 px: the Roundness setting,
its fallbacks in the code, the default settings file, Umbriel's window corners that umbriel_conf.py
writes), run in a throw-away home. Nothing outside the temp folder is touched.

    python3 parallax/tools/test_settings_defaults.py
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
SRC = os.path.join(REPO, "parallax", "native", "bar", "src")
UMBRIEL_CONF = os.path.join(REPO, "parallax", "shell", "scripts", "umbriel_conf.py")


def slurp(p):
    with open(p, encoding="utf-8") as f:
        return f.read()


class Roundness(unittest.TestCase):
    def test_the_default_is_5_in_one_place_and_the_rows_use_it(self):
        prefs = slurp(os.path.join(SRC, "prefs.rs"))
        self.assertRegex(prefs, r"pub const DEFAULT_ROUNDNESS: f64 = 5\.0;")
        self.assertRegex(prefs, r'key: "theme\.radius", def: Lit::N\(DEFAULT_ROUNDNESS\)')
        self.assertRegex(prefs, r'key: "niri:window-rule\|geometry-corner-radius", def: Lit::N\(DEFAULT_ROUNDNESS\)')

    def test_no_fallback_in_the_code_says_12_for_the_roundness(self):
        for name in sorted(os.listdir(SRC)):
            if not name.endswith(".rs"):
                continue
            for n, line in enumerate(slurp(os.path.join(SRC, name)).split("\n"), 1):
                if re.search(r'(radius|borderRadius)"\]\.as_f64\(\)\.unwrap_or\(1[02]\.0\)', line):
                    self.fail("%s:%d still falls back to the old roundness: %s" % (name, n, line.strip()))

    def test_the_default_settings_file_has_no_other_roundness(self):
        v = json.loads(slurp(os.path.join(REPO, "config", "parallax", "settings.json")))
        self.assertEqual(v["theme"]["borderRadius"], 5)
        self.assertNotIn("radius", v["theme"])

    def test_the_inventory_says_5(self):
        inv = slurp(os.path.join(REPO, "parallax", "dev", "settings-inventory.md"))
        self.assertRegex(inv, r"theme\.radius \| Roundness \| Number \| Lit::N\(5\.0\)")


class UmbrielCorners(unittest.TestCase):
    """umbriel_conf.py: the window corners Umbriel gets when you and Settings say nothing"""

    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.home = os.path.join(self.tmp, "home")
        os.makedirs(self.home)
        # (an umbriel program with its packaged config beside it: share/umbriel/config.toml, 10 px
        # corners, as Umbriel itself has them)
        prefix = os.path.join(self.tmp, "prefix")
        os.makedirs(os.path.join(prefix, "bin"))
        os.makedirs(os.path.join(prefix, "share", "umbriel"))
        exe = os.path.join(prefix, "bin", "umbriel")
        with open(exe, "w") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(exe, 0o755)
        with open(os.path.join(prefix, "share", "umbriel", "config.toml"), "w") as f:
            f.write("[appearance]\ncorner_radius = 10\nborder_width = 3\n")
        self.path = os.path.join(prefix, "bin") + ":/usr/bin:/bin"
        self.mine = os.path.join(self.home, ".config", "umbriel", "parallax")
        self.config = os.path.join(self.home, ".config", "umbriel", "config.toml")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def conf(self, *args):
        env = {"PATH": self.path, "HOME": self.home}
        r = subprocess.run([sys.executable, "-I", UMBRIEL_CONF] + list(args), env=env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        return json.loads(r.stdout) if r.stdout.strip().startswith(("{", "[")) else r.stdout

    def radius_built(self):
        m = re.search(r"(?m)^corner_radius = (\d+)$", slurp(self.config))
        return int(m.group(1)) if m else None

    def test_a_fresh_install_gets_5_where_umbriels_packaged_config_says_10(self):
        self.assertEqual(self.conf("build"), {"ok": True})
        self.assertEqual(self.radius_built(), 5)
        self.assertEqual(self.conf("read")["appearance.corner_radius"], 5)
        # (the rest of the packaged config is as it was)
        self.assertIn("border_width = 3", slurp(self.config))

    def test_a_value_set_in_settings_is_kept(self):
        self.conf("build")
        self.assertEqual(self.conf("set", "appearance.corner_radius", "14"), {"ok": True})
        self.assertEqual(self.radius_built(), 14)
        self.assertEqual(self.conf("read")["appearance.corner_radius"], 14)
        # (and back to the default)
        self.conf("unset", "appearance.corner_radius")
        self.assertEqual(self.radius_built(), 5)

    def test_a_radius_in_your_own_config_is_kept(self):
        os.makedirs(self.mine)
        with open(os.path.join(self.mine, "my-config.toml"), "w") as f:
            f.write("[appearance]\ncorner_radius = 0\n")
        self.conf("build")
        self.assertEqual(self.radius_built(), 0)
        self.assertEqual(self.conf("read")["appearance.corner_radius"], 0)

    def test_your_own_config_without_one_gets_5(self):
        os.makedirs(self.mine)
        with open(os.path.join(self.mine, "my-config.toml"), "w") as f:
            f.write("[layout]\ngap = 3\n")
        self.conf("build")
        self.assertEqual(self.radius_built(), 5)
        self.assertIn("gap = 3", slurp(self.config))

    def test_with_no_umbriel_at_all_the_settings_page_still_says_5(self):
        self.path = "/usr/bin:/bin"
        self.assertEqual(self.conf("read")["appearance.corner_radius"], 5)


if __name__ == "__main__":
    unittest.main()
