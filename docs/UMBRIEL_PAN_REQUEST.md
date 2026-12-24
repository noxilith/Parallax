# Request to noctalia-dev/umbriel: what a floating "endless canvas" pan needs

Nothing here has been sent anywhere. It is text to paste into an issue (or to bring to the Discord first, as
`SCOPE.md` asks for ideas), written against the 1.0.0 sources (`umbriel-src`), for the user to send or not.
Parallax's use of it, and what it does today without any of it: `docs/PAN.md`.

## Issue text (short form)

> **Title:** Floating layout: pan every window of a workspace together (and what a shell needs to do it today)
>
> A shell on top of Umbriel (Parallax) lets you turn one workspace floating (`workspace-set-layout stacking`)
> and hold Super+Alt to slide *all* its windows with the mouse, like an endless desktop. With IPC alone it
> works, but only inside four limits that all sit in the floating layout or in IPC, none in a new layout:
>
> 1. **A floating window can never leave the screen.** `window-move-to`/`-by` and drags keep 10 to 75 px of
>    it in the usable area (`floatingKeepVisible`, `src/view/floating.h:88`). A pan has to park windows at the
>    edge, and the shell keeps their true places itself.
> 2. **One action moves one window, and one IPC connection takes one request** (`src/server/ipc.cpp:400-419`),
>    so panning 20 windows is 20 connections and the windows can land in different frames.
> 3. **No pointer position and no modifier state in IPC**, so a shell reads the pointer with an overlay surface,
>    a pointer lock and `zwp_relative_pointer_v1`, and the modifiers with an exclusive-keyboard surface.
> 4. **A runtime `workspace-set-layout` is dropped by any config reload that touches layout**
>    (`src/workspace/workspace_group.cpp:478-486`, a comment says it is on purpose), so a floating workspace
>    silently re-tiles when e.g. the gap is changed from a settings app.
>
> Smallest set that would make this solid, each a refinement of what exists (SCOPE: floating layout, IPC for state
> it already tracks): **(A)** `workspace-pan <dx> <dy>`, **(B)** an `actions` batch request, **(C)** a `cursor`
> query, **(D)** keep a runtime layout across a reload that did not change that workspace's configured
> layout, **(E)** `attached` and `z` in `windows`, **(F)** a hold binding for two modifiers. Patch sketches
> for A, B and D below; happy to send them as PRs once agreed on shape.

## What is wanted, in order of value

### A. `workspace-pan <delta-x> <delta-y> [--workspace ...]`: the one that removes the limits

Move every floating window of the active workspace (not pinned, fullscreen, maximised or in a scratchpad) by
exactly `dx, dy` logical pixels, **in one step, and without the keep-visible clamp**. The workspace keeps a pan
offset; windows keep true places and may be wholly off the output. Needed rules, so nobody loses a window:

- windows far off the output are still mapped, unfocusable by pointer, and reachable with the keyboard focus
  actions (which should pan them into view: `window-focus` of one off-screen window centres it, or applies
  `workspace-pan-reset`);
- `workspace-pan-reset` puts the offset back to 0 (and the windows with it);
- `clampFloatingPosition()` (`src/view/view_floating.cpp:159`) must not pull windows back while the offset is
  non-zero (usable-area changes would otherwise undo the pan for any window past the margin);
- a new window opens where it does now (in the view), its true place being that minus the offset;
- IPC: `workspaces` gets `"pan": {"x": int, "y": int}`; `windows` keeps reporting the true `x`, `y`;
- `layout.stacking.pan = true` (default false) switches the clamp off for panned windows, so existing setups
  keep today's behaviour.

A pointer form like the existing `layout-scroll-drag` (`docs/user/actions.md:110`), `workspace-pan-drag`, for
`"Mod+Alt+MouseLeft" = "workspace-pan-drag"`, would make Umbriel's own binding a complete answer for people
without a shell; the shell would still want the button-less hold of F.

#### Patch sketch (untested; against 1.0.0)

`src/config/keybind_parse.cpp` (action table, next to `window-move-by`, same argument form):

```diff
         {"window-move-by", "<delta-x> <delta-y> [--window <window-id>]", "Move the floating window by logical pixels",
          KeybindAction::WindowMoveBy, ActionArgKind::WindowMoveBy},
+        {"workspace-pan", "<delta-x> <delta-y>", "Pan every floating window of the workspace by logical pixels",
+         KeybindAction::WorkspacePan, ActionArgKind::WindowMoveBy},
+        {"workspace-pan-reset", "", "Put the workspace's pan back to zero", KeybindAction::WorkspacePanReset},
```

`src/server/actions.cpp` (beside `actionWindowMoveBy`, which it reuses the payload of; `--window` is refused):

```cpp
    bool actionWorkspacePan(Server& server, const Keybind& bind, std::string* error) {
      const auto* arg = payloadIf<WindowMoveByArg>(bind);
      if (arg == nullptr) {
        return true;
      }
      if (!arg->id.empty()) {
        return reject(error, "workspace-pan takes no window");
      }
      Workspace* workspace = windowActionWorkspace(server);
      if (workspace == nullptr || workspace->layoutMode() != LayoutMode::Stacking) {
        return reject(error, "workspace-pan requires the stacking layout");
      }
      workspace->panFloating(arg->deltaX, arg->deltaY);
      return true;
    }
```

`src/workspace/workspace.cpp` (`m_floatingStack` is the workspace's floats, `workspace.h:483`):

```cpp
  void Workspace::panFloating(int dx, int dy) {
    m_pan.x += dx;
    m_pan.y += dy;
    for (View* view : m_floatingStack) {
      if (view->mapped() && !view->pinned() && !view->scheduledFullscreen() && !view->scheduledMaximized()
          && !view->attached()) {
        view->moveFloatingByUnclamped(dx, dy);
      }
    }
    m_group->server()->scheduleIpcWorkspacesEvent();
  }
```

`src/view/view_floating.cpp` (a copy of `moveFloatingBy`, `:247`, without the `clampFloatingOrigin` and without
`rememberPositionFraction`, which would remember a place off the output):

```cpp
  bool View::moveFloatingByUnclamped(int deltaX, int deltaY) {
    if (!m_mapped || m_tiled || scheduledFullscreen() || currentFullscreen()) {
      return false;
    }
    clearFloatingSizeRequest();
    clearRegionState();
    animateTo(layoutTargetX() + deltaX, layoutTargetY() + deltaY);
    return true;
  }
```

`View::clampFloatingPosition` (`:159`): `if (m_workspace != nullptr && m_workspace->panned()) { return; }`.
`docs/user/actions.md` (Move & size table) and `docs/user/layout-stacking.md` get a paragraph; `ipc.md`'s
workspace entry paragraph gets `pan`. A unit test: pan a workspace of three floats far off, pan back, assert
the three `windows` entries are where they started.

### B. An `actions` batch: many actions, one dispatch

```json
{"cmd":"actions","list":[{"action":"window-move-to","anchor":"top_left","x":10,"y":20,"window":"a"},
                         {"action":"window-move-to","anchor":"top_left","x":40,"y":60,"window":"b"}]}
```
Reply `{"ok":[{"ok":null},{"err":"..."}]}`, every item in the order given, **all run before the loop returns to
rendering**, so all the windows move in the same frame. (With A this is moot for panning, but it is what any
shell moving several windows wants: tidy, snap, restore a layout.)

`src/server/ipc.cpp`, in `dispatchRequest` next to `if (cmd == "action")` (`:680` in 1.0.0):

```cpp
    if (cmd == "actions") {
      const auto list = req.find("list");
      if (list == req.end() || !list->is_array() || list->empty() || list->size() > 256) {
        return R"({"err":"malformed request"})";
      }
      nlohmann::json replies = nlohmann::json::array();
      for (const auto& item : *list) {
        if (!item.is_object()) {
          replies.push_back({{"err", "malformed request"}});
          continue;
        }
        nlohmann::json one = item;
        one["cmd"] = "action";
        replies.push_back(IpcCommands::action(*m_server, one));
      }
      return nlohmann::json{{"ok", std::move(replies)}}.dump();
    }
```
Docs: a row in the IPC "Actions" section. The request limit is 65,536 bytes (`kMaxRequestSize`, `src/server/ipc.cpp:33`),
enough for a few hundred moves.

### C. A pointer position query

`{"cmd":"cursor"}` → `{"ok":{"x":812.0,"y":344.5,"output":"DP-1","visible":true}}` in layout coordinates. It is
state Umbriel already tracks (`Cursor`), and it is what `spawn` already uses to pick "the pointer-preferred
output" (`docs/user/actions.md`, Notes). Lets a script place a window, or tell which output a hold-to-pan is on,
without an overlay surface.

### D. A runtime layout survives a reload that did not change it

`src/workspace/workspace_group.cpp:478`:

```diff
   void WorkspaceGroup::refreshLayouts() {
     refreshWorkspaceAxis();
     for (const auto& workspace : m_workspaces) {
-      // A config reload reasserts the configured mode, dropping any runtime
-      // workspace-set-layout override.
-      workspace->clearLayoutModeOverride();
       ResolvedLayoutConfig layout = workspaceLayout(*workspace, workspace->index(), false);
+      // A reload reasserts the configured mode only where the configuration changed it: a gap or a
+      // title bar changing must not re-tile a workspace someone floated for the evening.
+      if (workspace->layoutModeOverride() && layout.mode != workspace->configuredLayoutMode()) {
+        workspace->clearLayoutModeOverride();
+      }
+      workspace->setConfiguredLayoutMode(layout.mode);
+      if (const auto overridden = workspace->layoutModeOverride()) {
+        layout.mode = *overridden;
+      }
       if (workspace->layoutConfig() != layout) {
```
(`configuredLayoutMode` is the mode `workspaceLayout()` last resolved, stored beside `m_layoutModeOverride`,
`workspace.h:487`; the same in `ScratchpadManager::refreshLayouts`, `scratchpad.cpp:356`.) Without it any
Settings change that touches layout, `gap` included, re-tiles every floated workspace. At least an event
(`"layout_reset"` in the `workspaces` family) would let a shell put it back.

### E. `windows` entries: `attached` and `z`

`attached: true` for a modal dialog attached to its parent (an action aimed at it moves the parent,
`src/server/actions.cpp:191`, so a shell has to know to leave it alone), `z`: the window's place in the stacking
order (floats within the workspace, 0 at the back). Both are state Umbriel has (`View::attached()`,
`Workspace::floatingStack()`), only not listed. In `windowEntry` (`src/server/ipc_commands.cpp:919`):
`entry["attached"] = view.attached();` and the index of `&view` in `workspace->floatingStack()` or -1.

### F. A hold binding on two modifiers

`"Super+Alt" = { action = "...", release = "..." }`. Today a modifier-only bind is one modifier and a *tap*
(`src/config/keybind_parse.cpp:859`, `fields_keybinds.cpp:120` refuses `release` on it); a chord of two
modifiers does not parse ("Alt" is no key name). Parallax gets the same with four binds on
`Super+Alt_L`, `Super+Alt_R`, `Alt+Super_L`, `Alt+Super_R`, whose release only fires when the *second* key is let
go, so letting go of the first modifier is seen by the shell's own overlay instead. A hold binding that runs
`action` when the last modifier of the set goes down and `release` when the first goes up would make the pan's
start and stop exact and compositor-side, with nothing needed from the shell's overlay but the pointer.

## What Parallax does without any of it (today)

`docs/PAN.md`: the canvas kept by the shell, absolute `window-move-to` from it, a clear overlay surface with a
pointer lock and relative motion, four release binds, batched connections, the animation switched off for the length
of a pan, and `Super+B` looking at the layout Umbriel actually has instead of trusting its own file. With A and B
the shell's canvas and clamp mirror (`floating.rs`: `clamp_origin`) go away; with D the "tiles by itself after a
reload" case does.
