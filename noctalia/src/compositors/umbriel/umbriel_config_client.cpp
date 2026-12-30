#include "compositors/umbriel/umbriel_config_client.h"

#include "compositors/umbriel/umbriel_runtime.h"
#include "core/deferred_call.h"
#include "system/process.h"

#include <algorithm>
#include <array>
#include <cctype>
#include <sstream>
#include <utility>

namespace compositors::umbriel {

  namespace {
    constexpr auto kRequestTimeout = std::chrono::milliseconds(3000);

    bool mentionsOverridesFlag(const std::string& error) {
      return error.find("--overrides") != std::string::npos || error.find("overrides file") != std::string::npos
             || error.find("overrides path") != std::string::npos;
    }

    constexpr auto kSchemaTimeout = std::chrono::milliseconds(5000);

    constexpr std::string_view kFontKey = "appearance.title_bar.font";
    constexpr std::string_view kButtonsKey = "appearance.title_bar.buttons";
    constexpr std::string_view kCornerRadiusKey = "appearance.title_bar.button_corner_radius";
    constexpr std::string_view kVirtFontFamily = "ui.title_bar.font_family";
    constexpr std::string_view kVirtFontSize = "ui.title_bar.font_size";
    constexpr std::string_view kVirtButtonPrefix = "ui.title_bar.button.";
    constexpr std::string_view kVirtButtonOrder = "ui.title_bar.button_order";
    constexpr std::string_view kVirtRound = "ui.title_bar.round_buttons";
    constexpr std::string_view kVirtMatchTheme = "colors.title_bar.match_noctalia";
    constexpr std::string_view kColorPrefix = "colors.title_bar.";
    constexpr int kRoundRadius = 100;

    // Button sequences "from the title outward" for the order presets; the last sits at the window edge.
    constexpr std::array<std::pair<std::string_view, std::array<std::string_view, 3>>, 3> kOrders{{
        {"default", {"minimize", "maximize", "close"}},
        {"reversed", {"close", "maximize", "minimize"}},
        {"macos", {"close", "minimize", "maximize"}},
    }};

    std::vector<std::string> currentButtons(const nlohmann::json& effective) {
      std::vector<std::string> out;
      const auto* node = UmbrielConfigClient::lookup(effective, std::string(kButtonsKey));
      if (node == nullptr || !node->is_array()) {
        return {"minimize", "maximize", "close"};
      }
      for (const auto& item : *node) {
        if (item.is_string()) {
          out.push_back(item.get<std::string>());
        }
      }
      return out;
    }

    // The preset whose sequence is consistent with the order of `buttons` (first match; "default" when none).
    std::string detectOrder(const std::vector<std::string>& buttons) {
      for (const auto& [name, sequence] : kOrders) {
        std::size_t last = 0;
        bool ok = true;
        for (const auto& button : buttons) {
          const auto it = std::ranges::find(sequence, button);
          if (it == sequence.end()) {
            continue;
          }
          const auto index = static_cast<std::size_t>(it - sequence.begin());
          if (index < last) {
            ok = false;
            break;
          }
          last = index;
        }
        if (ok) {
          return std::string(name);
        }
      }
      return "default";
    }

    nlohmann::json composeButtons(const std::vector<std::string>& enabled, const std::string& order) {
      nlohmann::json list = nlohmann::json::array();
      for (const auto& [name, sequence] : kOrders) {
        if (name != order) {
          continue;
        }
        for (const auto button : sequence) {
          if (std::ranges::find(enabled, std::string(button)) != enabled.end()) {
            list.push_back(std::string(button));
          }
        }
      }
      return list;
    }

    // Splits a Pango description such as "sans 10" into family and size.
    std::pair<std::string, double> splitFont(const nlohmann::json* node) {
      std::string text = node != nullptr && node->is_string() ? node->get<std::string>() : "sans 10";
      while (!text.empty() && std::isspace(static_cast<unsigned char>(text.back())) != 0) {
        text.pop_back();
      }
      const std::size_t space = text.find_last_of(' ');
      if (space != std::string::npos && space + 1 < text.size()) {
        const std::string tail = text.substr(space + 1);
        const bool numeric = std::ranges::all_of(tail, [](char c) { return std::isdigit(static_cast<unsigned char>(c)) != 0 || c == '.'; });
        if (numeric) {
          std::string family = text.substr(0, space);
          while (!family.empty() && family.back() == ' ') {
            family.pop_back();
          }
          return {family, std::stod(tail)};
        }
      }
      return {text, 10.0};
    }

    std::string formatFont(const std::string& family, double size) {
      std::string number = std::to_string(size);
      while (number.back() == '0') {
        number.pop_back();
      }
      if (number.back() == '.') {
        number.pop_back();
      }
      return family + " " + number;
    }

    void assignKey(nlohmann::json& root, const std::string& key, const nlohmann::json& value) {
      nlohmann::json* node = &root;
      std::size_t start = 0;
      while (true) {
        const std::size_t dot = key.find('.', start);
        const std::string part = key.substr(start, dot == std::string::npos ? std::string::npos : dot - start);
        if (!node->is_object()) {
          *node = nlohmann::json::object();
        }
        node = &(*node)[part];
        if (dot == std::string::npos) {
          break;
        }
        start = dot + 1;
      }
      *node = value;
    }

    void eraseKey(nlohmann::json& root, const std::string& key) {
      nlohmann::json* node = &root;
      std::size_t start = 0;
      while (true) {
        const std::size_t dot = key.find('.', start);
        const std::string part = key.substr(start, dot == std::string::npos ? std::string::npos : dot - start);
        if (!node->is_object()) {
          return;
        }
        const auto it = node->find(part);
        if (it == node->end()) {
          return;
        }
        if (dot == std::string::npos) {
          node->erase(it);
          return;
        }
        node = &*it;
        start = dot + 1;
      }
    }
  } // namespace

  bool UmbrielConfigClient::isVirtualKey(const std::string& key) {
    return key.starts_with("ui.title_bar.") || key == kVirtMatchTheme;
  }

  const std::vector<std::string>& UmbrielConfigClient::titleBarColorKeys() {
    static const std::vector<std::string> keys = [] {
      std::vector<std::string> out;
      for (const char* name :
           {"background", "background_unfocused", "text", "text_unfocused", "close", "maximize", "minimize",
            "close_glyph", "maximize_glyph", "minimize_glyph", "close_glyph_hover", "maximize_glyph_hover",
            "minimize_glyph_hover"}) {
        out.push_back(std::string(kColorPrefix) + name);
      }
      return out;
    }();
    return keys;
  }

  nlohmann::json UmbrielConfigClient::virtualValue(const Snapshot& snapshot, const std::string& key) {
    if (key == kVirtFontFamily) {
      return splitFont(lookup(snapshot.effective, std::string(kFontKey))).first;
    }
    if (key == kVirtFontSize) {
      return splitFont(lookup(snapshot.effective, std::string(kFontKey))).second;
    }
    if (key.starts_with(kVirtButtonPrefix)) {
      const auto buttons = currentButtons(snapshot.effective);
      return std::ranges::find(buttons, key.substr(kVirtButtonPrefix.size())) != buttons.end();
    }
    if (key == kVirtButtonOrder) {
      return detectOrder(currentButtons(snapshot.effective));
    }
    if (key == kVirtRound) {
      const auto* node = lookup(snapshot.effective, std::string(kCornerRadiusKey));
      return node != nullptr && node->is_number() && node->get<int>() == kRoundRadius;
    }
    if (key == kVirtMatchTheme) {
      // Theme matching is on while no colors.title_bar.* value is overridden: Noctalia's template colours then show.
      return !std::ranges::any_of(titleBarColorKeys(), [&](const std::string& colorKey) {
        return isOverridden(snapshot, colorKey);
      });
    }
    return nullptr;
  }

  std::vector<std::pair<std::string, std::optional<nlohmann::json>>> UmbrielConfigClient::expandVirtual(
      const Snapshot& snapshot, const std::string& key, const std::optional<nlohmann::json>& value
  ) {
    std::vector<std::pair<std::string, std::optional<nlohmann::json>>> out;
    const auto unsetIfOverridden = [&](const std::string& real) {
      if (isOverridden(snapshot, real)) {
        out.emplace_back(real, std::nullopt);
      }
    };

    if (key == kVirtFontFamily || key == kVirtFontSize) {
      if (!value.has_value()) {
        unsetIfOverridden(std::string(kFontKey));
        return out;
      }
      auto [family, size] = splitFont(lookup(snapshot.effective, std::string(kFontKey)));
      if (key == kVirtFontFamily && value->is_string()) {
        family = value->get<std::string>();
      } else if (key == kVirtFontSize && value->is_number()) {
        size = value->get<double>();
      }
      if (!family.empty()) {
        out.emplace_back(std::string(kFontKey), formatFont(family, size));
      }
    } else if (key.starts_with(kVirtButtonPrefix) || key == kVirtButtonOrder) {
      if (!value.has_value()) {
        unsetIfOverridden(std::string(kButtonsKey));
        return out;
      }
      auto buttons = currentButtons(snapshot.effective);
      std::string order = detectOrder(buttons);
      if (key == kVirtButtonOrder) {
        if (value->is_string()) {
          order = value->get<std::string>();
        }
      } else {
        const std::string name = key.substr(kVirtButtonPrefix.size());
        std::erase(buttons, name);
        if (value->is_boolean() && value->get<bool>()) {
          buttons.push_back(name);
        }
      }
      out.emplace_back(std::string(kButtonsKey), composeButtons(buttons, order));
    } else if (key == kVirtRound) {
      if (value.has_value() && value->is_boolean() && value->get<bool>()) {
        out.emplace_back(std::string(kCornerRadiusKey), kRoundRadius);
      } else {
        unsetIfOverridden(std::string(kCornerRadiusKey));
      }
    } else if (key == kVirtMatchTheme) {
      if (value.has_value() && value->is_boolean() && !value->get<bool>()) {
        // Switch off: pin the current (template) colours as overrides so they become editable and win over the include.
        for (const auto& colorKey : titleBarColorKeys()) {
          if (isOverridden(snapshot, colorKey)) {
            continue;
          }
          if (const auto* node = lookup(snapshot.effective, colorKey); node != nullptr && node->is_string()) {
            out.emplace_back(colorKey, *node);
          }
        }
      } else {
        // Switch on (or reset): drop every override so the template's colours show again.
        for (const auto& colorKey : titleBarColorKeys()) {
          unsetIfOverridden(colorKey);
        }
      }
    }
    return out;
  }

  UmbrielConfigClient& UmbrielConfigClient::instance() {
    static UmbrielConfigClient client;
    return client;
  }

  UmbrielConfigClient::~UmbrielConfigClient() {
    {
      std::scoped_lock lock(m_mutex);
      m_stop = true;
    }
    m_cv.notify_all();
    if (m_worker.joinable()) {
      m_worker.join();
    }
  }

  void UmbrielConfigClient::setChangedCallback(std::function<void()> callback) { m_onChanged = std::move(callback); }

  void UmbrielConfigClient::ensureWorker() {
    // m_mutex held by the caller.
    if (!m_worker.joinable()) {
      m_worker = std::thread([this] { workerLoop(); });
    }
  }

  void UmbrielConfigClient::refresh() {
    std::scoped_lock lock(m_mutex);
    m_refreshQueued = true;
    ensureWorker();
    m_cv.notify_all();
  }

  void UmbrielConfigClient::queueLocked(const std::string& key, std::optional<nlohmann::json> value) {
    // m_mutex held by the caller.
    m_pending[key] = value;
    m_flushAt = std::chrono::steady_clock::now() + kDebounce;
    m_snapshot.saving = true;
    // Optimistic local view so the UI keeps showing what the user chose until the compositor replies.
    if (value.has_value()) {
      assignKey(m_snapshot.effective, key, *value);
      assignKey(m_snapshot.overrides, key, *value);
    } else {
      eraseKey(m_snapshot.overrides, key);
    }
  }

  void UmbrielConfigClient::set(const std::string& key, nlohmann::json value) {
    std::scoped_lock lock(m_mutex);
    if (isVirtualKey(key)) {
      for (auto& [realKey, realValue] : expandVirtual(m_snapshot, key, std::move(value))) {
        queueLocked(realKey, std::move(realValue));
      }
    } else {
      // The colour picker yields #RRGGBB; keep the alpha the key already has (title bars are often translucent).
      if (key.starts_with(kColorPrefix) && value.is_string() && value.get_ref<const std::string&>().size() == 7) {
        const auto* current = lookup(m_snapshot.effective, key);
        std::string alpha = "ff";
        if (current != nullptr && current->is_string() && current->get_ref<const std::string&>().size() == 9) {
          alpha = current->get_ref<const std::string&>().substr(7);
        }
        value = value.get<std::string>() + alpha;
      }
      queueLocked(key, std::move(value));
    }
    ensureWorker();
    m_cv.notify_all();
  }

  void UmbrielConfigClient::unset(const std::string& key) {
    std::scoped_lock lock(m_mutex);
    if (isVirtualKey(key)) {
      for (auto& [realKey, realValue] : expandVirtual(m_snapshot, key, std::nullopt)) {
        queueLocked(realKey, std::move(realValue));
      }
    } else {
      queueLocked(key, std::nullopt);
    }
    ensureWorker();
    m_cv.notify_all();
  }

  UmbrielConfigClient::Snapshot UmbrielConfigClient::snapshot() const {
    std::scoped_lock lock(m_mutex);
    return m_snapshot;
  }

  const nlohmann::json* UmbrielConfigClient::lookup(const nlohmann::json& root, const std::string& dottedKey) {
    const nlohmann::json* node = &root;
    std::size_t start = 0;
    while (start <= dottedKey.size()) {
      const std::size_t dot = dottedKey.find('.', start);
      const std::string part = dottedKey.substr(start, dot == std::string::npos ? std::string::npos : dot - start);
      if (!node->is_object()) {
        return nullptr;
      }
      const auto it = node->find(part);
      if (it == node->end()) {
        return nullptr;
      }
      node = &*it;
      if (dot == std::string::npos) {
        break;
      }
      start = dot + 1;
    }
    return node->is_null() ? nullptr : node;
  }

  bool UmbrielConfigClient::isOverridden(const Snapshot& snapshot, const std::string& dottedKey) {
    if (dottedKey == kVirtFontFamily || dottedKey == kVirtFontSize) {
      return isOverridden(snapshot, std::string(kFontKey));
    }
    if (dottedKey.starts_with(kVirtButtonPrefix) || dottedKey == kVirtButtonOrder) {
      return isOverridden(snapshot, std::string(kButtonsKey));
    }
    if (dottedKey == kVirtRound) {
      return isOverridden(snapshot, std::string(kCornerRadiusKey));
    }
    if (dottedKey == kVirtMatchTheme) {
      return !virtualValue(snapshot, dottedKey).get<bool>();
    }
    return lookup(snapshot.overrides, dottedKey) != nullptr;
  }

  nlohmann::json
  UmbrielConfigClient::buildOverridesRequest(const std::map<std::string, std::optional<nlohmann::json>>& changes) {
    nlohmann::json set = nlohmann::json::object();
    nlohmann::json unset = nlohmann::json::array();
    for (const auto& [key, value] : changes) {
      if (value.has_value()) {
        set[key] = *value;
      } else {
        unset.push_back(key);
      }
    }
    return {{"cmd", "config-overrides"}, {"set", std::move(set)}, {"unset", std::move(unset)}, {"unset_all", false}};
  }

  const nlohmann::json* UmbrielConfigClient::parseReply(const nlohmann::json& reply, std::string& error) {
    if (reply.is_object()) {
      if (const auto it = reply.find("ok"); it != reply.end()) {
        return &*it;
      }
      if (const auto it = reply.find("err"); it != reply.end() && it->is_string()) {
        error = it->get<std::string>();
        return nullptr;
      }
    }
    error = "unexpected reply from Umbriel";
    return nullptr;
  }

  void UmbrielConfigClient::applyDump(const nlohmann::json& ok) {
    // m_mutex held by the caller.
    if (const auto it = ok.find("effective"); it != ok.end() && it->is_object()) {
      m_snapshot.effective = *it;
      m_snapshot.loaded = true;
    }
    if (const auto it = ok.find("overrides"); it != ok.end() && it->is_object()) {
      m_snapshot.overrides = *it;
    }
    if (const auto it = ok.find("base"); it != ok.end() && it->is_object()) {
      m_snapshot.base = *it;
    }
    if (const auto it = ok.find("overrides_path"); it != ok.end() && it->is_string()) {
      m_snapshot.overridesPath = it->get<std::string>();
    }
  }

  std::map<std::string, std::vector<std::string>> UmbrielConfigClient::fetchSchemaChoices() {
    std::map<std::string, std::vector<std::string>> out;
    const auto result = process::runSyncWithTimeoutAndOutputLimit({"umbriel", "config", "schema", "--json"}, kSchemaTimeout, 16U * 1024U * 1024U);
    if (!result) {
      return out;
    }
    const auto doc = nlohmann::json::parse(result.out, nullptr, false);
    if (!doc.is_object() || !doc.contains("options") || !doc["options"].is_array()) {
      return out;
    }
    for (const auto& option : doc["options"]) {
      if (!option.is_object() || !option.contains("path") || !option["path"].is_string()) {
        continue;
      }
      const auto values = option.find("values");
      if (values == option.end() || !values->is_array()) {
        continue;
      }
      std::vector<std::string> list;
      for (const auto& value : *values) {
        if (value.is_string()) {
          list.push_back(value.get<std::string>());
        }
      }
      if (!list.empty()) {
        out[option["path"].get<std::string>()] = std::move(list);
      }
    }
    return out;
  }

  std::map<std::string, std::pair<std::string, std::string>> UmbrielConfigClient::fetchActions(const std::string& socketPath) {
    std::map<std::string, std::pair<std::string, std::string>> out;
    if (socketPath.empty()) {
      return out;
    }
    const IpcReply reply = exchange(socketPath, "{\"cmd\":\"actions\"}\n", kRequestTimeout);
    if (reply.status != IpcReply::Status::Replied || !reply.json.has_value()) {
      return out;
    }
    std::string ignored;
    const nlohmann::json* ok = parseReply(*reply.json, ignored);
    if (ok == nullptr || !ok->is_array()) {
      return out;
    }
    for (const auto& item : *ok) {
      if (item.is_object() && item.value("name", std::string{}) != "") {
        out[item.value("name", std::string{})] = {item.value("summary", std::string{}), item.value("group", std::string{})};
      }
    }
    return out;
  }

  void UmbrielConfigClient::toggleShortcutsInhibit() {
    std::thread([] {
      const std::string socketPath = findSocketPath();
      if (!socketPath.empty()) {
        (void)exchange(socketPath, "{\"cmd\":\"action\",\"action\":\"shortcuts-inhibit-toggle\"}\n", kRequestTimeout);
      }
    }).detach();
  }

  void UmbrielConfigClient::publish() {
    DeferredCall::callLater([this] {
      if (m_onChanged) {
        m_onChanged();
      }
    });
  }

  void UmbrielConfigClient::workerLoop() {
    while (true) {
      std::map<std::string, std::optional<nlohmann::json>> batch;
      bool doRefresh = false;
      {
        std::unique_lock lock(m_mutex);
        while (!m_stop) {
          const auto now = std::chrono::steady_clock::now();
          if (!m_pending.empty() && now >= m_flushAt) {
            break;
          }
          if (m_refreshQueued && m_pending.empty()) {
            break;
          }
          if (m_pending.empty()) {
            m_cv.wait(lock);
          } else {
            m_cv.wait_until(lock, m_flushAt);
          }
        }
        if (m_stop) {
          return;
        }
        batch.swap(m_pending);
        doRefresh = m_refreshQueued;
        m_refreshQueued = false;
      }

      const std::string socketPath = findSocketPath();
      std::string error;
      bool needsFlag = false;
      std::optional<nlohmann::json> okPayload;     // state to adopt on success
      std::optional<nlohmann::json> restorePayload; // fresh dump to adopt after a failed write

      const auto request = [&](const nlohmann::json& body, std::string& err) -> std::optional<nlohmann::json> {
        const IpcReply reply = exchange(socketPath, body.dump() + "\n", kRequestTimeout);
        if (reply.status != IpcReply::Status::Replied || !reply.json.has_value()) {
          err = "no reply from Umbriel";
          return std::nullopt;
        }
        const nlohmann::json* ok = parseReply(*reply.json, err);
        return ok != nullptr ? std::optional<nlohmann::json>(*ok) : std::nullopt;
      };

      if (socketPath.empty()) {
        error = "Umbriel IPC socket not found";
      } else if (batch.empty()) {
        okPayload = request({{"cmd", "config-dump"}}, error);
      } else {
        okPayload = request(buildOverridesRequest(batch), error);
        if (!okPayload.has_value()) {
          needsFlag = mentionsOverridesFlag(error);
          // Drop the optimistic values of the rejected write.
          std::string ignored;
          restorePayload = request({{"cmd", "config-dump"}}, ignored);
        }
      }
      (void)doRefresh;

      {
        std::scoped_lock lock(m_mutex);
        if (okPayload.has_value()) {
          applyDump(*okPayload);
          m_snapshot.error.clear();
          m_snapshot.needsOverridesFlag = false;
        } else {
          if (restorePayload.has_value()) {
            applyDump(*restorePayload);
          }
          m_snapshot.error = error;
          m_snapshot.needsOverridesFlag = needsFlag;
        }
        m_snapshot.saving = !m_pending.empty();
      }
      if (okPayload.has_value() && !m_schemaFetched) {
        m_schemaFetched = true;
        auto choices = fetchSchemaChoices();
        auto actions = fetchActions(socketPath);
        std::scoped_lock lock(m_mutex);
        m_snapshot.choices = std::move(choices);
        m_snapshot.actions = std::move(actions);
      }
      publish();
    }
  }

} // namespace compositors::umbriel
