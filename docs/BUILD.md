# Building and testing the shell

What was run, with the exact commands, and what came out. The shell is the Rust program
`parallax-bar` in `parallax/native/bar` (about 118k lines, 2024 edition). Nothing here needs a
compositor: it compiles and runs the unit tests only.

## Toolchain

Rust **1.100.1** (rustup, `~/.cargo/bin`; not on the PATH of the machine this was run on, so the
commands put it there). The committed `Cargo.lock` is used as it is (`--locked`: the build fails if it
would have to change), with the **default features** (`reader`: the capture menu's text reader,
PaddleOCR through `rten`, which needs Rust 1.94 or newer). No MSRV workaround, no `[patch]`, no
`--no-default-features`.

The source rewrites made in phase 1 so the tree builds with Debian 13's Rust 1.85 (`let`-chain-free
syntax and the like) are still in the tree. 1.100.1 does not need them; they compile there too and
were left alone.

## The pinned toolchain of the release workflow

`.github/workflows/parallax-release.yml` builds the release in a `debian:trixie` container with exactly
this, from the values in the workflow's `env:`; `parallax/tools/test_ci.py` fails if this table and the
workflow differ:

| What | Value |
|---|---|
| Rust | 1.100.1 (`RUST_VERSION`), installed with `--profile minimal` |
| rustup | 1.29.4 (`RUSTUP_VERSION`) |
| `rustup-init` sha256, `x86_64-unknown-linux-gnu` | `dd881cd289f588cae10e098b675fe77e2dc66cba7246a2ef2381f33a0f363c13` (`RUSTUP_INIT_SHA256`) |

The checksum is the one `https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-unknown-linux-gnu/rustup-init.sha256`
publishes (read 2026-12-23); the workflow downloads `rustup-init` from the archive path of that exact
version and stops if the sha256 differs. To move to another Rust: change `RUST_VERSION` here and in the
workflow, rebuild and run the tests locally first (this page's commands), then let the workflow build a
pre-release. To move to another rustup: take the new version's `.sha256` from the same address and
change both values here and in the workflow.

## Commands

One machine, one build at a time: the machine has crashed from heavy parallel builds before, so
everything runs at the lowest priority with one job.

```sh
export PATH="$HOME/.cargo/bin:$PATH" RUSTC="$HOME/.cargo/bin/rustc"
export CARGO_TARGET_DIR="$HOME/.cache/parallax_target_a" CARGO_HTTP_MULTIPLEXING=false
cd parallax/native/bar

nice -n 19 cargo build --locked -j1      # dev profile (debug), default features
nice -n 19 cargo test  --locked -j1      # the unit tests, same profile
```

(`--locked` is added to what the task asked for, so a stray `Cargo.lock` change cannot go unnoticed;
`git status` shows `Cargo.lock` untouched after both runs.)

## The Store's helper (`parallax/native/store-helper`)

A separate crate with no dependencies (it runs as root), its own `Cargo.lock`. Built and tested the same way:

```sh
cd parallax/native/store-helper
nice -n 19 cargo build --locked -j1      # release: add --release (the package build does)
nice -n 19 cargo test  --locked -j1      # unit tests, and tests/helper.rs against a fake forge and dpkg-query
```

The Store itself is in the shell crate: `cargo test --locked -j1 store` runs its parser, merge, cache, job and window
tests (no network, no root, no compositor). `PARALLAX_STORE_DUMP=/some/folder cargo test dump_screens -- --ignored`
paints every screen into pictures. `python3 scripts/check-deb-tree.py` checks the helper's packaging and polkit file.

## Result (2026-12-23, SingularitySYS host, 8 cores, 15 GB, rustc 1.100.1)

| Step | Result | Time |
|---|---|---|
| `cargo build --locked -j1` | **succeeds**; 59 warnings in `parallax-bar` (unused items and doc comments, nothing about the 1.100 toolchain) | 3 min 14 s (all dependencies included, empty target dir) |
| `cargo test --locked -j1` | 516 tests: **466 passed, 6 failed, 44 ignored** | 59 s to compile the test profile, 175 s to run |

### The 6 failures

They are the same six that phase 1 recorded, and by phase 1's check they fail the same way on the
untouched Monolith 8.1.0 source. None is about Parallax's changes:

| Test | What it says | Why |
|---|---|---|
| `aqua::tests::a_kept_frame_is_quick` | 148 ms for a 2000x1300 frame | a speed limit; this is a debug build on a busy machine (another build ran at the same time) |
| `finish::knit_tests::knitting_a_big_panel_is_quick` | 127 ms for 1600x1000 | the same kind of speed limit |
| `ff::tests::its_answer_and_its_place` | `left: "19"`, `right: "15"` | expects a given `ffmpeg` version's answer; the host has ffmpeg 7.1.1 |
| `wconvert::tests::converts_with_the_real_tools` | `Encoder not found` | needs an `ffmpeg` with the WebP encoder |
| `wconvert::tests::progress_then_cancel` | `Option not found` | the same ffmpeg |
| `prefs::bedrock_anim_roundtrip::a_set_saved_reads_back_as_that_set` | `left: "niri"`, `right: "snappy"` | passes when run alone (`cargo test --locked -j1 bedrock_anim_roundtrip`: 1 passed, run with a throw-away `HOME`), fails in the whole suite: another test changes the same global compositor state first. It is a Bedrock/niri test; it goes with the backend removal |

The tests ran with the real `$HOME`; none of them left `~/.config/parallax` behind.

### Not done here

- A **release** build (`--release`, LTO) of the shell. `scripts/build-deb.sh` does that; see
  `docs/RELEASING.md` for how long it is expected to take.
- Running the shell: no compositor was started (the rules for this machine forbid it).
