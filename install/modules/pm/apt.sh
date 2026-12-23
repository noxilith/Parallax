#!/usr/bin/env bash
# apt engine: a Debian (or a distro made from Debian) that still has apt. SingularitySYS has none; it
# uses forge.sh. This is the old apt code of the installer, unchanged apart from the names (the rest
# is in deb.sh). Not used by Parallax's own distro.

DEB_ENGINE=apt
DEB_INSTALL_CMD="sudo apt install"
DEB_REFRESH_CMD="sudo apt update"
DEB_UPGRADE_CMD="apt upgrade"
DEB_FIX_CMD="sudo dpkg --configure -a"

# every name in the map asked for at once (apt-cache takes as long for one as for all).
# "(none)" is a name that only other packages provide or ask for
deb_policy_read() {
    local n c
    while read -r n c; do DEB_AVAIL["$n"]=$c; done < <(LC_ALL=C apt-cache policy "$@" 2>/dev/null \
        | awk '/^[^ ].*:$/ { n = $1; sub(/:$/, "", n) } /^  Candidate:/ { print n, ($2 == "(none)" ? 0 : 1) }')
}
deb_lists_here() { compgen -G '/var/lib/apt/lists/*_Packages*' >/dev/null; }

# apt-get as root, no questions: a settings file you changed stays yours, nothing only recommended is
# brought in, no package is taken out, and another program at the packages is waited for
APT_OPTS=(-y -o DPkg::Lock::Timeout=300 -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold
    -o APT::Install-Recommends=false -o Dpkg::Use-Pty=false)
deb_run() {
    deb_wait || true
    sudo env "${DEB_ENV[@]}" apt-get "${APT_OPTS[@]}" --no-remove "$@"
}
deb_upgrade_all() { deb_run --with-new-pkgs upgrade; }

# the package lists fetched anew. Their lock isn't one apt waits for by itself. 1: they couldn't be
deb_update() {
    local n log rc
    log="$(mktemp)" || return 1
    for n in 1 2 3 4 5 6 7 8 9 10 11 12; do
        sudo env LC_ALL=C apt-get update >"$log" 2>&1; rc=$?
        [ $rc -ne 0 ] && grep -q 'Could not get lock' "$log" || break
        [ $n -gt 1 ] || echo "  Another program is reading the package lists: waiting for it..."
        sleep 5
    done
    grep -E '^(E|W):' "$log" | sed 's/^/  /' | head -n 8
    rm -f "$log"
    deb_avail_forget
    return $rc
}

# would these go in without taking anything out? (a try that changes nothing.) DEB_WHY: why not
deb_try() {
    local out rc gone
    out="$(LC_ALL=C apt-get -s "${APT_OPTS[@]}" install "$@" 2>&1)"; rc=$?
    gone="$(sed -n 's/^Remv \([^ ]*\).*/\1/p' <<< "$out" | sort -u | tr '\n' ' ')"
    DEB_WHY=""
    if [ -n "$gone" ]; then DEB_WHY="it would take out: ${gone% }"; return 1; fi
    [ $rc -eq 0 ] && return 0
    DEB_WHY="$(sed -n -e 's/^E: //p' -e 's/^ \([^ ].* : .*\)/\1/p' <<< "$out" | head -n 2 | tr '\n' ' ')"
    return 1
}

# some installed packages miss what they need: apt does nothing before that's put right, and what it
# would do to do so is yours to see
deb_engine_whole() {
    local out
    out="$(LC_ALL=C apt-get -s -o APT::Install-Recommends=false install 2>&1)" && return 0
    grep -q 'Unmet dependencies' <<< "$out" || return 0
    sed -n '/unmet dependencies/,$p' <<< "$out" | head -n 8 >&2
    deb_stop "Some installed packages miss what they need, and apt installs nothing until that's put right. This shows what it would do and asks first; then run this again:
  sudo apt --fix-broken install"
}
