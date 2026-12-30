// What a config file holds: the top-level tables in reading order, and reading a merged document into a Config.

#include "config/config.h"

#include "config/config_merge.h"
#include "config/config_registry.h"
#include "config/fields.h"
#include "config/overrides.h"
#include "config/resolve.h"
#include "config/section.h"
#include "config/store.h"

#include <algorithm>
#include <exception>
#include <format>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace umbriel {

  namespace {

    // Every top-level table, in reading order: a table may depend on one read before it, as hot corner actions
    // depend on the scratchpads they name.
    const registry::Fields<Config>& configFields() {
      using registry::KeyDescription;
      static const registry::Fields<Config> fields{
          colorsTable(),
          effectsTable(),
          animationTable(),
          appearanceTable(),
          overviewTable(),
          scratchpadTable(),
          hotCornersTable(),
          layoutTable(),
          generalTable(),
          drmTable(),
          environmentTable(),
          eventsTable(),
          workspaceSettingsTable(),
          screencastTable(),
          screenshotTable(),
          inputTable(),
          outputTable(),
          keybindsTable(),
          globalShortcutsTable(),
          windowRuleTable(),
          layerRuleTable(),
          securityContextRuleTable(),
          workspaceRulesTable(),
          // Read before any table, by the include merge; declared here so the schema lists it.
          registry::handRead<Config>(
              "include", KeyDescription("table"),
              [] {
                registry::Descriptions keys{
                    KeyDescription("string_array").withFormat("path"),
                    KeyDescription("table"),
                    KeyDescription("string_array").withFormat("path"),
                };
                keys[0].path = ".files";
                keys[1].path = ".optional";
                keys[2].path = ".optional.files";
                return keys;
              }(),
              [](Section&, Config&, registry::ReadContext&) {}
          ),
      };
      return fields;
    }

    // The effect readers read only declared names. Names a runtime override introduces are declared after the file's,
    // and a name the file already declares as the other kind is dropped, as the include merge drops a pool shadowed by
    // a preset.
    void declareOverrideEffects(configmerge::MergeResult& result, const toml::table& overrides) {
      const auto* effects = overrides.get_as<toml::table>("effects");
      if (effects == nullptr) {
        return;
      }
      const auto declared = [](const std::vector<configmerge::EffectDeclaration>& declarations, std::string_view name) {
        return std::ranges::find(declarations, name, &configmerge::EffectDeclaration::name) != declarations.end();
      };
      const auto declare = [&](std::string_view kind, std::vector<configmerge::EffectDeclaration>& own,
                               const std::vector<configmerge::EffectDeclaration>& other, std::string_view otherKind) {
        const auto* names = effects->get_as<toml::table>(kind);
        if (names == nullptr) {
          return;
        }
        for (const auto& [name, value] : *names) {
          if (declared(other, name.str())) {
            emitDiag(
                ConfigDiagnostic::Severity::Warning, nullptr,
                std::format("ignoring effects.{}.{} ({} with this name is declared)", kind, name.str(), otherKind)
            );
            if (auto* merged = result.merged["effects"][kind].as_table()) {
              merged->erase(name.str());
            }
            continue;
          }
          if (!declared(own, name.str())) {
            own.push_back({.name = std::string(name.str()), .source = {}});
          }
        }
      };
      declare("preset", result.presets, result.pools, "pool");
      declare("pool", result.pools, result.presets, "preset");
    }

    constexpr int kFloatingButtonCornerRadius = 100; // Larger than any button: a circle.

    // The floating layout (layout.mode = "floating", or its deprecated alias "stacking") swaps the title bar's
    // built-in defaults for macOS-style ones: bars on, round traffic-light buttons. Each default applies only when the
    // document does not set the key, so user and include values (Noctalia's generated colors) always win. They are
    // recorded in config.floatingTitleBar for every workspace in the floating layout (window resolution applies them
    // under window rules), and also written into the global title bar when the global layout.mode is floating.
    void applyFloatingTitleBarDefaults(Config& config, const toml::table& document) {
      const auto unset = [&document](std::string_view path) { return document.at_path(path).node() == nullptr; };
      auto& defaults = config.floatingTitleBar;
      defaults = {};
      if (unset("appearance.title_bar.mode")) {
        defaults.mode = TitleBarMode::On;
      }
      if (unset("appearance.title_bar.button_corner_radius")) {
        defaults.buttonCornerRadius = kFloatingButtonCornerRadius;
      }
      if (unset("colors.title_bar.close")) {
        defaults.close = {1.0F, 0.3725490F, 0.3411765F, 1.0F}; // #ff5f57
      }
      if (unset("colors.title_bar.minimize")) {
        defaults.minimize = {0.9960784F, 0.7372549F, 0.1803922F, 1.0F}; // #febc2e
      }
      if (unset("colors.title_bar.maximize")) {
        defaults.maximize = {0.1568627F, 0.7843137F, 0.2509804F, 1.0F}; // #28c840
      }
      if (config.layout.mode != LayoutMode::Stacking) {
        return;
      }
      auto& bar = config.appearance.titleBar;
      auto& colors = config.colors.titleBar;
      bar.mode = defaults.mode.value_or(bar.mode);
      bar.buttonCornerRadius = defaults.buttonCornerRadius.value_or(bar.buttonCornerRadius);
      colors.close = defaults.close.value_or(colors.close);
      colors.minimize = defaults.minimize.value_or(colors.minimize);
      colors.maximize = defaults.maximize.value_or(colors.maximize);
    }

  } // namespace

  DropZoneAction DropZoneActions::forRegion(WindowRegion region) const {
    return (*this.*kDropZoneActionMembers[static_cast<size_t>(region)]).value_or(DropZoneAction::Region);
  }

  ConfigParseOutcome parseConfig(
      Config& out, toml::table& base, Config& baseConfig, toml::table& effective, const std::filesystem::path* rootPath,
      std::vector<std::filesystem::path>* baseFiles
  ) {
    ConfigStore& store = configStore();
    try {
      configmerge::MergeResult result;
      if (rootPath != nullptr) {
        result = configmerge::mergeWithIncludes(*rootPath);
      }
      store.setMissingIncludes(result.missingIncludes);
      for (auto& diagnostic : result.diagnostics) {
        store.addDiagnostic(std::move(diagnostic));
      }
      for (const auto& path : result.loadedFiles) {
        store.addWatchPath(path);
        if (baseFiles != nullptr) {
          baseFiles->push_back(path);
        }
      }
      toml::table baseCopy = result.merged;
      // The base alone, read before overrides declare anything, so clients see every handwritten value in the form
      // Umbriel reports it. The full read below reports this document's problems, so drop the duplicates.
      Config baseLoaded;
      if (rootPath == nullptr) {
        baseLoaded.keybinds = defaultKeybinds();
      }
      {
        const auto mark = static_cast<std::ptrdiff_t>(store.diagnostics().size());
        std::vector<EffectReference> baseReferences;
        {
          Section root(baseCopy, "", store.mutableDiagnostics());
          registry::ReadContext context{
              .loaded = baseLoaded,
              .effectReferences = baseReferences,
              .keybindLayers = result.keybindLayers,
              .presetDeclarations = result.presets,
              .poolDeclarations = result.pools
          };
          registry::readFields(root, configFields(), baseLoaded, context);
          applyFloatingTitleBarDefaults(baseLoaded, baseCopy);
        }
        auto& diagnostics = store.mutableDiagnostics();
        diagnostics.erase(diagnostics.begin() + mark, diagnostics.end());
      }
      configoverrides::overlay(result.merged, store.persistedOverrides());
      declareOverrideEffects(result, store.persistedOverrides());
      configoverrides::overlay(result.merged, store.overrides());
      declareOverrideEffects(result, store.overrides());
      if ((result.missingIncludes || result.missingOptionalIncludes) && result.merged.contains("drm")) {
        emitDiag(
            ConfigDiagnostic::Severity::Error, nullptr, "cannot safely load DRM policy while an include is missing"
        );
        return ConfigParseOutcome::Failed;
      }
      if (result.hadError) {
        return ConfigParseOutcome::Failed;
      }

      Config loaded;
      if (rootPath == nullptr) {
        // Without a file the session runs the default binds, which overrides only add to.
        loaded.keybinds = defaultKeybinds();
      }
      std::vector<EffectReference> effectReferences;
      {
        Section root(result.merged, "", store.mutableDiagnostics());
        registry::ReadContext context{
            .loaded = loaded,
            .effectReferences = effectReferences,
            .keybindLayers = result.keybindLayers,
            .presetDeclarations = result.presets,
            .poolDeclarations = result.pools
        };
        registry::readFields(root, configFields(), loaded, context);
        applyFloatingTitleBarDefaults(loaded, result.merged);
        auto& titleBar = loaded.appearance.titleBar;
        if (titleBar.buttonSize == 0 || titleBar.buttonSize > titleBar.height) {
          const int used = std::clamp(titleBar.buttonSize, 1, titleBar.height);
          warnAt(
              result.merged.at_path("appearance.title_bar.button_size").node()->source(),
              "appearance.title_bar.button_size = {} out of range (-1 or 1 to height {}), clamped to {}",
              titleBar.buttonSize, titleBar.height, used
          );
        }
        if (titleBar.buttonGlyphSize == 0) {
          warnAt(
              result.merged.at_path("appearance.title_bar.button_glyph_size").node()->source(),
              "appearance.title_bar.button_glyph_size = 0 out of range (-1 or 1 to 128), clamped to 1"
          );
        }
        // A thinner stroke antialiases to nothing visible at scale 1.
        if (titleBar.buttonGlyphStroke != -1.0 && titleBar.buttonGlyphStroke < kMinTitleBarGlyphStroke) {
          warnAt(
              result.merged.at_path("appearance.title_bar.button_glyph_stroke").node()->source(),
              "appearance.title_bar.button_glyph_stroke = {} out of range (-1 or {} to 16), clamped to {}",
              titleBar.buttonGlyphStroke, kMinTitleBarGlyphStroke, kMinTitleBarGlyphStroke
          );
        }
        clampTitleBarStyle(titleBar);
        warnScrollButtonBinds(loaded);
        validateEffectReferences(loaded, effectReferences);
        auto& workspaces = loaded.animation.workspaces;
        if (workspaces.style == WorkspaceAnimationStyle::Reveal) {
          const auto* preset = findEffectPreset(loaded.effects, workspaces.effect);
          if (preset == nullptr || preset->inert()) {
            warnAt(
                result.merged.at_path("animation.workspaces.style").node()->source(),
                "ignoring animation.workspaces.style (reveal requires an animation preset with a shader)"
            );
            workspaces.style = WorkspaceAnimationStyle::Slide;
          }
        }
      }

      // Reject config if any error-level diagnostics were emitted.
      const bool hasErrors = std::ranges::any_of(store.diagnostics(), [](const ConfigDiagnostic& d) {
        return d.severity == ConfigDiagnostic::Severity::Error;
      });
      if (hasErrors) {
        return ConfigParseOutcome::Failed;
      }

      out = std::move(loaded);
      base = std::move(baseCopy);
      baseConfig = std::move(baseLoaded);
      effective = std::move(result.merged);
      return ConfigParseOutcome::Loaded;
    } catch (const std::exception& exception) {
      emitDiag(ConfigDiagnostic::Severity::Error, nullptr, std::format("config load error: {}", exception.what()));
    } catch (...) {
      emitDiag(ConfigDiagnostic::Severity::Error, nullptr, "config load error: unknown error");
    }
    return ConfigParseOutcome::Failed;
  }

  registry::Descriptions registry::describeConfig(const Config& values) {
    Descriptions keys;
    describeFields(configFields(), values, "", keys);
    return keys;
  }

  const Config::Input::Device* Config::Input::findDevice(std::string_view name) const {
    const auto found = std::ranges::find_if(devices, [name](const Device& device) { return device.name == name; });
    return found == devices.end() ? nullptr : &*found;
  }

} // namespace umbriel
