#include "shell/bar/widgets/battery_fill_state.h"
#include "tests/test_check.h"

int main() {
  // Disabled: never changes the fill.
  TEST_CHECK(batteryFillTone(BatteryState::Charging, 50.0, false) == BatteryFillTone::Normal);
  TEST_CHECK(batteryFillTone(BatteryState::Discharging, 3.0, false) == BatteryFillTone::Normal);

  // Charging is green, and wins over low.
  TEST_CHECK(batteryFillTone(BatteryState::Charging, 50.0, true) == BatteryFillTone::Charging);
  TEST_CHECK(batteryFillTone(BatteryState::Charging, 5.0, true) == BatteryFillTone::Charging);

  // Low applies at the threshold (after rounding) and below, not above it.
  TEST_CHECK(batteryFillTone(BatteryState::Discharging, 10.0, true) == BatteryFillTone::Low);
  TEST_CHECK(batteryFillTone(BatteryState::Discharging, 10.4, true) == BatteryFillTone::Low);
  TEST_CHECK(batteryFillTone(BatteryState::Discharging, 10.5, true) == BatteryFillTone::Normal);
  TEST_CHECK(batteryFillTone(BatteryState::Discharging, 0.0, true) == BatteryFillTone::Low);
  TEST_CHECK(batteryFillTone(BatteryState::Discharging, 11.0, true) == BatteryFillTone::Normal);

  // No reading yet is not low.
  TEST_CHECK(batteryFillTone(BatteryState::Unknown, -1.0, true) == BatteryFillTone::Normal);

  // Full on AC is green like charging; pending charge falls back to the charge level.
  TEST_CHECK(batteryFillTone(BatteryState::FullyCharged, 100.0, true) == BatteryFillTone::Charging);
  TEST_CHECK(batteryFillTone(BatteryState::PendingCharge, 8.0, true) == BatteryFillTone::Low);
  return 0;
}
