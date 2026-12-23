#!/usr/bin/env python3
"""Parallax's Umbriel updater: installs, checks, updates and rolls back the Umbriel compositor.

    parallax umbriel check    [--channel C] [--json] [--quiet]
    parallax umbriel update   [--version V] [--channel C] [--force] [--no-switch] [--yes]
    parallax umbriel rollback [--to V]
    parallax umbriel status   [--json] [--verify]
    (used by `parallax session`:  session-pick, session-record VERSION EXIT_CODE SECONDS)

The design is docs/UMBRIEL_UPDATER.md. In short: a manifest signed with a key Parallax ships
(verified by gpgv) lists the releases and each tarball's sha256 and size; a tarball is downloaded
into staging/, checked, unpacked by a hand-written safe extractor, smoke tested, moved into
versions/<version>/ and made `current` by an atomic symlink switch. Nothing needs root, nothing is
modified after it is installed, the previous version is kept for `rollback`.

Python 3 standard library only. Exit codes: 0 done / up to date, 1 refused, 2 could not check
(offline, nothing configured, no matching file), 3 verification failed, 4 smoke test failed,
10 (check) an update is available.
"""
import argparse
import contextlib
import datetime
import fcntl
import hashlib
import json
import os
import platform
import re
import shutil
import socket
import stat
import struct
import subprocess
import sys
import tarfile
import time
import urllib.parse

# --- constants: what to change to point Parallax at another release site or key ---------------

# Where Parallax's Umbriel releases are published (a folder of manifest.json, manifest.json.sig and
# the tarballs, https only). EMPTY on purpose: until the owner sets it (here, in
# /etc/parallax/umbriel.conf, ~/.config/parallax/umbriel.conf or PARALLAX_UMBRIEL_RELEASE_URL),
# `check` and `update` say how to set it and call nobody's server. For GitHub releases it looks like
# https://github.com/<owner>/<repo>/releases/download/umbriel-releases
DEFAULT_RELEASE_URL = "https://github.com/noxilith/Parallax/releases/download/umbriel-releases"
DEFAULT_CHANNEL = "stable"
# The pinned public keyring the manifest's signature is checked against (shipped by Parallax's
# package, never downloaded). PARALLAX_UMBRIEL_KEYRING overrides it (development).
KEYRING = "/usr/share/parallax/keyrings/umbriel-release.gpg"
# The Umbriel versions the shell's IPC code (native/bar/src/umbriel.rs) is written against; a
# release outside it is only offered with --force
UMBRIEL_COMPAT = ">=1.1,<2"

SCHEMA = 1
MAX_MANIFEST = 1 << 20          # bytes
MAX_MEMBERS = 20000             # tar members
EXTRACT_FACTOR = 8              # unpacked size at most this many times the download's
SMOKE_TIMEOUT = 2.0
PROBATION_SECS = 20
PROBATION_STARTS = 2
# The prefix the release build is configured with (Umbriel compiles its data directory in, so it
# can't be moved after the build). At install it is replaced by the version's real folder: in
# text files by a plain replace, in programs by overwriting the C string that holds it (the
# real path is shorter; the rest of the string is kept and NUL padded). Must match
# scripts/make-umbriel-release.sh.
PLACEHOLDER = "/parallax-umbriel-prefix-" + "_" * 215

EX_OK, EX_REFUSED, EX_OFFLINE, EX_VERIFY, EX_SMOKE, EX_AVAILABLE = 0, 1, 2, 3, 4, 10


class UpdateError(Exception):
    """a step failed: `code` is the exit code the command ends with"""
    def __init__(self, message, code=EX_REFUSED):
        super().__init__(message)
        self.code = code


# --- versions ---------------------------------------------------------------------------------

_VER = re.compile(r"^(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:-([0-9A-Za-z.-]+))?$")


def vkey(version):
    """a sortable key: 1.5.0 < 1.5.1 < 1.6.0-rc2 < 1.6.0 (a pre-release is before its release)"""
    m = _VER.match(str(version).strip().lstrip("v"))
    if not m:
        raise ValueError("not a version: %r" % (version,))
    major, minor, patch, pre = int(m.group(1)), int(m.group(2) or 0), int(m.group(3) or 0), m.group(4)
    ids = ()
    if pre:
        # (numbers before words, as semver has it; digits inside a word count as numbers: rc2 < rc10)
        ids = tuple((0, int(p), ()) if p.isdigit() else (1, 0, tuple((0, int(c), "") if c.isdigit() else (1, 0, c) for c in re.findall(r"\d+|\D+", p))) for p in pre.split("."))
    return (major, minor, patch, 0 if pre else 1, ids)


def newer(a, b):
    return vkey(a) > vkey(b)


def in_range(version, spec):
    """a range such as '>=1.4,<2' (comma = and); an empty one holds for every version"""
    spec = (spec or "").strip()
    if not spec:
        return True
    v = vkey(version)
    for clause in spec.split(","):
        m = re.match(r"^\s*(>=|<=|==|=|>|<)\s*(\S+)\s*$", clause)
        if not m:
            raise ValueError("not a version range: %r" % (spec,))
        op, other = m.group(1), vkey(m.group(2))
        # (a bare 2 in "<2" means 2.0.0: its pre-releases are below it, and not in the range either)
        ok = {">=": v >= other, "<=": v <= other, "==": v == other, "=": v == other, ">": v > other, "<": v < other}[op]
        if not ok:
            return False
    return True


def libc_version():
    try:
        name, ver = os.confstr("CS_GNU_LIBC_VERSION").split()
        return ver if name == "glibc" else ""
    except (ValueError, OSError, AttributeError):
        return ""


def libc_at_least(have, need):
    def parts(t):
        return [int(x) for x in re.findall(r"\d+", t)] or [0]
    return parts(have) >= parts(need)


# --- manifest ---------------------------------------------------------------------------------

_HEX64 = re.compile(r"^[0-9a-f]{64}$")
_ARCHES = {"x86_64", "aarch64"}
_FORMATS = {"tar.xz", "tar.zst"}


def _check_relative(url):
    """an artifact's address in the manifest: relative to the release folder, nothing clever"""
    if not isinstance(url, str) or not url or url.startswith("/") or "\\" in url or "\x00" in url:
        raise UpdateError("manifest: bad artifact address %r" % (url,), EX_VERIFY)
    parsed = urllib.parse.urlsplit(url)
    if parsed.scheme or parsed.netloc or parsed.query or parsed.fragment:
        raise UpdateError("manifest: artifact address must be a plain relative path: %r" % (url,), EX_VERIFY)
    if any(p in ("", ".", "..") for p in url.split("/")):
        raise UpdateError("manifest: bad artifact address %r" % (url,), EX_VERIFY)
    return url


def parse_manifest(data):
    """the manifest's bytes read and checked (signature already verified); returns the dict.
    Raises UpdateError(.., EX_VERIFY) for anything this Parallax doesn't understand or trust."""
    if len(data) > MAX_MANIFEST:
        raise UpdateError("manifest is too big", EX_VERIFY)
    try:
        m = json.loads(data.decode("utf-8"))
    except (ValueError, UnicodeDecodeError):
        raise UpdateError("manifest is not valid JSON", EX_VERIFY)
    if not isinstance(m, dict):
        raise UpdateError("manifest is not an object", EX_VERIFY)
    schema = m.get("schema")
    if not isinstance(schema, int) or isinstance(schema, bool):
        raise UpdateError("manifest has no schema", EX_VERIFY)
    if schema > SCHEMA:
        raise UpdateError("manifest schema %d is newer than this Parallax knows (%d): update Parallax" % (schema, SCHEMA), EX_VERIFY)
    if m.get("product") != "umbriel":
        raise UpdateError("manifest is not for umbriel", EX_VERIFY)
    serial = m.get("serial")
    if not isinstance(serial, int) or isinstance(serial, bool) or serial < 0:
        raise UpdateError("manifest has no serial", EX_VERIFY)
    channels = m.get("channels", {})
    if not isinstance(channels, dict):
        raise UpdateError("manifest channels are not an object", EX_VERIFY)
    for ch, ver in channels.items():
        try:
            vkey(ver)
        except (ValueError, TypeError):
            raise UpdateError("manifest: channel %s names a bad version" % ch, EX_VERIFY)
    releases = m.get("releases")
    if not isinstance(releases, list):
        raise UpdateError("manifest has no releases", EX_VERIFY)
    seen = set()
    for r in releases:
        if not isinstance(r, dict):
            raise UpdateError("manifest: a release is not an object", EX_VERIFY)
        try:
            vkey(r.get("version"))
        except (ValueError, TypeError):
            raise UpdateError("manifest: a release has a bad version", EX_VERIFY)
        if r["version"] in seen:
            raise UpdateError("manifest: version %s twice" % r["version"], EX_VERIFY)
        seen.add(r["version"])
        r.setdefault("channel", DEFAULT_CHANNEL)
        r.setdefault("revoked", False)
        arts = r.get("artifacts")
        if not isinstance(arts, list):
            raise UpdateError("manifest: release %s has no artifacts" % r["version"], EX_VERIFY)
        for a in arts:
            if not isinstance(a, dict):
                raise UpdateError("manifest: an artifact is not an object", EX_VERIFY)
            if a.get("arch") not in _ARCHES or a.get("format") not in _FORMATS:
                raise UpdateError("manifest: artifact of %s has an unknown arch or format" % r["version"], EX_VERIFY)
            if not isinstance(a.get("sha256"), str) or not _HEX64.match(a["sha256"]):
                raise UpdateError("manifest: artifact of %s has a bad sha256" % r["version"], EX_VERIFY)
            size = a.get("size")
            if not isinstance(size, int) or isinstance(size, bool) or size <= 0:
                raise UpdateError("manifest: artifact of %s has a bad size" % r["version"], EX_VERIFY)
            _check_relative(a.get("url"))
            a.setdefault("libc", "glibc")
            a.setdefault("libc_min", "")
    return m


def pick_release(manifest, channel, parallax_version, version=None, force=False):
    """(release, why_not): the newest release on a channel that this Parallax can drive and that
    isn't revoked, or the exact `version` asked for. `why_not` says what was skipped"""
    rels = manifest["releases"]
    skipped = []
    if version:
        for r in rels:
            if r["version"] == version.lstrip("v"):
                if r["revoked"]:
                    raise UpdateError("Umbriel %s has been withdrawn (revoked) and won't be installed" % r["version"])
                return r, skipped
        raise UpdateError("the release list has no Umbriel %s" % version)
    cands = [r for r in rels if r.get("channel") == channel or (channel == "beta" and r.get("channel") == "stable")]
    cands.sort(key=lambda r: vkey(r["version"]), reverse=True)
    for r in cands:
        if r["revoked"]:
            continue
        if not in_range(parallax_version, r.get("requires_parallax", "")):
            skipped.append("Umbriel %s needs Parallax %s" % (r["version"], r.get("requires_parallax")))
            continue
        if not force and not in_range(r["version"], UMBRIEL_COMPAT):
            skipped.append("Umbriel %s is outside what this Parallax drives (%s); --force installs it anyway" % (r["version"], UMBRIEL_COMPAT))
            continue
        return r, skipped
    return None, skipped


def pick_artifact(release, arch, libc):
    """the file for this machine: its CPU, and a glibc at least as new as the build's"""
    for a in release["artifacts"]:
        if a["arch"] == arch and a["libc"] == "glibc" and (not a["libc_min"] or (libc and libc_at_least(libc, a["libc_min"]))):
            return a
    return None


# --- the places and the state -----------------------------------------------------------------

class Paths:
    def __init__(self, home=None, state=None, shim=None):
        data = os.environ.get("XDG_DATA_HOME") or os.path.join(os.path.expanduser("~"), ".local", "share")
        st = os.environ.get("XDG_STATE_HOME") or os.path.join(os.path.expanduser("~"), ".local", "state")
        self.home = home or os.environ.get("PARALLAX_UMBRIEL_HOME") or os.path.join(data, "parallax", "umbriel")
        self.state_dir = state or os.path.join(st, "parallax", "umbriel")
        self.shim_dir = shim or os.path.join(os.path.expanduser("~"), ".local", "bin")
        self.baseline = os.environ.get("PARALLAX_UMBRIEL_BASELINE", "/opt/parallax/umbriel")

    versions = property(lambda s: os.path.join(s.home, "versions"))
    current = property(lambda s: os.path.join(s.home, "current"))
    previous = property(lambda s: os.path.join(s.home, "previous"))
    staging = property(lambda s: os.path.join(s.home, "staging"))
    lock = property(lambda s: os.path.join(s.home, "lock"))
    state_file = property(lambda s: os.path.join(s.home, "state.json"))
    status_file = property(lambda s: os.path.join(s.state_dir, "status.json"))
    config_toml = property(lambda s: os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config"), "umbriel", "config.toml"))


def now_iso():
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def atomic_write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = "%s.new.%d" % (path, os.getpid())
    with open(tmp, "w", encoding="utf-8") as f:
        f.write(text)
        f.flush()
        os.fsync(f.fileno())
    os.replace(tmp, path)


def load_json(path, default):
    try:
        with open(path, encoding="utf-8") as f:
            v = json.load(f)
        return v if isinstance(v, type(default)) else default
    except (OSError, ValueError):
        return default


def load_state(p):
    st = {"schema": 1, "installed": None, "previous": None, "channel": DEFAULT_CHANNEL, "last_serial": 0, "last_check": None,
          "last_result": None, "available": None, "pinned": [], "failed": [], "probation": None}
    st.update(load_json(p.state_file, {}))
    return st


def save_state(p, st):
    atomic_write(p.state_file, json.dumps(st, indent=2, sort_keys=True) + "\n")


def link_target_version(link):
    """the version a current/previous link points at (its folder name), or None"""
    try:
        t = os.readlink(link)
    except OSError:
        return None
    return os.path.basename(t.rstrip("/")) or None


def read_config(extra_paths=None):
    """release_url and channel, in this order (later wins): /etc/parallax/umbriel.conf,
    ~/.config/parallax/umbriel.conf, the environment. Files hold `key = value` lines."""
    cfg = {"release_url": DEFAULT_RELEASE_URL, "channel": DEFAULT_CHANNEL}
    conf_home = os.environ.get("XDG_CONFIG_HOME") or os.path.join(os.path.expanduser("~"), ".config")
    for path in (extra_paths if extra_paths is not None else ["/etc/parallax/umbriel.conf", os.path.join(conf_home, "parallax", "umbriel.conf")]):
        try:
            with open(path, encoding="utf-8") as f:
                for line in f:
                    line = line.split("#", 1)[0].strip()
                    if "=" in line:
                        k, v = line.split("=", 1)
                        k, v = k.strip(), v.strip().strip("'\"")
                        if k in cfg and v:
                            cfg[k] = v
        except OSError:
            pass
    if os.environ.get("PARALLAX_UMBRIEL_RELEASE_URL"):
        cfg["release_url"] = os.environ["PARALLAX_UMBRIEL_RELEASE_URL"]
    if os.environ.get("PARALLAX_UMBRIEL_CHANNEL"):
        cfg["channel"] = os.environ["PARALLAX_UMBRIEL_CHANNEL"]
    return cfg


def parallax_version():
    if os.environ.get("PARALLAX_VERSION"):
        return os.environ["PARALLAX_VERSION"]
    here = os.path.dirname(os.path.abspath(__file__))
    st = os.environ.get("XDG_STATE_HOME") or os.path.join(os.path.expanduser("~"), ".local", "state")
    for f in (os.path.join(here, "..", "..", "version.txt"), os.path.join(here, "..", "version.txt"), os.path.join(st, "parallax", "version")):
        try:
            with open(f, encoding="utf-8") as fh:
                t = fh.read().strip().split()[0]
            vkey(t)
            return t
        except (OSError, IndexError, ValueError):
            continue
    return "0.0.0"


# --- locking ----------------------------------------------------------------------------------

@contextlib.contextmanager
def locked(p, wait=30.0):
    os.makedirs(p.home, exist_ok=True)
    fd = os.open(p.lock, os.O_CREAT | os.O_RDWR, 0o600)
    end = time.time() + wait
    try:
        while True:
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except OSError:
                if time.time() >= end:
                    raise UpdateError("another update is running", EX_REFUSED)
                time.sleep(0.2)
        yield
    finally:
        os.close(fd)


# --- fetching and verifying -------------------------------------------------------------------

def curl_fetch(url, dest, max_size, timeout=30):
    """download with curl: https only (also after redirects), a hard size cap. UpdateError(EX_OFFLINE) on failure"""
    if not url.startswith("https://"):
        raise UpdateError("release address must be https: %s" % url, EX_OFFLINE)
    cmd = ["curl", "--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--proto-redir", "=https",
           "--max-time", str(int(timeout)), "--max-filesize", str(int(max_size)), "-o", dest, url]
    try:
        r = subprocess.run(cmd, capture_output=True, text=True)
    except OSError as e:
        raise UpdateError("curl isn't available: %s" % e, EX_OFFLINE)
    if r.returncode != 0:
        with contextlib.suppress(OSError):
            os.unlink(dest)
        # (63: bigger than the signed size says: not a network trouble)
        raise UpdateError("could not download %s: %s" % (url, (r.stderr or "").strip() or "curl failed"), EX_VERIFY if r.returncode == 63 else EX_OFFLINE)


def gpgv_verify(manifest_path, sig_path, keyring=None):
    """the manifest's detached signature checked against the pinned keyring: with gpgv (a dependency
    of apt, so on every Debian-based system), else with gpg in a private empty home. A key that
    isn't in the keyring is never trusted. UpdateError(EX_VERIFY) if it isn't good."""
    import tempfile
    keyring = keyring or os.environ.get("PARALLAX_UMBRIEL_KEYRING") or KEYRING
    if not os.path.isfile(keyring):
        raise UpdateError("the release keyring isn't installed (%s): can't verify" % keyring, EX_VERIFY)
    home = None
    if shutil.which("gpgv"):
        argv = ["gpgv", "--keyring", keyring, sig_path, manifest_path]
    elif shutil.which("gpg"):
        home = tempfile.mkdtemp(prefix="parallax-gpg-")
        argv = ["gpg", "--homedir", home, "--batch", "--no-tty", "--no-default-keyring", "--keyring", keyring, "--trust-model", "always", "--verify", sig_path, manifest_path]
    else:
        raise UpdateError("gpgv isn't installed (apt install gpgv): can't verify", EX_VERIFY)
    try:
        r = subprocess.run(argv, capture_output=True, text=True)
    except OSError:
        raise UpdateError("gpgv can't be run: can't verify", EX_VERIFY)
    finally:
        if home:
            shutil.rmtree(home, ignore_errors=True)
    if r.returncode != 0:
        last = (r.stderr or "").strip().splitlines()[-1:]
        raise UpdateError("the release list's signature is not good: %s" % (last[0] if last else "no reason given"), EX_VERIFY)


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


# --- safe extraction --------------------------------------------------------------------------

def _clean_member_name(name, top):
    """a member's name inside the tree: absolute names, .. parts and names outside `top` are refused"""
    if not name or name.startswith("/") or "\\" in name or "\x00" in name:
        raise UpdateError("unsafe path in the archive: %r" % (name,), EX_VERIFY)
    parts = name.split("/")
    if parts[-1] == "":
        parts = parts[:-1]
    if any(p in ("", ".", "..") for p in parts):
        raise UpdateError("unsafe path in the archive: %r" % (name,), EX_VERIFY)
    if parts[0] != top:
        raise UpdateError("the archive has %r outside its top folder %r" % (name, top), EX_VERIFY)
    return parts


def _link_stays_inside(parts, target, top):
    """a symlink's target (relative, from the member's own folder) resolved without touching the disk"""
    if target.startswith("/") or "\\" in target or "\x00" in target or not target:
        return False
    here = parts[:-1]
    for p in target.split("/"):
        if p in ("", "."):
            continue
        if p == "..":
            if len(here) <= 1:      # would leave the top folder
                return False
            here.pop()
        else:
            here.append(p)
    return len(here) >= 1 and here[0] == top


def safe_extract(archive, dest, top, max_total, fmt="tar.xz", max_members=MAX_MEMBERS):
    """unpack `archive` into `dest` (an empty folder): everything under `top`/ only; regular files,
    folders and symlinks that stay in the tree; no devices, fifos, hard links, setuid/setgid/sticky,
    duplicates, too many members or too many bytes. Files are written 0755 or 0644.
    Raises UpdateError(EX_VERIFY); the caller deletes `dest`."""
    zproc = None
    try:
        if fmt == "tar.zst":
            try:
                zproc = subprocess.Popen(["zstd", "-dc", "--", archive], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            except OSError:
                raise UpdateError("zstd isn't installed: can't unpack a .tar.zst", EX_SMOKE)
            tf = tarfile.open(fileobj=zproc.stdout, mode="r|")
        else:
            tf = tarfile.open(archive, mode="r:xz" if fmt == "tar.xz" else "r:*")
    except (tarfile.TarError, OSError, EOFError) as e:
        raise UpdateError("the archive can't be read: %s" % e, EX_VERIFY)
    seen, total, n = set(), 0, 0
    root = os.path.realpath(dest)
    try:
        for m in tf:
            n += 1
            if n > max_members:
                raise UpdateError("the archive has too many files", EX_VERIFY)
            parts = _clean_member_name(m.name, top)
            rel = "/".join(parts)
            if rel in seen:
                raise UpdateError("the archive has %r twice" % rel, EX_VERIFY)
            seen.add(rel)
            if m.mode & (stat.S_ISUID | stat.S_ISGID | stat.S_ISVTX):
                raise UpdateError("the archive has a setuid/setgid/sticky file: %r" % rel, EX_VERIFY)
            target = os.path.join(root, *parts)
            # (every folder above must be one we made: a symlink in the way would send the file elsewhere)
            parent = os.path.dirname(target)
            if os.path.realpath(parent) != parent and not os.path.realpath(parent).startswith(root + os.sep) and os.path.realpath(parent) != root:
                raise UpdateError("unsafe path in the archive: %r" % rel, EX_VERIFY)
            if m.isdir():
                os.makedirs(target, mode=0o755, exist_ok=True)
                os.chmod(target, 0o755)
            elif m.isreg():
                total += m.size
                if total > max_total:
                    raise UpdateError("the archive unpacks to more than allowed", EX_VERIFY)
                os.makedirs(parent, mode=0o755, exist_ok=True)
                if os.path.islink(parent):
                    raise UpdateError("unsafe path in the archive: %r" % rel, EX_VERIFY)
                src = tf.extractfile(m)
                fd = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0), 0o600)
                with os.fdopen(fd, "wb") as out:
                    shutil.copyfileobj(src, out)
                os.chmod(target, 0o755 if m.mode & 0o111 else 0o644)
            elif m.issym():
                if not _link_stays_inside(parts, m.linkname, top):
                    raise UpdateError("the archive has a symlink that leaves its folder: %r -> %r" % (rel, m.linkname), EX_VERIFY)
                os.makedirs(parent, mode=0o755, exist_ok=True)
                os.symlink(m.linkname, target)
            else:
                raise UpdateError("the archive has a member that is not a file, folder or link: %r" % rel, EX_VERIFY)
    except (tarfile.TarError, OSError, EOFError) as e:
        raise UpdateError("the archive can't be unpacked: %s" % e, EX_VERIFY)
    finally:
        with contextlib.suppress(Exception):
            tf.close()
        if zproc is not None:
            with contextlib.suppress(Exception):
                zproc.stdout.close()
                zproc.wait(timeout=5)
    tree = os.path.join(root, top)
    if not os.path.isdir(tree):
        raise UpdateError("the archive has no %s/ folder" % top, EX_VERIFY)
    # (symlinks checked once more on the disk, now that every target exists)
    for dirpath, dirs, files in os.walk(tree):
        for name in dirs + files:
            f = os.path.join(dirpath, name)
            if os.path.islink(f):
                r = os.path.realpath(f)
                if r != tree and not r.startswith(tree + os.sep):
                    raise UpdateError("the archive has a symlink that leaves its folder: %s" % os.path.relpath(f, tree), EX_VERIFY)
    return tree


def write_file_hashes(tree):
    """FILES.sha256 (sha256sum's format, every regular file but itself), written at install"""
    lines = []
    for dirpath, dirs, files in os.walk(tree):
        dirs.sort()
        for name in sorted(files):
            f = os.path.join(dirpath, name)
            rel = os.path.relpath(f, tree)
            if rel == "FILES.sha256" or os.path.islink(f):
                continue
            lines.append("%s  %s\n" % (sha256_file(f), rel))
    with open(os.path.join(tree, "FILES.sha256"), "w", encoding="utf-8") as fh:
        fh.writelines(lines)


def verify_file_hashes(tree):
    """files that differ from or are missing against FILES.sha256 (status --verify)"""
    bad = []
    try:
        with open(os.path.join(tree, "FILES.sha256"), encoding="utf-8") as fh:
            for line in fh:
                digest, _, rel = line.rstrip("\n").partition("  ")
                f = os.path.join(tree, rel)
                try:
                    if not os.path.isfile(f) or sha256_file(f) != digest:
                        bad.append(rel)
                except OSError:
                    bad.append(rel)
    except OSError:
        return ["FILES.sha256"]
    return bad


def relocate(tree, real):
    """the build's placeholder prefix replaced by this version's real folder (see PLACEHOLDER)"""
    old = PLACEHOLDER.encode()
    new = real.encode()
    if len(new) >= len(old):
        raise UpdateError("the install folder's path is too long (%d characters)" % len(new), EX_REFUSED)
    for dirpath, _dirs, files in os.walk(tree):
        for name in files:
            f = os.path.join(dirpath, name)
            if os.path.islink(f) or name == "FILES.sha256":
                continue
            try:
                with open(f, "rb") as fh:
                    data = fh.read()
            except OSError:
                continue
            if old not in data:
                continue
            if data[:2] == b"#!" or b"\x00" not in data[:4096]:
                out = data.replace(old, new)          # text: a plain replace
            else:
                # (a program: the C string holding the prefix is rewritten in place, NUL padded)
                out = bytearray(data)
                i = 0
                while True:
                    i = out.find(old, i)
                    if i < 0:
                        break
                    j = out.index(b"\x00", i)
                    rest = bytes(out[i + len(old):j])
                    repl = new + rest
                    if len(repl) > j - i:
                        raise UpdateError("relocation doesn't fit in %s" % name, EX_REFUSED)
                    out[i:j] = repl + b"\x00" * ((j - i) - len(repl))
                    i = j
                out = bytes(out)
            mode = os.stat(f).st_mode & 0o777
            tmp = f + ".reloc"
            with open(tmp, "wb") as fh:
                fh.write(out)
            os.chmod(tmp, mode)
            os.replace(tmp, f)


# --- smoke tests ------------------------------------------------------------------------------

def clean_env():
    env = {k: v for k, v in os.environ.items() if k not in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "UMBRIEL_SOCKET", "DISPLAY")}
    env["LC_ALL"] = "C"
    return env


def run_capture(argv, timeout=SMOKE_TIMEOUT):
    """(returncode, text) of a command run with the sanitised environment; (None, why) if it couldn't run"""
    try:
        r = subprocess.run(argv, capture_output=True, text=True, timeout=timeout, env=clean_env(), stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        return None, "timed out after %s s" % timeout
    except OSError as e:
        return None, str(e)
    return r.returncode, (r.stdout or "") + (r.stderr or "")


def smoke_test(tree, version, config_toml, runner=run_capture):
    """('ok' | 'config', message): the version answers, no library is missing, the user's config is accepted.
    'config' means only the config check failed (installed, not switched). Raises UpdateError(EX_SMOKE) otherwise."""
    exe = os.path.join(tree, "bin", "umbriel")
    if not os.path.isfile(exe) or not os.access(exe, os.X_OK):
        raise UpdateError("the release has no bin/umbriel", EX_SMOKE)
    rc, out = runner([exe, "--version"])
    if rc != 0 or version not in out:
        raise UpdateError("bin/umbriel --version didn't say %s (%s)" % (version, (out or "no answer").strip()[:200]), EX_SMOKE)
    rc, out = runner(["ldd", exe])
    missing = [l.split("=>")[0].strip() for l in (out or "").splitlines() if "not found" in l]
    if missing:
        raise UpdateError("libraries Umbriel needs are missing on this system: %s" % ", ".join(missing), EX_SMOKE)
    if os.path.isfile(config_toml):
        rc, out = runner([exe, "config", "validate", "-c", config_toml, "--json"], 10)
        if rc != 0:
            return "config", "this Umbriel rejects your config.toml: %s" % ((out or "").strip()[:400] or "no reason given")
    return "ok", ""


# --- install, switch, rollback ----------------------------------------------------------------

def _symlink_atomic(link, target):
    """`link` made to point at the relative `target`, replacing what's there in one rename(2)"""
    tmp = link + ".new"
    with contextlib.suppress(OSError):
        os.unlink(tmp)
    os.symlink(target, tmp)
    os.replace(tmp, link)


def switch(p, version):
    """current -> versions/<version>; previous -> what current was (a no-op for previous when it's the same)"""
    if not os.path.isdir(os.path.join(p.versions, version)):
        raise UpdateError("Umbriel %s isn't installed" % version)
    was = link_target_version(p.current)
    _symlink_atomic(p.current, os.path.join("versions", version))
    if was and was != version:
        _symlink_atomic(p.previous, os.path.join("versions", was))
    return was


def installed_versions(p):
    try:
        return sorted((v for v in os.listdir(p.versions) if not v.startswith(".") and os.path.isdir(os.path.join(p.versions, v)) and _safe_version(v)), key=vkey)
    except OSError:
        return []


def _safe_version(v):
    try:
        vkey(v)
        return True
    except ValueError:
        return False


def prune(p, st, running=None):
    """keep current, previous, pinned, the one running and the newest failed; the rest go"""
    keep = {link_target_version(p.current), link_target_version(p.previous), running, st.get("installed")} | set(st.get("pinned", []))
    for v in installed_versions(p):
        if v not in keep:
            shutil.rmtree(os.path.join(p.versions, v), ignore_errors=True)


def running_version(p):
    """the version of the compositor running now (its /proc/<pid>/exe), when UMBRIEL_SOCKET names it"""
    sock = os.environ.get("UMBRIEL_SOCKET")
    if not sock or not os.path.exists(sock):
        return None
    try:
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.settimeout(1)
        s.connect(sock)
        cred = s.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, struct.calcsize("3i"))
        pid = struct.unpack("3i", cred)[0]
        s.close()
        exe = os.readlink("/proc/%d/exe" % pid).replace(" (deleted)", "")
    except (OSError, struct.error):
        return None
    m = re.search(r"/versions/([^/]+)/bin/", exe)
    return m.group(1) if m else None


def make_shims(p):
    """~/.local/bin/umbriel and start-umbriel as symlinks into current/ (one that's someone else's is left alone)"""
    notes = []
    os.makedirs(p.shim_dir, exist_ok=True)
    for name in ("umbriel", "start-umbriel"):
        link = os.path.join(p.shim_dir, name)
        target = os.path.relpath(os.path.join(p.current, "bin", name), p.shim_dir)
        if os.path.islink(link):
            cur = os.readlink(link)
            if os.path.normpath(os.path.join(p.shim_dir, cur)) != os.path.normpath(os.path.join(p.shim_dir, target)) and "parallax/umbriel" not in cur:
                notes.append("%s is a link of yours: left alone" % link)
                continue
            _symlink_atomic(link, target)
        elif os.path.exists(link):
            notes.append("%s exists and isn't Parallax's: left alone" % link)
        else:
            _symlink_atomic(link, target)
    return notes


def active_root(p):
    if os.path.isfile(os.path.join(p.current, "bin", "umbriel")):
        return "user"
    if os.path.isfile(os.path.join(p.baseline, "current", "bin", "umbriel")):
        return "opt"
    return "path" if shutil.which("umbriel") else "none"


# --- status.json ------------------------------------------------------------------------------

def compute_status(p, st, state=None, notes="", problem=None, channel=None, extra=None):
    installed = link_target_version(p.current)
    running = running_version(p)
    available = st.get("available")
    if state is None:
        if installed is None:
            state = "not-installed"
        elif st.get("last_result") in ("auto-rolled-back", "verify-failed", "offline", "no-release-url"):
            state = st["last_result"]
        elif running and running != installed:
            state = "restart-needed"
        elif st.get("last_result") == "ready" and available and newer(available, installed) and os.path.isdir(os.path.join(p.versions, available)):
            state = "ready"
        elif available and newer(available, installed):
            state = "update-available"
        else:
            state = "up-to-date"
    s = {"schema": 1, "checked": st.get("last_check"), "channel": channel or st.get("channel", DEFAULT_CHANNEL), "installed": installed,
         "previous": link_target_version(p.previous), "running": running, "available": available,
         "needs_restart": bool(installed and running and running != installed), "root": active_root(p), "state": state,
         "notes": notes or st.get("notes", ""), "problem": problem}
    if extra:
        s.update(extra)
    return s


def write_status(p, st, **kw):
    s = compute_status(p, st, **kw)
    atomic_write(p.status_file, json.dumps(s, indent=2) + "\n")
    return s


# --- the commands -----------------------------------------------------------------------------

class Ctx:
    """everything a command touches that a test wants to replace"""
    def __init__(self, paths=None, fetch=curl_fetch, verify=gpgv_verify, runner=run_capture, arch=None, libc=None, pversion=None,
                 config=None, out=None, err=None, ask=None):
        self.p = paths or Paths()
        self.fetch, self.verify, self.runner = fetch, verify, runner
        self.arch = arch or platform.machine()
        self.libc = libc if libc is not None else libc_version()
        self.pversion = pversion or parallax_version()
        self.config = config if config is not None else read_config()
        self.out = out or sys.stdout
        self.err = err or sys.stderr
        self.ask = ask or (lambda q: input(q))

    def say(self, text=""):
        print(text, file=self.out)

    def warn(self, text):
        print(text, file=self.err)


def fetch_manifest(ctx, st):
    """(manifest, raw) from the release folder: downloaded, its signature verified, its serial not lower than the last one seen"""
    url = ctx.config.get("release_url", "").rstrip("/")
    if not url:
        raise UpdateError("No release address is set. Put `release_url = https://…` in /etc/parallax/umbriel.conf or "
                          "~/.config/parallax/umbriel.conf (or set PARALLAX_UMBRIEL_RELEASE_URL): Parallax doesn't call anybody's server by itself.", EX_OFFLINE)
    p = ctx.p
    shutil.rmtree(p.staging, ignore_errors=True)
    os.makedirs(p.staging, mode=0o700)
    mpath, spath = os.path.join(p.staging, "manifest.json"), os.path.join(p.staging, "manifest.json.sig")
    ctx.fetch(url + "/manifest.json", mpath, MAX_MANIFEST)
    ctx.fetch(url + "/manifest.json.sig", spath, 64 * 1024)
    ctx.verify(mpath, spath)
    with open(mpath, "rb") as f:
        raw = f.read()
    m = parse_manifest(raw)
    if m["serial"] < st.get("last_serial", 0):
        raise UpdateError("the release list is older (serial %d) than one already seen (%d): refused" % (m["serial"], st["last_serial"]), EX_VERIFY)
    return m, raw


def _record_check(ctx, st, m, channel, rel):
    st["last_serial"] = max(st.get("last_serial", 0), m["serial"])
    st["last_check"] = now_iso()
    st["channel"] = channel
    st["available"] = rel["version"] if rel else None
    st["notes"] = (rel or {}).get("notes", "")


def cmd_check(ctx, channel=None, as_json=False, quiet=False):
    p = ctx.p
    channel = channel or ctx.config.get("channel", DEFAULT_CHANNEL)
    os.makedirs(p.home, exist_ok=True)
    try:
        with locked(p):
            st = load_state(p)
            try:
                m, _ = fetch_manifest(ctx, st)
            except UpdateError as e:
                result = {EX_VERIFY: "verify-failed", EX_OFFLINE: "offline"}.get(e.code, "offline")
                if "No release address" in str(e):
                    result = "no-release-url"
                st["last_check"] = now_iso()
                st["last_result"] = result
                save_state(p, st)
                write_status(p, st, state=result, problem=str(e), channel=channel)
                raise
            installed = link_target_version(p.current)
            rel, skipped = pick_release(m, channel, ctx.pversion)
            _record_check(ctx, st, m, channel, rel)
            code = EX_OK
            if rel and rel["artifacts"] and pick_artifact(rel, ctx.arch, ctx.libc) is None:
                st["last_result"] = "no-artifact"
                code = EX_OFFLINE
                msg = "Umbriel %s has no file for this computer (%s, glibc %s)" % (rel["version"], ctx.arch, ctx.libc or "?")
            elif rel and (installed is None or newer(rel["version"], installed)):
                st["last_result"] = "update-available"
                code = EX_AVAILABLE
                msg = "Umbriel %s is available%s" % (rel["version"], " (you have %s)" % installed if installed else "")
            else:
                st["last_result"] = "up-to-date"
                msg = "Umbriel is up to date (%s)" % (installed or "nothing installed")
                if skipped:
                    msg += "; " + "; ".join(skipped)
            # (an installed version that's been withdrawn: strongly advised)
            note = None
            for r in m["releases"]:
                if installed and r["version"] == installed and r["revoked"]:
                    note = "Umbriel %s has been withdrawn: updating is strongly advised" % installed
            save_state(p, st)
            s = write_status(p, st, channel=channel, problem=note)
            shutil.rmtree(p.staging, ignore_errors=True)
            if as_json:
                ctx.say(json.dumps(s, indent=2))
            elif not quiet:
                ctx.say(msg)
                if note:
                    ctx.say(note)
            return code
    except UpdateError as e:
        if not quiet:
            ctx.warn(str(e))
        return e.code


def cmd_update(ctx, version=None, channel=None, force=False, no_switch=False, yes=False):
    p = ctx.p
    channel = channel or ctx.config.get("channel", DEFAULT_CHANNEL)
    os.makedirs(p.home, exist_ok=True)
    try:
        with locked(p):
            st = load_state(p)
            try:
                m, _ = fetch_manifest(ctx, st)
            except UpdateError as e:
                st["last_check"] = now_iso()
                st["last_result"] = {EX_VERIFY: "verify-failed"}.get(e.code, "no-release-url" if "No release address" in str(e) else "offline")
                save_state(p, st)
                write_status(p, st, state=st["last_result"], problem=str(e), channel=channel)
                raise
            rel, skipped = pick_release(m, channel, ctx.pversion, version=version, force=force)
            if rel is None:
                for s in skipped:
                    ctx.say(s)
                _record_check(ctx, st, m, channel, None)
                st["last_result"] = "up-to-date"
                save_state(p, st)
                write_status(p, st, channel=channel)
                ctx.say("There is no Umbriel release for this Parallax on the %s channel." % channel)
                return EX_OK
            if version and not force and not in_range(rel["version"], UMBRIEL_COMPAT):
                raise UpdateError("Umbriel %s is outside what this Parallax drives (%s); --force installs it anyway" % (rel["version"], UMBRIEL_COMPAT))
            if version and not in_range(ctx.pversion, rel.get("requires_parallax", "")) and not force:
                raise UpdateError("Umbriel %s needs Parallax %s (this is %s)" % (rel["version"], rel.get("requires_parallax"), ctx.pversion))
            v = rel["version"]
            _record_check(ctx, st, m, channel, rel)
            installed = link_target_version(p.current)
            on_disk = os.path.isdir(os.path.join(p.versions, v))
            if installed == v and not version:
                st["last_result"] = "up-to-date"
                save_state(p, st)
                write_status(p, st, channel=channel)
                ctx.say("Umbriel is up to date (%s)." % v)
                return EX_OK
            art = pick_artifact(rel, ctx.arch, ctx.libc)
            if art is None:
                raise UpdateError("Umbriel %s has no file for this computer (%s, glibc %s)" % (v, ctx.arch, ctx.libc or "?"), EX_OFFLINE)
            switched = False
            if not on_disk:
                install_release(ctx, st, rel, art, force)
            msg = ""
            if installed != v:
                msg = _decide_switch(ctx, st, v, installed, no_switch, yes, force)
            switched = link_target_version(p.current) == v
            if switched:
                prune(p, st, running_version(p))
            save_state(p, st)
            s = write_status(p, st, channel=channel)
            if msg:
                ctx.say(msg)
            if s.get("state") == "restart-needed" or (switched and installed):
                ctx.say("Umbriel %s is installed. Log out and in to use it (Parallax never restarts your session by itself)." % v)
            elif switched:
                ctx.say("Umbriel %s is installed." % v)
            shutil.rmtree(p.staging, ignore_errors=True)
            return EX_OK if (switched or no_switch) else EX_REFUSED
    except UpdateError as e:
        ctx.warn(str(e))
        return e.code


def install_release(ctx, st, rel, art, force):
    """download, check, unpack, smoke test and move into versions/ (nothing of the old install touched before the move)"""
    p = ctx.p
    v = rel["version"]
    need = art["size"] * 3
    os.makedirs(p.staging, exist_ok=True)
    free = shutil.disk_usage(p.staging).free
    if free < need:
        raise UpdateError("not enough free space (%d MB needed)" % (need >> 20), EX_OFFLINE)
    base = ctx.config["release_url"].rstrip("/")
    archive = os.path.join(p.staging, "artifact." + art["format"])
    ctx.say("Downloading Umbriel %s (%d MB)…" % (v, art["size"] >> 20))
    ctx.fetch(base + "/" + art["url"], archive, art["size"])
    try:
        if os.path.getsize(archive) != art["size"] or sha256_file(archive) != art["sha256"]:
            raise UpdateError("the download doesn't match the signed size and sha256: deleted", EX_VERIFY)
    except OSError as e:
        raise UpdateError("the download is missing: %s" % e, EX_OFFLINE)
    top = "umbriel-" + v
    unpack = os.path.join(p.staging, "unpack")
    shutil.rmtree(unpack, ignore_errors=True)
    os.makedirs(unpack, mode=0o700)
    try:
        tree = safe_extract(archive, unpack, top, art["size"] * EXTRACT_FACTOR, art["format"])
    except UpdateError:
        shutil.rmtree(p.staging, ignore_errors=True)
        raise
    final = os.path.join(p.versions, v)
    os.makedirs(p.versions, exist_ok=True)
    # (relocated to the path it will live at, then tested where it is)
    try:
        relocate(tree, os.path.abspath(final))
        with open(os.path.join(tree, "RELEASE.json"), "w", encoding="utf-8") as f:
            json.dump({"version": v, "released": rel.get("released"), "channel": rel.get("channel"), "artifact": art, "installed": now_iso(),
                       "notes": rel.get("notes", ""), "serial": st.get("last_serial")}, f, indent=2)
        write_file_hashes(tree)
        # (the smoke test needs the final path: the program has it inside; a move comes first, undone if it fails)
        stash = None
        if os.path.exists(final):
            stash = final + ".old"
            shutil.rmtree(stash, ignore_errors=True)
            os.rename(final, stash)
        os.rename(tree, final)
        try:
            outcome, why = smoke_test(final, v, p.config_toml, ctx.runner)
        except UpdateError:
            shutil.rmtree(final, ignore_errors=True)
            if stash:
                os.rename(stash, final)
            raise
        if stash:
            shutil.rmtree(stash, ignore_errors=True)
    finally:
        shutil.rmtree(unpack, ignore_errors=True)
        with contextlib.suppress(OSError):
            os.unlink(archive)
    st["installed_pending_config"] = v if outcome == "config" else None
    st["config_problem"] = why if outcome == "config" else None
    if st.get("installed") is None:
        st["installed"] = None


def _decide_switch(ctx, st, v, installed, no_switch, yes, force):
    p = ctx.p
    if no_switch:
        st["last_result"] = "ready"
        return "Umbriel %s is installed but not switched to (--no-switch): parallax umbriel update --version %s switches." % (v, v)
    if st.get("installed_pending_config") == v and not force:
        st["last_result"] = "ready"
        return ("Umbriel %s is installed but not switched to: %s\nFix the config, or `parallax umbriel update --version %s --force` to switch anyway."
                % (v, st.get("config_problem"), v))
    if installed and not yes:
        try:
            answer = ctx.ask("Switch to Umbriel %s (you have %s)? It starts at your next login. [y/N] " % (v, installed))
        except EOFError:
            answer = ""
        if answer.strip().lower() not in ("y", "yes"):
            st["last_result"] = "ready"
            return "Umbriel %s is installed, not switched to." % v
    was = switch(p, v)
    st["previous"] = was
    st["installed"] = v
    st["failed"] = [f for f in st.get("failed", []) if f != v]
    st["last_result"] = "restart-needed" if running_version(p) not in (None, v) else "up-to-date"
    st["available"] = None if not newer(st.get("available") or "0.0.0", v) else st["available"]
    # (probation: its first starts are watched, see session-record)
    st["probation"] = {"version": v, "since": now_iso(), "bad_starts": 0} if was else None
    for note in make_shims(p):
        ctx.say(note)
    return ""


def cmd_rollback(ctx, to=None):
    p = ctx.p
    try:
        with locked(p):
            st = load_state(p)
            cur = link_target_version(p.current)
            target = to.lstrip("v") if to else link_target_version(p.previous)
            if not target or target == cur:
                ctx.warn("There is nothing to roll back to." if not to else "Umbriel %s is the one in use." % to)
                return EX_REFUSED
            if not os.path.isdir(os.path.join(p.versions, target)):
                ctx.warn("Umbriel %s isn't installed here (installed: %s)." % (target, ", ".join(installed_versions(p)) or "none"))
                return EX_REFUSED
            was = switch(p, target)
            # (the two swap: a second rollback undoes this one)
            if was:
                _symlink_atomic(p.previous, os.path.join("versions", was))
            st["installed"], st["previous"] = target, was
            if was and was not in st["failed"]:
                st["failed"].append(was)
            st["probation"] = None
            st["last_result"] = "rolled-back"
            save_state(p, st)
            write_status(p, st, state="restart-needed" if running_version(p) not in (None, target) else "up-to-date")
            ctx.say("Umbriel is back at %s (was %s). Log out and in to use it. Your Umbriel config is untouched." % (target, was))
            return EX_OK
    except UpdateError as e:
        ctx.warn(str(e))
        return e.code


def cmd_status(ctx, as_json=False, verify=False):
    p = ctx.p
    st = load_state(p)
    s = compute_status(p, st)
    bad = []
    if verify:
        cur = os.path.join(p.current)
        bad = verify_file_hashes(cur) if os.path.isdir(cur) else ["no current version"]
        s["verify"] = {"ok": not bad, "changed": bad}
    if as_json:
        ctx.say(json.dumps(s, indent=2))
        return EX_OK
    ctx.say("installed: %s%s" % (s["installed"] or "none", "  (%s root)" % s["root"] if s["root"] not in ("user", "none") else ""))
    ctx.say("previous:  %s" % (s["previous"] or "none"))
    ctx.say("running:   %s" % (s["running"] or "unknown"))
    ctx.say("channel:   %s" % s["channel"])
    ctx.say("available: %s" % (s["available"] or "nothing known"))
    ctx.say("last check: %s (%s)" % (st.get("last_check") or "never", st.get("last_result") or "-"))
    if st.get("failed"):
        ctx.say("failed:    %s" % ", ".join(st["failed"]))
    if st.get("probation"):
        ctx.say("probation: %s since %s (%d bad starts)" % (st["probation"]["version"], st["probation"]["since"], st["probation"]["bad_starts"]))
    if s["needs_restart"]:
        ctx.say("A newer Umbriel is installed than the one running: log out and in.")
    if verify:
        ctx.say("files:     %s" % ("all as installed" if not bad else "CHANGED: " + ", ".join(bad[:10])))
    return EX_OK


def cmd_session_pick(ctx):
    """prints the umbriel folder `parallax session` should start (…/bin holds start-umbriel):
    `current`, unless it has failed twice in a row within its probation, then `previous` (and says so)"""
    p = ctx.p
    cur = os.path.join(p.current, "bin")
    try:
        with locked(p, wait=3):
            st = load_state(p)
            pr = st.get("probation")
            prev = link_target_version(p.previous)
            if pr and pr.get("bad_starts", 0) >= PROBATION_STARTS and prev and os.path.isdir(os.path.join(p.versions, prev)):
                bad = pr["version"]
                switch(p, prev)
                _symlink_atomic(p.previous, os.path.join("versions", bad))
                st["installed"], st["previous"] = prev, bad
                if bad not in st["failed"]:
                    st["failed"].append(bad)
                st["probation"] = None
                st["last_result"] = "auto-rolled-back"
                save_state(p, st)
                write_status(p, st, state="auto-rolled-back", problem="Umbriel %s failed to start twice in a row: Umbriel %s is used again" % (bad, prev))
                print("parallax: Umbriel %s exited at once twice; starting %s again" % (bad, prev), file=ctx.err)
    except UpdateError:
        pass
    if os.path.isdir(cur):
        ctx.say(cur)
        return EX_OK
    return EX_REFUSED


def cmd_session_record(ctx, version, code, seconds):
    """a start of Umbriel ended: a non-zero exit within PROBATION_SECS counts against the version on probation; living longer clears it"""
    p = ctx.p
    try:
        with locked(p, wait=3):
            st = load_state(p)
            pr = st.get("probation")
            if not pr or pr.get("version") != version:
                return EX_OK
            if seconds >= PROBATION_SECS:
                st["probation"] = None
            elif code != 0:
                pr["bad_starts"] = pr.get("bad_starts", 0) + 1
            else:
                pr["bad_starts"] = 0
            save_state(p, st)
    except UpdateError:
        pass
    return EX_OK


# --- command line -----------------------------------------------------------------------------

def main(argv=None, ctx=None):
    ap = argparse.ArgumentParser(prog="parallax umbriel", description="Umbriel, installed and kept up to date by Parallax")
    sub = ap.add_subparsers(dest="cmd")
    c = sub.add_parser("check")
    c.add_argument("--channel")
    c.add_argument("--json", action="store_true")
    c.add_argument("--quiet", action="store_true")
    u = sub.add_parser("update")
    u.add_argument("--version")
    u.add_argument("--channel")
    u.add_argument("--force", action="store_true")
    u.add_argument("--no-switch", action="store_true")
    u.add_argument("--yes", action="store_true")
    r = sub.add_parser("rollback")
    r.add_argument("--to")
    s = sub.add_parser("status")
    s.add_argument("--json", action="store_true")
    s.add_argument("--verify", action="store_true")
    sub.add_parser("session-pick")
    sr = sub.add_parser("session-record")
    sr.add_argument("version")
    sr.add_argument("code", type=int)
    sr.add_argument("seconds", type=float)
    a = ap.parse_args(argv)
    ctx = ctx or Ctx()
    if a.cmd == "check":
        return cmd_check(ctx, a.channel, a.json, a.quiet)
    if a.cmd == "update":
        return cmd_update(ctx, a.version, a.channel, a.force, a.no_switch, a.yes)
    if a.cmd == "rollback":
        return cmd_rollback(ctx, a.to)
    if a.cmd == "status":
        return cmd_status(ctx, a.json, a.verify)
    if a.cmd == "session-pick":
        return cmd_session_pick(ctx)
    if a.cmd == "session-record":
        return cmd_session_record(ctx, a.version, a.code, a.seconds)
    ap.print_help(sys.stderr)
    return EX_REFUSED


if __name__ == "__main__":
    sys.exit(main())
