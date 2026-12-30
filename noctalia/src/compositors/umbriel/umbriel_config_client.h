#pragma once

#include <chrono>
#include <condition_variable>
#include <functional>
#include <map>
#include <mutex>
#include <nlohmann/json.hpp>
#include <optional>
#include <string>
#include <thread>
#include <utility>
#include <vector>

namespace compositors::umbriel {

  // Reads and edits Umbriel's configuration over its control socket (config-dump / config-overrides). All socket I/O
  // runs on a worker thread, so callers never block. Writes are debounced and coalesced per key; the persisted
  // overrides file is the only thing ever written (never config.toml). Results are published as a snapshot and the
  // change callback runs on the main loop via DeferredCall.
  class UmbrielConfigClient {
  public:
    struct Snapshot {
      bool loaded = false; // a config-dump has succeeded at least once
      bool saving = false; // a write is queued or in flight
      nlohmann::json effective = nlohmann::json::object();
      nlohmann::json overrides = nlohmann::json::object();
      nlohmann::json base = nlohmann::json::object(); // resolved config.toml layer (below persisted overrides)
      std::string overridesPath;
      // Last failure ("" when none). `needsOverridesFlag` is true when Umbriel rejected the write because it was not
      // started with --overrides.
      std::string error;
      bool needsOverridesFlag = false;
      // Allowed values per enum key, read once from `umbriel config schema --json` (empty when unavailable).
      std::map<std::string, std::vector<std::string>> choices;
      // Action name -> {summary, group} from the `actions` command (empty when unavailable).
      std::map<std::string, std::pair<std::string, std::string>> actions;
    };

    static UmbrielConfigClient& instance();

    UmbrielConfigClient(const UmbrielConfigClient&) = delete;
    UmbrielConfigClient& operator=(const UmbrielConfigClient&) = delete;
    ~UmbrielConfigClient();

    // Debounce between the last queued write and the request that carries it.
    static constexpr std::chrono::milliseconds kDebounce{300};

    // Main thread. Runs after every snapshot change; pass nullptr to detach.
    void setChangedCallback(std::function<void()> callback);

    // Queue a fresh config-dump.
    void refresh();
    // Queue `key = value` / removal of the persisted override for dotted `key`.
    void set(const std::string& key, nlohmann::json value);
    void unset(const std::string& key);

    Snapshot snapshot() const;

    // Asks Umbriel to toggle keyboard-shortcut passthrough for the focused surface, so the keybind recorder can see
    // chords the compositor would otherwise consume. Fire and forget; call it once to start and once to end recording.
    static void toggleShortcutsInhibit();

    // Virtual keys ("ui.*" and "colors.title_bar.match_noctalia") are page-level controls that map onto one or more real
    // Umbriel keys: font family/size -> appearance.title_bar.font, per-button toggles and order ->
    // appearance.title_bar.buttons, round buttons -> button_corner_radius, theme matching -> the colors.title_bar.*
    // overrides. set/unset/isOverridden accept them like real keys.
    static bool isVirtualKey(const std::string& key);
    // Current value of a virtual key derived from `snapshot` (null json when unknown).
    static nlohmann::json virtualValue(const Snapshot& snapshot, const std::string& key);
    // Real-key changes a virtual `set`/`unset` stands for (nullopt value = unset). `value` is ignored for unsets.
    static std::vector<std::pair<std::string, std::optional<nlohmann::json>>>
    expandVirtual(const Snapshot& snapshot, const std::string& key, const std::optional<nlohmann::json>& value);
    // The colors.title_bar.* keys written when theme matching is switched off.
    static const std::vector<std::string>& titleBarColorKeys();

    // Dotted-path lookup in a nested JSON object (nullptr when absent or null).
    static const nlohmann::json* lookup(const nlohmann::json& root, const std::string& dottedKey);
    // True when the persisted overrides in `snapshot` contain `dottedKey`.
    static bool isOverridden(const Snapshot& snapshot, const std::string& dottedKey);

    // Builds the config-overrides request for a batch of pending changes (nullopt value = unset).
    static nlohmann::json buildOverridesRequest(const std::map<std::string, std::optional<nlohmann::json>>& changes);
    // Parses a reply line; returns the `ok` payload or sets `error`.
    static const nlohmann::json* parseReply(const nlohmann::json& reply, std::string& error);

  private:
    UmbrielConfigClient() = default;
    void ensureWorker();
    void queueLocked(const std::string& key, std::optional<nlohmann::json> value);
    void workerLoop();
    static std::map<std::string, std::vector<std::string>> fetchSchemaChoices();
    static std::map<std::string, std::pair<std::string, std::string>> fetchActions(const std::string& socketPath);
    void applyDump(const nlohmann::json& ok);
    void publish();

    mutable std::mutex m_mutex;
    std::condition_variable m_cv;
    std::thread m_worker;
    bool m_stop = false;
    bool m_refreshQueued = false;
    bool m_schemaFetched = false; // worker thread only
    std::map<std::string, std::optional<nlohmann::json>> m_pending;
    std::chrono::steady_clock::time_point m_flushAt;
    Snapshot m_snapshot;

    std::function<void()> m_onChanged; // main thread only
  };

} // namespace compositors::umbriel
