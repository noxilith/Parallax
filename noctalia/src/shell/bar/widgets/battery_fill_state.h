#pragma once

#include "dbus/upower/upower_service.h"

#include <cmath>

// Which colour the graphic battery's fill takes when `colored_fill` is enabled.
enum class BatteryFillTone : std::uint8_t { Normal, Charging, Low };

// Charge (percent, rounded) at or below which a discharging battery's fill turns red.
inline constexpr int kBatteryLowFillPercent = 10;

// Charging (or full on AC) wins over low; with the option off the fill always keeps its existing colour.
inline BatteryFillTone batteryFillTone(BatteryState state, double percentage, bool coloredFill) {
  if (!coloredFill) {
    return BatteryFillTone::Normal;
  }
  // A full battery on AC counts as charging: it keeps the green fill and the bolt.
  if (state == BatteryState::Charging || state == BatteryState::FullyCharged) {
    return BatteryFillTone::Charging;
  }
  // A negative percentage means no reading yet.
  if (percentage >= 0.0 && std::round(percentage) <= kBatteryLowFillPercent) {
    return BatteryFillTone::Low;
  }
  return BatteryFillTone::Normal;
}
