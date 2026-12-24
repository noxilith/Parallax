# Changelog

What changed in the newest versions of Parallax, newest first. The shell shows this in Settings →
Updates & about. Parallax is a modified version of Monolith by apolloKapa
(https://github.com/apolloKapa/monolith), forked from Monolith 8.1.0: the entries from 8.1.0 down
are Monolith's own, kept unchanged as the history of the code Parallax started from.

## 0.2.1
### Parallax
- foot's (and kitty's) 16 colours follow Vesper's matugen foot layout instead of a mix of One Dark colours and the accent. Slot by slot: black `surface_container_highest`, red `error`, green `secondary`, yellow `tertiary`, blue `primary`, magenta `tertiary_container`, cyan `secondary_container`, white `on_surface_variant`; bright black `outline`, bright red/green/yellow/blue those four roles lightened by 12 (matugen's `lighten: 12`: the lightness in HSL plus 12 points), bright magenta `on_tertiary_container`, bright cyan `on_secondary_container`, bright white `on_surface`. Text is `on_surface` on `surface`, and selections `on_primary_container` on `primary_container`. In light mode the roles are the same, the bright ones are darkened by 12 instead, and colours 1-6 are darkened only as far as they need to read on the background. Open foot windows get the same values.
- "foot client" and "foot server" (footclient.desktop, foot-server.desktop) are hidden from the launcher, the start menu, the dock's app picker and the Settings app list until you choose otherwise: Settings → Apps lists them with their switch off, and switching one on shows it (the setting `search.hidden` is yours once you change it; "Show all" shows everything). The plain foot entry stays.
- Tests: `parallax/tools/test_terminal.py` (the exact colours matugen wrote for Vesper, each slot's role, the lighten maths), a unit test for the hidden default.

## 0.2.0 (23 December 2026)
### Parallax
- The default roundness is 5 px (it was 12): Settings → Appearance → Style & colours → Roundness, and so the corners of the bar, dock, cards and menus on a fresh install. The window corners Umbriel draws are 5 px too (Umbriel's own default is 10): `umbriel_conf.py` writes it into `~/.config/umbriel/config.toml` unless your own config or Settings says another. A value you saved stays.
- Settings → Appearance → Other apps' colours: the terminal row now says foot (it said Terminal and, underneath, kitty). On by default; your old choice carries over (the setting `apps.kitty` is moved to `apps.foot` when the shell starts). foot's colours are written as foot.ini(5) has them: `[colors-dark]` and `[colors-light]` for foot 1.24 and newer (`[colors]` for older ones), RRGGBB without `#`, no alpha. foot doesn't read its config again while it runs (SIGUSR1 and SIGUSR2 only switch between the dark and light colours it already has), so a change reaches foot windows that are open as colour escape sequences written to their terminals; new windows read `~/.config/foot/colors.ini`. A `foot --server` reads it once at its start: restart it. `PARALLAX_FOOT_LIVE=0` leaves open windows alone.
- kitty's colours are a separate row, off by default, shown only where kitty is installed.
- New row, off by default: ShellTint (https://github.com/Jazzmedo/ShellTint, the browser extension that colours Firefox, Chromium and 130+ websites). Switched on, Parallax writes the palette in the format ShellTint documents to `~/.cache/shelltint/sources/noctalia.json` (the file its Auto source reads) and `parallax.json`; off removes them. ShellTint itself is not part of Parallax: the row says so while it isn't installed.
- Tests: `parallax/tools/test_terminal.py` (foot's files and live colours with a fake foot, kitty, ShellTint), `parallax/tools/test_settings_defaults.py` (roundness and Umbriel's corners), the unit tests of the key move and of the app switches.
### Floating workspaces and the endless canvas
- **Super+B** turns the workspace in front into a floating one (Umbriel's stacking layout, for that workspace alone) and, pressed again, back into the layout it had. The place of each window is kept per workspace, with the view: floating again puts every window back where you left it, even after a restart of the shell. `parallax floating toggle | on | off | home | status` does the same from a terminal; `home` brings windows that are far off back to the middle.
- Hold **Super+Alt** over a floating workspace and move the mouse: all its windows slide together, the arrow stays where it is. Windows may go off the screen and come back to the same places when you pan back. Letting go of Super or Alt ends it, and so do Escape, a click, switching workspace, or eight seconds without movement. Settings (`settings.json`): `floating.panSpeed` (1.0) and `floating.panInstant` (true: Umbriel's window-move animation is off while you pan).
- Umbriel never lets a floating window leave the screen entirely (a quarter of it stays, 10 to 75 px), so the shell keeps the endless canvas itself: a window panned far off waits at the edge, a sliver showing, and returns to its true place. What Umbriel would have to add to do without that is in docs/UMBRIEL_PAN_REQUEST.md; the design, the saved file (`~/.local/state/parallax/floating.json`, versioned) and the edge cases are in docs/PAN.md.
- Fullscreen, maximised, pinned, scratchpad and minimised windows, and dialogs with a parent, stay out of the canvas; windows opened while panned open where you are looking; several screens each pan within their own.
- **The web browser's key is now Super+Shift+B** (it was Super+B), in the shipped keymap, the installer's page about apps and the older keymaps Settings made. A Super+B of your own stays as it is. Super+Alt is listed in Settings → Keyboard shortcuts and in the keys cheatsheet.
- Known: a change that makes Umbriel reload its configuration with layout changes (a gap, a title bar) makes it forget runtime layouts, so floating workspaces tile again; Super+B floats them again with every window in its place.
### The Parallax Store
- New: the Parallax Store, the shell's own app installer (launcher, dock, `parallax store`, Settings → Software). Debian packages are installed with forge through a small polkit-authorised helper; Flatpaks come from Flathub, installed for you alone, no password.
- Home with featured apps, collections and categories, search, an app page (description, screenshots, sizes, version, what a Flatpak may do), Installed with Remove, Updates with Update all, and its own settings.
- When an app is in both sources the Store picks one (already installed, your choice, the owner's, then Debian) and says why; the app page switches.
- It keeps a cache on disk, works offline, and asks the internet nothing while Settings → General → Internet lookups is off.
- The featured list is signed with the release key and checked before it is read.

## 0.1.0 (22 December 2026)
### Parallax
- First Parallax release: Monolith 8.1.0 turned into the desktop shell for Umbriel on a Debian-based distro.
- Renamed everywhere you see it: the `parallax` command, the `parallax-bar` program, `~/.config/parallax`, `~/.local/share/parallax`, the login screen theme and the lock screen's PAM service.
- Gone: Bedrock, niri, Hyprland, sway, mango and DriftWM setup and their installers, the other distros' installers, Strata, Vessel, the Extras settings page, and the update check against upstream's GitHub. Only Umbriel and Debian (apt) are set up.
- Umbriel is not an apt package: Parallax will install, update and roll it back itself (`parallax umbriel check|update|rollback|status`, not written yet).
### Fixes after the first package
- The default terminal is foot, not kitty: `terminalCommand`, the dock's first app, the launcher's and `parallax terminal`'s order, Umbriel's Mod+Return (`parallax terminal`), the installer's picks, and the package (`Depends: foot`, kitty only suggested). foot gets Parallax's `foot.ini` (made when you have none) and the wallpaper's colours in `colors.ini`; Settings → Colours → Terminal is on by default.
- The colours from the wallpaper no longer need matugen and ffmpeg (both are only recommended by the package): the shell reads PNG and JPEG pictures itself and makes the colours from them when matugen isn't there. Before, a package without both made none, and the bar kept its default colours.
- When the wallpaper's colours can't be made, or matugen is missing, the shell's log says why and Settings → Colours shows a note. The colours, the terminal's config and the palette are made at the first start too, before any wallpaper or setting has made `next.json`.
- Wallpapers downloaded from Wallhaven in the picker now show in the wallpaper grid at once (the grid asked again for its pictures; it kept the old list of asked cards), the picker's folder is the one the download goes to (a `~/` typed in Settings → Wallpaper → Wallpaper folder is your home), the default folder is made when it isn't there, and a download that fails says why in the log.
- The dock starts with foot, Thunar and LibreWolf (those installed) when there is no `settings.json` in your home, as after installing the package.

## 8.1.0 (22 December 2026)
### Looks and themes
- Themes from the gallery now bring the whole look: widgets, wallpaper, borders and gaps, transparency, fonts, bar, dock and lock screen. Widgets land in the right place on a screen of another size or shape.
- Before you switch, Monolith says what your PC doesn't have; one click brings your old look back.
- The theme website has clearer publishing, pictures that load, and better phone pages.
- Settings → Profiles & backup shows each profile's own home and lock screen; click one to see it large. Publish works for a profile you're not on, without switching to it.
- Dark and light can switch by themselves: Settings → Appearance → Dark mode, font & icons → Switch by itself. At sunrise and sunset where you are, or at hours of yours. From an idea by tqe0 (#74).
- New: No animations (Settings → Animations). Menus, windows, workspaces, the lock screen, Strata and Vessel go straight to where they end. Colours, blur, glass and shadows stay, and your own animation choices are kept for when you turn it off.
- With animations off, the auto-hiding bar in the Frame style could leave the frame's line across it, and Liquid Glass could show the wallpaper shifted in a menu. Both are fixed.
### Wallpapers
- The wallpaper picker is new: Gallery, Classic and Grid views, with cards you can drag and throw (#76).
- Find wallpapers by colour, name, favourites or the ones you had on before. A details panel shows size, palette and which screen it goes on.
- Optional: try wallpapers on the desktop while you browse.
- Making previews of videos no longer slows the PC down, and the picker says when ffmpeg is missing (#77).
- Downloaded wallpapers never replace a picture or video of yours with the same name, and go to the folder set in Monolith. The ones that failed are fetched by the next update.
- If your wallpaper's file is gone, switching between dark and light still changes the colours.
### Shell
- Calendar: an Orbit look, events from .ics files, and moving between months with the wheel, the keys or Today (#78).
- The 12-hour clock is used everywhere (#72).
- Lyrics: a Mask look, a list that glides, an optional translation under each line, and Hebrew and Arabic in the right order (#79).
- An app pinned to the dock shows its windows on its own icon (#65).
- Stay awake can be on from login (#71), and one switch turns off every lookup on the internet (#70).
- Your Android phone's screen can be shown on the desktop, with scrcpy (#69).
- On the first start the volume card no longer lies over the welcome tour's buttons.
- A settings file that's a link into a dotfiles folder stays a link when Settings saves.
### Bedrock and Umbriel
- Bedrock can share one window instead of the whole screen, and apps can ask for global shortcuts, which you approve and can change first (#66).
- Bedrock has HDMI scaling, without patching anything: Settings → Displays, on an HDMI screen (AMD, and nouveau).
- Bedrock builds on Arch again: a library it no longer needs had changed there (libdisplay-info 0.4).
- Umbriel: Settings shows the layout and title bars, and Floating turns title bars on (#64).
### Strata
- Strata is in Spanish, and its main menus and settings are in every other language (#63).
- A Lines style for the side bar's icons (#73), a close button you can turn off (#75), and the window can be dragged by its top bar (#64).
### New distros
- Monolith installs on Debian 13, testing and unstable, with Bedrock, niri, sway or DriftWM; testing and unstable also have Hyprland, mango and Umbriel. Ubuntu 26.04 works too, with Bedrock, sway or Hyprland.
- On Debian and Ubuntu nothing is installed that would remove another package, no repositories are added, and settings files you changed stay yours. If you had GDM or LightDM on Debian, `monolith remove` brings it back.
- Monolith installs on openSUSE Tumbleweed and Slowroll (#68).
- Settings → Updates & about can clean up after apt and zypper.
### Installing and updating
- Hyprland installed from Monolith's Settings came up with its own stock config and no Monolith. It's now set up before your first login there.
- Each desktop's config is copied and checked before Monolith changes it. If a step fails, or the desktop refuses the result, yours goes back as it was, and the last page says which desktop couldn't be set up, why, and how to try again.
- A full disk, a failed download or a failed build during an update could leave you without a working Monolith, or say the update worked. The new files are now copied and checked first, and the Monolith you have stays if anything fails.
- An update could empty your settings when jq was missing or broken, and a settings file that couldn't be read was replaced by an almost empty one. Both are left alone now. Reinstall keeps a dated copy of your settings and says where it is.
- An update without internet installed an old copy and said "up to date". It now stops or asks; `monolith install --offline` installs the copy from last time.
- Things that went wrong without stopping the install (a service that didn't start, a package left out, a font) are listed on the last page, with what to do about them.
- HDMI scaling and niri's extras (minimising, dragging windows across screens) stopped working on Arch and CachyOS after an update: Arch changed how its niri package is made on 20 December, and patching it again failed. It works again, and the last page says so if it ever fails.
- Turning off HDMI scaling or niri's extras lasts past the next update.
### Login screen
- Your old login manager is switched off only once SDDM is installed, set up and switched on; it stays if anything goes wrong, its package is never removed, and saying No to replacing it is respected everywhere.
- On X11 the login screen no longer goes dark when a monitor can't be switched on.
- Bedrock's entry on the login screen works for every account on the PC, not just the last one to install it. If Bedrock couldn't be installed, the installer says so and tries again next time.
### Other shells and other desktops
- Replacing another shell only touches what really belongs to it, never a service or startup entry that only mentions it. It stops when the backup can't be made, and your old shell goes only once Monolith is in its place. The backups are in ~/.local/share/monolith-replaced and survive updates.
- `monolith new wm` asks about each shell once, keeps it unless you say otherwise, says which other desktops would lose it, and says what couldn't be installed.
- Update in the installer keeps your niri config and your other shells.
### Removing
- Removing Monolith deletes only what it made itself and you haven't changed. It could take files of yours before (foot, fish, the session's PATH, other apps' default settings, the backups of replaced shells).
- Removing it from niri gives back your old bar and the keys it had taken over; your own changes on Hyprland, mango, DriftWM and Umbriel are kept in a folder beside the config.
- Removing Strata or Vessel leaves your other default apps alone and brings your earlier folder app back. A Vessel you installed yourself is no longer deleted.
### Distros
- Arch: when the system upgrade fails, no new packages are put on top of a half-updated system, and you're told what went wrong.
- sway is only replaced once SwayFX can be had, and comes back if SwayFX fails or you stop the installer.
- The installer uses your distro's own package manager even with another one installed, and says so when a distro isn't supported. Apps from Flathub are installed for you only.
- Gentoo: ImageMagick and pavucontrol install on a plain profile too; Hyprland's overlay is added when you pick Hyprland, a package missing a USE flag is named with the fix, and a patch of your own is put back when a build fails.
- Void: NetworkManager is no longer started next to dhcpcd, which could cut your connection.
- FreeBSD: with NVIDIA next to Intel or AMD graphics, the Intel or AMD driver is set up. FreeBSD and Void: packages your system doesn't have are listed once, not as failures on every update.
- NixOS: your own niri config stays at the first login. `monolith niri-config` changes to Monolith's and `monolith niri-config restore` brings yours back. The shell starts even when the session folder is full.

## 8.0.13 (21 December 2026)
### Widgets and wallpapers
- Each profile now remembers where you put your desktop and lock screen widgets, including their sizes and which monitor they’re on. Close the widget editor to save your layout. You no longer need to press Update for these changes.
- Community themes remember widgets you add or remove, even if the author shared no layout. Installing the same theme again through Direct or importing the same file again brings back your local arrangement.
- Applying a widget preset now replaces the widgets visible on the selected screen, including ones moved there from a disconnected monitor.
- If a community theme comes without a wallpaper, Monolith keeps your current background. Pick an image in Wallpapers to save it for that theme. Monolith restores it the next time you switch back, including any separate choices for each monitor.

## 8.0.12 (20 December 2026)
- Community themes are in Settings → General → Community. Browse the gallery or save a local preview with your desktop, lock screen and optional wallpaper. Review the images before publishing.
- Choose Direct in the gallery and confirm Switch theme, or import a downloaded .monolith.json through Profiles & backup. Monolith saves your previous look before switching.
- Shared widget layouts carry positions, sizes, supported fonts and colours. Moving a widget in an imported layout saves its position locally. Themes with missing or empty layouts keep your existing widgets.
- On Hyprland, the touchpad tap-to-click setting now uses tap_to_click in Lua and keeps its original spelling in hyprland.conf.

## 8.0.11 (19 December 2026)
- Bedrock: changing a shortcut in Settings to keys Bedrock already had a shortcut on didn't work: Bedrock ran that shortcut instead. It now lets Monolith's menus hold the keys while Settings records them.
- Bedrock: minimising a window animates: it shrinks and fades into the bar (towards its spot on the taskbar), and brought back (taskbar, Alt+Tab, Show Desktop) it grows out of the same spot to its place. Fullscreen and maximised windows too; follows Settings → Animations (closing's time and curve to put away, opening's to bring back; animations off: at once as before).
- Notifications: one that went by itself (or was closed) just as the others' surface was changing size vanished at once, the cards under it jumping up, instead of sliding off.
