#!/usr/bin/env bash
# harness: outputs=1
# The Alt+wheel chord scales the workspace presentation down to layout.zoom_out_min_scale and back up to 1.0, never
# past it, without touching window geometry; a click at a window's scaled position still focuses that window.
set -euo pipefail
source "$UMBRIEL_HARNESS_LIB"

readonly CLIENT="${UMBRIEL_FRACTIONAL_CLIENT:-./build-debug/tests/fractional-client}"
readonly OUTPUT_W=1280
readonly OUTPUT_H=720

cat >>"$UMBRIEL_CONFIG" <<'EOF2'

[layout]
mode = "scrolling"
zoom_out_min_scale = 0.5
zoom_modifiers = "Alt"

[animation]
enabled = false

[appearance]
border_width = 0
outer_border_width = 0

[[window_rule]]
match.title = "^wzo-(a|b)$"
default_floating_size_px = { width = 400, height = 300 }
EOF2
"$UMBRIEL" msg config-reload >/dev/null

box() { "$UMBRIEL" windows --json | jq -r --arg t "$1" '.[] | select(.title == $t) | "\(.x) \(.y) \(.w) \(.h)"'; }
zoom() { "$UMBRIEL" windows --json | jq -r --arg t "$1" '.[] | select(.title == $t) | .zoom'; }
focused() { "$UMBRIEL" focused-window --json | jq -r '.title'; }
fail() { echo "$*: $("$UMBRIEL" windows --json)"; exit 1; }
# True when the two numbers agree to a thousandth.
near() { awk -v a="$1" -v b="$2" 'BEGIN { d = a - b; exit !(d < 0.001 && d > -0.001) }'; }

for t in wzo-a wzo-b; do
  "$CLIENT" "$t" 400 300 >"$UMBRIEL_RUNTIME_DIR/$t.log" 2>&1 &
  for _ in $(seq 80); do [[ -n $(box "$t") ]] && break; sleep 0.1; done
done
"$UMBRIEL" settle
near "$(zoom wzo-a)" 1 || fail "windows start unscaled"
layout_a=$(box wzo-a)
layout_b=$(box wzo-b)

# One wheel-down notch scales by 1/1.25.
pointer_hold "$OUTPUT_W" "$OUTPUT_H" mod alt move 640 360 notch 1 -- mod none
pointer_release
"$UMBRIEL" settle
near "$(zoom wzo-a)" 0.8 || fail "one notch down should scale to 0.8, got $(zoom wzo-a)"
[[ $(box wzo-a) == "$layout_a" && $(box wzo-b) == "$layout_b" ]] || fail "zoom-out changed the window geometry"

# Further notches clamp at the configured minimum.
pointer_hold "$OUTPUT_W" "$OUTPUT_H" mod alt notch 1 notch 1 notch 1 notch 1 notch 1 -- mod none
pointer_release
"$UMBRIEL" settle
near "$(zoom wzo-b)" 0.5 || fail "zoom-out should clamp at 0.5, got $(zoom wzo-b)"
[[ $(box wzo-a) == "$layout_a" ]] || fail "clamped zoom changed the window geometry"

# A click where window a appears (scaled about the pointer's pivot at 640,360) focuses it, and b likewise.
for target in wzo-a wzo-b; do
  read -r x y w h <<<"$(box "$target")"
  vx=$(awk -v x="$x" -v w="$w" 'BEGIN { printf "%d", 640 + 0.5 * (x + w / 2 - 640) }')
  vy=$(awk -v y="$y" -v h="$h" 'BEGIN { printf "%d", 360 + 0.5 * (y + h / 2 - 360) }')
  pointer_hold "$OUTPUT_W" "$OUTPUT_H" move "$vx" "$vy" click 272 -- mod none
  pointer_release
  "$UMBRIEL" settle
  [[ $(focused) == "$target" ]] || fail "clicking the scaled $target focused $(focused)"
done

# Wheel up returns to exactly 1.0 and stops there.
pointer_hold "$OUTPUT_W" "$OUTPUT_H" mod alt move 640 360 notch -1 notch -1 notch -1 notch -1 notch -1 notch -1 notch -1 -- mod none
pointer_release
"$UMBRIEL" settle
near "$(zoom wzo-a)" 1 || fail "zoom-in should stop at 1.0, got $(zoom wzo-a)"

# The actions drive the same scale, and zoom-reset restores it.
"$UMBRIEL" msg workspace-zoom-out >/dev/null
near "$(zoom wzo-a)" 0.8 || fail "workspace-zoom-out should scale to 0.8, got $(zoom wzo-a)"
"$UMBRIEL" msg zoom-reset >/dev/null
near "$(zoom wzo-a)" 1 || fail "zoom-reset should restore 1.0, got $(zoom wzo-a)"
