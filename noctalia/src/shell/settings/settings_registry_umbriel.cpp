#include "compositors/umbriel/umbriel_config_client.h"
#include "compositors/umbriel/umbriel_keybinds.h"
#include "i18n/i18n.h"
#include "shell/settings/settings_registry.h"
#include "shell/settings/settings_registry_common.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdint>
#include <initializer_list>
#include <memory>
#include <nlohmann/json.hpp>
#include <string>
#include <string_view>
#include <vector>

// Umbriel compositor options edited through the control socket (see UmbrielConfigClient). Entries use the path
// {"umbriel", "<dotted.umbriel.key>"}; SettingsWindow routes writes and resets on that prefix to the client instead of
// Noctalia's own config. Ranges mirror `umbriel config schema --json`.
namespace settings::registry {

  namespace {

    using compositors::umbriel::UmbrielConfigClient;

    enum class Kind : std::uint8_t { Toggle, Int, Float, Enum, FontFamily, Color };

    struct Row {
      std::string_view key;
      std::string_view group;
      Kind kind;
      double min = 0.0;
      double max = 0.0;
      double step = 1.0;
      double defaultNumber = 0.0; // also the default bool for Toggle (0/1)
      std::initializer_list<std::string_view> values = {};
      std::string_view suffix = {};
    };

    // clang-format off
    constexpr Row kRows[] = {
        // Appearance
        {"appearance.border_width", "appearance", Kind::Int, 0, 100, 1, 2, {}, "px"},
        {"appearance.corner_radius", "appearance", Kind::Int, 0, 100, 1, 12, {}, "px"},
        {"appearance.corner_shape", "appearance", Kind::Enum, 0, 0, 0, 0, {"smooth", "circular"}},
        {"appearance.prefer_no_csd", "appearance", Kind::Toggle, 0, 0, 0, 1},
        {"appearance.shadow.enabled", "appearance", Kind::Toggle, 0, 0, 0, 1},
        // Title bars. `ui.*` and match_noctalia are page-level keys the client maps onto real keys (see
        // UmbrielConfigClient::isVirtualKey).
        {"appearance.title_bar.mode", "title-bar", Kind::Enum, 0, 0, 0, 0, {"off", "negotiated", "on", "forced"}},
        {"appearance.title_bar.height", "title-bar", Kind::Int, 16, 128, 1, 28, {}, "px"},
        {"ui.title_bar.font_family", "title-bar", Kind::FontFamily},
        {"ui.title_bar.font_size", "title-bar", Kind::Int, 6, 48, 1, 10, {}, "pt"},
        {"appearance.title_bar.title_align", "title-bar", Kind::Enum, 0, 0, 0, 0, {"left", "center", "right"}},
        {"appearance.title_bar.button_position", "title-bar-buttons", Kind::Enum, 0, 0, 0, 0, {"right", "left"}},
        {"ui.title_bar.button.minimize", "title-bar-buttons", Kind::Toggle, 0, 0, 0, 1},
        {"ui.title_bar.button.maximize", "title-bar-buttons", Kind::Toggle, 0, 0, 0, 1},
        {"ui.title_bar.button.close", "title-bar-buttons", Kind::Toggle, 0, 0, 0, 1},
        {"ui.title_bar.button_order", "title-bar-buttons", Kind::Enum, 0, 0, 0, 0, {"default", "reversed", "macos"}},
        {"ui.title_bar.round_buttons", "title-bar-buttons", Kind::Toggle, 0, 0, 0, 0},
        {"appearance.title_bar.button_size", "title-bar-buttons", Kind::Int, 1, 128, 1, 14, {}, "px"},
        {"appearance.title_bar.button_gap", "title-bar-buttons", Kind::Int, 0, 100, 1, 8, {}, "px"},
        {"appearance.title_bar.button_corner_radius", "title-bar-buttons", Kind::Int, 0, 100, 1, 12, {}, "px"},
        {"appearance.title_bar.button_glyph", "title-bar-buttons", Kind::Enum, 0, 0, 0, 0, {"hover", "always", "never"}},
        {"appearance.title_bar.button_background", "title-bar-buttons", Kind::Toggle, 0, 0, 0, 1},
        {"appearance.title_bar.focus_colors", "title-bar-colors", Kind::Toggle, 0, 0, 0, 0},
        {"colors.title_bar.match_noctalia", "title-bar-colors", Kind::Toggle, 0, 0, 0, 1},
        {"colors.title_bar.background", "title-bar-colors", Kind::Color},
        {"colors.title_bar.background_unfocused", "title-bar-colors", Kind::Color},
        {"colors.title_bar.text", "title-bar-colors", Kind::Color},
        {"colors.title_bar.text_unfocused", "title-bar-colors", Kind::Color},
        {"colors.title_bar.close", "title-bar-colors", Kind::Color},
        {"colors.title_bar.maximize", "title-bar-colors", Kind::Color},
        {"colors.title_bar.minimize", "title-bar-colors", Kind::Color},
        {"colors.title_bar.close_glyph", "title-bar-colors", Kind::Color},
        {"colors.title_bar.maximize_glyph", "title-bar-colors", Kind::Color},
        {"colors.title_bar.minimize_glyph", "title-bar-colors", Kind::Color},
        {"colors.title_bar.close_glyph_hover", "title-bar-colors", Kind::Color},
        {"colors.title_bar.maximize_glyph_hover", "title-bar-colors", Kind::Color},
        {"colors.title_bar.minimize_glyph_hover", "title-bar-colors", Kind::Color},
        // Blur
        {"appearance.blur.enabled", "blur", Kind::Toggle, 0, 0, 0, 1},
        {"appearance.blur.passes", "blur", Kind::Int, 0, 8, 1, 2},
        {"appearance.blur.radius", "blur", Kind::Int, 0, 100, 1, 5, {}, "px"},
        {"appearance.blur.noise", "blur", Kind::Float, 0.0, 1.0, 0.01, 0.02},
        {"appearance.blur.brightness", "blur", Kind::Float, 0.0, 2.0, 0.01, 0.9},
        {"appearance.blur.contrast", "blur", Kind::Float, 0.0, 2.0, 0.01, 0.9},
        {"appearance.blur.saturation", "blur", Kind::Float, 0.0, 2.0, 0.01, 1.1},
        // Animation
        {"animation.enabled", "motion", Kind::Toggle, 0, 0, 0, 1},
        {"animation.duration_ms", "motion", Kind::Int, 1, 10000, 10, 250, {}, "ms"},
        // Input
        {"input.touchpad.enabled", "input", Kind::Toggle, 0, 0, 0, 1},
        {"input.touchpad.tap", "input", Kind::Toggle, 0, 0, 0, 1},
        {"input.touchpad.natural_scroll", "input", Kind::Toggle, 0, 0, 0, 0},
        {"input.touchpad.disable_while_typing", "input", Kind::Toggle, 0, 0, 0, 1},
        {"input.mouse.natural_scroll", "input", Kind::Toggle, 0, 0, 0, 0},
        {"input.keyboard.repeat_rate", "input", Kind::Int, 0, 1000, 1, 25, {}, "/s"},
        {"input.keyboard.repeat_delay", "input", Kind::Int, 0, 10000, 10, 600, {}, "ms"},
        {"input.focus.follows_mouse", "input", Kind::Enum, 0, 0, 0, 0, {"off", "sloppy", "always"}},
        // General
        {"general.mod_key", "general", Kind::Enum, 0, 0, 0, 0, {"Super", "Alt", "Ctrl", "Shift"}},
        {"general.xwayland", "general", Kind::Toggle, 0, 0, 0, 1},
        {"general.focus_on_activate", "general", Kind::Toggle, 0, 0, 0, 0},
        // Layout
        {"layout.gap", "layout", Kind::Int, 0, 500, 1, 8, {}, "px"},
        {"layout.mode", "layout", Kind::Enum, 0, 0, 0, 0, {"scrolling", "dwindle", "master", "floating", "stacking"}},
        {"layout.scrolling.single_window", "layout", Kind::Enum, 0, 0, 0, 0, {"default", "preferred-left", "fill"}},
    };
    // clang-format on

    std::string slug(std::string_view key) {
      std::string out(key);
      for (char& c : out) {
        if (c == '.' || c == '_') {
          c = '-';
        }
      }
      return out;
    }

    std::string capitalized(std::string_view value) {
      std::string out(value);
      if (!out.empty()) {
        out[0] = static_cast<char>(std::toupper(static_cast<unsigned char>(out[0])));
      }
      return out;
    }

    // Translated option label; a label specific to the row ("<row slug>-<value>", for values several rows share under
    // different meanings) wins, and values without a translation fall back to the capitalised value.
    std::string optionLabel(std::string_view key, std::string_view value) {
      std::string label = i18n::tr("settings.umbriel.option." + slug(key) + "-" + std::string(value));
      if (!label.starts_with("!!")) {
        return label;
      }
      label = i18n::tr("settings.umbriel.option." + std::string(value));
      return label.starts_with("!!") ? capitalized(value) : label;
    }

    // Allowed values: the schema's choices when Umbriel reported them (the row's list orders them first), else the
    // row's built-in list. The current value is always offered so an unknown one is shown rather than hidden.
    std::vector<std::string> enumValues(const Row& row, const UmbrielConfigClient::Snapshot& snap, const std::string& current) {
      std::vector<std::string> values;
      for (const auto value : row.values) {
        values.emplace_back(value);
      }
      if (const auto it = snap.choices.find(std::string(row.key)); it != snap.choices.end()) {
        std::vector<std::string> ordered;
        for (const auto& value : values) {
          if (std::ranges::find(it->second, value) != it->second.end()) {
            ordered.push_back(value);
          }
        }
        for (const auto& value : it->second) {
          if (std::ranges::find(ordered, value) == ordered.end()) {
            ordered.push_back(value);
          }
        }
        values = std::move(ordered);
      }
      // "stacking" is the old name of "floating": offer it only to a config that still uses it.
      if (std::ranges::find(values, "floating") != values.end() && current != "stacking") {
        std::erase(values, "stacking");
      }
      if (!current.empty() && std::ranges::find(values, current) == values.end()) {
        values.push_back(current);
      }
      return values;
    }

    std::string tags(const Row& row) {
      std::string out = "umbriel compositor ";
      out += row.key;
      for (char& c : out) {
        if (c == '.' || c == '_') {
          c = ' ';
        }
      }
      return out;
    }

  } // namespace

  void addUmbrielConfigSettings(std::vector<SettingEntry>& entries, const RegistryEnvironment& env) {
    using i18n::tr;
    if (!env.umbrielConfigSupported) {
      return;
    }
    auto& client = UmbrielConfigClient::instance();
    const auto snap = client.snapshot();

    // Status row: loading / error / where changes are saved, plus a reload button.
    std::string status;
    if (snap.needsOverridesFlag) {
      status = tr("settings.umbriel.status.needs-overrides-flag");
    } else if (!snap.error.empty()) {
      status = tr("settings.umbriel.status.error", "error", snap.error);
    } else if (!snap.loaded) {
      status = tr("settings.umbriel.status.loading");
    } else if (snap.overridesPath.empty()) {
      status = tr("settings.umbriel.status.needs-overrides-flag");
    } else {
      status = tr("settings.umbriel.status.saving-to", "path", snap.overridesPath);
    }
    entries.push_back(makeEntry(
        SettingsSection::Umbriel, "saving", tr("settings.umbriel.status.label"), status, {},
        ButtonSetting{
            .label = tr("settings.umbriel.status.reload"),
            .action = [] { UmbrielConfigClient::instance().refresh(); },
            .glyph = "refresh",
        },
        "umbriel compositor overrides save reload"
    ));
    if (!snap.loaded) {
      return;
    }

    const bool matchTheme = UmbrielConfigClient::virtualValue(snap, "colors.title_bar.match_noctalia").get<bool>();
    const double barHeight = [&] {
      const auto* node = UmbrielConfigClient::lookup(snap.effective, "appearance.title_bar.height");
      return node != nullptr && node->is_number() ? node->get<double>() : 28.0;
    }();

    for (const Row& row : kRows) {
      const std::string key(row.key);
      // Newer Umbriel keys: hidden while the running Umbriel does not report them (older binaries).
      if (key == "appearance.title_bar.focus_colors"
          && UmbrielConfigClient::lookup(snap.effective, key) == nullptr) {
        continue;
      }
      // Only a scrolling layout has a lone-window position; hidden for other modes and for Umbriels without the key.
      if (key == "layout.scrolling.single_window") {
        if (UmbrielConfigClient::lookup(snap.effective, key) == nullptr) {
          continue;
        }
        const auto* mode = UmbrielConfigClient::lookup(snap.effective, "layout.mode");
        if (mode != nullptr && mode->is_string() && mode->get<std::string>() != "scrolling") {
          continue;
        }
      }
      // Colours are edited only once theme matching is off; while on, Noctalia's template colours apply.
      if (row.kind == Kind::Color && matchTheme) {
        continue;
      }
      const std::string base = "settings.umbriel." + slug(row.key);
      const std::string title = tr(base + ".label");
      const std::string subtitle = tr(base + ".description");
      const std::string group(row.group);
      const std::vector<std::string> path{"umbriel", key};
      nlohmann::json current;
      if (UmbrielConfigClient::isVirtualKey(key)) {
        current = UmbrielConfigClient::virtualValue(snap, key);
      } else if (const auto* node = UmbrielConfigClient::lookup(snap.effective, key); node != nullptr) {
        current = *node;
      }

      SettingControl control;
      switch (row.kind) {
      case Kind::Toggle:
        control = ToggleSetting{current.is_boolean() ? current.get<bool>() : row.defaultNumber != 0.0};
        break;
      case Kind::Int:
      case Kind::Float: {
        double value = current.is_number() ? current.get<double>() : row.defaultNumber;
        double max = row.max;
        if (key == "appearance.title_bar.button_size") {
          // -1 derives the size from the bar height (about half of it).
          max = std::min(max, barHeight);
          if (value < 0.0) {
            value = std::max(8.0, std::floor((barHeight + 1.0) / 2.0));
          }
        } else if (key == "appearance.title_bar.button_corner_radius" && value < 0.0) {
          // -1 follows the window corner radius.
          const auto* radius = UmbrielConfigClient::lookup(snap.effective, "appearance.corner_radius");
          value = radius != nullptr && radius->is_number() ? radius->get<double>() : row.defaultNumber;
        }
        SliderSetting slider(std::clamp(value, row.min, max), row.min, max, row.step, row.kind == Kind::Int);
        slider.valueSuffix = std::string(row.suffix);
        control = std::move(slider);
        break;
      }
      case Kind::Enum: {
        SelectSetting select;
        select.selectedValue = current.is_string() ? current.get<std::string>() : std::string(*row.values.begin());
        for (const auto& value : enumValues(row, snap, select.selectedValue)) {
          select.options.push_back(SelectOption{value, optionLabel(row.key, value), {}});
        }
        control = std::move(select);
        break;
      }
      case Kind::FontFamily: {
        const std::string family = current.is_string() ? current.get<std::string>() : std::string("sans");
        if (env.fontFamilies.empty()) {
          control = TextSetting{.value = family, .placeholder = "sans"};
        } else {
          control = SearchPickerSetting{
              .options = env.fontFamilies,
              .selectedValue = family,
              .placeholder = "sans",
              .emptyText = tr("ui.controls.search-picker.empty"),
              .preferredHeight = 280.0F,
          };
        }
        break;
      }
      case Kind::Color: {
        control = ColorSpecPickerSetting{
            .roles = {},
            .selectedValue = current.is_string() ? current.get<std::string>() : std::string{},
            .allowNone = false,
            .allowCustomColor = true,
            .allowThemeRoles = false,
        };
        break;
      }
      }
      entries.push_back(makeEntry(SettingsSection::Umbriel, group, title, subtitle, path, std::move(control), tags(row)));
    }
  }

  namespace {

    namespace kb = compositors::umbriel::keybinds;

    // Everything an edit callback needs, captured once per registry build.
    struct BindEditContext {
      kb::BindSet current;   // effective binds (tombstones dropped)
      kb::BindSet inherited; // the layer under the persisted overrides: config.toml or Umbriel's built-ins
      std::string modKey;
      std::map<std::string, std::string> labels; // chord -> human label
    };

    // Persists `edited`: the complete set plus tombstones, or removes the override when it equals the inherited set.
    void commitBinds(const BindEditContext& ctx, const kb::BindSet& edited) {
      auto& client = UmbrielConfigClient::instance();
      if (kb::sameBindSet(ctx.inherited, edited)) {
        client.unset("keybinds");
      } else {
        client.set("keybinds", kb::buildOverrideTable(ctx.inherited, edited, ctx.modKey));
      }
    }

    std::string groupSlug(const std::string& group) {
      std::string out;
      for (const char c : group) {
        if (std::isalnum(static_cast<unsigned char>(c)) != 0) {
          out += static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
        } else if (!out.empty() && out.back() != '-') {
          out += '-';
        }
      }
      while (!out.empty() && out.back() == '-') {
        out.pop_back();
      }
      return out;
    }

  } // namespace

  void addUmbrielKeybindSettings(std::vector<SettingEntry>& entries, const RegistryEnvironment& env) {
    using i18n::tr;
    if (!env.umbrielConfigSupported) {
      return;
    }
    const auto snap = UmbrielConfigClient::instance().snapshot();
    if (!snap.loaded) {
      return;
    }
    const auto* effectiveTable = UmbrielConfigClient::lookup(snap.effective, "keybinds");
    if (effectiveTable == nullptr) {
      return;
    }
    const auto* baseTable = UmbrielConfigClient::lookup(snap.base, "keybinds");
    const auto* modSetting = UmbrielConfigClient::lookup(snap.effective, "general.mod_key");

    auto ctx = std::make_shared<BindEditContext>();
    ctx->current = kb::bindsFromJson(*effectiveTable);
    ctx->inherited = baseTable != nullptr ? kb::bindsFromJson(*baseTable) : ctx->current;
    ctx->modKey = kb::effectiveModKey(modSetting != nullptr ? *modSetting : nlohmann::json(), env.umbrielNested);

    const auto summaryOf = [&](const nlohmann::json& entry) -> std::string {
      const auto it = snap.actions.find(kb::actionName(entry));
      return it != snap.actions.end() ? it->second.first : std::string{};
    };

    struct Row {
      std::string chord;
      std::string group;
      std::string label;
    };
    std::vector<Row> rows;
    for (const auto& [chord, entry] : ctx->current) {
      const auto it = snap.actions.find(kb::actionName(entry));
      const std::string apiGroup = it != snap.actions.end() ? it->second.second : std::string{};
      rows.push_back({chord, kb::groupFor(chord, entry, apiGroup), kb::humanLabel(entry, summaryOf(entry))});
      ctx->labels[chord] = rows.back().label;
    }
    std::ranges::stable_sort(rows, [](const Row& a, const Row& b) {
      const int oa = kb::groupOrder(a.group);
      const int ob = kb::groupOrder(b.group);
      return oa != ob ? oa < ob : a.label < b.label;
    });

    const bool overridden = UmbrielConfigClient::isOverridden(snap, "keybinds");
    entries.push_back(makeEntry(
        SettingsSection::Keybinds, "umbriel-keys-status", tr("settings.umbriel-keybinds.status.label"),
        tr("settings.umbriel-keybinds.status.description", "mod", ctx->modKey), {},
        ButtonSetting{
            .label = tr("settings.umbriel-keybinds.reset-all"),
            .action = [] { UmbrielConfigClient::instance().unset("keybinds"); },
            .glyph = "refresh",
            .variant = overridden ? ButtonVariant::Default : ButtonVariant::Ghost,
        },
        "umbriel compositor keybinds shortcuts hotkeys reset"
    ));

    for (const Row& row : rows) {
      const auto parsed = kb::parseChord(row.chord);
      const bool editable = parsed.has_value() && kb::isKeyboardChord(*parsed);
      UmbrielBindSetting control;
      control.chord = row.chord;
      control.modKey = ctx->modKey;
      control.editable = editable;
      control.canReset = !kb::sameBindSet(kb::resetBind(ctx->current, ctx->inherited, row.chord, ctx->modKey), ctx->current);
      control.onChange = [ctx, from = row.chord](const std::string& to) -> std::string {
        if (kb::sameChord(from, to, ctx->modKey)) {
          return {};
        }
        if (const auto other = kb::findConflict(ctx->current, to, from, ctx->modKey)) {
          const auto label = ctx->labels.find(*other);
          return tr(
              "settings.umbriel-keybinds.conflict", "chord", kb::displayChord(to), "action",
              label != ctx->labels.end() ? label->second : *other
          );
        }
        commitBinds(*ctx, kb::rebind(ctx->current, from, to, ctx->modKey));
        return {};
      };
      control.onReset = [ctx, chord = row.chord] {
        commitBinds(*ctx, kb::resetBind(ctx->current, ctx->inherited, chord, ctx->modKey));
      };
      entries.push_back(makeEntry(
          SettingsSection::Keybinds, "umbriel-keys-" + groupSlug(row.group), row.label,
          tr("settings.umbriel-keybinds.row-description", "chord", kb::displayChord(row.chord)), {}, std::move(control),
          "umbriel compositor keybind shortcut hotkey " + row.chord + " " + row.group
      ));
    }
  }

} // namespace settings::registry
