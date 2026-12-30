# Floating layout

![Three windows with title bars overlapping in the floating layout](assets/layout-stacking.webp)

The floating layout lets windows overlap at their own size and position, the way a traditional desktop does. This is all it takes to get a Mac-style desktop with title bars:

```toml
[layout]
mode = "floating"
```

`"stacking"` is the former name of this mode. It is still accepted and behaves identically, but Umbriel reports `"floating"` everywhere (IPC, `umbriel config schema`, action output). The per-layout settings keep their table name: `[layout.stacking]` and `layout.stacking.*` in `[[workspace]]` rules.

## Mac-style title bar defaults

While the global `layout.mode` is `"floating"`, the title bar uses these defaults instead of the built-in ones. Each applies only to a key that no config file, include, or override sets, so your own values and Noctalia's generated colors always win:

| Key                                         | Default in floating          | Default in other layouts |
| ------------------------------------------- | ---------------------------- | ------------------------ |
| `appearance.title_bar.mode`                 | `"on"`                       | `"off"`                  |
| `appearance.title_bar.button_corner_radius` | `100` (round buttons)        | `-1`                     |
| `colors.title_bar.close`                    | red `#ff5f57`               | `#ff6b6b`                |
| `colors.title_bar.minimize`                 | yellow `#febc2e`            | `#ffd166`                |
| `colors.title_bar.maximize`                 | green `#28c840`             | `#7aa2ff`                |

Title text on the left, buttons on the right in the order minimize, maximize, close (close at the edge), and glyphs shown on hover are already the general defaults (`title_align`, `button_position`, `buttons`, `button_glyph`). The defaults apply per workspace: every workspace in the floating layout (set globally, per workspace or output, with `workspace-set-layout`, or with `workspace-toggle-floating`) gives its windows these title bars, under any [window rule](window-rules-appearance.md), while other workspaces keep the normal settings. With a global `layout.mode = "floating"` the defaults are also the global title bar settings, so a tiling workspace there keeps its bars. Set any of the keys above to opt out, for example `mode = "off"` for no title bars.

Every ordinary window opens floating at its preferred size. Oversized automatic windows are reduced proportionally to fit the usable area, including title bars and margins. Client-driven size changes keep automatic placement centered until you move the window. New windows start at the center and shift diagonally when they would completely cover another window whose upper-left corner is visible. Placement includes title bars and borders. The offset clears the decorated title bar, with a minimum of 32 logical pixels, and wraps to fresh diagonals at the output boundary, including when several windows open simultaneously. Dialogs center over their parent; explicit position rules take precedence.

Enable title bars to move windows without a modifier and use their close and maximize buttons. Dragging updates the window position continuously, so maximize and restore use its current position even while the pointer is held. Region placement animations start where you release the window and keep the normal restore box from before the drag. The configured `appearance.drag_opacity` still applies.

Focus cycles through windows in reading order: left to right, then top to bottom, with the window ID breaking position ties. `window-focus-right`, `window-focus-down`, and `window-focus-next` advance to the next window; `window-focus-left`, `window-focus-up`, and `window-focus-previous` go to the previous window. All six wrap around and skip minimized windows. Moving a window can change its place in the cycle; raising it leaves the order unchanged. Floating scratchpads use the same cycle. Other layouts retain their directional navigation.

## Floating one workspace

`workspace-toggle-floating` (`Mod+T` in the example config) switches the active workspace between its tiling layout and the floating layout, and only that workspace. Windows get title bars while it floats. Every window remembers its floating position and size, so floating, tiling and floating again puts each window back where you left it; windows that never floated get the normal placement. Tiling does not discard the saved geometry.

## Panning the desktop

```toml
[layout.stacking]
pan_modifiers = "Mod+Alt"
```

In a floating workspace, hold the `pan_modifiers` chord (no mouse button) and move the pointer: every window of the workspace moves by the pointer delta, with no clamping, so windows can leave the screen. The panned positions are the windows' floating positions. The pointer stays frozen where the pan began while the chord is held (the relative motion only pans), and normal motion resumes from that spot on release. Clients receive no pointer focus or motion while panning, and Mod+drag move and resize are unaffected. The chord uses keybind modifier words (`Mod`, `Shift`, `Ctrl`, `Alt`, `Super`); `""` disables panning. When Umbriel runs nested, `Mod` is Alt, so `Mod+Alt` is plain Alt. Global only.

`window-toggle-floating` is rejected in this layout. Switching to a tiling layout re-tiles windows floated by the layout, while windows explicitly floated by a rule or before entering this layout stay floating. Moving a layout-floated window to a tiling workspace also tiles it there.

## Drop zones and region placement

```toml
[layout.stacking]
drop_zones = true
```

Drop zones are enabled by default in the floating layout. Drag an ordinary eligible window by its title bar, a client-side move control, or Mod+drag to preview a half-screen placement on any edge or a quarter-screen placement in any corner. Targets respect panels, layout struts, gaps, borders, title bars, and client size limits in logical coordinates. Both windows floated by the layout and explicitly floating windows inside floating can use them.

Set `drop_zones = false` to keep free dragging without edge previews or placement. This leaves existing region placements and the explicit `window-set-region` and `window-clear-region` actions available. Override it per workspace with `layout.stacking.drop_zones` in a `[[workspace]]` rule.

Each zone decides what it does with the window it catches. The keys are the region names `window-set-region` uses:

```toml
[layout.stacking.drop_zone_actions]
left = "region"
right = "region"
top = "maximize"
bottom = "region"
top_left = "region"
top_right = "region"
bottom_left = "region"
bottom_right = "region"
```

| Value        | Behavior                                                                        |
| ------------ | ------------------------------------------------------------------------------- |
| `"region"`   | The default: the window takes the region, a half or a quarter.                  |
| `"maximize"` | The window maximizes instead, filling the usable area inside the layout margin. |
| `"none"`     | The zone catches nothing; a drop there stays a free drop.                       |

A zone nobody names keeps the default. A maximizing zone previews the box the window will take, and the window restores to the box it had before the drag, the way a region placement restores its own normal box. A zone set to `"none"` takes the pointer with it: a closed corner does not hand the drop to the edge it shares. Override the zones per workspace with `layout.stacking.drop_zone_actions` in a `[[workspace]]` rule.

`window-set-region <region>` selects a half or quarter. Repeating the selected region leaves it in place; changing regions preserves the original normal box. `window-clear-region` restores that box, and clearing an unplaced window does nothing. A maximized window can be returned to its retained region with `window-set-region`. Fullscreen windows reject new region placement. Maximize and fullscreen round trips within floating preserve the placement.

Individual floating windows above scrolling, dwindle, and master cannot use drop zones or create region placements. Leaving floating clears region metadata. A window floated by the layout returns to tiling, while an explicitly floating window keeps its current geometry and stays floating. Maximize and fullscreen state remain intact. Returning to floating does not revive an old region.

Settings shared by every layout, such as `gap` and struts, are in [Layout](layout.md#settings-for-every-layout).
