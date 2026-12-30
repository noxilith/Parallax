#include "shell/settings/bar_style.h"
#include "tests/test_check.h"

#include <algorithm>
#include <string>
#include <variant>

using namespace settings::bar_style;

namespace {

  // Applies a preset's keys onto a BarConfig the way the config loader would read them back.
  BarConfig apply(BarConfig bar, Preset preset) {
    for (const auto& [key, value] : keysFor(preset, bar)) {
      if (key == "concave_edge_corners") {
        bar.concaveEdgeCorners = std::get<bool>(value);
      } else if (key == "margin_edge") {
        bar.marginEdge = static_cast<std::int32_t>(std::get<std::int64_t>(value));
      } else if (key == "margin_ends") {
        bar.marginEnds = LengthSpec::fromPixels(static_cast<std::int32_t>(std::get<std::int64_t>(value)));
      } else if (key == "capsule") {
        bar.widgetCapsuleDefault = std::get<bool>(value);
      } else if (key == "background_opacity") {
        bar.backgroundOpacity = static_cast<float>(std::get<double>(value));
      } else if (key == "compositor_blur") {
        bar.compositorBlur = std::get<bool>(value);
      } else if (key == "radius_top_left") {
        bar.radiusTopLeft = static_cast<std::int32_t>(std::get<std::int64_t>(value));
      } else if (key == "radius_top_right") {
        bar.radiusTopRight = static_cast<std::int32_t>(std::get<std::int64_t>(value));
      } else if (key == "radius_bottom_left") {
        bar.radiusBottomLeft = static_cast<std::int32_t>(std::get<std::int64_t>(value));
      } else if (key == "radius_bottom_right") {
        bar.radiusBottomRight = static_cast<std::int32_t>(std::get<std::int64_t>(value));
      }
    }
    return bar;
  }

} // namespace

int main() {
  // The shell's default bar is the Notched preset.
  TEST_CHECK(detect(BarConfig{}) == Preset::Notched);

  // Every preset round-trips, from any starting preset.
  for (const Preset from : {Preset::Notched, Preset::Floating, Preset::Full, Preset::Capsule}) {
    const BarConfig start = apply(BarConfig{}, from);
    for (const Preset to : {Preset::Notched, Preset::Floating, Preset::Full, Preset::Capsule}) {
      TEST_CHECK(detect(apply(start, to)) == to);
    }
  }

  // Concave corners need margin_edge == 0; Floating must not be concave.
  const BarConfig notched = apply(BarConfig{}, Preset::Notched);
  TEST_CHECK(notched.concaveEdgeCorners && notched.marginEdge == 0);
  const BarConfig floating = apply(BarConfig{}, Preset::Floating);
  TEST_CHECK(!floating.concaveEdgeCorners && floating.marginEdge > 0 && !floating.widgetCapsuleDefault);
  const BarConfig full = apply(BarConfig{}, Preset::Full);
  TEST_CHECK(full.marginEnds.value == 0 && full.marginEdge == 0 && !full.concaveEdgeCorners && full.radiusTopLeft == 0);
  const BarConfig capsule = apply(BarConfig{}, Preset::Capsule);
  TEST_CHECK(capsule.widgetCapsuleDefault && capsule.backgroundOpacity <= 0.3F && !capsule.compositorBlur);

  // Leaving Capsule restores opacity and blur; leaving Full width restores the corner radii.
  const BarConfig back = apply(capsule, Preset::Floating);
  TEST_CHECK(back.backgroundOpacity == 1.0F && back.compositorBlur);
  TEST_CHECK(apply(full, Preset::Notched).radiusTopLeft == BarConfig{}.radius);

  // Hand-picked radii and opacity survive switching between non-flat presets.
  BarConfig tuned;
  tuned.radiusTopLeft = tuned.radiusTopRight = tuned.radiusBottomLeft = tuned.radiusBottomRight = 20;
  tuned.backgroundOpacity = 0.8F;
  const BarConfig tunedFloating = apply(tuned, Preset::Floating);
  TEST_CHECK(tunedFloating.radiusTopLeft == 20 && tunedFloating.backgroundOpacity == 0.8F);

  // Editing any single preset key gives Custom.
  BarConfig edited = notched;
  edited.marginEnds = LengthSpec::fromPixels(101);
  TEST_CHECK(detect(edited) == Preset::Custom);
  edited = notched;
  edited.marginEnds = LengthSpec::fromPercent(100);
  TEST_CHECK(detect(edited) == Preset::Custom);
  edited = floating;
  edited.marginEdge = 11;
  TEST_CHECK(detect(edited) == Preset::Custom);
  edited = floating;
  edited.widgetCapsuleDefault = true; // capsules but still an opaque bar
  TEST_CHECK(detect(edited) == Preset::Custom);
  edited = full;
  edited.radiusBottomLeft = 4;
  TEST_CHECK(detect(edited) == Preset::Custom);

  // Option ids round-trip; Custom writes nothing.
  TEST_CHECK(presetFromId("floating") == Preset::Floating);
  TEST_CHECK(presetFromId("nonsense") == Preset::Custom);
  TEST_CHECK(keysFor(Preset::Custom, BarConfig{}).empty());
  return 0;
}
