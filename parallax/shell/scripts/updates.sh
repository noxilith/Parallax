#!/bin/sh
# Parallax's updater, for Settings → About, the update notification and the bar's update icon.
#   updates.sh check DIR    what's new, one change per line (nothing: up to date). The first line
#                           is "@<version> <commit>" of what the checkout's upstream has. A change's line is its
#                           title, then (when it has one) a tab and the rest of its description,
#                           its line breaks written \n (and a backslash \\)
#   updates.sh update DIR   bring it up to date (run in a terminal: it may ask for your password
#                           when a new package is needed), then restart the shell
# DIR is the shell folder. In a git checkout (development) that's git fetch / pull --ff-only
# (only when the branch tracks something). Installed copies have no update source: see the end.
dir="$2"

# commits' messages (GitHub's compare JSON on stdin, or with "raw" git's NUL-separated ones) →
# one line each: the title (cut at 200), and a tab and the rest of it when there's more
changes='import json,sys
def line(m):
    m = m.strip()
    if not m: return
    t, _, b = m.partition("\n")
    t = t if len(t) <= 200 else t[:199].rstrip() + "\u2026"
    b = b.strip()
    print(t + ("\t" + b.replace("\\", "\\\\").replace("\t", " ").replace("\n", "\\n") if b else ""))
try:
    if sys.argv[1:] == ["raw"]:
        for m in sys.stdin.read().split("\0"): line(m)
    else:
        for c in json.load(sys.stdin).get("commits", []): line(c["commit"]["message"])
except Exception: pass'

# a git checkout: plain git
if git -C "$dir" rev-parse --git-dir >/dev/null 2>&1; then
    case "$1" in
        check)
            git -C "$dir" rev-parse -q --verify '@{u}' >/dev/null 2>&1 || exit 0   # (tracks nothing: nothing to compare with)
            git -C "$dir" fetch -q 2>/dev/null || exit 2                # (unreachable: the last answer stands, #924)
            n=$(git -C "$dir" rev-list --count HEAD..@{u} 2>/dev/null) && [ "$n" = 0 ] && exit 0   # (up to date)
            [ "${n:-0}" -gt 0 ] && echo "@git $(git -C "$dir" rev-parse --short @{u})" && git -C "$dir" log -z --format=%B HEAD..@{u} 2>/dev/null | python3 -c "$changes" raw
            ;;
        update) git -C "$dir" pull --ff-only && exec "$dir/../bin/parallax" restart ;;
    esac
    exit
fi

# Installed (not a git checkout): there is no update source configured. Parallax's own installer
# pulled from GitHub here (apolloKapa/monolith); that is gone from this fork, so a copy of this
# shell is updated by whatever installed it (the distro's package, or `parallax install --update`
# from a newer tree). Umbriel has its own updater (docs/UMBRIEL_UPDATER.md).
case "$1" in
    check) exit 0 ;;                                   # (nothing to compare with: up to date)
    update) exec "$dir/../bin/parallax" install --update ;;
esac
