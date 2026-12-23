# Floating workspaces and the endless canvas (Super+B, Super+Alt)

Status: **implemented, not yet tried in a live Umbriel session** (see "What was and wasn't tested").
Code: `parallax/native/bar/src/floating.rs` (the logic, the saved file, the pan), the pan's surface in
`parallax/native/bar/src/main.rs` (`PanWin`, `pan_start`, `pan_end`), the keys in
`install/modules/umbriel_keys.py`, the commands in `parallax/bin/parallax`. Tests: `cargo test floating`
(44) and `python3 parallax/tools/test_floating.py` (14). What Umbriel would have to add to do this
better: `docs/UMBRIEL_PAN_REQUEST.md`.

## What it does

| You do | What happens |
|---|---|
| **Super+B** | The workspace in front turns floating: Umbriel's *stacking* layout, for that workspace alone. Every window floats where it was last left on this workspace (new ones in a diagonal). Again: the workspace tiles again, in the layout it had before (scrolling, dwindle, master), and the places of its windows are kept. |
| Hold **Super+Alt**, move the mouse | Every window of that workspace moves with the mouse, together: the arrow stays where it is, the desktop slides under it. Windows may go off the screen; they come back to the same places when you pan back. Letting go of Super *or* Alt ends it (so do Escape, a click, switching workspace, or 8 seconds without moving). |
| Super+B, Super+B | The arrangement is back as you left it, **including where you had panned to**. If nothing would be on the screen (you left it far away) the windows are brought back to the middle. |
| `parallax floating home` | Bring the floating windows back in view: their middle in the middle of the screen. |

Super+B was Parallax's key for the web browser: that is now **Super+Shift+B**. (A Super+B of your own in
`my-config.toml`, or a Super+B that isn't Parallax's browser key in your keymap, is left as it is.)

Commands: `parallax floating toggle | on | off | home | status` and `parallax pan start | stop` (the
two Super+Alt binds run the last). Settings (in `settings.json`, no page for them yet):
`floating.panSpeed` (1.0: the windows move as far as the mouse; 0.1 to 10) and `floating.panInstant`
(true: Umbriel's window-move animation is off while panning, because windows that glide after a held
mouse lag behind it).

## What Umbriel provides, and what it doesn't

Umbriel is C++ (`noctalia-dev/umbriel`, sources read in `umbriel-src`, the 1.0.0 tree), shipped
unmodified and signed, so everything below is what is there. Paths are in `umbriel-src`.

| Need | What Umbriel has | Where |
|---|---|---|
| A floating layout per workspace | `workspace-set-layout stacking` (and back). Every window of a workspace floats at its own size; `windows` reports `floating`, `x`, `y`, `w`, `h`; `workspaces` reports `layout` and `layout_override` | `docs/user/layout-stacking.md`, `docs/user/actions.md:246`, `src/workspace/workspace.cpp:3415-3500` (`applyLayoutConfig`), `src/view/view_state.cpp:787` (`floatForStackingLayout`) |
| Absolute window position | `window-move-to <anchor> <x> <y> [--window id]`, IPC `{"cmd":"action","action":"window-move-to","anchor":"top_left","x":..,"y":..,"window":id}`; `top_left` counts from the usable area's corner | `docs/user/actions.md:28,142`, `src/server/actions.cpp:1462`, `src/view/view_floating.cpp:229` (`moveFloatingTo`), `:304` (`getFloatingPosition`) |
| Relative move | `window-move-by <dx> <dy> [--window id]` | `src/server/actions.cpp:1478`, `src/view/view_floating.cpp:247` |
| Window list and changes | `windows`, and a push stream: `{"cmd":"subscribe","events":["windows","workspaces","outputs",...]}`, whole snapshots, at most one per 16 ms | `docs/user/ipc.md:169-199`, `src/server/ipc.cpp:683` |
| Per-key release actions | `"Super+Alt_L" = { action = "...", release = "...", repeat = false }`: the release action runs when that key is let go, whatever else was pressed since (only *modifier-only* binds are cancelled by other input) | `docs/user/keybinds.md:77`, `src/input/pending_releases.h:74`, `src/config/fields_keybinds.cpp:120` |
| Pointer motion for a client | A layer-shell surface gets the pointer and `zwp_relative_pointer_v1` motion; pointer locks work on layer surfaces | `src/input/cursor.cpp:992`, `src/input/cursor_constraint.cpp:66` |
| Keyboard held state | A layer surface with exclusive keyboard interactivity is told the modifiers (`wl_keyboard.modifiers`). Parallax's Alt+Tab card already relies on it | `main.rs` `alt_has_keys` |
| Change one config value at runtime | `config set <key> <value>` / `config unset <key>` through IPC (`{"cmd":"config-set","args":[key,value]}`) | `docs/user/configuration.md:72`, `src/server/ipc_commands.cpp:1581` |

What Umbriel does **not** have, and what is done instead:

1. **A window can't be put off the screen.** `window-move-to` and `window-move-by` (and a drag) keep a
   quarter of the window, 10 to 75 px, inside the usable area, and below the top by its title bar
   (`floatingKeepVisible`, `clampFloatingOrigin`, `keepTitleBarReachable`: `src/view/floating.h:23,88,98`).
   *Done instead:* the shell keeps the endless canvas itself. Each window has a place on the canvas and the
   workspace a view offset; Umbriel is asked for canvas place + offset, which it holds back by that same
   rule. A window panned far off waits at the screen's edge, a sliver showing, and goes back to its true
   place when the view comes back. Relative moves are never used (each would lose what the rule
   cut off, and the windows would drift apart); every move is absolute, from the canvas.
2. **No pointer position query and no modifier or key state in IPC.** Neither `umbriel msg` nor an event
   family says where the pointer is or which modifiers are held (`docs/user/ipc.md:17-31`, `:183-193`).
   *Done instead:* the pointer is read as the compositor hands it to any client: a clear overlay
   surface under the pointer, relative motion, pointer locked. Super and Alt held is the release binds
   above plus the overlay's own modifier check.
3. **No stacking-layout pan.** `layout-scroll-drag`/`layout-scroll-*` pan only the scrolling strip
   (`docs/user/actions.md:310-318`).
4. **No atomic batch of moves.** One action moves one window, and a non-subscribed IPC connection takes
   one request (`src/server/ipc.cpp:400-419`). *Done instead:* all of a pan step's requests are written
   to their own connections first, and the answers read after, so Umbriel finds them waiting together
   (`umbriel::ask_many`). Windows can still land in different frames now and then.
5. **A layout set at runtime is lost when the configuration is reloaded with layout changes** ("A config
   reload reasserts the configured mode", `src/workspace/workspace_group.cpp:478-486`; which keys count:
   `src/config/change.cpp:248-256`). Changing the window move animation does not (animation only:
   `change.cpp:263`), so the pan's use of it is safe. *Done instead:* nothing could be: after such a
   reload the workspace tiles, `floating` in the file is stale, and Super+B (which looks at the layout
   Umbriel really has, not at the file) floats it again and puts every window back. Two presses, nothing lost.
6. **`windows` doesn't say which windows are attached modal dialogs or the stacking order.** A move
   addressed at an attached dialog moves its parent (`placementTarget`, `src/server/actions.cpp:191`),
   so windows that have a `parent` are never moved on their own (they follow it when attached, and stay
   where they are when not).

## Design

```
 Super+B ──► parallax floating toggle ──► parallax-bar floating toggle   (a one-shot, the shell needn't run)
                                           │  Umbriel IPC: workspace-set-layout, window-move-to
                                           ▼
                                  ~/.local/state/parallax/floating.json

 Super+Alt_L / Alt+Super_L ... ──► parallax pan start ──► parallax-bar msg pan start ──► the shell
 (let go of the key)           ──► parallax pan stop  ──►                  pan stop           │
                                                                          ┌──────────────────┘
        PanWin: a clear overlay surface, all four anchors, no input region cut, keyboard none (exclusive
        after the first movement); locks the pointer; relative motion ──► floating::pan_motion(dx, dy)
                                                                          │
        worker thread (floating::worker): sums what arrived, Canvas::pan, Canvas::moves ──► window-move-to × n
```

**The canvas** (`floating::Canvas`): `view` (the pan offset) and `items`, each with its canvas place
`(x, y)`, its size, its identity (Umbriel's window id, `app_id`, `pid`) and `placed`, where Umbriel last
showed it. Pure arithmetic, no I/O (`Rect`, `clamp_origin`, `Subpixel`, `Canvas::{pan, target, parked,
moves, reconcile, settle, home}`), driven in the tests by a pretend Umbriel that follows the C++ clamp.

- *Pan step:* the pointer's movement is added up in millionths of a pixel (a slow mouse moves a
  fraction a time), whole pixels go to `view`, and each window whose `clamp_origin(canvas + view)` differs
  from the last place asked for is moved. Windows already waiting at an edge, and still beyond it, cost
  nothing.
- *Reconcile* (at the start of a pan, and when toggling off): what Umbriel shows is compared with the
  canvas. A window not on the canvas is added **where it is** (so a window opened while panned opens where
  you are looking, and stays there when you pan on); one that is gone is dropped; one at `placed`, or at where
  the rule would put its canvas place, hasn't moved, even if the canvas has it much farther away;
  anywhere else it was moved by hand, and the canvas place becomes where it is.
- *Settle* (the end of a pan, after toggling on): the places Umbriel really has are read back into `placed`, and
  the canvas keeps its places (Umbriel's can't be told from the rule's).
- *Toggle on:* remember the layout, `workspace-set-layout stacking`, wait (up to half a second) for the windows to
  report `floating`, put the saved windows back at their canvas places (the same window only: same id,
  `app_id` and, where both are known, `pid`), spread the new ones that landed on each other down and
  right by 32 px (as Umbriel cascades), bring everything home if none would show, move, read back, save.
- *Toggle off:* end a running pan, reconcile, save the canvas as the arrangement, `workspace-set-layout`
  the remembered tiling layout (never `stacking`; `scrolling` if there is none, as when stacking is the
  configured layout).
- *Which workspace:* the one `workspaces` says is `focused` (the active one of the pointer's screen). Its
  windows are `windows` whose `workspace` is its id. Left out: minimised, pinned (they belong to the screen),
  fullscreen, windowed-fullscreen, maximised (also to edges), in a scratchpad, with a parent.

**The pan's surface** (`PanWin` in `main.rs`, started by `Ipc::Pan(true)`): a layer-shell *overlay* over the
screen of the focused workspace (`parallax-native-pan`), made only when `floating::pan_begin()` found a
floating workspace (so Super+Alt over a tiled workspace, or in a chord like Super+Alt+C, costs two
queries and shows nothing). A clear pixel stretched by `wp_viewporter`, as the edge sensors do. On pointer
enter: `zwp_pointer_constraints_v1.lock_pointer` (oneshot) and the "grabbing" cursor; relative motion
(`zwp_relative_pointer_v1`, made only while it is needed) goes to the worker. After the first movement it takes
the keyboard (exclusive), only to see `wl_keyboard.modifiers` lose Super or Alt (a modifier let go before the
release bind arrives, or Super let go first). It ends on: the release bind (`parallax pan stop`), either
modifier let go, Escape, a pointer press, a workspace change (the worker checks while idle), eight seconds
without movement (a failsafe: a surface that took clicks and never went away would be the worst failure here),
or the compositor closing it. The surface goes 40 ms after the keyboard is handed back (as Alt+Tab's card),
the pointer lock at once.

**The keys** (`install/modules/umbriel_keys.py`): `Mod+B` (floating toggle; the browser to `Mod+Shift+B`, and an
older keymap's Super+B browser is replaced the same way), and four pan binds, `Super+Alt_L`, `Super+Alt_R`,
`Alt+Super_L`, `Alt+Super_R` (the first modifier by name, the second as the key; Umbriel's modifier-only
binds can't have a release action and can't be a chord of two). Each is
`{ action = "spawn parallax pan start", release = "spawn parallax pan stop", repeat = false }`. The shipped
keymap (`config/niri/config/keybinds.kdl`) has Super+B and Super+Shift+B; the pan is listed in Settings →
Keyboard shortcuts and the keys cheatsheet as "Super+Alt (hold)".

**Umbriel's move animation** is switched off for the length of a pan (`config set
animation.windows_move.enabled false`, then `config unset`; `anim_override` in the file says it is off so a
crashed pan's leftover is put back by the shell at its next start, `floating::cleanup`).

## The saved file

`~/.local/state/parallax/floating.json` (`$XDG_STATE_HOME/parallax/floating.json`), private (0600), written
whole or not at all. `floating.lock` beside it is flocked while a command or a pan changes the file. A file
that can't be read is moved to `floating.json.bad` and a fresh one is started. A file with a higher `version`
than this Parallax knows is **never changed** (the commands say so and do nothing). Missing fields take
their defaults, so a file may be written by hand.

```json
{
  "version": 1,
  "anim_override": false,
  "workspaces": {
    "2": {
      "name": "2",
      "output": "DP-1",
      "floating": true,
      "prev_layout": "scrolling",
      "view": [-340, 120],
      "items": [
        { "id": "ext-abc123", "app_id": "foot", "pid": 4242,
          "x": 100, "y": 80, "w": 800, "h": 500, "title_bar": false, "placed": [-240, 200] }
      ]
    }
  }
}
```

The key is Umbriel's workspace `id`. `view` is the pan offset; `items` the canvas, where `x, y` is a window's place
*on the canvas* (its screen place is `x + view[0], y + view[1]`, held back by Umbriel's rule), `w, h` its size when
last seen, `placed` where Umbriel last showed it. With `floating: false`, `items` is the arrangement kept from
when the workspace stopped floating. `prev_layout` is what Super+B returns to. Windows are known again by `id`,
`app_id` and (both known) `pid`: Umbriel's ids last only while it runs, so after it restarts nothing is put on a
window that is not the same program. Entries of workspaces that no longer exist are dropped at each save.

## Edge cases

| Case | What happens |
|---|---|
| New window while panned | Opens where Umbriel puts it (the middle of the screen you see), is put on the canvas there, and pans with the rest from then on. One opened *during* a pan stays on the screen until the pan ends, then joins. |
| New window while tiled (arrangement saved) | Unknown to the file: where Umbriel floats it; diagonal-spread if it lands on another. The saved ones go back to theirs. |
| Window closed while floating, or while the arrangement was saved | Dropped at the next look; nothing else moves. |
| Window moved or resized by hand | Its new place is its canvas place from the next look (a pan, a toggle off). |
| Fullscreen / maximised window | Not on the canvas and never moved; the rest pans behind it. (Umbriel refuses to move a fullscreen window, and a maximised one isn't a place on a canvas.) |
| Pinned window | Belongs to the screen, not the workspace: stays put. |
| Dialog with a parent | Not moved on its own (see 6 above): it follows an attached parent, and stays where it is if it isn't attached. |
| Other workspaces | Their windows are never touched. The file keeps each workspace's own arrangement and view; switching workspace in the middle of a pan ends the pan. |
| Several screens | The pan is of the focused workspace on its own screen: the room is that screen's `usable_area` (layer-shell bars excluded), windows can't cross to another screen, and each screen's workspaces have their own view. |
| Umbriel's configuration reloaded with layout changes | The workspace tiles (Umbriel drops runtime layouts). Super+B floats it again with the arrangement. |
| Umbriel or the shell restarted | Windows are new (ids), so nothing is restored onto the wrong one; `prev_layout` and view stay. A stale `anim_override` is cleared when the shell starts. |
| Session locked | No pan starts. |
| `input.cursor.follows_focus` on | Umbriel warps the pointer to a moved focused window: during a pan the pointer is locked and the warp is held back, but it may jump after. Leave it off for panning (the default). |
| Title bars | Off by default in Parallax: windows are moved with Super+drag. With `appearance.title_bar.mode = "on"` windows with one stay 28 px below the top. |
| Edge-snapped windows (stacking drop zones) | Moving one clears its snap; it is a floating window of the canvas from then on. |
| `parallax floating` outside Umbriel | Says so and does nothing. |

## Compared with VesperDE's infinite floating

VesperDE (`noxilith/VesperDE`, `crates/vesper-compositor/src/{input,layout,state}.rs`) has `Mod+V` to float a
workspace (`toggle_float_workspace`, `float_mode`, `float_forced`, `float_saved`) and Mod+Alt pointer motion
that adds the delta to every floating rectangle (`canvas_pan_held`, `pan_floating`, sub-pixel `pan_frac`),
all inside its own compositor, so windows can really leave the screen. Same here: the chord, the sub-pixel
carry, the arrangement kept for next time, only the workspace's windows. What differs:

- It has to stand on Umbriel's rules, so windows wait at an edge instead of leaving (above); the compensation is that
  the *canvas* never forgets where they are, however far you pan.
- The saved arrangement is a versioned file, kept per workspace across restarts of the shell, with the view,
  and validated against the windows that exist now (closed windows dropped, same-name programs not confused).
- Windows opened while panned are placed where you look and keep their relation to the rest; VesperDE
  places them by the workspace's cascade, wherever the view is.
- Fullscreen, maximised, pinned, scratchpad and minimised windows are left alone; several screens are held to their
  own screen; ending the pan by either key, Escape, a click, a workspace change, or a timeout; a failsafe
  that undoes the animation change.
- `parallax floating home` to find the windows again.

## What was and wasn't tested

Tested here (no live Umbriel with a pointer): the arithmetic, the file, the toggle and pan flows with a pretend
Umbriel that follows `floating.h` (`cargo test floating`); the keys, their TOML, the Settings list and the
commands (`python3 parallax/tools/test_floating.py`); the shell builds with the pan's surface. A headless
Umbriel (the Rust `umbriel-rs`, not upstream) answered `parallax floating toggle`/`status` (layout switch both
ways, the file, `config set`/`unset` of the animation key); it has no `window-move-to` and no windows to try.

**Not tested, needs a live Umbriel 1.x session:** that the overlay really gets the pointer and the lock under a
running pointer; that Umbriel accepts the four `Super+Alt_L`-style binds and fires their release when Alt or Super
goes; that exclusive keyboard on the overlay shows both modifiers; how Umbriel really places windows when the
layout changes (`floatForStackingLayout`) and whether the diagonal spread is needed; the feel (speed, lag) with
many windows. How to try each: the "by hand" list in the report this was delivered with; in short:

1. `parallax floating status` says `"floating": false`; Super+B; `parallax floating status` says `true`, the windows float.
2. Drag two windows apart; hold Super+Alt, move the mouse: both slide together and the arrow stays still.
3. Let go of **Super first** (Alt still down): it must stop. Again with Alt first.
4. Pan far (windows leave), pan back: the same arrangement. `parallax floating status` shows `parked`.
5. Super+B (tiles), Super+B (floating again at the same places, same view).
6. Open a window while panned; close one; switch workspace in the middle of a pan; panic: `parallax floating home`.
7. If the screen ever seems stuck: `parallax pan stop`, and if the windows animate sluggishly after a
   crash: `umbriel config unset animation.windows_move.enabled`.
