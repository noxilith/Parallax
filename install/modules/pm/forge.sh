#!/usr/bin/env bash
# forge engine: the package manager of SingularitySYS V2 (a Rust program that reads Debian's
# repositories and .deb files and runs the real dpkg; there is no apt there). Everything that is not
# about forge itself is in deb.sh. What forge does and does not do, as far as this file depends on it
# (forge's man page and docs/DESIGN.md):
#   - `forge update` refreshes the lists AND upgrades. There is no refresh-only command, so
#     `forge update --check` as root is used for that: it fetches the lists and then only reports.
#   - `forge list --all` prints "name version" for every package a repository has: one call answers
#     "is there a package of this name", where apt needs one `apt-cache policy` per batch.
#   - `forge install` may take a conflicting package out, and with --yes it does. The installer looks
#     at `forge --dry-run install` first (deb_try) and leaves out whatever would take another package out.
#   - forge does not wait for another forge or dpkg at the packages: it stops at once, naming it
#     ("another forge is running", "another program is installing packages"). deb_run and deb_update
#     wait and try again.
#   - Everything that changes the system needs root: `sudo forge ...`. Looking (list, policy, a dry
#     run) does not.

DEB_ENGINE=forge
DEB_INSTALL_CMD="sudo forge install"
DEB_REFRESH_CMD="sudo forge update"
DEB_UPGRADE_CMD="forge update"
DEB_FIX_CMD="sudo forge fix"

# what forge says when another program holds its lock (and dpkg's)
FORGE_BUSY_RE='another forge is running|another program is installing packages'

FORGE_LISTS_DIR="${FORGE_STATE_DIR:-/var/lib/forge}/lists"
deb_lists_here() { [ -d "$FORGE_LISTS_DIR" ] && [ -n "$(ls -A "$FORGE_LISTS_DIR" 2>/dev/null)" ]; }

# every package a repository has, at once (the names asked for are only marked absent when forge
# doesn't list them). `forge list --all` also lists name:arch of foreign architectures
deb_policy_read() {
    local n
    if [ "$DEB_ALL_READ" != true ]; then
        while read -r n _; do [ -n "$n" ] && DEB_AVAIL["$n"]=1; done < <(LC_ALL=C forge list --all 2>/dev/null)
        DEB_ALL_READ=true
    fi
    for n in "$@"; do [[ -v DEB_AVAIL["$n"] ]] || DEB_AVAIL["$n"]=0; done
}

# forge as root, no questions: a settings file you changed stays yours (--yes keeps the old one),
# nothing only recommended is brought in, and another program at the packages is waited for (forge
# gives up at once). The first word is forge's command: `deb_run install a b`
deb_run() {
    local n log rc
    deb_wait || true
    log="$(mktemp)" || return 1
    for n in 1 2 3 4 5 6 7 8 9 10 11 12; do
        sudo env "${DEB_ENV[@]}" forge --yes --no-recommends "$@" 2>&1 | tee "$log"
        rc=${PIPESTATUS[0]}
        [ $rc -ne 0 ] && grep -qE "$FORGE_BUSY_RE" "$log" || break
        [ $n -gt 1 ] || echo "  Another program is installing packages: waiting for it..."
        sleep 5
    done
    rm -f "$log"
    return $rc
}

# everything brought up to date (`forge update`: it takes nothing out; a new Debian release is only
# said, never taken without --release)
deb_upgrade_all() { deb_run update; }

# the package lists fetched anew: `forge update --check` as root fetches and then only reports (what
# is upgradable is not printed here). 1: a repository couldn't be fetched, or forge couldn't run
deb_update() {
    local n log rc=1
    log="$(mktemp)" || return 1
    for n in 1 2 3 4 5 6 7 8 9 10 11 12; do
        sudo env LC_ALL=C forge update --check >"$log" 2>&1; rc=$?
        grep -qE "$FORGE_BUSY_RE" "$log" || break
        [ $n -gt 1 ] || echo "  Another program is reading the package lists: waiting for it..."
        sleep 5
    done
    # (what went wrong: a repository that failed, one with no such release, forge's own error)
    grep -E '^  (FAILED|missing) |^forge: ' "$log" | sed -e 's/^  \(FAILED\|missing\) */  \1: /' -e 's/^forge: /  forge: /' | head -n 8
    grep -q '^  FAILED ' "$log" && rc=1
    rm -f "$log"
    deb_avail_forget
    return $rc
}

# would these go in without taking anything out? `forge --dry-run install` prints the plan and needs
# no root; "Will be removed (n):" lists what would go, a plan that can't be made is "forge: <why>"
deb_try() {
    local out rc gone
    out="$(LC_ALL=C forge --dry-run --no-recommends install "$@" 2>&1)"; rc=$?
    gone="$(awk '/^Will be removed \(/ { on = 1; next } /^[^ ]/ { on = 0 } on { print }' <<< "$out" \
        | tr ',' '\n' | awk 'NF { print $1 }' | sort -u | tr '\n' ' ')"
    DEB_WHY=""
    if [ -n "$gone" ]; then DEB_WHY="it would take out: ${gone% }"; return 1; fi
    [ $rc -eq 0 ] && return 0
    DEB_WHY="$(sed -n 's/^forge: //p' <<< "$out" | head -n 2 | tr '\n' ' ')"
    return 1
}

# forge itself stops, naming the packages and `forge fix`, when dpkg was interrupted; deb_whole did
# that already. Nothing else to check (there's no "unmet dependencies" state forge installs through)
deb_engine_whole() { return 0; }
