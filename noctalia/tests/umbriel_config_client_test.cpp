#include "compositors/umbriel/umbriel_config_client.h"
#include "tests/test_check.h"

#include <chrono>
#include <cstdlib>
#include <print>
#include <thread>

using compositors::umbriel::UmbrielConfigClient;
using nlohmann::json;

namespace {

  UmbrielConfigClient::Snapshot snapshotWith(const json& effective, const json& overrides = json::object()) {
    UmbrielConfigClient::Snapshot snap;
    snap.loaded = true;
    snap.effective = effective;
    snap.overrides = overrides;
    return snap;
  }

  json baseEffective() {
    return json::parse(R"({
      "appearance": {"title_bar": {"font": "sans 10", "buttons": ["minimize", "maximize", "close"],
                                   "button_corner_radius": -1}},
      "colors": {"title_bar": {"background": "#112233ff", "text": "#ffffffff", "close": "#ff0000ff"}}
    })");
  }

  const json* find(const auto& changes, const std::string& key) {
    for (const auto& [k, v] : changes) {
      if (k == key) {
        return v.has_value() ? &*v : nullptr;
      }
    }
    return nullptr;
  }

  void testFont() {
    const auto snap = snapshotWith(baseEffective());
    TEST_CHECK(UmbrielConfigClient::virtualValue(snap, "ui.title_bar.font_family") == "sans");
    TEST_CHECK(UmbrielConfigClient::virtualValue(snap, "ui.title_bar.font_size") == 10.0);
    auto changes = UmbrielConfigClient::expandVirtual(snap, "ui.title_bar.font_family", json("Noto Sans"));
    TEST_CHECK(changes.size() == 1);
    TEST_CHECK(*find(changes, "appearance.title_bar.font") == "Noto Sans 10");
    changes = UmbrielConfigClient::expandVirtual(snap, "ui.title_bar.font_size", json(12));
    TEST_CHECK(*find(changes, "appearance.title_bar.font") == "sans 12");

    auto bold = baseEffective();
    bold["appearance"]["title_bar"]["font"] = "Fira Code Bold 9.5";
    const auto snap2 = snapshotWith(bold);
    TEST_CHECK(UmbrielConfigClient::virtualValue(snap2, "ui.title_bar.font_family") == "Fira Code Bold");
    TEST_CHECK(UmbrielConfigClient::virtualValue(snap2, "ui.title_bar.font_size") == 9.5);
    changes = UmbrielConfigClient::expandVirtual(snap2, "ui.title_bar.font_size", json(11));
    TEST_CHECK(*find(changes, "appearance.title_bar.font") == "Fira Code Bold 11");
  }

  void testButtons() {
    const auto snap = snapshotWith(baseEffective());
    TEST_CHECK(UmbrielConfigClient::virtualValue(snap, "ui.title_bar.button.close") == true);
    TEST_CHECK(UmbrielConfigClient::virtualValue(snap, "ui.title_bar.button_order") == "default");
    auto changes = UmbrielConfigClient::expandVirtual(snap, "ui.title_bar.button.maximize", json(false));
    TEST_CHECK(*find(changes, "appearance.title_bar.buttons") == json::parse(R"(["minimize","close"])"));
    changes = UmbrielConfigClient::expandVirtual(snap, "ui.title_bar.button_order", json("macos"));
    TEST_CHECK(*find(changes, "appearance.title_bar.buttons") == json::parse(R"(["close","minimize","maximize"])"));

    auto mac = baseEffective();
    mac["appearance"]["title_bar"]["buttons"] = json::parse(R"(["close","minimize","maximize"])");
    const auto snapMac = snapshotWith(mac);
    TEST_CHECK(UmbrielConfigClient::virtualValue(snapMac, "ui.title_bar.button_order") == "macos");
    changes = UmbrielConfigClient::expandVirtual(snapMac, "ui.title_bar.button.minimize", json(false));
    TEST_CHECK(*find(changes, "appearance.title_bar.buttons") == json::parse(R"(["close","maximize"])"));
    changes = UmbrielConfigClient::expandVirtual(snapMac, "ui.title_bar.button.minimize", json(true));
    TEST_CHECK(*find(changes, "appearance.title_bar.buttons") == json::parse(R"(["close","minimize","maximize"])"));

    auto none = baseEffective();
    none["appearance"]["title_bar"]["buttons"] = json::array();
    TEST_CHECK(UmbrielConfigClient::virtualValue(snapshotWith(none), "ui.title_bar.button.close") == false);
  }

  void testRound() {
    const auto snap = snapshotWith(baseEffective());
    TEST_CHECK(UmbrielConfigClient::virtualValue(snap, "ui.title_bar.round_buttons") == false);
    auto changes = UmbrielConfigClient::expandVirtual(snap, "ui.title_bar.round_buttons", json(true));
    TEST_CHECK(*find(changes, "appearance.title_bar.button_corner_radius") == 100);

    auto round = baseEffective();
    round["appearance"]["title_bar"]["button_corner_radius"] = 100;
    const auto snapRound = snapshotWith(round, json::parse(R"({"appearance":{"title_bar":{"button_corner_radius":100}}})"));
    TEST_CHECK(UmbrielConfigClient::virtualValue(snapRound, "ui.title_bar.round_buttons") == true);
    TEST_CHECK(UmbrielConfigClient::isOverridden(snapRound, "ui.title_bar.round_buttons"));
    changes = UmbrielConfigClient::expandVirtual(snapRound, "ui.title_bar.round_buttons", json(false));
    TEST_CHECK(changes.size() == 1 && !changes[0].second.has_value());
  }

  void testThemeMatch() {
    const auto snap = snapshotWith(baseEffective());
    TEST_CHECK(UmbrielConfigClient::virtualValue(snap, "colors.title_bar.match_noctalia") == true);
    TEST_CHECK(!UmbrielConfigClient::isOverridden(snap, "colors.title_bar.match_noctalia"));

    // Off: the template colours currently in effect are pinned as overrides, only for keys Umbriel reports.
    const auto off = UmbrielConfigClient::expandVirtual(snap, "colors.title_bar.match_noctalia", json(false));
    TEST_CHECK(off.size() == 3);
    TEST_CHECK(*find(off, "colors.title_bar.background") == "#112233ff");

    // Overrides exist -> switch reads off; turning it on unsets exactly the overridden colour keys.
    const auto overridden = snapshotWith(
        baseEffective(), json::parse(R"({"colors":{"title_bar":{"background":"#aabbccff","text":"#000000ff"}}})")
    );
    TEST_CHECK(UmbrielConfigClient::virtualValue(overridden, "colors.title_bar.match_noctalia") == false);
    TEST_CHECK(UmbrielConfigClient::isOverridden(overridden, "colors.title_bar.match_noctalia"));
    const auto on = UmbrielConfigClient::expandVirtual(overridden, "colors.title_bar.match_noctalia", json(true));
    TEST_CHECK(on.size() == 2);
    for (const auto& [key, value] : on) {
      TEST_CHECK(!value.has_value());
      TEST_CHECK(key == "colors.title_bar.background" || key == "colors.title_bar.text");
    }
    TEST_CHECK(UmbrielConfigClient::expandVirtual(overridden, "colors.title_bar.match_noctalia", std::nullopt).size() == 2);
    TEST_CHECK(UmbrielConfigClient::titleBarColorKeys().size() == 13);
  }

  // Live check against a running Umbriel started with --overrides (UMBRIEL_E2E=1): exercises the worker thread, the
  // debounce and the virtual-key expansion end to end.
  void testLive() {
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
    const auto first = client.snapshot();
    std::println("live: overrides path {}, {} schema choice lists", first.overridesPath, first.choices.size());
    TEST_CHECK(!first.overridesPath.empty());
    TEST_CHECK(first.choices.contains("layout.mode"));
    TEST_CHECK(UmbrielConfigClient::virtualValue(first, "colors.title_bar.match_noctalia") == true);

    client.set("colors.title_bar.match_noctalia", false);
    client.set("ui.title_bar.round_buttons", true);
    client.set("ui.title_bar.font_size", 13);
    client.set("ui.title_bar.button.maximize", false);
    client.set("colors.title_bar.close", "#123456");
    TEST_CHECK(waitFor([](const auto& s) { return UmbrielConfigClient::isOverridden(s, "colors.title_bar.close"); }));
    auto snap = client.snapshot();
    TEST_CHECK(snap.error.empty());
    TEST_CHECK(UmbrielConfigClient::virtualValue(snap, "colors.title_bar.match_noctalia") == false);
    TEST_CHECK(*UmbrielConfigClient::lookup(snap.effective, "appearance.title_bar.button_corner_radius") == 100);
    TEST_CHECK(*UmbrielConfigClient::lookup(snap.effective, "appearance.title_bar.buttons") == json::parse(R"(["minimize","close"])"));
    TEST_CHECK(UmbrielConfigClient::lookup(snap.effective, "appearance.title_bar.font")->get<std::string>().ends_with(" 13"));
    std::println("live: close = {}", UmbrielConfigClient::lookup(snap.effective, "colors.title_bar.close")->get<std::string>());
    // The 13 colour keys are pinned (template values), the picked colour keeps the existing alpha.
    for (const auto& key : UmbrielConfigClient::titleBarColorKeys()) {
      TEST_CHECK(UmbrielConfigClient::isOverridden(snap, key));
    }

    client.unset("colors.title_bar.match_noctalia");
    client.unset("ui.title_bar.round_buttons");
    client.unset("ui.title_bar.font_size");
    client.unset("ui.title_bar.button.maximize");
    TEST_CHECK(waitFor([](const auto& s) { return !UmbrielConfigClient::isOverridden(s, "colors.title_bar.close"); }));
    snap = client.snapshot();
    TEST_CHECK(snap.error.empty());
    TEST_CHECK(snap.overrides.empty() || !snap.overrides.contains("colors"));
    TEST_CHECK(UmbrielConfigClient::virtualValue(snap, "colors.title_bar.match_noctalia") == true);
    TEST_CHECK(!UmbrielConfigClient::isOverridden(snap, "ui.title_bar.round_buttons"));
    std::println("live: restored, overrides = {}", snap.overrides.dump());
  }

} // namespace

int main() {
  testFont();
  testButtons();
  testRound();
  testThemeMatch();
  if (const char* e2e = std::getenv("UMBRIEL_E2E"); e2e != nullptr && std::string_view(e2e) == "1") {
    testLive();
  }
  return 0;
}
