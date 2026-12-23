#!/usr/bin/env python3
"""Static tests of the GitHub Actions workflows and the scripts they call. None of the CI can run on a
developer's machine (it needs the Debian container and GitHub), so these check what can be checked:

  * the workflow files are valid YAML (needs PyYAML; skipped, loudly, without it)
  * every `run:` block passes `bash -n`, and holds no ${{ }} expression (values reach shell by env only)
  * every `uses:` is pinned to a full commit SHA
  * least privilege: read-only token by default, write only in the jobs that publish and that have no
    container; secrets only in the jobs that check or use the signing key, never in a build job
  * the build image is pinned by digest
  * the Rust version, rustup version and rustup-init checksum in the workflow and in docs/BUILD.md agree
  * every option a workflow passes to a script of scripts/ exists in that script
  * scripts/ci-gpg-setup.sh really imports, signs and refuses what it should (with throw-away keys)

    python3 parallax/tools/test_ci.py          (PYTHONPATH may point at a PyYAML)
"""
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", ".."))
WORKFLOWS = os.path.join(REPO, ".github", "workflows")
FILES = ["umbriel-release.yml", "parallax-release.yml", "ci.yml"]

try:
    import yaml
except ImportError:                                   # pragma: no cover
    yaml = None


def slurp(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def load(name):
    doc = yaml.safe_load(slurp(os.path.join(WORKFLOWS, name)))
    if True in doc and "on" not in doc:               # (YAML 1.1 reads the key `on` as true)
        doc["on"] = doc.pop(True)
    return doc


def run_blocks(doc):
    """(job, step name, script) of every run: step"""
    for jname, job in doc["jobs"].items():
        for i, step in enumerate(job["steps"]):
            if "run" in step:
                yield jname, step.get("name", "step %d" % i), step["run"]


def run(argv, **kw):
    return subprocess.run(argv, capture_output=True, text=True, **kw)


needs_yaml = unittest.skipUnless(yaml, "PyYAML is not installed: the workflow files were NOT parsed (point PYTHONPATH at one)")


@needs_yaml
class Workflows(unittest.TestCase):
    def test_they_parse_and_have_the_expected_shape(self):
        for name in FILES:
            doc = load(name)
            self.assertIn("jobs", doc, name)
            self.assertIn("on", doc, name)
            self.assertTrue(doc["name"], name)
        self.assertEqual(sorted(load("parallax-release.yml")["on"]), ["push", "workflow_dispatch"])
        self.assertEqual(load("parallax-release.yml")["on"]["push"]["tags"], ["v*"])
        self.assertIn("version", load("parallax-release.yml")["on"]["workflow_dispatch"]["inputs"])
        self.assertEqual(list(load("umbriel-release.yml")["on"]), ["workflow_dispatch"])
        self.assertEqual(sorted(load("ci.yml")["on"]), ["pull_request", "push"])

    def test_run_blocks_are_valid_bash_and_take_no_expressions(self):
        n = 0
        for name in FILES:
            for job, step, script in run_blocks(load(name)):
                n += 1
                self.assertNotIn("${{", script, "%s / %s / %s: an expression inside a run block (pass it through env:)" % (name, job, step))
                r = run(["bash", "-n"], input=script)
                self.assertEqual(r.returncode, 0, "%s / %s / %s: %s" % (name, job, step, r.stderr))
        self.assertGreater(n, 15)

    def test_every_action_is_pinned_to_a_commit(self):
        seen = set()
        for name in FILES:
            for job in load(name)["jobs"].values():
                for step in job["steps"]:
                    if "uses" in step:
                        m = re.fullmatch(r"([\w.-]+/[\w.-]+)@([0-9a-f]{40})", step["uses"])
                        self.assertTrue(m, "%s: %s is not owner/repo@<40 hex>" % (name, step["uses"]))
                        seen.add(step["uses"])
                        text = slurp(os.path.join(WORKFLOWS, name))
                        self.assertRegex(text, re.escape(step["uses"]) + r" # v\d", "%s: say which release the SHA is" % step["uses"])
        # (one commit per action across both files)
        by_repo = {}
        for u in seen:
            by_repo.setdefault(u.split("@")[0], set()).add(u)
        for repo, us in by_repo.items():
            self.assertEqual(len(us), 1, "%s is pinned to different commits: %s" % (repo, us))
        self.assertTrue({"actions/checkout", "actions/cache", "actions/upload-artifact", "actions/download-artifact"} <= set(by_repo))

    def test_least_privilege(self):
        for name in FILES:
            doc = load(name)
            self.assertEqual(doc["permissions"], {"contents": "read"}, name)
            for jname, job in doc["jobs"].items():
                perms = job.get("permissions")
                self.assertIsNotNone(perms, "%s/%s: permissions not stated for the job" % (name, jname))
                self.assertLessEqual(set(perms), {"contents"}, "%s/%s" % (name, jname))
                if perms.get("contents") == "write":
                    self.assertNotIn("container", job, "%s/%s: a job with a write token must not run build code in a container" % (name, jname))
                    self.assertIn(jname, ("publish", "release"))
                text = repr(job)
                if "secrets." in text:
                    self.assertIn(jname, ("preflight", "check", "publish", "release"), "%s/%s uses secrets" % (name, jname))
                if jname == "build":
                    self.assertNotIn("secrets.", text)
                    self.assertNotIn("github.token", text)
                    self.assertEqual(perms, {"contents": "read"})
                for step in job["steps"]:
                    if "uses" in step:
                        # (nothing that checks out may leave the token in .git/config)
                        if step["uses"].startswith("actions/checkout"):
                            self.assertIs(step["with"].get("persist-credentials"), False, "%s/%s" % (name, jname))

    def test_secrets_are_only_the_named_ones(self):
        for name, wanted in (("umbriel-release.yml", {"UMBRIEL_RELEASE_GPG_KEY", "UMBRIEL_RELEASE_GPG_PASSPHRASE"}),
                             ("parallax-release.yml", {"PARALLAX_RELEASE_GPG_KEY", "PARALLAX_RELEASE_GPG_PASSPHRASE"})):
            used = set(re.findall(r"secrets\.([A-Z0-9_]+)", slurp(os.path.join(WORKFLOWS, name))))
            self.assertEqual(used, wanted, name)

    def test_the_build_images_are_pinned_by_digest(self):
        for name in FILES:
            for jname, job in load(name)["jobs"].items():
                if "container" in job:
                    image = job["container"]["image"]
                    self.assertRegex(image, r"'debian@sha256:[0-9a-f]{64}'", "%s/%s: the default image is not pinned" % (name, jname))

    def test_the_rust_pins_agree_with_build_md(self):
        env = load("parallax-release.yml")["env"]
        build_md = slurp(os.path.join(REPO, "docs", "BUILD.md"))
        for key in ("RUST_VERSION", "RUSTUP_VERSION", "RUSTUP_INIT_SHA256"):
            self.assertIn(str(env[key]), build_md, "docs/BUILD.md does not carry %s=%s" % (key, env[key]))
        self.assertRegex(env["RUSTUP_INIT_SHA256"], r"^[0-9a-f]{64}$")
        self.assertRegex(env["RUST_VERSION"], r"^\d+\.\d+\.\d+$")
        # (the version BUILD.md says it was tested with is the one the release uses)
        self.assertRegex(build_md, r"Rust \*\*%s\*\*" % re.escape(env["RUST_VERSION"]))

    def test_options_passed_to_the_repositorys_scripts_exist(self):
        for name in FILES:
            for job, step, script in run_blocks(load(name)):
                logical = re.sub(r"\\\n\s*", " ", script)
                for line in logical.splitlines():
                    for m in re.finditer(r"\bscripts/([A-Za-z0-9_.-]+)", line):
                        path = os.path.join(REPO, "scripts", m.group(1))
                        self.assertTrue(os.path.isfile(path), "%s: scripts/%s does not exist" % (name, m.group(1)))
                        text = slurp(path)
                        for opt in set(re.findall(r"(?<![\w$-])(--[a-z][a-z0-9-]*)", line.split(m.group(0), 1)[1])):
                            self.assertIn(opt, text, "%s / %s: scripts/%s has no option %s" % (name, step, m.group(1), opt))
                    for m in re.finditer(r"\bparallax/tools/([A-Za-z0-9_.-]+)", line):
                        self.assertTrue(os.path.isfile(os.path.join(REPO, "parallax", "tools", m.group(1))), "%s: %s" % (name, m.group(0)))

    def test_the_container_jobs_install_what_their_scripts_need(self):
        text = slurp(os.path.join(WORKFLOWS, "umbriel-release.yml"))
        for pkg in ("meson", "ninja-build", "patchelf", "binutils", "bison", "flex", "libliftoff-dev", "libseat-dev", "libwacom-dev",
                    "libevdev-dev", "libmtdev-dev", "hwdata", "xwayland", "libei-dev"):
            self.assertRegex(text, r"\b%s\b" % re.escape(pkg))
        # (and not the old headers that would shadow the ones built from source)
        install = "\n".join(s for _, _, s in run_blocks(load("umbriel-release.yml")) if "apt-get install" in s)
        install = re.sub(r"#[^\n]*", "", install)               # (the comments name the packages that are left out)
        for old in ("libwayland-dev", "wayland-protocols", "libinput-dev", "libxkbcommon-dev", "libdrm-dev", "libpixman-1-dev"):
            self.assertNotRegex(install, r"(?<![\w-])%s(?![\w-])" % re.escape(old), "%s would shadow the library built from source" % old)
        text = slurp(os.path.join(WORKFLOWS, "parallax-release.yml"))
        # debian/control's Build-Depends
        control = slurp(os.path.join(REPO, "debian", "control"))
        bd = control.split("Build-Depends:")[1].split("\n\n")[0]
        for pkg in re.findall(r"^ ([a-z0-9][a-z0-9.+-]*)", bd, re.M):
            if pkg.startswith("debhelper-compat"):
                continue
            self.assertRegex(text, r"\b%s\b" % re.escape(pkg), "parallax-release.yml does not install Build-Depends %s" % pkg)


class Scripts(unittest.TestCase):
    def test_shell_scripts_parse(self):
        for f in sorted(os.listdir(os.path.join(REPO, "scripts"))):
            p = os.path.join(REPO, "scripts", f)
            if not os.path.isfile(p):
                continue
            first = slurp(p).split("\n", 1)[0]
            if f.endswith(".sh"):
                sh = "bash" if "bash" in first else "sh"
                r = run([sh, "-n", p])
                self.assertEqual(r.returncode, 0, "%s: %s" % (f, r.stderr))
            elif f.endswith(".py"):
                r = run([sys.executable, "-I", "-c", "import ast,sys; ast.parse(open(sys.argv[1]).read())", p])
                self.assertEqual(r.returncode, 0, "%s: %s" % (f, r.stderr))

    @unittest.skipUnless(shutil.which("shellcheck"), "shellcheck is not installed")
    def test_shellcheck(self):
        for f in ("build-umbriel-deps.sh", "make-umbriel-release.sh", "ci-gpg-setup.sh"):
            r = run(["shellcheck", "-x", "--severity=warning", os.path.join(REPO, "scripts", f)])
            self.assertEqual(r.returncode, 0, r.stdout)


@unittest.skipUnless(shutil.which("gpg"), "gpg needed")
class GpgSetup(unittest.TestCase):
    """scripts/ci-gpg-setup.sh with throw-away keys"""
    SCRIPT = os.path.join(REPO, "scripts", "ci-gpg-setup.sh")

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="gpgsetup-")
        self.addCleanup(shutil.rmtree, self.tmp, True)

    def make_key(self, name, passphrase):
        home = os.path.join(self.tmp, "make-" + name)
        os.makedirs(home, mode=0o700)
        env = dict(os.environ, GNUPGHOME=home)
        r = run(["gpg", "--batch", "--no-tty", "--quiet", "--pinentry-mode", "loopback", "--passphrase", passphrase,
                 "--quick-generate-key", "%s <%s@example.invalid>" % (name, name), "ed25519", "sign", "never"], env=env)
        self.assertEqual(r.returncode, 0, r.stderr)
        secret = run(["gpg", "--batch", "--pinentry-mode", "loopback", "--passphrase", passphrase, "--armor", "--export-secret-keys"], env=env).stdout
        ring = os.path.join(self.tmp, name + ".gpg")
        with open(ring, "wb") as f:
            f.write(subprocess.run(["gpg", "--batch", "--export"], env=env, capture_output=True).stdout)
        return secret, ring

    def verify(self, ring, sig, doc):
        if shutil.which("gpgv"):
            return run(["gpgv", "--keyring", ring, sig, doc]).returncode
        home = os.path.join(self.tmp, "verify-home")
        os.makedirs(home, mode=0o700, exist_ok=True)
        return run(["gpg", "--batch", "--no-default-keyring", "--keyring", ring, "--verify", sig, doc], env=dict(os.environ, GNUPGHOME=home)).returncode

    def setup(self, secret, ring, passphrase, tag="run"):
        rt = os.path.join(self.tmp, "rt-" + tag)
        os.makedirs(rt)
        genv = os.path.join(self.tmp, "github-env-" + tag)
        env = dict(os.environ, KEY=secret, PASS=passphrase, RUNNER_TEMP=rt, GITHUB_ENV=genv)
        env.pop("GNUPGHOME", None)
        r = run(["bash", self.SCRIPT, ring], env=env)
        return r, rt, genv

    def test_a_good_key_with_and_without_passphrase(self):
        for pw in ("", "correct horse"):
            secret, ring = self.make_key("good" + str(bool(pw)), pw)
            r, rt, genv = self.setup(secret, ring, pw, tag="pw" + str(bool(pw)))
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            env = slurp(genv)
            self.assertIn("GNUPGHOME=%s/release-gnupg" % rt, env)
            self.assertRegex(env, r"SIGN_KEYID=[0-9A-F]{40}")
            if pw:
                self.assertNotIn(pw, r.stdout + r.stderr)
            # (and it signs, as the manifest scripts do: --local-user KEYID, no prompt)
            keyid = re.search(r"SIGN_KEYID=(\w+)", env).group(1)
            doc = os.path.join(self.tmp, "doc%s" % bool(pw))
            with open(doc, "w") as f:
                f.write("x")
            r2 = run(["gpg", "--batch", "--yes", "--no-tty", "--local-user", keyid, "--detach-sign", "-o", doc + ".sig", doc],
                     env=dict(os.environ, GNUPGHOME=os.path.join(rt, "release-gnupg")))
            self.assertEqual(r2.returncode, 0, r2.stderr)
            self.assertEqual(self.verify(ring, doc + ".sig", doc), 0)
            # --clean removes the passphrase file
            self.assertTrue(os.path.exists(os.path.join(rt, "release-gnupg", "pass")))
            run(["bash", self.SCRIPT, "--clean"], env=dict(os.environ, RUNNER_TEMP=rt))
            self.assertFalse(os.path.exists(os.path.join(rt, "release-gnupg", "pass")))

    def test_a_key_that_is_not_in_the_keyring_is_refused(self):
        secret, _ = self.make_key("one", "")
        _, other_ring = self.make_key("two", "")
        r, _, _ = self.setup(secret, other_ring, "")
        self.assertEqual(r.returncode, 1)
        self.assertIn("not in", r.stderr)

    def test_a_wrong_passphrase_is_refused(self):
        secret, ring = self.make_key("locked", "right")
        r, _, _ = self.setup(secret, ring, "wrong")
        self.assertEqual(r.returncode, 1)
        self.assertIn("could not sign", r.stderr)

    def test_nonsense_and_empty_secrets_are_refused(self):
        _, ring = self.make_key("any", "")
        r, _, _ = self.setup("not a key", ring, "", tag="a")
        self.assertEqual(r.returncode, 1)
        r, _, _ = self.setup("", ring, "", tag="b")
        self.assertEqual(r.returncode, 1)

    def test_the_committed_keyrings_are_what_the_workflows_expect(self):
        for k in ("parallax-release.gpg", "umbriel-release.gpg"):
            r = run(["gpg", "--batch", "--show-keys", "--with-colons", os.path.join(REPO, "packaging", "keyrings", k)])
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(r.stdout.count("\npub:") + (1 if r.stdout.startswith("pub:") else 0), 1, k)


if __name__ == "__main__":
    unittest.main()
