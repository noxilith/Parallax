#!/usr/bin/env python3
"""Tests of shell/scripts/umbriel_update.py: manifest parsing, version ordering, safe extraction,
the symlink switch, rollback, probation and the whole update flow. Temp folders and a fake
release folder only: no network, no gpg, no real Umbriel.

    python3 parallax/tools/test_umbriel_update.py
"""
import hashlib
import importlib.util
import io
import json
import os
import shutil
import stat
import sys
import tarfile
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("umbriel_update", os.path.join(HERE, "..", "shell", "scripts", "umbriel_update.py"))
U = importlib.util.module_from_spec(spec)
sys.modules["umbriel_update"] = U
spec.loader.exec_module(U)


def jload(path):
    with open(path) as f:
        return json.load(f)


def slurp(path):
    with open(path) as f:
        return f.read()


def sha(b):
    return hashlib.sha256(b).hexdigest()


class Tree:
    """a tar.xz in memory: add() files, dirs, links and odd members"""
    def __init__(self):
        self.buf = io.BytesIO()
        self.tf = tarfile.open(fileobj=self.buf, mode="w:xz")

    def file(self, name, data=b"", mode=0o644):
        i = tarfile.TarInfo(name)
        i.size, i.mode = len(data), mode
        self.tf.addfile(i, io.BytesIO(data))
        return self

    def dir(self, name):
        i = tarfile.TarInfo(name)
        i.type, i.mode = tarfile.DIRTYPE, 0o755
        self.tf.addfile(i)
        return self

    def link(self, name, target, hard=False):
        i = tarfile.TarInfo(name)
        i.type = tarfile.LNKTYPE if hard else tarfile.SYMTYPE
        i.linkname = target
        self.tf.addfile(i)
        return self

    def odd(self, name, kind):
        i = tarfile.TarInfo(name)
        i.type = kind
        self.tf.addfile(i)
        return self

    def bytes(self):
        self.tf.close()
        return self.buf.getvalue()


def release_tree(version, config_ok=True, say=None):
    """the files of a fake Umbriel release: a shell script for bin/umbriel, a start-umbriel and a
    'program' holding the placeholder prefix like a real build's compiled-in data dir"""
    say = say or version
    t = Tree().dir("umbriel-%s" % version).dir("umbriel-%s/bin" % version).dir("umbriel-%s/share" % version)
    umb = "#!/bin/sh\ncase \"$1\" in\n  --version) echo 'umbriel %s';;\n  config) %s;;\nesac\n" % (say, "exit 0" if config_ok else "echo bad key >&2; exit 3")
    t.file("umbriel-%s/bin/umbriel" % version, umb.encode(), 0o755)
    t.file("umbriel-%s/bin/start-umbriel" % version, ("#!/bin/sh\nexec %s/bin/umbriel \"$@\"\n" % U.PLACEHOLDER).encode(), 0o755)
    t.file("umbriel-%s/share/prog" % version, b"\x7fELF\x00\x01" + (U.PLACEHOLDER + "/share").encode() + b"\x00tail\x00", 0o755)
    t.file("umbriel-%s/share/LICENSE" % version, b"MIT\n")
    return t


class FakeSite:
    """a release folder on disk, plus a fetch() and a verify() that use it"""
    def __init__(self, root):
        self.root = root
        os.makedirs(root, exist_ok=True)
        self.releases = []
        self.serial = 1
        self.bad_sig = False
        self.offline = False

    def add(self, version, data=None, channel="stable", revoked=False, requires_parallax="", libc_min="2.36", **kw):
        data = data or release_tree(version).bytes()
        name = "umbriel-%s-x86_64.tar.xz" % version
        with open(os.path.join(self.root, name), "wb") as f:
            f.write(data)
        art = {"arch": "x86_64", "libc": "glibc", "libc_min": libc_min, "format": "tar.xz", "url": name, "size": len(data), "sha256": sha(data)}
        art.update(kw.pop("art", {}))
        rel = {"version": version, "released": "2026-12-20T09:00:00Z", "channel": channel, "requires_parallax": requires_parallax,
               "notes": "notes for " + version, "revoked": revoked, "artifacts": [art]}
        self.releases.append(rel)
        return rel

    def publish(self, channels=None, **extra):
        m = {"schema": 1, "product": "umbriel", "serial": self.serial, "generated": "2026-12-22T11:58:00Z",
             "channels": channels or {"stable": max((r["version"] for r in self.releases), key=U.vkey)}, "releases": self.releases}
        m.update(extra)
        raw = json.dumps(m).encode()
        with open(os.path.join(self.root, "manifest.json"), "wb") as f:
            f.write(raw)
        with open(os.path.join(self.root, "manifest.json.sig"), "w") as f:
            f.write("BAD" if self.bad_sig else sha(raw))

    def fetch(self, url, dest, max_size, timeout=30):
        if self.offline:
            raise U.UpdateError("could not download %s: offline" % url, U.EX_OFFLINE)
        name = url.rsplit("/", 1)[1]
        src = os.path.join(self.root, name)
        if not os.path.isfile(src):
            raise U.UpdateError("could not download %s: 404" % url, U.EX_OFFLINE)
        if os.path.getsize(src) > max_size:
            raise U.UpdateError("too big", U.EX_VERIFY)
        shutil.copy(src, dest)

    def verify(self, manifest, sig, keyring=None):
        with open(sig) as f, open(manifest, "rb") as m:
            good = f.read() == sha(m.read())
        if not good:
            raise U.UpdateError("the release list's signature is not good", U.EX_VERIFY)


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="parallax-umb-test-")
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.site = FakeSite(os.path.join(self.tmp, "site"))
        self.paths = U.Paths(home=os.path.join(self.tmp, "home", "umbriel"), state=os.path.join(self.tmp, "state"), shim=os.path.join(self.tmp, "bin"))
        self.paths.baseline = os.path.join(self.tmp, "no-baseline")
        cfg = os.path.join(self.tmp, "config")
        os.makedirs(os.path.join(cfg, "umbriel"))
        self.config_toml = os.path.join(cfg, "umbriel", "config.toml")
        os.environ["XDG_CONFIG_HOME"] = cfg
        os.environ.pop("UMBRIEL_SOCKET", None)
        self.addCleanup(os.environ.pop, "XDG_CONFIG_HOME", None)
        self.out, self.err = io.StringIO(), io.StringIO()

    def ctx(self, **kw):
        args = dict(paths=self.paths, fetch=self.site.fetch, verify=self.site.verify, arch="x86_64", libc="2.41", pversion="0.1.0",
                    config={"release_url": "https://example.invalid/umbriel", "channel": "stable"}, out=self.out, err=self.err,
                    ask=lambda q: "y")
        args.update(kw)
        return U.Ctx(**args)

    def update(self, **kw):
        ask = kw.pop("ask", None)
        c = self.ctx(**({"ask": ask} if ask else {}))
        return U.cmd_update(c, **kw)

    def cur(self):
        return U.link_target_version(self.paths.current)

    def clear(self):
        self.out.seek(0)
        self.out.truncate()


class VersionTests(unittest.TestCase):
    def test_ordering(self):
        order = ["1.4.2", "1.5.0", "1.5.1", "1.6.0-rc1", "1.6.0-rc2", "1.6.0-rc10", "1.6.0", "1.10.0", "2.0.0-beta", "2.0.0"]
        self.assertEqual(sorted(reversed(order), key=U.vkey), order)
        self.assertTrue(U.newer("1.5.10", "1.5.9"))
        self.assertFalse(U.newer("1.6.0-rc2", "1.6.0"))
        self.assertEqual(U.vkey("v1.2"), U.vkey("1.2.0"))
        with self.assertRaises(ValueError):
            U.vkey("one.two")

    def test_ranges(self):
        self.assertTrue(U.in_range("1.4.2", ">=1.4,<2"))
        self.assertFalse(U.in_range("2.0.0", ">=1.4,<2"))
        self.assertFalse(U.in_range("2.0.0-rc1", ">=2.0.0"))
        self.assertTrue(U.in_range("0.1.0", ">=0.1.0"))
        self.assertTrue(U.in_range("9.9.9", ""))
        self.assertFalse(U.in_range("0.0.9", ">=0.1.0"))
        with self.assertRaises(ValueError):
            U.in_range("1.0.0", "about 1")

    def test_libc(self):
        self.assertTrue(U.libc_at_least("2.41", "2.36"))
        self.assertTrue(U.libc_at_least("2.41", "2.41"))
        self.assertFalse(U.libc_at_least("2.35", "2.36"))
        self.assertTrue(U.libc_at_least("2.100", "2.41"))


def manifest(**over):
    art = {"arch": "x86_64", "libc": "glibc", "libc_min": "2.41", "format": "tar.xz", "url": "umbriel-1.5.1-x86_64.tar.xz", "size": 10, "sha256": "a" * 64}
    m = {"schema": 1, "product": "umbriel", "serial": 41, "channels": {"stable": "1.5.1"},
         "releases": [{"version": "1.5.1", "channel": "stable", "artifacts": [art]}]}
    m.update(over)
    return json.dumps(m).encode()


class ManifestTests(unittest.TestCase):
    def bad(self, data, text):
        with self.assertRaises(U.UpdateError) as c:
            U.parse_manifest(data)
        self.assertEqual(c.exception.code, U.EX_VERIFY)
        self.assertIn(text, str(c.exception))

    def test_good(self):
        m = U.parse_manifest(manifest())
        self.assertEqual(m["serial"], 41)
        self.assertEqual(m["releases"][0]["revoked"], False)

    def test_refused(self):
        self.bad(b"not json", "JSON")
        self.bad(b"[]", "object")
        self.bad(manifest(schema=2), "newer")
        self.bad(manifest(schema="1"), "schema")
        self.bad(manifest(product="other"), "umbriel")
        self.bad(manifest(serial=-1), "serial")
        self.bad(manifest(serial="3"), "serial")
        self.bad(manifest(channels={"stable": "soon"}), "channel")
        self.bad(manifest(releases="x"), "releases")
        self.bad(b"x" * (U.MAX_MANIFEST + 1), "big")

    def test_artifacts(self):
        base = json.loads(manifest())
        def with_art(**kw):
            m = json.loads(manifest())
            m["releases"][0]["artifacts"][0].update(kw)
            return json.dumps(m).encode()
        self.bad(with_art(sha256="XYZ"), "sha256")
        self.bad(with_art(sha256="A" * 64), "sha256")
        self.bad(with_art(size=0), "size")
        self.bad(with_art(size=True), "size")
        self.bad(with_art(arch="riscv"), "arch")
        self.bad(with_art(format="zip"), "format")
        for url in ["/etc/passwd", "../x.tar.xz", "a/../b", "https://evil.example/x.tar.xz", "x?y=1", "a//b", "", "a\\b", "./x"]:
            self.bad(with_art(url=url), "address")
        dup = json.loads(manifest())
        dup["releases"].append(dup["releases"][0])
        self.bad(json.dumps(dup).encode(), "twice")

    def test_pick(self):
        m = U.parse_manifest(manifest(releases=[
            {"version": "1.5.0", "artifacts": []},
            {"version": "1.5.1", "artifacts": [], "revoked": True},
            {"version": "1.6.0-rc2", "channel": "beta", "artifacts": []},
            {"version": "1.4.0", "artifacts": [], "requires_parallax": ">=9.0"},
            {"version": "2.0.0", "artifacts": []},
        ]))
        r, _ = U.pick_release(m, "stable", "0.1.0")
        self.assertEqual(r["version"], "1.5.0")                       # revoked and out-of-range ones skipped
        r, skipped = U.pick_release(m, "stable", "0.1.0", force=True)
        self.assertEqual(r["version"], "2.0.0")
        r, skipped = U.pick_release(m, "stable", "0.1.0")
        self.assertTrue(any("2.0.0" in s for s in skipped))
        r, _ = U.pick_release(m, "beta", "0.1.0")
        self.assertEqual(r["version"], "1.6.0-rc2")
        with self.assertRaises(U.UpdateError):
            U.pick_release(m, "stable", "0.1.0", version="1.5.1")    # revoked: refused by name too
        r, _ = U.pick_release(m, "stable", "0.1.0", version="v1.4.0")
        self.assertEqual(r["version"], "1.4.0")

    def test_artifact_choice(self):
        rel = {"artifacts": [{"arch": "aarch64", "libc": "glibc", "libc_min": "2.36"}, {"arch": "x86_64", "libc": "glibc", "libc_min": "2.41"}]}
        self.assertEqual(U.pick_artifact(rel, "x86_64", "2.41")["libc_min"], "2.41")
        self.assertIsNone(U.pick_artifact(rel, "x86_64", "2.36"))
        self.assertIsNone(U.pick_artifact(rel, "riscv64", "2.41"))
        self.assertIsNone(U.pick_artifact(rel, "x86_64", ""))


class ExtractTests(Base):
    def extract(self, tree, top="umbriel-1.0.0", **kw):
        archive = os.path.join(self.tmp, "a.tar.xz")
        with open(archive, "wb") as f:
            f.write(tree.bytes())
        dest = os.path.join(self.tmp, "dest")
        shutil.rmtree(dest, ignore_errors=True)
        os.makedirs(dest)
        return U.safe_extract(archive, dest, top, kw.pop("max_total", 1 << 20), **kw), dest

    def refused(self, tree, text="", **kw):
        with self.assertRaises(U.UpdateError) as c:
            self.extract(tree, **kw)
        self.assertEqual(c.exception.code, U.EX_VERIFY)
        self.assertIn(text, str(c.exception))
        return c.exception

    def good(self):
        return Tree().dir("umbriel-1.0.0").file("umbriel-1.0.0/bin/umbriel", b"x", 0o755).file("umbriel-1.0.0/share/a", b"y", 0o600)

    def test_a_good_tree(self):
        tree, dest = self.extract(self.good().link("umbriel-1.0.0/bin/u", "umbriel").dir("umbriel-1.0.0/lib"))
        self.assertEqual(tree, os.path.join(os.path.realpath(dest), "umbriel-1.0.0"))
        self.assertEqual(stat.S_IMODE(os.stat(os.path.join(tree, "bin/umbriel")).st_mode), 0o755)
        self.assertEqual(stat.S_IMODE(os.stat(os.path.join(tree, "share/a")).st_mode), 0o644)   # 0600 becomes 0644
        self.assertEqual(os.readlink(os.path.join(tree, "bin/u")), "umbriel")

    def test_paths(self):
        self.refused(self.good().file("../evil", b"x"), "unsafe")
        self.refused(self.good().file("umbriel-1.0.0/../../evil", b"x"), "unsafe")
        self.refused(self.good().file("/abs/evil", b"x"), "unsafe")
        self.refused(self.good().file("umbriel-1.0.0/a/./b", b"x"), "unsafe")
        self.refused(self.good().file("umbriel-1.0.0\\a", b"x"), "unsafe")
        self.refused(self.good().file("other/evil", b"x"), "outside its top")
        self.assertFalse(os.path.exists(os.path.join(self.tmp, "evil")))

    def test_links(self):
        self.refused(self.good().link("umbriel-1.0.0/l", "/etc/passwd"), "symlink")
        self.refused(self.good().link("umbriel-1.0.0/l", "../../etc"), "symlink")
        self.refused(self.good().link("umbriel-1.0.0/bin/l", "../../outside"), "symlink")
        self.refused(self.good().link("umbriel-1.0.0/l", "bin/../../x"), "symlink")
        self.refused(self.good().link("umbriel-1.0.0/l", ""), "symlink")
        self.refused(self.good().link("umbriel-1.0.0/h", "umbriel-1.0.0/bin/umbriel", hard=True), "not a file")
        self.refused(self.good().link("umbriel-1.0.0/h", "/etc/passwd", hard=True), "not a file")
        # a file written through a link that leaves: never reached (the link itself was refused)
        self.refused(self.good().link("umbriel-1.0.0/out", "../..").file("umbriel-1.0.0/out/pwned", b"x"), "symlink")
        self.assertFalse(os.path.exists(os.path.join(self.tmp, "pwned")))
        # a link to a folder inside is fine, and a file through it is written inside the tree
        tree, _ = self.extract(self.good().link("umbriel-1.0.0/b", "bin"))
        self.assertTrue(os.path.islink(os.path.join(tree, "b")))

    def test_member_kinds_and_bits(self):
        self.refused(self.good().odd("umbriel-1.0.0/dev", tarfile.CHRTYPE), "not a file")
        self.refused(self.good().odd("umbriel-1.0.0/dev", tarfile.BLKTYPE), "not a file")
        self.refused(self.good().odd("umbriel-1.0.0/pipe", tarfile.FIFOTYPE), "not a file")
        self.refused(self.good().file("umbriel-1.0.0/su", b"x", 0o4755), "setuid")
        self.refused(self.good().file("umbriel-1.0.0/sg", b"x", 0o2755), "setuid")
        self.refused(self.good().file("umbriel-1.0.0/st", b"x", 0o1755), "setuid")

    def test_duplicates_and_sizes(self):
        self.refused(self.good().file("umbriel-1.0.0/bin/umbriel", b"again"), "twice")
        self.refused(self.good(), "too many", max_members=2)
        self.refused(Tree().dir("umbriel-1.0.0").file("umbriel-1.0.0/big", b"x" * 5000), "more than allowed", max_total=1000)
        self.refused(Tree().file("top-less", b"x"), "outside")
        self.refused(Tree().dir("elsewhere"), "outside")

    def test_not_an_archive(self):
        archive = os.path.join(self.tmp, "junk.tar.xz")
        with open(archive, "wb") as f:
            f.write(b"this is not an archive")
        os.makedirs(os.path.join(self.tmp, "d2"))
        with self.assertRaises(U.UpdateError):
            U.safe_extract(archive, os.path.join(self.tmp, "d2"), "umbriel-1.0.0", 1000)

    def test_hashes_and_relocation(self):
        tree, _ = self.extract(release_tree("1.0.0"))
        real = os.path.join(self.tmp, "versions", "1.0.0")
        U.relocate(tree, real)
        text = slurp(os.path.join(tree, "bin", "start-umbriel"))
        self.assertIn(real + "/bin/umbriel", text)
        self.assertNotIn("parallax-umbriel-prefix", text)
        with open(os.path.join(tree, "share", "prog"), "rb") as f:
            prog = f.read()
        self.assertIn(real.encode() + b"/share\x00", prog)
        self.assertIn(b"\x00tail\x00", prog)
        self.assertNotIn(b"parallax-umbriel-prefix", prog)
        self.assertEqual(len(prog), len(b"\x7fELF\x00\x01" + (U.PLACEHOLDER + "/share").encode() + b"\x00tail\x00"))
        U.write_file_hashes(tree)
        self.assertEqual(U.verify_file_hashes(tree), [])
        with open(os.path.join(tree, "share", "LICENSE"), "a") as f:
            f.write("changed")
        os.unlink(os.path.join(tree, "bin", "start-umbriel"))
        self.assertEqual(sorted(U.verify_file_hashes(tree)), ["bin/start-umbriel", "share/LICENSE"])
        with self.assertRaises(U.UpdateError):
            U.relocate(tree, "/" + "x" * 300)


class SwitchTests(Base):
    def install(self, *versions):
        for v in versions:
            os.makedirs(os.path.join(self.paths.versions, v, "bin"))

    def test_switch_and_rollback(self):
        self.install("1.0.0", "1.1.0", "1.2.0")
        self.assertIsNone(U.switch(self.paths, "1.0.0"))
        self.assertEqual(os.readlink(self.paths.current), os.path.join("versions", "1.0.0"))       # relative links
        self.assertFalse(os.path.lexists(self.paths.previous))
        self.assertEqual(U.switch(self.paths, "1.1.0"), "1.0.0")
        self.assertEqual((self.cur(), U.link_target_version(self.paths.previous)), ("1.1.0", "1.0.0"))
        self.assertFalse(os.path.lexists(self.paths.current + ".new"))
        with self.assertRaises(U.UpdateError):
            U.switch(self.paths, "9.9.9")
        self.assertEqual(self.cur(), "1.1.0")                                                      # a failed switch changes nothing
        U.save_state(self.paths, dict(U.load_state(self.paths), installed="1.1.0", previous="1.0.0"))
        c = self.ctx()
        self.assertEqual(U.cmd_rollback(c), U.EX_OK)
        self.assertEqual((self.cur(), U.link_target_version(self.paths.previous)), ("1.0.0", "1.1.0"))
        st = U.load_state(self.paths)
        self.assertEqual(st["failed"], ["1.1.0"])
        self.assertEqual(U.cmd_rollback(c), U.EX_OK)                                               # a second one undoes the first
        self.assertEqual(self.cur(), "1.1.0")
        self.assertEqual(U.cmd_rollback(c, to="1.2.0"), U.EX_OK)
        self.assertEqual(self.cur(), "1.2.0")
        self.assertEqual(U.cmd_rollback(c, to="1.2.0"), U.EX_REFUSED)                              # already it
        self.assertEqual(U.cmd_rollback(c, to="7.0.0"), U.EX_REFUSED)                              # not installed
        self.assertTrue(os.path.isfile(self.paths.status_file))

    def test_nothing_to_roll_back_to(self):
        self.install("1.0.0")
        U.switch(self.paths, "1.0.0")
        self.assertEqual(U.cmd_rollback(self.ctx()), U.EX_REFUSED)
        self.assertIn("nothing to roll back", self.err.getvalue())
        self.assertEqual(self.cur(), "1.0.0")

    def test_prune_keeps_what_matters(self):
        self.install("1.0.0", "1.1.0", "1.2.0", "1.3.0", "1.4.0")
        U.switch(self.paths, "1.1.0")
        U.switch(self.paths, "1.2.0")
        U.prune(self.paths, {"pinned": ["1.0.0"], "installed": "1.2.0"}, running="1.3.0")
        self.assertEqual(U.installed_versions(self.paths), ["1.0.0", "1.1.0", "1.2.0", "1.3.0"])

    def test_shims(self):
        self.install("1.0.0")
        U.switch(self.paths, "1.0.0")
        self.assertEqual(U.make_shims(self.paths), [])
        link = os.path.join(self.paths.shim_dir, "umbriel")
        self.assertEqual(os.path.realpath(link), os.path.realpath(os.path.join(self.paths.current, "bin", "umbriel")))
        self.assertFalse(os.path.isabs(os.readlink(link)))
        os.unlink(link)
        with open(link, "w") as f:
            f.write("mine")
        notes = U.make_shims(self.paths)
        self.assertEqual(len(notes), 1)
        self.assertEqual(slurp(link), "mine")                     # a file that isn't ours is left alone

    def test_a_second_updater_waits_then_gives_up(self):
        with U.locked(self.paths):
            with self.assertRaises(U.UpdateError) as c:
                with U.locked(self.paths, wait=0.3):
                    pass
        self.assertIn("another update", str(c.exception))
        with U.locked(self.paths, wait=0.3):
            pass


class UpdateFlowTests(Base):
    def test_first_install_then_update_then_rollback(self):
        self.site.add("1.1.0")
        self.site.publish()
        self.assertEqual(self.update(yes=False), U.EX_OK)                 # nothing installed: no question
        self.assertEqual(self.cur(), "1.1.0")
        tree = os.path.join(self.paths.versions, "1.1.0")
        for f in ("bin/umbriel", "bin/start-umbriel", "RELEASE.json", "FILES.sha256", "share/LICENSE"):
            self.assertTrue(os.path.isfile(os.path.join(tree, f)), f)
        self.assertIn(tree + "/bin/umbriel", slurp(os.path.join(tree, "bin/start-umbriel")))     # relocated to where it lives
        self.assertEqual(jload(os.path.join(tree, "RELEASE.json"))["version"], "1.1.0")
        self.assertEqual(U.verify_file_hashes(tree), [])
        self.assertTrue(os.path.islink(os.path.join(self.paths.shim_dir, "umbriel")))
        self.assertFalse(os.path.exists(self.paths.staging))
        st = U.load_state(self.paths)
        self.assertEqual((st["installed"], st["last_serial"]), ("1.1.0", 1))
        self.assertIsNone(st["probation"])                                 # a first install has nothing to fall back to
        status = jload(self.paths.status_file)
        self.assertEqual((status["installed"], status["state"], status["root"]), ("1.1.0", "up-to-date", "user"))

        # an update: asked, then probation
        self.site.add("1.2.0")
        self.site.serial = 2
        self.site.publish()
        asked = []
        self.assertEqual(self.update(ask=lambda q: asked.append(q) or "n"), U.EX_REFUSED)
        self.assertEqual(self.cur(), "1.1.0")                              # declined: installed, not switched
        self.assertTrue(os.path.isdir(os.path.join(self.paths.versions, "1.2.0")))
        self.assertEqual(len(asked), 1)
        self.assertEqual(self.update(yes=True), U.EX_OK)
        self.assertEqual((self.cur(), U.link_target_version(self.paths.previous)), ("1.2.0", "1.1.0"))
        st = U.load_state(self.paths)
        self.assertEqual(st["probation"]["version"], "1.2.0")
        self.assertEqual(self.update(yes=True), U.EX_OK)
        self.assertIn("up to date", self.out.getvalue())

        self.assertEqual(U.cmd_rollback(self.ctx()), U.EX_OK)
        self.assertEqual(self.cur(), "1.1.0")
        self.assertIn("1.2.0", U.load_state(self.paths)["failed"])

    def test_a_bad_signature_changes_nothing(self):
        self.site.add("1.1.0")
        self.site.publish()
        self.site.bad_sig = True
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_VERIFY)
        self.assertIsNone(self.cur())
        self.assertFalse(os.path.exists(self.paths.versions) and os.listdir(self.paths.versions))
        status = jload(self.paths.status_file)
        self.assertEqual(status["state"], "verify-failed")

    def test_a_replayed_old_manifest_is_refused(self):
        self.site.add("1.1.0")
        self.site.serial = 5
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_OK)
        self.site.serial = 4
        self.site.add("1.2.0")
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_VERIFY)
        self.assertEqual(self.cur(), "1.1.0")
        self.assertIn("older", self.err.getvalue())
        self.site.serial = 5                                               # an equal serial is fine
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_OK)

    def test_a_download_that_does_not_match_is_deleted(self):
        rel = self.site.add("1.1.0")
        self.site.publish()
        # (the file on the site is changed after the manifest was written)
        with open(os.path.join(self.site.root, rel["artifacts"][0]["url"]), "ab") as f:
            f.write(b"tampered")
        self.assertEqual(self.update(yes=True), U.EX_VERIFY)
        self.assertIsNone(self.cur())
        self.assertFalse(os.listdir(self.paths.versions) if os.path.isdir(self.paths.versions) else [])
        # same size, other bytes
        data = release_tree("1.1.0").bytes()
        rel = self.site.releases[0]
        rel["artifacts"][0].update(size=len(data) , sha256="0" * 64)
        with open(os.path.join(self.site.root, rel["artifacts"][0]["url"]), "wb") as f:
            f.write(data)
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_VERIFY)
        self.assertIsNone(self.cur())

    def test_a_hostile_archive_is_refused(self):
        self.site.add("1.1.0", data=release_tree("1.1.0").file("umbriel-1.1.0/../../x", b"x").bytes())
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_VERIFY)
        self.assertIsNone(self.cur())
        self.assertFalse(os.path.exists(self.paths.staging))

    def test_smoke_tests(self):
        # the program says another version
        self.site.add("1.1.0", data=release_tree("1.1.0", say="9.9.9").bytes())
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_SMOKE)
        self.assertIsNone(self.cur())
        self.assertFalse(os.path.exists(os.path.join(self.paths.versions, "1.1.0")))                 # not left behind
        # libraries missing
        self.site.releases.clear()
        self.site.add("1.1.0")
        self.site.publish()
        def runner(argv, timeout=U.SMOKE_TIMEOUT):
            if argv[0] == "ldd":
                return 0, "\tlibwlroots-0.20.so => not found\n\tlibc.so.6 => /lib/libc.so.6 (0x1)\n"
            return U.run_capture(argv, timeout)
        c = self.ctx(runner=runner)
        self.assertEqual(U.cmd_update(c, yes=True), U.EX_SMOKE)
        self.assertIn("libwlroots-0.20.so", self.err.getvalue())
        self.assertFalse(os.path.exists(os.path.join(self.paths.versions, "1.1.0")))

    def test_a_config_the_new_version_rejects_is_installed_but_not_switched(self):
        self.site.add("1.1.0")
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_OK)
        with open(self.config_toml, "w") as f:
            f.write("[general]\n")
        self.site.add("1.2.0", data=release_tree("1.2.0", config_ok=False).bytes())
        self.site.serial = 2
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_REFUSED)
        self.assertEqual(self.cur(), "1.1.0")
        self.assertTrue(os.path.isdir(os.path.join(self.paths.versions, "1.2.0")))
        self.assertIn("rejects your config", self.out.getvalue())
        self.assertEqual(self.update(yes=True, force=True), U.EX_OK)
        self.assertEqual(self.cur(), "1.2.0")

    def test_no_switch(self):
        self.site.add("1.1.0")
        self.site.publish()
        self.assertEqual(self.update(no_switch=True), U.EX_OK)
        self.assertIsNone(self.cur())
        self.assertTrue(os.path.isdir(os.path.join(self.paths.versions, "1.1.0")))
        self.assertEqual(self.update(version="1.1.0", yes=True), U.EX_OK)
        self.assertEqual(self.cur(), "1.1.0")

    def test_installed_but_not_active_is_ready(self):
        self.site.add("1.1.0")
        self.site.publish()
        self.update(yes=True)
        self.site.add("1.2.0")
        self.site.serial = 2
        self.site.publish()
        self.assertEqual(self.update(no_switch=True), U.EX_OK)
        self.assertEqual(self.cur(), "1.1.0")
        s = jload(self.paths.status_file)
        self.assertEqual((s["state"], s["available"], s["installed"]), ("ready", "1.2.0", "1.1.0"))

    def test_revoked_and_unfitting_releases(self):
        self.site.add("1.1.0")
        self.site.add("1.2.0", revoked=True)
        self.site.add("1.3.0", requires_parallax=">=5.0")
        self.site.add("2.0.0")
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_OK)
        self.assertEqual(self.cur(), "1.1.0")
        self.assertEqual(self.update(version="1.2.0", yes=True), U.EX_REFUSED)
        self.assertIn("withdrawn", self.err.getvalue())
        self.assertEqual(self.update(version="1.3.0", yes=True), U.EX_REFUSED)
        self.assertEqual(self.update(version="2.0.0", yes=True), U.EX_REFUSED)
        self.assertEqual(self.update(version="2.0.0", yes=True, force=True), U.EX_OK)
        self.assertEqual(self.cur(), "2.0.0")

    def test_no_file_for_this_computer(self):
        self.site.add("1.1.0")
        self.site.publish()
        self.assertEqual(U.cmd_update(self.ctx(libc="2.31"), yes=True), U.EX_OFFLINE)
        self.assertEqual(U.cmd_update(self.ctx(arch="aarch64"), yes=True), U.EX_OFFLINE)

    def test_check(self):
        self.site.add("1.1.0")
        self.site.publish()
        self.assertEqual(U.cmd_check(self.ctx()), U.EX_AVAILABLE)                     # nothing installed yet
        self.assertEqual(U.load_state(self.paths)["available"], "1.1.0")
        self.assertIsNone(self.cur())                                                  # a check installs nothing
        self.assertFalse(os.path.exists(self.paths.versions) and os.listdir(self.paths.versions))
        self.assertEqual(jload(self.paths.status_file)["state"], "not-installed")
        self.assertEqual(self.update(yes=True), U.EX_OK)
        self.assertEqual(U.cmd_check(self.ctx()), U.EX_OK)
        self.site.add("1.2.0")
        self.site.serial = 2
        self.site.publish()
        self.clear()
        self.assertEqual(U.cmd_check(self.ctx(), as_json=True), U.EX_AVAILABLE)
        s = json.loads(self.out.getvalue())
        self.assertEqual((s["state"], s["installed"], s["available"], s["notes"]), ("update-available", "1.1.0", "1.2.0", "notes for 1.2.0"))
        self.clear()
        self.assertEqual(U.cmd_check(self.ctx(), quiet=True), U.EX_AVAILABLE)
        self.assertEqual(self.out.getvalue(), "")

    def test_check_failures(self):
        self.assertEqual(U.cmd_check(self.ctx(config={"release_url": "", "channel": "stable"})), U.EX_OFFLINE)
        self.assertIn("release address", self.err.getvalue())
        self.assertEqual(jload(self.paths.status_file)["state"], "no-release-url")
        self.site.add("1.1.0")
        self.site.publish()
        self.site.offline = True
        self.assertEqual(U.cmd_check(self.ctx()), U.EX_OFFLINE)
        self.assertEqual(jload(self.paths.status_file)["state"], "offline")
        self.site.offline = False
        self.site.bad_sig = True
        self.site.publish()
        self.assertEqual(U.cmd_check(self.ctx()), U.EX_VERIFY)
        self.assertEqual(jload(self.paths.status_file)["state"], "verify-failed")

    def test_an_installed_version_that_was_withdrawn_is_flagged(self):
        self.site.add("1.1.0")
        self.site.publish()
        self.assertEqual(self.update(yes=True), U.EX_OK)
        self.site.releases[0]["revoked"] = True
        self.site.add("1.2.0")
        self.site.serial = 2
        self.site.publish()
        self.assertEqual(U.cmd_check(self.ctx()), U.EX_AVAILABLE)
        self.assertIn("strongly advised", self.out.getvalue())
        self.assertIn("withdrawn", jload(self.paths.status_file)["problem"])

    def test_status_verify(self):
        self.site.add("1.1.0")
        self.site.publish()
        self.update(yes=True)
        self.clear()
        self.assertEqual(U.cmd_status(self.ctx(), as_json=True, verify=True), U.EX_OK)
        self.assertTrue(json.loads(self.out.getvalue())["verify"]["ok"])
        with open(os.path.join(self.paths.current, "share", "LICENSE"), "a") as f:
            f.write("x")
        self.clear()
        U.cmd_status(self.ctx(), as_json=True, verify=True)
        v = json.loads(self.out.getvalue())["verify"]
        self.assertEqual((v["ok"], v["changed"]), (False, ["share/LICENSE"]))

    def test_probation_and_automatic_rollback(self):
        self.site.add("1.1.0")
        self.site.publish()
        self.update(yes=True)
        self.site.add("1.2.0")
        self.site.serial = 2
        self.site.publish()
        self.update(yes=True)
        c = self.ctx()
        rec = lambda code, secs: U.cmd_session_record(c, "1.2.0", code, secs)
        rec(1, 3)
        self.assertEqual(U.load_state(self.paths)["probation"]["bad_starts"], 1)
        rec(0, 5)                                                          # a clean quick exit isn't a crash
        self.assertEqual(U.load_state(self.paths)["probation"]["bad_starts"], 0)
        rec(1, 3)
        rec(1, 4)
        self.assertEqual(U.cmd_session_pick(c), U.EX_OK)                  # two in a row: the old one starts
        self.assertEqual(self.cur(), "1.1.0")
        self.assertIn("auto-rolled-back", slurp(self.paths.status_file))
        st = U.load_state(self.paths)
        self.assertEqual((st["failed"], st["probation"]), (["1.2.0"], None))
        self.assertTrue(self.out.getvalue().strip().endswith("current/bin"))
        # a start that lives past the limit clears probation
        self.update(yes=True, version="1.2.0")
        U.cmd_session_record(c, "1.2.0", 0, 60)
        self.assertIsNone(U.load_state(self.paths)["probation"])
        # a record for another version is ignored
        self.assertEqual(U.cmd_session_record(c, "0.0.1", 1, 1), U.EX_OK)

    def test_config_files_and_environment(self):
        d = os.path.join(self.tmp, "cfg")
        os.makedirs(d)
        a, b = os.path.join(d, "a.conf"), os.path.join(d, "b.conf")
        with open(a, "w") as f:
            f.write("# distro\nrelease_url = https://a.example/x\nchannel = beta  # comment\nunknown = 1\n")
        with open(b, "w") as f:
            f.write("channel = stable\n")
        cfg = U.read_config([a, b, os.path.join(d, "missing")])
        self.assertEqual(cfg, {"release_url": "https://a.example/x", "channel": "stable"})
        os.environ["PARALLAX_UMBRIEL_RELEASE_URL"] = "https://env.example"
        self.addCleanup(os.environ.pop, "PARALLAX_UMBRIEL_RELEASE_URL", None)
        self.assertEqual(U.read_config([a])["release_url"], "https://env.example")

    def test_http_is_never_used(self):
        with self.assertRaises(U.UpdateError):
            U.curl_fetch("http://example.invalid/manifest.json", os.path.join(self.tmp, "m"), 100)


REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
SCRIPTS = os.path.join(REPO, "scripts")


@unittest.skipUnless(shutil.which("tar") and shutil.which("xz") and shutil.which("sha256sum"), "tar, xz and sha256sum needed")
class ReleaseScriptTests(Base):
    """scripts/make-umbriel-release.sh and make-umbriel-manifest.sh produce what the updater reads: the
    release it builds installs, and the manifest it writes is accepted by parse_manifest (and signed)"""
    def run_script(self, name, *args, env=None):
        import subprocess
        e = dict(os.environ, **(env or {}))
        r = subprocess.run(["sh", os.path.join(SCRIPTS, name)] + list(args), capture_output=True, text=True, env=e)
        return r

    def fake_build(self, version):
        stage = os.path.join(self.tmp, "stage-" + version)
        tree = stage + U.PLACEHOLDER
        os.makedirs(os.path.join(tree, "bin"))
        os.makedirs(os.path.join(tree, "share", "umbriel"))
        with open(os.path.join(tree, "bin", "umbriel"), "w") as f:
            f.write("#!/bin/sh\ncase \"$1\" in --version) echo 'umbriel %s';; config) exit 0;; esac\n# data dir %s/share\n" % (version, U.PLACEHOLDER))
        os.chmod(os.path.join(tree, "bin", "umbriel"), 0o755)
        with open(os.path.join(tree, "bin", "start-umbriel"), "w") as f:
            f.write("#!/bin/sh\nexec %s/bin/umbriel \"$@\"\n" % U.PLACEHOLDER)
        os.chmod(os.path.join(tree, "bin", "start-umbriel"), 0o755)
        src = os.path.join(self.tmp, "src-" + version)
        os.makedirs(src)
        with open(os.path.join(src, "LICENSE"), "w") as f:
            f.write("MIT License\n\nCopyright (c) Umbriel Authors\n")
        return stage, src

    def release(self, version, out):
        stage, src = self.fake_build(version)
        r = self.run_script("make-umbriel-release.sh", "--stage", stage, "--version", version, "--source", src, "--source-url", "https://example.invalid/umbriel",
                            "--commit", "abc1234", "--out", out, "--no-patchelf", "--libc-min", "2.36")
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_placeholder_matches_the_updaters(self):
        r = self.run_script("make-umbriel-release.sh", "--print-placeholder")
        self.assertEqual(r.stdout.strip(), U.PLACEHOLDER)

    def test_release_then_manifest_then_install(self):
        dist = os.path.join(self.tmp, "dist")
        self.release("1.1.0", dist)
        self.release("1.2.0-rc1", dist)
        self.assertTrue(os.path.isfile(os.path.join(dist, "umbriel-1.1.0-%s.tar.xz" % os.uname().machine)))
        r = self.run_script("make-umbriel-manifest.sh", "--dir", dist, "--no-sign", "--notes", "first")
        self.assertEqual(r.returncode, 0, r.stderr)
        with open(os.path.join(dist, "manifest.json"), "rb") as f:
            m = U.parse_manifest(f.read())
        self.assertEqual((m["serial"], m["channels"]), (1, {"stable": "1.1.0", "beta": "1.2.0-rc1"}))
        self.assertEqual(sorted(r["version"] for r in m["releases"]), ["1.1.0", "1.2.0-rc1"])
        self.assertEqual([r["channel"] for r in m["releases"] if r["version"] == "1.2.0-rc1"], ["beta"])
        # a later one is added to the earlier list, the serial goes up, a withdrawn one is flagged
        self.release("1.1.1", dist)
        shutil.copy(os.path.join(dist, "manifest.json"), os.path.join(self.tmp, "previous.json"))
        r = self.run_script("make-umbriel-manifest.sh", "--dir", dist, "--previous", os.path.join(self.tmp, "previous.json"), "--no-sign", "--revoke", "1.1.0")
        self.assertEqual(r.returncode, 0, r.stderr)
        with open(os.path.join(dist, "manifest.json"), "rb") as f:
            m = U.parse_manifest(f.read())
        self.assertEqual((m["serial"], m["channels"]["stable"]), (2, "1.1.1"))
        self.assertTrue([r for r in m["releases"] if r["version"] == "1.1.0"][0]["revoked"])
        # the tarball installs, with its licence and source note, relocated to where it lives
        self.site.root = dist
        with open(os.path.join(dist, "manifest.json.sig"), "w") as f:
            with open(os.path.join(dist, "manifest.json"), "rb") as mf:
                f.write(sha(mf.read()))
        self.assertEqual(self.update(yes=True), U.EX_OK)
        self.assertEqual(self.cur(), "1.1.1")
        tree = os.path.join(self.paths.versions, "1.1.1")
        self.assertIn("MIT License", slurp(os.path.join(tree, "LICENSE")))
        self.assertIn("abc1234", slurp(os.path.join(tree, "SOURCE")))
        self.assertIn(os.path.abspath(tree) + "/share", slurp(os.path.join(tree, "bin", "umbriel")))
        self.assertNotIn("parallax-umbriel-prefix", slurp(os.path.join(tree, "bin", "start-umbriel")))

    def test_it_refuses_to_pack_without_the_licence(self):
        stage, src = self.fake_build("1.1.0")
        os.unlink(os.path.join(src, "LICENSE"))
        r = self.run_script("make-umbriel-release.sh", "--stage", stage, "--version", "1.1.0", "--source", src, "--source-url", "u", "--commit", "c", "--out", os.path.join(self.tmp, "o"), "--no-patchelf")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("LICENSE", r.stderr)

    @unittest.skipUnless(shutil.which("gpg"), "gpg needed")
    def test_the_manifest_is_signed_and_verifies(self):
        import subprocess
        gh = os.path.join(self.tmp, "gnupg")
        os.makedirs(gh, mode=0o700)
        env = {"GNUPGHOME": gh}
        subprocess.run(["gpg", "--batch", "--no-tty", "--quiet", "--passphrase", "", "--pinentry-mode", "loopback", "--quick-generate-key", "Release <r@example.invalid>", "ed25519", "sign", "never"],
                       env=dict(os.environ, **env), capture_output=True)
        ring = os.path.join(self.tmp, "ring.gpg")
        with open(ring, "wb") as f:
            f.write(subprocess.run(["gpg", "--export"], env=dict(os.environ, **env), capture_output=True).stdout)
        dist = os.path.join(self.tmp, "dist")
        self.release("1.1.0", dist)
        r = self.run_script("make-umbriel-manifest.sh", "--dir", dist, "--key", "Release", env=env)
        self.assertEqual(r.returncode, 0, r.stderr)
        U.gpgv_verify(os.path.join(dist, "manifest.json"), os.path.join(dist, "manifest.json.sig"), ring)
        with open(os.path.join(dist, "manifest.json"), "a") as f:
            f.write(" ")
        with self.assertRaises(U.UpdateError):
            U.gpgv_verify(os.path.join(dist, "manifest.json"), os.path.join(dist, "manifest.json.sig"), ring)


if __name__ == "__main__":
    unittest.main()
