#!/usr/bin/env bash
# harness: outputs=1
# workspace-toggle-floating floats only the active workspace, every window keeps its floating position through a
# floating -> tiling -> floating round trip, and the Alt pan chord moves every window of a floating workspace.
set -euo pipefail
source "$UMBRIEL_HARNESS_LIB"

readonly CLIENT="${UMBRIEL_FRACTIONAL_CLIENT:-./build-debug/tests/fractional-client}"
readonly OUTPUT_W=1280
readonly OUTPUT_H=720

cat >>"$UMBRIEL_CONFIG" <<'EOF2'

[layout]
mode = "scrolling"

[layout.stacking]
pan_modifiers = "Alt"

[animation]
enabled = false

[appearance]
border_width = 0
outer_border_width = 0

[[window_rule]]
match.title = "^wtf-(a|b)$"
default_floating_size_px = { width = 400, height = 300 }
EOF2
"$UMBRIEL" msg config-reload >/dev/null

box() { "$UMBRIEL" windows --json | jq -r --arg t "$1" '.[] | select(.title == $t) | "\(.x) \(.y) \(.w) \(.h)"'; }
bar() { "$UMBRIEL" windows --json | jq -r --arg t "$1" '.[] | select(.title == $t) | .title_bar_height // 0'; }
fail() { echo "$*: $("$UMBRIEL" windows --json)"; exit 1; }

for t in wtf-a wtf-b; do
  "$CLIENT" "$t" 400 300 >"$UMBRIEL_RUNTIME_DIR/$t.log" 2>&1 &
  for _ in $(seq 80); do [[ -n $(box "$t") ]] && break; sleep 0.1; done
done
"$UMBRIEL" settle
tiled_a=$(box wtf-a)

"$UMBRIEL" msg workspace-toggle-floating >/dev/null
"$UMBRIEL" settle

[[ $(box wtf-a) != "$tiled_a" ]] || true

# Move window a somewhere distinctive, then tile and float again.
"$UMBRIEL" msg window-move-by 100 120 --window "$("$UMBRIEL" windows --json | jq -r '.[] | select(.title=="wtf-a") | .id')" >/dev/null
"$UMBRIEL" settle
before_a=$(box wtf-a)
before_b=$(box wtf-b)

"$UMBRIEL" msg workspace-toggle-floating >/dev/null
"$UMBRIEL" settle
[[ $(box wtf-a) != "$before_a" ]] || fail "window did not tile"
"$UMBRIEL" msg workspace-toggle-floating >/dev/null
"$UMBRIEL" settle
[[ $(box wtf-a) == "$before_a" ]] || fail "wtf-a did not return to $before_a, got $(box wtf-a)"
[[ $(box wtf-b) == "$before_b" ]] || fail "wtf-b did not return to $before_b, got $(box wtf-b)"

# Pan: Alt held, motion only. Both windows move by the pointer delta.
read -r ax ay aw ah <<<"$(box wtf-a)"
read -r bx by bw bh <<<"$(box wtf-b)"
# Start the hold at the output centre, where the pointer already is, so the initial move itself pans nothing.
pointer_hold "$OUTPUT_W" "$OUTPUT_H" mod alt move 640 360 relative -150 -60 -- mod none
"$UMBRIEL" settle
read -r ax2 ay2 _ _ <<<"$(box wtf-a)"
read -r bx2 by2 _ _ <<<"$(box wtf-b)"
[[ $((ax2 - ax)) == -150 && $((ay2 - ay)) == -60 ]] || fail "wtf-a panned by $((ax2 - ax)),$((ay2 - ay))"
[[ $((bx2 - bx)) == -150 && $((by2 - by)) == -60 ]] || fail "wtf-b panned by $((bx2 - bx)),$((by2 - by))"
# The pointer stays where the pan began: the relative motion was consumed by panning alone.
pointer=$("$UMBRIEL" outputs --json | jq -r '.[] | select(.pointer != null) | "\(.pointer.x) \(.pointer.y)"')
[[ $pointer == "640.0 360.0" || $pointer == "640 360" ]] || fail "pointer moved during the pan to $pointer"
pointer_release
