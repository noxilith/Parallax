#include "shell/settings/bar_style.h"

#include <cmath>

namespace settings::bar_style {

  namespace {

    bool nearly(float a, float b) { return std::fabs(a - b) < 0.005F; }

    bool allCornersAre(const BarConfig& bar, std::int32_t value) {
      return bar.radiusTopLeft == value && bar.radiusTopRight == value && bar.radiusBottomLeft == value
          && bar.radiusBottomRight == value;
    }

    bool marginEndsIs(const BarConfig& bar, int px) {
      return bar.marginEnds.unit == LengthSpec::Unit::Pixels && bar.marginEnds.value == px;
    }

    void addRadius(std::vector<KeyValue>& out, std::int64_t radius) {
      for (const char* key : {"radius", "radius_top_left", "radius_top_right", "radius_bottom_left",
                              "radius_bottom_right"}) {
        out.emplace_back(key, ConfigOverrideValue{radius});
      }
    }

  } // namespace

  std::string_view presetId(Preset preset) {
    switch (preset) {
    case Preset::Notched:
      return "notched";
    case Preset::Floating:
      return "floating";
    case Preset::Full:
      return "full";
    case Preset::Capsule:
      return "capsule";
    case Preset::Custom:
      break;
    }
    return "custom";
  }

  Preset presetFromId(std::string_view id) {
    for (const Preset p : {Preset::Notched, Preset::Floating, Preset::Full, Preset::Capsule}) {
      if (presetId(p) == id) {
        return p;
      }
    }
    return Preset::Custom;
  }

  Preset detect(const BarConfig& bar) {
    if (bar.widgetCapsuleDefault) {
      if (!bar.concaveEdgeCorners && bar.marginEdge == kFloatingMarginEdge && marginEndsIs(bar, kFloatingMarginEnds)
          && bar.backgroundOpacity <= kCapsuleMaxOpacity) {
        return Preset::Capsule;
      }
      return Preset::Custom;
    }
    if (bar.concaveEdgeCorners && bar.marginEdge == 0 && marginEndsIs(bar, kNotchedMarginEnds)) {
      return Preset::Notched;
    }
    if (!bar.concaveEdgeCorners && bar.marginEdge == kFloatingMarginEdge && marginEndsIs(bar, kFloatingMarginEnds)) {
      return Preset::Floating;
    }
    if (!bar.concaveEdgeCorners && bar.marginEdge == 0 && marginEndsIs(bar, 0) && allCornersAre(bar, 0)) {
      return Preset::Full;
    }
    return Preset::Custom;
  }

  std::vector<KeyValue> keysFor(Preset preset, const BarConfig& current) {
    std::vector<KeyValue> out;
    if (preset == Preset::Custom) {
      return out;
    }
    const auto set = [&out](const char* key, ConfigOverrideValue value) { out.emplace_back(key, std::move(value)); };

    const bool capsule = preset == Preset::Capsule;
    const bool concave = preset == Preset::Notched;
    std::int64_t marginEnds = kFloatingMarginEnds;
    std::int64_t marginEdge = kFloatingMarginEdge;
    if (preset == Preset::Notched) {
      marginEnds = kNotchedMarginEnds;
      marginEdge = 0;
    } else if (preset == Preset::Full) {
      marginEnds = 0;
      marginEdge = 0;
    }

    set("concave_edge_corners", concave);
    set("margin_edge", marginEdge);
    set("margin_ends", marginEnds);
    set("capsule", capsule);
    // Opacity and blur: a transparent bar must not blur what is behind it. Leaving Capsule restores both.
    if (capsule) {
      set("background_opacity", static_cast<double>(kCapsuleBackgroundOpacity));
      set("compositor_blur", false);
    } else if (nearly(current.backgroundOpacity, kCapsuleBackgroundOpacity)) {
      set("background_opacity", 0.75);
      set("compositor_blur", true);
    }
    if (preset == Preset::Full) {
      addRadius(out, 0);
    } else if (allCornersAre(current, 0)) {
      addRadius(out, static_cast<std::int64_t>(BarConfig{}.radius));
    }
    return out;
  }

} // namespace settings::bar_style
