#pragma once

#include "config/config_types.h"

#include <cstdint>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

// Bar style presets (Settings -> Bar -> Bar Style). A preset is not a config key: choosing one writes the existing
// bar keys below, and the active preset is derived back from those keys, so the individual options stay editable
// and a hand-tuned bar simply reads as Custom.
namespace settings::bar_style {

  enum class Preset : std::uint8_t { Notched, Floating, Full, Capsule, Custom };

  constexpr int kNotchedMarginEnds = 100;  // the shell's default inset
  constexpr int kFloatingMarginEnds = 180; // matches example.toml
  constexpr int kFloatingMarginEdge = 10;
  constexpr float kCapsuleBackgroundOpacity = 0.0F; // transparent bar, only the widget capsules show
  constexpr float kCapsuleMaxOpacity = 0.3F;        // up to this background opacity still reads as Capsule widgets

  // Option value used by the select ("notched", "floating", "full", "capsule", "custom").
  std::string_view presetId(Preset preset);
  Preset presetFromId(std::string_view id);

  // Which preset the bar currently matches. Exact match on concave_edge_corners, margin_edge, margin_ends and
  // capsule; Capsule widgets also needs background_opacity <= 0.3, Full width all four corner radii at 0. Anything
  // else is Custom.
  Preset detect(const BarConfig& bar);

  using KeyValue = std::pair<std::string, ConfigOverrideValue>;

  // Bar keys (relative to [bar.<name>]) a preset writes. Corner radii are only rewritten when the preset needs them
  // (Full width flattens them, leaving it restores them), so hand-picked radii survive switching presets.
  std::vector<KeyValue> keysFor(Preset preset, const BarConfig& current);

} // namespace settings::bar_style
