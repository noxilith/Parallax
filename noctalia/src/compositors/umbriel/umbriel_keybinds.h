#pragma once

#include <cstdint>
#include <map>
#include <nlohmann/json.hpp>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace compositors::umbriel::keybinds {

  // Pure helpers for editing Umbriel's `[keybinds]` table (chord -> "action args" | {action = ..., repeat = ...}).
  // Umbriel merges the persisted overrides layer over config.toml per chord, and a chord set to "unbind" removes an
  // inherited bind. Because defining the table replaces the built-in bind set, edits always write the COMPLETE bind
  // set plus tombstones for inherited chords that were dropped.

  namespace mod {
    inline constexpr std::uint32_t Ctrl = 1U << 0;
    inline constexpr std::uint32_t Alt = 1U << 1;
    inline constexpr std::uint32_t Shift = 1U << 2;
    inline constexpr std::uint32_t Super = 1U << 3;
    inline constexpr std::uint32_t Mod = 1U << 4; // symbolic `Mod` (general.mod_key)
  } // namespace mod

  struct Chord {
    std::uint32_t mods = 0;
    std::string key; // key name as written (keysym name, "WheelUp", "Button1", ...); empty for a lone modifier
    bool operator==(const Chord&) const = default;
  };

  // Parses "Mod+Shift+S". Modifier names are case-insensitive (Mod, Super/Logo/Win/Meta, Ctrl/Control, Alt, Shift).
  // A chord with only modifiers ("Mod") yields an empty key. Returns nullopt for an empty or malformed chord.
  std::optional<Chord> parseChord(std::string_view text);
  // Canonical spelling: Mod+Ctrl+Alt+Shift+Super order, key last.
  std::string formatChord(const Chord& chord);
  // The modifier `Mod` stands for: "Super" (default), "Alt", "Ctrl" or "Shift" (matches general.mod_key).
  // Returns the resolved chord (Mod replaced) with a lower-cased key, so equal chords compare equal.
  Chord resolveChord(const Chord& chord, std::string_view modKey);
  // `chord` with `Mod` spelled out as `modKey` ("Mod+Q" -> "Super+Q"), key case kept; for display and key parsing.
  std::string expandMod(std::string_view chord, std::string_view modKey);
  // True when both spellings name the same physical chord under `modKey`.
  bool sameChord(std::string_view a, std::string_view b, std::string_view modKey);
  // True for wheel and mouse-button chords and lone-modifier chords, which cannot be recorded from the keyboard.
  bool isKeyboardChord(const Chord& chord);
  // Builds the chord string for a recorded key: `keyName` is the keysym name; `pressed` uses mod::Ctrl/Alt/Shift/Super.
  // The held modifier that equals `modKey` is written as `Mod`. A recorded key without a modifier stays bare.
  std::string chordFromKey(std::string_view keyName, std::uint32_t pressed, std::string_view modKey);

  // The modifier name `Mod` resolves to: the configured `general.mod_key`, else Alt when nested, else Super.
  std::string effectiveModKey(const nlohmann::json& modKeySetting, bool nested);

  // chord -> bind entry, the shape Umbriel reports and accepts.
  using BindSet = std::map<std::string, nlohmann::json>;

  // Reads a `keybinds` table; entries set to the string "unbind" (tombstones) are dropped.
  BindSet bindsFromJson(const nlohmann::json& keybindsTable);
  // The action text of an entry ("window-close", "spawn kitty"); entries with only a `release` action yield that.
  std::string actionText(const nlohmann::json& entry);
  std::string actionName(const nlohmann::json& entry); // first word of actionText
  std::string actionArgs(const nlohmann::json& entry); // remainder of actionText

  // A chord of `binds` (other than `except`) that resolves to the same physical chord as `chord`.
  std::optional<std::string>
  findConflict(const BindSet& binds, std::string_view chord, std::string_view except, std::string_view modKey);

  // Moves the entry bound to `from` onto `to`. An existing different bind on `to` is replaced (callers confirm first).
  BindSet rebind(const BindSet& binds, const std::string& from, const std::string& to, std::string_view modKey);

  // Restores the bind of `chord` to what `defaults` says: the chord(s) of `defaults` carrying the same entry replace
  // the current chord. Returns the modified set, or the input when `defaults` has no such entry.
  BindSet resetBind(const BindSet& current, const BindSet& defaults, const std::string& chord, std::string_view modKey);

  // The `keybinds` table to persist: every bind of `edited`, plus "unbind" for each chord of `inherited` (the layer the
  // overrides sit on) that `edited` no longer binds, so removed or moved chords stay removed.
  nlohmann::json buildOverrideTable(const BindSet& inherited, const BindSet& edited, std::string_view modKey);

  // True when `edited` is the same set as `inherited`, i.e. no override is needed.
  bool sameBindSet(const BindSet& a, const BindSet& b);

  // Cheatsheet group of an action: Umbriel's own `group`, refined for Noctalia media/volume/brightness spawns, and
  // mouse-wheel chords go to "Mouse".
  std::string groupFor(const std::string& chord, const nlohmann::json& entry, const std::string& apiGroup);
  // Display order of groups; unknown groups sort last.
  int groupOrder(std::string_view group);
  // Human label: the action's one-line summary plus its arguments, e.g. "Switch workspace (--index 3)".
  std::string humanLabel(const nlohmann::json& entry, std::string_view summary);
  // Friendlier chord text for display ("Mod+Shift+S" -> "Mod + Shift + S").
  std::string displayChord(std::string_view chord);

} // namespace compositors::umbriel::keybinds
