# Parallax keybinds (Umbriel + Noctalia)

`Mod` is **Super** on a normal session and **Alt** when Umbriel runs nested inside another compositor.
Source of truth: `umbriel/examples/config.toml` (`[keybinds]`). Defining that table replaces the built-in set, so this
list is exactly what the example config binds. Edit `~/.config/umbriel/config.toml` to change anything.

## Apps and session

| Keys | Action |
| --- | --- |
| `Mod` (tap) | Open or close the Control Center (the menu the Singularity icon on the bar opens) |
| `Mod+Space` | Open or close the app launcher (Noctalia) |
| `Mod+Return` | Open a terminal (`kitty`) |
| `Mod+Q` | Close the focused window |
| `Mod+L` | Lock the session |
| `Mod+Escape` | Quit the session |
| `Mod+Shift+Escape` | Toggle shortcut inhibition (let an app grab all keys) |

## Screenshots

| Keys | Action |
| --- | --- |
| `Print` | Screenshot all outputs |
| `Mod+Shift+S` | Screenshot a region |
| `Mod+Ctrl+Shift+S` | Screenshot a window |

## Media, volume, brightness (work on the lock screen; shown in Noctalia OSDs)

| Keys | Action |
| --- | --- |
| `XF86AudioRaiseVolume` / `XF86AudioLowerVolume` | Volume up / down |
| `XF86AudioMute` | Mute |
| `XF86AudioPlay` | Play / pause |
| `XF86AudioNext` / `XF86AudioPrev` | Next / previous track |
| `XF86MonBrightnessUp` / `XF86MonBrightnessDown` | Brightness up / down |

## Focus and moving windows

| Keys | Action |
| --- | --- |
| `Mod+Left` | Focus left |
| `Mod+Down` | Focus down |
| `Mod+Up` | Focus up |
| `Mod+Right` | Focus right |
| `Mod+WheelUp` / `Mod+WheelDown` | Focus left / right |
| `Mod+Shift+Left` / `Mod+Shift+Right` | Move column left / right |
| `Mod+Shift+Down` / `Mod+Shift+Up` | Move window down / up |
| `Mod+Comma` / `Mod+Period` | Consume window from the left / right into this column |
| `Mod+Ctrl+Comma` / `Mod+Ctrl+Period` | Consume this column from the left / right |

## Window state and layout

| Keys | Action |
| --- | --- |
| `Mod+T` | Toggle floating for the whole workspace (windows keep their floating positions) |
| `Mod+Alt` + mouse move | Pan all windows of a floating workspace (infinite desktop; `layout.stacking.pan_modifiers`); the pointer stays frozen while panning |
| `Mod+Alt+WheelDown` / `Mod+Alt+WheelUp` | Zoom the workspace out (all windows smaller, down to `layout.zoom_out_min_scale`, default 0.25) / back in (never past 1.0); `layout.zoom_modifiers`, actions `workspace-zoom-out` / `workspace-zoom-in` |
| `Mod+Shift+T` | Switch focus between floating and tiled |
| `Mod+P` | Pin window |
| `Mod+F` | Fullscreen |
| `Mod+Shift+F` | Windowed fullscreen |
| `Mod+Ctrl+F` | Maximize |
| `Mod+M` | Minimize window |
| `Mod+Shift+M` | Maximize / restore |
| `Mod+R` / `Mod+Shift+R` | Cycle column width preset forward / back |
| `Mod+Minus` / `Mod+Equal` | Shrink / grow width by 2% |
| `Mod+Shift+Minus` / `Mod+Shift+Equal` | Shrink / grow height by 2% |
| `Mod+W` | Open wallpaper changer (Noctalia) |
| `Mod+Ctrl+Right` / `Mod+Ctrl+Left` | Next / previous tab in a tabbed column |
| `Mod+Ctrl+WheelUp` / `Mod+Ctrl+WheelDown` | Magnify the output in / out (1.0 and up; also steps a scaled-down workspace back to 1.0 first) |

## Overview and window switcher

| Keys | Action |
| --- | --- |
| `Mod+O` | Workspace overview |
| `Alt+Tab` (hold) | Window switcher |
| `Alt+Shift+Tab` (hold) | Window switcher, reverse |

## Workspaces

| Keys | Action |
| --- | --- |
| `Mod+1` … `Mod+9` | Switch to workspace 1–9 |
| `Mod+Shift+1` … `Mod+Shift+9` | Move the window to workspace 1–9 |

## Scratchpad

| Keys | Action |
| --- | --- |
| `Mod+B` | Show / hide the scratchpad |
| `Mod+Shift+B` | Move the window to the scratchpad |
| `Mod+Ctrl+B` | Restore the window from the scratchpad |

## Inside Noctalia panels and the launcher

These come from `[keybinds]` in Noctalia's own config (`noctalia/example.toml`).

| Keys | Action |
| --- | --- |
| `Return`, `KP Enter`, `Space` | Confirm / activate |
| `Escape` | Cancel / close |
| Arrow keys | Move selection |
| `Tab` / `Shift+Tab` | Next / previous tab |
| `Delete` | Delete the selected item |

## Changes made in this fork

- `Mod+H/J/K/L` and `Mod+F1` are unbound (`Mod+L` now locks the session).
- `Mod+Space` now opens the launcher. The scratchpad toggle moved from `Mod+Space` to `Mod+B`.
- Column/tab chords use `Mod+Ctrl+Left/Right`, and `Mod+Shift+F`. The upstream `Mod+Alt+...` forms
  collapsed into plain `Mod+...` chords when Mod is Alt in a nested session.
