#include "compositors/umbriel/umbriel_config_client.h"
#include "compositors/umbriel/umbriel_keybinds.h"
#include "tests/test_check.h"

#include <chrono>
#include <cstdlib>
#include <fstream>
#include <print>
#include <sstream>
#include <thread>

using namespace compositors::umbriel::keybinds;
using nlohmann::json;

namespace {

  BindSet sample() {
    return bindsFromJson(json::parse(R"({
      "Mod+Q": {"action": "window-close", "repeat": false},
      "Mod+Return": {"action": "spawn kitty", "repeat": false},
      "Mod+Left": "window-focus-left",
      "Mod": "spawn noctalia msg panel-toggle control-center",
      "Mod+WheelUp": "window-focus-left",
      "Mod+Space": "unbind",
      "XF86AudioMute": {"action": "spawn noctalia msg volume-mute", "allow_when_locked": true}
    })"));
  }

  void testParseFormat() {
    const auto c = parseChord("mod+shift+S");
    TEST_CHECK(c && c->mods == (mod::Mod | mod::Shift) && c->key == "S");
    TEST_CHECK(formatChord(*c) == "Mod+Shift+S");
    TEST_CHECK(formatChord(*parseChord("Shift+Ctrl+Alt+x")) == "Ctrl+Alt+Shift+x");
    const auto lone = parseChord("Mod");
    TEST_CHECK(lone && lone->key.empty() && !isKeyboardChord(*lone));
    TEST_CHECK(formatChord(*lone) == "Mod");
    TEST_CHECK(!parseChord(""));
    TEST_CHECK(!parseChord("Mod++S"));
    TEST_CHECK(!parseChord("S+Mod"));
    TEST_CHECK(!isKeyboardChord(*parseChord("Mod+WheelUp")));
    TEST_CHECK(isKeyboardChord(*parseChord("Alt+Tab")));
    TEST_CHECK(expandMod("Mod+Shift+Q", "Super") == "Shift+Super+Q");
    TEST_CHECK(expandMod("Mod+Q", "Alt") == "Alt+Q");
    TEST_CHECK(displayChord("Mod+Shift+S") == "Mod + Shift + S");
  }

  void testSameChord() {
    TEST_CHECK(sameChord("Mod+Space", "Super+space", "Super"));
    TEST_CHECK(!sameChord("Mod+Space", "Super+space", "Alt"));
    TEST_CHECK(sameChord("Mod+Tab", "Alt+Tab", "Alt"));
    TEST_CHECK(!sameChord("Mod+Tab", "Alt+Tab", "Super"));
    TEST_CHECK(!sameChord("Mod+Shift+S", "Mod+S", "Super"));
  }

  void testChordFromKey() {
    TEST_CHECK(chordFromKey("Q", mod::Super, "Super") == "Mod+Q");
    TEST_CHECK(chordFromKey("Q", mod::Alt, "Alt") == "Mod+Q");
    TEST_CHECK(chordFromKey("Q", mod::Alt, "Super") == "Alt+Q");
    TEST_CHECK(chordFromKey("S", mod::Super | mod::Shift | mod::Ctrl, "Super") == "Mod+Ctrl+Shift+S");
    TEST_CHECK(chordFromKey("Print", 0, "Super") == "Print");
    TEST_CHECK(effectiveModKey(json(nullptr), false) == "Super");
    TEST_CHECK(effectiveModKey(json(nullptr), true) == "Alt");
    TEST_CHECK(effectiveModKey(json("control"), true) == "Ctrl");
  }

  void testBinds() {
    const BindSet binds = sample();
    TEST_CHECK(binds.size() == 6); // tombstone dropped
    TEST_CHECK(actionText(binds.at("Mod+Q")) == "window-close");
    TEST_CHECK(actionName(binds.at("Mod+Return")) == "spawn");
    TEST_CHECK(actionArgs(binds.at("Mod+Return")) == "kitty");
    TEST_CHECK(actionArgs(binds.at("Mod+Left")).empty());
  }

  void testConflict() {
    const BindSet binds = sample();
    TEST_CHECK(findConflict(binds, "Super+q", "Mod+Return", "Super") == std::optional<std::string>("Mod+Q"));
    TEST_CHECK(!findConflict(binds, "Mod+Q", "Mod+Q", "Super")); // own chord is no conflict
    TEST_CHECK(!findConflict(binds, "Mod+Shift+Q", "Mod+Q", "Super"));
    TEST_CHECK(!findConflict(binds, "Mod+Space", "Mod+Q", "Super")); // tombstoned chord is free
  }

  void testRebind() {
    const BindSet binds = sample();
    BindSet moved = rebind(binds, "Mod+Q", "Mod+Shift+Q", "Super");
    TEST_CHECK(!moved.contains("Mod+Q") && moved.at("Mod+Shift+Q") == binds.at("Mod+Q"));
    TEST_CHECK(moved.size() == binds.size());
    // Rebinding onto another bind replaces it (the caller confirmed the conflict).
    BindSet stolen = rebind(binds, "Mod+Q", "Super+return", "Super");
    TEST_CHECK(stolen.size() == binds.size() - 1);
    TEST_CHECK(actionText(stolen.at("Super+return")) == "window-close");
    TEST_CHECK(!stolen.contains("Mod+Return"));
    TEST_CHECK(rebind(binds, "Nope", "X", "Super") == binds);
  }

  void testReset() {
    const BindSet defaults = sample();
    BindSet edited = rebind(defaults, "Mod+Q", "Mod+Shift+Q", "Super");
    BindSet restored = resetBind(edited, defaults, "Mod+Shift+Q", "Super");
    TEST_CHECK(restored == defaults);
    TEST_CHECK(resetBind(defaults, defaults, "Mod+Q", "Super") == defaults); // already default
    BindSet extra = defaults;
    extra["Mod+Z"] = "window-minimize";
    TEST_CHECK(resetBind(extra, defaults, "Mod+Z", "Super") == extra); // no default for a custom bind
    // A default chord now used by another action is taken over by the reset.
    BindSet swapped = rebind(defaults, "Mod+Return", "Mod+Q", "Super");
    swapped["Mod+X"] = defaults.at("Mod+Q");
    BindSet back = resetBind(swapped, defaults, "Mod+X", "Super");
    TEST_CHECK(actionText(back.at("Mod+Q")) == "window-close");
  }

  void testOverrideTable() {
    const BindSet inherited = sample();
    // No change: same set, nothing dropped.
    TEST_CHECK(sameBindSet(inherited, inherited));
    BindSet edited = rebind(inherited, "Mod+Q", "Mod+Shift+Q", "Super");
    TEST_CHECK(!sameBindSet(inherited, edited));
    const json table = buildOverrideTable(inherited, edited, "Super");
    TEST_CHECK(table.size() == inherited.size() + 1);
    TEST_CHECK(table.at("Mod+Q") == "unbind");
    TEST_CHECK(table.at("Mod+Shift+Q") == inherited.at("Mod+Q"));
    // Every other bind is intact.
    for (const auto& [chord, entry] : inherited) {
      if (chord != "Mod+Q") {
        TEST_CHECK(table.at(chord) == entry);
      }
    }
    // A re-spelled chord (Super+Return -> already Mod+Return) needs no tombstone.
    BindSet respelled = inherited;
    respelled.erase("Mod+Return");
    respelled["Super+Return"] = inherited.at("Mod+Return");
    const json t2 = buildOverrideTable(inherited, respelled, "Super");
    TEST_CHECK(!t2.contains("Mod+Return"));
    TEST_CHECK(t2.at("Super+Return") == inherited.at("Mod+Return"));
    // Round trip through bindsFromJson drops tombstones again.
    TEST_CHECK(bindsFromJson(table) == edited);
  }

  void testGroups() {
    const BindSet binds = sample();
    TEST_CHECK(groupFor("XF86AudioMute", binds.at("XF86AudioMute"), "Apps") == "Media");
    TEST_CHECK(groupFor("Mod+Return", binds.at("Mod+Return"), "Apps") == "Apps");
    TEST_CHECK(groupFor("Mod+WheelUp", binds.at("Mod+WheelUp"), "Focus") == "Mouse");
    TEST_CHECK(groupFor("Mod+Left", binds.at("Mod+Left"), "") == "Other");
    TEST_CHECK(groupOrder("Apps") < groupOrder("Focus"));
    TEST_CHECK(groupOrder("Media") < groupOrder("Mouse"));
    TEST_CHECK(groupOrder("Other") > groupOrder("Mouse"));
    TEST_CHECK(humanLabel(binds.at("Mod+Left"), "Focus window left") == "Focus window left");
    TEST_CHECK(humanLabel(binds.at("Mod+Return"), "Run a command") == "Run: kitty");
    TEST_CHECK(humanLabel(binds.at("Mod+Q"), "") == "Window close");
    TEST_CHECK(humanLabel(binds.at("Mod"), "Run a command") == "Noctalia: panel-toggle control-center");
  }

  // UMBRIEL_E2E=1 against a running Umbriel started with --overrides: change one chord through the same code path the
  // settings page uses, check every other bind survives and that Umbriel accepts the overrides file.
  void testLive() {
    using compositors::umbriel::UmbrielConfigClient;
    auto& client = UmbrielConfigClient::instance();
    const auto waitFor = [&](auto&& done) {
      for (int i = 0; i < 80; ++i) {
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
        const auto snap = client.snapshot();
        if (snap.loaded && !snap.saving && done(snap)) {
          return true;
        }
      }
      return false;
    };
    client.refresh();
    TEST_CHECK(waitFor([](const auto&) { return true; }));
    const auto before = client.snapshot();
    const BindSet current = bindsFromJson(*UmbrielConfigClient::lookup(before.effective, "keybinds"));
    const BindSet inherited = bindsFromJson(*UmbrielConfigClient::lookup(before.base, "keybinds"));
    TEST_CHECK(current.size() > 20 && current == inherited);
    TEST_CHECK(before.actions.contains("window-close"));
    const std::string modKey = "Alt"; // the nested test session
    BindSet edited = rebind(current, "Mod+Q", "Mod+Shift+Q", modKey);
    client.set("keybinds", buildOverrideTable(inherited, edited, modKey));
    TEST_CHECK(waitFor([](const auto& s) { return UmbrielConfigClient::isOverridden(s, "keybinds"); }));
    const auto after = client.snapshot();
    TEST_CHECK(after.error.empty());
    const BindSet now = bindsFromJson(*UmbrielConfigClient::lookup(after.effective, "keybinds"));
    TEST_CHECK(now == edited);
    TEST_CHECK(!now.contains("Mod+Q") && actionText(now.at("Mod+Shift+Q")) == "window-close");
    TEST_CHECK(now.size() == current.size());
    std::println("live: {} binds intact after moving Mod+Q, overrides at {}", now.size(), after.overridesPath);
    if (const char* bin = std::getenv("UMBRIEL_BIN"); bin != nullptr && std::getenv("UMBRIEL_CONFIG") != nullptr) {
      const std::string cmd = std::string(bin) + " config validate -c " + std::getenv("UMBRIEL_CONFIG") + " --overrides " +
          after.overridesPath + " > /dev/null 2>&1";
      TEST_CHECK(std::system(cmd.c_str()) == 0);
      std::println("live: umbriel config validate accepted the overrides file");
    }
    // Reset: dropping the override restores the inherited set.
    client.unset("keybinds");
    TEST_CHECK(waitFor([](const auto& s) { return !UmbrielConfigClient::isOverridden(s, "keybinds"); }));
    const BindSet restored = bindsFromJson(*UmbrielConfigClient::lookup(client.snapshot().effective, "keybinds"));
    TEST_CHECK(restored == inherited);
    std::println("live: reset restored the original {} binds", restored.size());
  }

} // namespace

int main() {
  testParseFormat();
  testSameChord();
  testChordFromKey();
  testBinds();
  testConflict();
  testRebind();
  testReset();
  testOverrideTable();
  testGroups();
  if (const char* e2e = std::getenv("UMBRIEL_E2E"); e2e != nullptr && std::string_view(e2e) == "1") {
    testLive();
  }
  return 0;
}
