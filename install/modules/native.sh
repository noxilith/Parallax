#!/usr/bin/env bash
# Monolith's shell (monolith/native/bar): one program, the only shell. Installed to
# ~/.local/bin/monolith-bar from a prebuilt binary given in MONOLITH_NATIVE_BIN (a path), else built
# here with cargo (a few minutes; Rust is installed for it). There is no download.

NATIVE_FLAG="${XDG_CONFIG_HOME:-$HOME/.config}/monolith/native"
NATIVE_BIN="$BIN_DIR/monolith-bar"
native_running() { pgrep -u "$(id -u)" -x monolith-bar >/dev/null 2>&1; }

# (a running copy keeps going on the old file: the new one goes next to it and is renamed over)
native_put() {
    local src="$1" tmp
    mkdir -p "$BIN_DIR"
    tmp="$(mktemp "$BIN_DIR/.monolith-bar.XXXXXX")" || return 1
    cp "$src" "$tmp" && chmod 755 "$tmp" && mv -f "$tmp" "$NATIVE_BIN" || { rm -f "$tmp"; return 1; }
}

# a prebuilt binary the packager gives (MONOLITH_NATIVE_BIN=/path/to/monolith-bar): it has to run
# here at all (0 or 1 are its answers to `check`, anything else is it failing). 1: none given or bad
native_prebuilt() {
    local bin="${MONOLITH_NATIVE_BIN:-}" rc
    [ -n "$bin" ] || return 1
    [ -x "$bin" ] || { echo -e "  ${C_RED:-}native shell:${RESET:-} MONOLITH_NATIVE_BIN isn't an executable file"; return 1; }
    "$bin" check --json >/dev/null 2>&1; rc=$?
    if [ $rc -gt 1 ]; then
        echo -e "  ${C_RED:-}native shell:${RESET:-} the given build doesn't run on this system"
        return 1
    fi
    native_put "$bin"
}
# built from this version's source (Rust: rustup's or the system's cargo)
native_build() {
    local project_root="$1" src="$1/monolith/native/bar" target
    [ -f "$src/Cargo.toml" ] || return 1
    if ! command -v cargo >/dev/null 2>&1; then
        [ -x "$HOME/.cargo/bin/cargo" ] && PATH="$HOME/.cargo/bin:$PATH"
    fi
    # (rustup there with no toolchain chosen: its cargo is only a stub that fails; stable it is)
    if command -v cargo >/dev/null 2>&1 && ! cargo --version >/dev/null 2>&1 && command -v rustup >/dev/null 2>&1; then
        echo "  native shell: rustup has no Rust chosen yet; using stable"
        rustup default stable >/dev/null 2>&1 || rustup toolchain install stable --profile minimal || return 1
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        echo "  native shell: Rust is needed to build it; installing it"
        pm_install_pkg rust || return 1
    fi
    if declare -f pm_rust_ready >/dev/null && ! pm_rust_ready; then return 1; fi
    # (the libraries it links, xkbcommon and PAM: Debian keeps their headers in packages of their
    # own, with the C compiler for the build scripts. No clang: PAM is called directly)
    apt_install gcc pkgconf libpam0g-dev libxkbcommon-dev >/dev/null || return 1
    target="${XDG_CACHE_HOME:-$HOME/.cache}/monolith-native-build"
    echo "  native shell: building it (a few minutes on a recent PC, longer on an older one)..."
    # (pipefail: the build's own result, not tail's; an older binary left in the target folder
    # isn't taken for a new one)
    local lowmem=false
    # (a PC with under 6 GB of memory (an older laptop): the same lighter build, as one-unit LTO
    # there takes the better part of an hour and can run it out of memory)
    local mem_kb=0
    [ -r /proc/meminfo ] && mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
    [ "${mem_kb:-0}" -gt 0 ] && [ "$mem_kb" -lt 6291456 ] && lowmem=true
    [ "$lowmem" = true ] && echo "  (a lighter build for this PC's memory; on an older processor it can still take 15 minutes or more)"
    # (the capture menu's text reader needs Rust 1.94; with an older one the shell is built without it,
    # and tesseract reads the text)
    local plain="" minor
    minor="$(cargo --version 2>/dev/null | sed -n 's/^cargo 1\.\([0-9]*\).*/\1/p')"
    if [ -n "$minor" ] && [ "$minor" -lt 94 ]; then
        plain="--no-default-features"
        echo "  (Rust 1.$minor: built without the new text reader, which needs 1.94; tesseract reads text instead)"
    fi
    if (cd "$src" && set -o pipefail \
        && if [ "$lowmem" = true ]; then export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16; fi \
        && CARGO_TARGET_DIR="$target" cargo build --release --locked $plain 2>&1 | tail -n 3); then
        [ -x "$target/release/monolith-bar" ] && native_put "$target/release/monolith-bar" && return 0
    fi
    return 1
}

# the step: the given prebuilt binary, else a build here. Neither: a build already there is kept (an
# older shell beats none), and it's said loudly; none there at all: 1, and the installer stops
# (install.sh runs this before it removes anything of the old shell)
install_native() {
    local project_root="$1"
    # (the old switch: there's nothing to switch between now)
    rm -f "$NATIVE_FLAG"
    if native_prebuilt; then
        echo -e "  ${C_GREEN:-}shell:${RESET:-} installed (the given build)"
        return 0
    fi
    if native_build "$project_root"; then
        echo -e "  ${C_GREEN:-}shell:${RESET:-} built and installed"
        return 0
    fi
    if [ -x "$NATIVE_BIN" ]; then
        echo -e "  ${C_RED:-}shell:${RESET:-} couldn't install this version's; the one already there stays"
        command -v notify-send >/dev/null 2>&1 && notify-send -a Monolith -u critical "Monolith's shell wasn't updated" "This version's couldn't be built; the one you had stays. monolith install --update tries again" 2>/dev/null
        return 1
    fi
    # (none there yet: the installer stops before anything of the old shell is removed, and says so)
    echo -e "  ${C_RED:-}shell:${RESET:-} couldn't install or build it"
    return 1
}
