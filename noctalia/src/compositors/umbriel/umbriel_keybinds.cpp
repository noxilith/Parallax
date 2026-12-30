#include "compositors/umbriel/umbriel_keybinds.h"

#include <algorithm>
#include <array>
#include <cctype>

namespace compositors::umbriel::keybinds {

  namespace {

    std::string lower(std::string_view text) {
      std::string out(text);
      for (char& c : out) {
        c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
      }
      return out;
    }

    // Modifier bit for a (case-insensitive) modifier name, 0 when `name` is not a modifier.
    std::uint32_t modifierBit(std::string_view name) {
      const std::string n = lower(name);
      if (n == "mod") {
        return mod::Mod;
      }
      if (n == "ctrl" || n == "control") {
        return mod::Ctrl;
      }
      if (n == "alt") {
        return mod::Alt;
      }
      if (n == "shift") {
        return mod::Shift;
      }
      if (n == "super" || n == "logo" || n == "win" || n == "meta") {
        return mod::Super;
      }
      return 0;
    }

    std::uint32_t modKeyBit(std::string_view modKey) {
      const std::uint32_t bit = modifierBit(modKey);
      return bit == 0 || bit == mod::Mod ? mod::Super : bit;
    }

    std::string trim(std::string_view text) {
      std::size_t b = 0;
      std::size_t e = text.size();
      while (b < e && std::isspace(static_cast<unsigned char>(text[b])) != 0) {
        ++b;
      }
      while (e > b && std::isspace(static_cast<unsigned char>(text[e - 1])) != 0) {
        --e;
      }
      return std::string(text.substr(b, e - b));
    }

  } // namespace

  std::optional<Chord> parseChord(std::string_view text) {
    const std::string spec = trim(text);
    if (spec.empty()) {
      return std::nullopt;
    }
    std::vector<std::string> tokens;
    std::size_t start = 0;
    while (true) {
      const std::size_t plus = spec.find('+', start);
      tokens.push_back(trim(std::string_view(spec).substr(start, plus == std::string::npos ? plus : plus - start)));
      if (plus == std::string::npos) {
        break;
      }
      start = plus + 1;
    }
    Chord chord;
    for (std::size_t i = 0; i < tokens.size(); ++i) {
      const std::string& token = tokens[i];
      if (token.empty()) {
        return std::nullopt;
      }
      const std::uint32_t bit = modifierBit(token);
      if (bit != 0) {
        chord.mods |= bit;
        continue;
      }
      if (i + 1 != tokens.size()) {
        return std::nullopt; // a key must come last
      }
      chord.key = token;
    }
    return chord;
  }

  std::string formatChord(const Chord& chord) {
    std::string out;
    const auto add = [&](std::uint32_t bit, const char* name) {
      if ((chord.mods & bit) != 0) {
        out += name;
        out += '+';
      }
    };
    add(mod::Mod, "Mod");
    add(mod::Ctrl, "Ctrl");
    add(mod::Alt, "Alt");
    add(mod::Shift, "Shift");
    add(mod::Super, "Super");
    if (chord.key.empty()) {
      if (!out.empty()) {
        out.pop_back();
      }
      return out;
    }
    return out + chord.key;
  }

  Chord resolveChord(const Chord& chord, std::string_view modKey) {
    Chord out;
    out.mods = chord.mods;
    if ((out.mods & mod::Mod) != 0) {
      out.mods = (out.mods & ~mod::Mod) | modKeyBit(modKey);
    }
    out.key = lower(chord.key);
    return out;
  }

  std::string expandMod(std::string_view chord, std::string_view modKey) {
    auto parsed = parseChord(chord);
    if (!parsed) {
      return std::string(chord);
    }
    if ((parsed->mods & mod::Mod) != 0) {
      parsed->mods = (parsed->mods & ~mod::Mod) | modKeyBit(modKey);
    }
    return formatChord(*parsed);
  }

  bool sameChord(std::string_view a, std::string_view b, std::string_view modKey) {
    const auto pa = parseChord(a);
    const auto pb = parseChord(b);
    if (!pa || !pb) {
      return a == b;
    }
    return resolveChord(*pa, modKey) == resolveChord(*pb, modKey);
  }

  bool isKeyboardChord(const Chord& chord) {
    if (chord.key.empty()) {
      return false;
    }
    const std::string key = lower(chord.key);
    return !(key.starts_with("wheel") || key.starts_with("button") || key.starts_with("mouse"));
  }

  std::string chordFromKey(std::string_view keyName, std::uint32_t pressed, std::string_view modKey) {
    Chord chord;
    chord.key = std::string(keyName);
    if (chord.key.size() == 1) {
      chord.key[0] = static_cast<char>(std::toupper(static_cast<unsigned char>(chord.key[0])));
    }
    chord.mods = pressed & (mod::Ctrl | mod::Alt | mod::Shift | mod::Super);
    const std::uint32_t bit = modKeyBit(modKey);
    if ((chord.mods & bit) != 0) {
      chord.mods = (chord.mods & ~bit) | mod::Mod;
    }
    return formatChord(chord);
  }

  std::string effectiveModKey(const nlohmann::json& modKeySetting, bool nested) {
    if (modKeySetting.is_string() && !modKeySetting.get<std::string>().empty()) {
      const std::uint32_t bit = modifierBit(modKeySetting.get<std::string>());
      switch (bit) {
      case mod::Alt:
        return "Alt";
      case mod::Ctrl:
        return "Ctrl";
      case mod::Shift:
        return "Shift";
      default:
        return "Super";
      }
    }
    return nested ? "Alt" : "Super";
  }

  BindSet bindsFromJson(const nlohmann::json& table) {
    BindSet out;
    if (!table.is_object()) {
      return out;
    }
    for (const auto& [chord, entry] : table.items()) {
      if (entry.is_string() && entry.get<std::string>() == "unbind") {
        continue;
      }
      out[chord] = entry;
    }
    return out;
  }

  std::string actionText(const nlohmann::json& entry) {
    if (entry.is_string()) {
      return entry.get<std::string>();
    }
    if (entry.is_object()) {
      for (const char* key : {"action", "release"}) {
        if (const auto it = entry.find(key); it != entry.end() && it->is_string()) {
          return it->get<std::string>();
        }
      }
    }
    return {};
  }

  std::string actionName(const nlohmann::json& entry) {
    const std::string text = actionText(entry);
    const std::size_t space = text.find(' ');
    return text.substr(0, space);
  }

  std::string actionArgs(const nlohmann::json& entry) {
    const std::string text = actionText(entry);
    const std::size_t space = text.find(' ');
    return space == std::string::npos ? std::string{} : trim(std::string_view(text).substr(space + 1));
  }

  std::optional<std::string>
  findConflict(const BindSet& binds, std::string_view chord, std::string_view except, std::string_view modKey) {
    for (const auto& [other, entry] : binds) {
      (void)entry;
      if (other == except) {
        continue;
      }
      if (sameChord(other, chord, modKey)) {
        return other;
      }
    }
    return std::nullopt;
  }

  BindSet rebind(const BindSet& binds, const std::string& from, const std::string& to, std::string_view modKey) {
    const auto it = binds.find(from);
    if (it == binds.end()) {
      return binds;
    }
    BindSet out;
    for (const auto& [chord, entry] : binds) {
      if (chord == from || sameChord(chord, to, modKey)) {
        continue;
      }
      out[chord] = entry;
    }
    out[to] = it->second;
    return out;
  }

  BindSet resetBind(const BindSet& current, const BindSet& defaults, const std::string& chord, std::string_view modKey) {
    const auto it = current.find(chord);
    if (it == current.end()) {
      return current;
    }
    const std::string text = actionText(it->second);
    std::vector<std::string> candidates;
    for (const auto& [defChord, entry] : defaults) {
      if (actionText(entry) == text) {
        candidates.push_back(defChord);
      }
    }
    if (candidates.empty()) {
      return current;
    }
    for (const auto& candidate : candidates) {
      if (sameChord(candidate, chord, modKey)) {
        return current; // already on a default chord
      }
    }
    // Prefer a default chord that is not already taken by this same action elsewhere.
    for (const auto& candidate : candidates) {
      bool taken = false;
      for (const auto& [other, entry] : current) {
        if (other != chord && sameChord(other, candidate, modKey) && actionText(entry) == text) {
          taken = true;
        }
      }
      if (!taken) {
        return rebind(current, chord, candidate, modKey);
      }
    }
    return current;
  }

  nlohmann::json buildOverrideTable(const BindSet& inherited, const BindSet& edited, std::string_view modKey) {
    nlohmann::json table = nlohmann::json::object();
    for (const auto& [chord, entry] : edited) {
      table[chord] = entry;
    }
    for (const auto& [chord, entry] : inherited) {
      (void)entry;
      if (table.contains(chord)) {
        continue;
      }
      // A re-spelled chord of the edited set already replaces the inherited bind (later layer wins).
      const bool respelled = std::ranges::any_of(
          edited, [&](const auto& kv) { return sameChord(kv.first, chord, modKey); }
      );
      if (!respelled) {
        table[chord] = "unbind";
      }
    }
    return table;
  }

  bool sameBindSet(const BindSet& a, const BindSet& b) {
    if (a.size() != b.size()) {
      return false;
    }
    return std::ranges::all_of(a, [&](const auto& kv) {
      const auto it = b.find(kv.first);
      return it != b.end() && actionText(it->second) == actionText(kv.second);
    });
  }

  std::string groupFor(const std::string& chord, const nlohmann::json& entry, const std::string& apiGroup) {
    if (const auto parsed = parseChord(chord); parsed && !parsed->key.empty() && !isKeyboardChord(*parsed)) {
      return "Mouse";
    }
    if (actionName(entry) == "spawn") {
      const std::string args = actionArgs(entry);
      for (const char* word : {"volume", "media", "brightness"}) {
        if (args.starts_with("noctalia msg ") && args.find(word) != std::string::npos) {
          return "Media";
        }
      }
    }
    return apiGroup.empty() ? "Other" : apiGroup;
  }

  int groupOrder(std::string_view group) {
    static constexpr std::array<std::string_view, 12> kOrder{"Apps",     "Screenshots", "Focus",   "Move & size",
                                                             "Windows",  "Workspaces",  "Scratchpad", "Overview",
                                                             "System",   "Media",       "Mouse",   "Screencasting"};
    for (std::size_t i = 0; i < kOrder.size(); ++i) {
      if (kOrder[i] == group) {
        return static_cast<int>(i);
      }
    }
    return static_cast<int>(kOrder.size());
  }

  std::string humanLabel(const nlohmann::json& entry, std::string_view summary) {
    const std::string name = actionName(entry);
    const std::string args = actionArgs(entry);
    if (name == "spawn" && args.starts_with("noctalia msg ")) {
      return "Noctalia: " + args.substr(13);
    }
    if (name == "spawn" && !args.empty()) {
      return "Run: " + args;
    }
    std::string label(summary);
    if (label.empty()) {
      label = name;
      std::ranges::replace(label, '-', ' ');
      if (!label.empty()) {
        label[0] = static_cast<char>(std::toupper(static_cast<unsigned char>(label[0])));
      }
    }
    if (!args.empty()) {
      label += " (" + args + ")";
    }
    return label;
  }

  std::string displayChord(std::string_view chord) {
    std::string out;
    for (const char c : chord) {
      out += c;
      if (c == '+') {
        out += ' ';
        out.insert(out.size() - 2, " ");
      }
    }
    return out;
  }

} // namespace compositors::umbriel::keybinds
