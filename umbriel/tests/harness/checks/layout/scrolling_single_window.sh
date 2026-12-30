#!/usr/bin/env bash
# layout.scrolling.single_window places a lone window of a scrolling workspace: "default" centers it, "preferred-left"
# rests it at the leading edge at its normal width, "fill" widens it to the whole usable width. Adding a second window
# returns the first to its normal column width in every mode.
set -euo pipefail

window_count() { "$UMBRIEL" windows --json | jq 'length'; }

wait_for_count() {
  for _ in $(seq 80); do
    [[ $(window_count) -eq $1 ]] && return 0
    sleep 0.25
  done
  echo "timed out waiting for $1 window(s), have $(window_count)"
  return 1
}

field_of() {
  "$UMBRIEL" windows --json \
    | jq -r --arg t "$1" --arg f "$2" \
      '[.[] | select(.title == $t) | .[$f]] | if length == 1 then .[0] | tostring else "missing" end'
}

fail() { echo "$*: $("$UMBRIEL" windows --json)"; exit 1; }

set_mode() {
  sed -i "s/^single_window = .*/single_window = \"$1\"/" "$UMBRIEL_CONFIG"
  "$UMBRIEL" msg config-reload > /dev/null
  "$UMBRIEL" settle
}

# True when |a - b| <= tolerance.
within() { awk -v a="$1" -v b="$2" -v t="$3" 'BEGIN { d = a - b; exit !(d <= t && d >= -t) }'; }

cat >> "$UMBRIEL_CONFIG" <<'EOF2'

[animation]
enabled = false

[layout.scrolling]
direction = "horizontal"
default_extent_fraction = 0.5
center_underfull_strip = true
single_window = "default"
EOF2
"$UMBRIEL" msg config-reload > /dev/null

foot --title=SW1 sh -c 'sleep 120' > /dev/null 2>&1 &
wait_for_count 1
"$UMBRIEL" settle

normal_w=$(field_of SW1 w)
[[ $normal_w != missing ]] || fail "SW1 did not map"
center_x=$(awk -v x="$(field_of SW1 x)" -v w="$normal_w" 'BEGIN { print x + w / 2 }')

# The lone window's center is the same in "default" and "fill": the strip is centered, or spans the viewport.
usable_center=$center_x

# preferred-left: normal width, flush left of where the centered window sat.
set_mode preferred-left
left_x=$(field_of SW1 x)
within "$(field_of SW1 w)" "$normal_w" 1 || fail "preferred-left changed the lone window's width"
awk -v l="$left_x" -v c="$center_x" -v w="$normal_w" 'BEGIN { exit !(l < c - w / 2 - 20) }' \
  || fail "preferred-left should sit left of the centered position (x=$left_x)"

# fill: the whole usable width, centered on the same point.
set_mode fill
fill_w=$(field_of SW1 w)
awk -v f="$fill_w" -v n="$normal_w" 'BEGIN { exit !(f > n * 1.5) }' || fail "fill should widen the lone window (w=$fill_w)"
within "$(awk -v x="$(field_of SW1 x)" -v w="$fill_w" 'BEGIN { print x + w / 2 }')" "$usable_center" 2 \
  || fail "fill should span the usable width symmetrically"

# A second window returns the first to its normal column width in every mode.
foot --title=SW2 sh -c 'sleep 120' > /dev/null 2>&1 &
wait_for_count 2
"$UMBRIEL" settle
within "$(field_of SW1 w)" "$normal_w" 1 || fail "fill should give the first window its column width back with a second"
within "$(field_of SW2 w)" "$normal_w" 1 || fail "second window should have the normal column width"

# Closing it restores the lone-window placement.
"$UMBRIEL" msg window-close "$(field_of SW2 id)" > /dev/null
wait_for_count 1
"$UMBRIEL" settle
awk -v f="$(field_of SW1 w)" -v n="$normal_w" 'BEGIN { exit !(f > n * 1.5) }' \
  || fail "fill should apply again once the window is alone"

# default is unchanged.
set_mode default
within "$(field_of SW1 w)" "$normal_w" 1 || fail "default changed the lone window's width"
within "$(awk -v x="$(field_of SW1 x)" -v w="$normal_w" 'BEGIN { print x + w / 2 }')" "$center_x" 2 \
  || fail "default should center the lone window"
