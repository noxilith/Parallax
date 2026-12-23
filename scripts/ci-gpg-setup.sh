#!/usr/bin/env bash
# For the release workflows: imports a release signing key that a job got in its environment into a
# private GNUPGHOME, checks that it is the key whose public half the package ships, and signs and
# verifies a test file with it, so a wrong secret or passphrase stops a job in its first minute and
# not after a build of an hour.
#
#   KEY=<armored secret key> PASS=<its passphrase, empty if none> \
#       scripts/ci-gpg-setup.sh PUBLIC_KEYRING          set up (what a job's step runs)
#   scripts/ci-gpg-setup.sh --clean                     remove the passphrase file (the end of the signing step)
#
# PUBLIC_KEYRING is the committed file (packaging/keyrings/parallax-release.gpg or umbriel-release.gpg):
# the secret key's primary fingerprint must be one of the keys in it. Needs gpg (and uses gpgv to
# check the test signature when it is installed).
#
# It writes GNUPGHOME and SIGN_KEYID to $GITHUB_ENV (when set) and prints the key id; it never
# prints the key or the passphrase. The passphrase goes to a file only this user can read (gpg's
# passphrase-file with loopback pinentry), never to a command line, and is removed by --clean.
set -euo pipefail

home="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/release-gnupg"

if [ "${1:-}" = "--clean" ]; then
    rm -f "$home/pass"
    exit 0
fi
ring="${1:?usage: ci-gpg-setup.sh PUBLIC_KEYRING}"
[ -f "$ring" ] || { echo "ci-gpg-setup: no keyring $ring" >&2; exit 1; }
[ -n "${KEY:-}" ] || { echo "ci-gpg-setup: the secret key is not set (the repository secret named in the workflow)" >&2; exit 1; }
command -v gpg >/dev/null || { echo "ci-gpg-setup: gpg is missing" >&2; exit 1; }

# a detached signature checked against a keyring file, as gpgv does (gpg with a private empty home
# where gpgv is not installed, as the updater does)
verify_sig() { # signature, file, keyring
    if command -v gpgv >/dev/null; then
        gpgv --keyring "$3" "$1" "$2"
    else
        local h rc
        h=$(mktemp -d); chmod 700 "$h"
        GNUPGHOME="$h" gpg --batch --no-default-keyring --keyring "$3" --verify "$1" "$2"
        rc=$?
        rm -rf "$h"
        return $rc
    fi
}

[ ! -e "$home" ] || { echo "ci-gpg-setup: $home exists already" >&2; exit 1; }
mkdir -p "$home" && chmod 700 "$home"
export GNUPGHOME="$home"
echo "allow-loopback-pinentry" > "$home/gpg-agent.conf"
printf 'pinentry-mode loopback\n' > "$home/gpg.conf"
printf '%s\n' "$KEY" | gpg --batch --quiet --import 2>/dev/null || { echo "ci-gpg-setup: the secret is not a key gpg can import" >&2; exit 1; }
# (output captured whole before it is cut: a reader that stops early would kill the writer with SIGPIPE under pipefail)
secret_list=$(gpg --batch --list-secret-keys --with-colons)
keyid=$(awk -F: '$1 == "fpr" { print $10; exit }' <<< "$secret_list")
[ -n "$keyid" ] || { echo "ci-gpg-setup: no secret key came out of the secret" >&2; exit 1; }
nsecret=$(grep -c '^sec:' <<< "$secret_list" || true)
[ "$nsecret" = 1 ] || { echo "ci-gpg-setup: the secret holds $nsecret keys; it must hold exactly one" >&2; exit 1; }

# the key must be one the shipped keyring trusts
ring_list=$(gpg --batch --show-keys --with-colons "$ring")
if ! grep -qx "$keyid" <<< "$(awk -F: '$1 == "fpr" { print $10 }' <<< "$ring_list")"; then
    echo "ci-gpg-setup: the secret key $keyid is not in $ring: a manifest signed with it would be refused by every client" >&2
    exit 1
fi

# the passphrase, for gpg only (empty is fine for a key without one)
( umask 077; printf '%s' "${PASS:-}" > "$home/pass" )
printf 'passphrase-file %s\n' "$home/pass" >> "$home/gpg.conf"

# sign and verify a test file the way a release is signed and checked
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
echo "signing test" > "$t/f"
gpg --batch --yes --no-tty --local-user "$keyid" --detach-sign --output "$t/f.sig" "$t/f" 2>/dev/null \
    || { echo "ci-gpg-setup: the key could not sign (wrong passphrase?)" >&2; rm -f "$home/pass"; exit 1; }
verify_sig "$t/f.sig" "$t/f" "$ring" 2>/dev/null \
    || { echo "ci-gpg-setup: the test signature does not verify against $ring" >&2; rm -f "$home/pass"; exit 1; }

echo "signing key $keyid is in $ring and signs"
if [ -n "${GITHUB_ENV:-}" ]; then
    { echo "GNUPGHOME=$home"; echo "SIGN_KEYID=$keyid"; } >> "$GITHUB_ENV"
fi
