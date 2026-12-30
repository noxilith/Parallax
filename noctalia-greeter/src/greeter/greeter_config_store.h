#pragma once

#include <filesystem>
#include <optional>
#include <string>
#include <unordered_map>
#include <vector>

namespace greeter::config {

  struct ConfigDiagnostic {
    std::filesystem::path path;
    std::size_t line = 0;
    std::size_t column = 0;
    std::string message;
  };

  struct GreeterTomlWallpaper {
    std::optional<std::string> path;
    std::optional<std::string> fillMode;
    std::optional<std::string> fillColor;
    // Background effect intensities in [0, 1]; 0 disables.
    std::optional<float> blur;
    std::optional<float> tint;
  };

  // Declarative Synced appearance under [appearance] in greeter.toml.
  struct GreeterTomlAppearance {
    std::optional<std::string> themeMode;
    std::optional<float> cornerRadiusScale;
    std::optional<std::string> fontFamily;
    // Hex strings keyed like appearance.json ("primary", "on_primary", …).
    std::unordered_map<std::string, std::string> palette;
    std::optional<GreeterTomlWallpaper> wallpaper;
    std::unordered_map<std::string, GreeterTomlWallpaper> wallpapers;

    [[nodiscard]] bool hasCompletePalette() const;
  };

  // Full declarative greeter.toml. UI and Sync never write this file.
  struct GreeterConfigFile {
    std::optional<std::string> sessionDefault;
    // Legacy only: migrated into sync.toml; stripped on greeter.toml write.
    std::optional<std::string> sessionLast;

    std::optional<std::string> userDefault;

    // Declarative scheme (overrides sync.toml last scheme when set).
    std::optional<std::string> appearanceScheme;
    std::optional<std::string> appearancePasswordStyle;
    std::optional<bool> appearanceHideLogo;
    // UI element positioning: "hidden", "bottom-left", "bottom-right", "top-left", "top-right"
    std::optional<std::string> appearancePowerButtonsPosition;
    std::optional<std::string> appearanceSchemeSelectorPosition;
    // Optional palette/wallpaper/font; declarative values win over matching Sync values.
    GreeterTomlAppearance appearance;

    std::optional<std::string> outputName;
    // Defaults to true; false uses only declarative output settings and compositor defaults.
    std::optional<bool> outputUseSyncedSettings;
    std::optional<std::string> outputLayout;
    std::optional<float> outputScale;
    std::optional<int> outputModeWidth;
    std::optional<int> outputModeHeight;
    std::optional<float> outputRefreshRate;
    std::optional<std::string> outputRefreshRateMap;
    std::optional<std::string> outputTransforms;
    // Per-connector scales (NAME:1.25; ...). Distinct from global outputScale.
    std::optional<std::string> outputScales;

    std::optional<int> idleTimeoutSec;

    std::optional<std::string> cursorTheme;
    std::optional<int> cursorSize;
    std::optional<std::string> cursorPath;

    std::optional<std::string> pointerAccelProfile;
    std::optional<double> pointerAccelSpeed;

    std::optional<std::string> keyboardLayout;
    std::optional<std::string> keyboardVariant;
    std::optional<std::string> keyboardOptions;
    std::optional<bool> keyboardNumlock;

    std::optional<bool> authAllowEmptyPassword;
    std::optional<bool> authAutoStartPam;
    std::optional<int> authRequestTimeoutSec;

    std::optional<bool> clockEnabled;
    std::optional<std::string> clockPosition;
    std::optional<std::string> clockTimeFormat;
    std::optional<std::string> clockDateFormat;
    std::optional<float> clockTimeFontSize;
    std::optional<float> clockDateFontSize;
  };

  // Login-screen options Noctalia can push through Sync (sync.toml). greeter.toml wins per key.
  // A staged payload is a full snapshot of these options when it carries appearance.hide_logo.
  struct GreeterSyncOptions {
    std::optional<bool> hideLogo;
    std::optional<std::string> passwordStyle;
    std::optional<std::string> powerButtonsPosition;
    std::optional<std::string> schemeSelectorPosition;
    std::optional<bool> clockEnabled;
    std::optional<std::string> clockPosition;
    std::optional<std::string> clockTimeFormat;
    std::optional<std::string> clockDateFormat;
    std::optional<bool> authAutoStartPam;
    std::optional<bool> authAllowEmptyPassword;

    [[nodiscard]] bool any() const {
      return hideLogo || passwordStyle || powerButtonsPosition || schemeSelectorPosition || clockEnabled
          || clockPosition || clockTimeFormat || clockDateFormat || authAutoStartPam || authAllowEmptyPassword;
    }
  };

  // Sync + UI mutable file (sync.toml). Never managed by Nix. Loses to greeter.toml.
  struct GreeterSyncFile {
    GreeterSyncOptions options;
    std::optional<std::string> sessionLast;
    std::optional<std::string> appearanceScheme;
    std::optional<std::string> outputLayout;
    std::optional<std::string> outputTransforms;
    std::optional<std::string> outputScales;

    // Sync-owned appearance (palette/wallpaper/theme/font); migrated from legacy appearance.json.
    GreeterTomlAppearance appearance;

    // Sync-owned session power actions; migrated from legacy appearance.json "session.power".
    std::optional<std::string> sessionPowerSuspend;
    std::optional<std::string> sessionPowerReboot;
    std::optional<std::string> sessionPowerShutdown;

    // Sync-owned session menu entries; migrated from legacy appearance.json "session.actions".
    struct SyncSessionAction {
      std::string action;
      std::optional<std::string> command;
      std::optional<std::string> label;
      std::optional<std::string> glyph;
    };
    std::vector<SyncSessionAction> sessionActions;
  };

  [[nodiscard]] GreeterConfigFile loadConfig(const std::filesystem::path& path);
  // Writes declarative keys only; never persists session.last.
  [[nodiscard]] bool writeConfig(const std::filesystem::path& path, const GreeterConfigFile& config);

  // Value checks for GreeterSyncOptions (enum positions, bounded format strings). Returns false and sets errorOut.
  [[nodiscard]] bool validateSyncOptions(const GreeterSyncOptions& options, std::string& errorOut);
  // Strict raw-TOML check of the option keys in a staged sync.toml: wrong types and unknown keys inside the
  // [clock] / [auth] tables are rejected (the lenient loader would silently drop them).
  [[nodiscard]] bool validateStagedSyncOptionsToml(const std::filesystem::path& path, std::string& errorOut);

  [[nodiscard]] GreeterSyncFile loadSync(const std::filesystem::path& path);
  [[nodiscard]] bool writeSync(const std::filesystem::path& path, const GreeterSyncFile& sync);

  // Parse failures are retained for the greeter UI, which can show a useful
  // on-screen diagnostic instead of silently falling back to defaults.
  void clearConfigDiagnostics();
  [[nodiscard]] const std::vector<ConfigDiagnostic>& configDiagnostics();

} // namespace greeter::config
