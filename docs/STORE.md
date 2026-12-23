# The Parallax Store: design

Status: **part 1 of the Store**. Written: this design, the backend (`parallax/native/bar/src/store/`), the
root helper (`parallax/native/store-helper/`, the polkit action, the packaging), and a first window
(`parallax/native/bar/src/storeui.rs`). Not run: nothing here has been seen on a screen (no compositor was
started), no real forge, no real Flathub, no real `pkexec`. Section 14 lists what only the user's machine can
tell. Section 15 lists what part 1 does and does not do.

The Store is Parallax's own app installer, in the manner of the Microsoft Store or Ubuntu's app centre. It
installs **Debian packages through forge** (the distro's package manager, which replaces apt; there is no apt
on SingularitySYS V2) and **Flatpaks from Flathub**. It is a window of the shell (`parallax-bar`), drawn by the
shell like Settings and the AppImages window: no toolkit is added.

## 1. Decisions taken by the owner (and kept as given)

| Decision | Where it shows |
|---|---|
| A window inside the shell (a new menu like Settings and AppImages), opened from the dock and the launcher, and from the bar and Settings | section 4 |
| Root rights for forge packages: a small **polkit-authorised helper**, run by `pkexec`, accepting only `install`, `remove`, `update`, `upgrade` for validated package names, never a shell string; it refuses removals that would take essential packages out (forge's own dry run tells) | section 8 |
| Flatpaks are installed and updated **per user** (`flatpak --user`), no root | section 9 |
| Catalogue = Flathub's AppStream data + Debian's package metadata, plus a **curated list** the owner publishes in the Parallax repo (featured apps, collections, hide list, preferred source when an app exists as deb and Flatpak) | sections 5, 6 |

Everything else in this document is a proposal made while writing the code, and says so.

## 2. What was read, and what it means for the design

**forge** (`/home/noxilith/Projects/forge`, 0.1.0; README, `docs/DESIGN.md`, `man/forge.1`, the source of its
commands). It has **no machine-readable output**: only text. What it offers and what the Store uses:

| forge | Output (from `commands.rs`) | Store uses it for |
|---|---|---|
| `forge list --all` | `name version[ [installed]]`, one per line, every package of every enabled repository | which Debian packages exist, their candidate version, whether installed. Names with `:arch` are skipped (foreign architectures) |
| `forge list --installed` (the default) | `name version[ [held]]` | installed state and version |
| `forge list --upgradable` | `name old -> new` | the Updates screen. Without root it reads the lists already on disk |
| `forge show <pkg>` | `Key: value` lines: `Version`, `Installed-Size: 12.3 MB` (really KiB / 1024, labelled MB), `Download-Size: 4.5 MB` (decimal MB), `Homepage`, `Section`, `Depends`, `Essential: yes`, `Repository`, `Installed: <version\|no> [(on hold)]`, `Description:` then the long text indented one space | the app page's sizes and homepage |
| `forge search` | `name/suite version[ [installed]] - summary` | **not used for the catalogue** (see below); the plain-package fallback search when a name is not in AppStream |
| `forge --dry-run --yes install\|remove <names>` | `Will be installed (N):` / `Will be removed (N):` followed by indented lines of `name version, name version, ...` (four per line), then `N to install, N to upgrade, N to remove; X MB to download.` | the helper's removal check; the app page's "this will also remove ..." line. Works without root |
| `forge update --check` | upgrades available, and whether a new Debian stable is out; as root it refreshes the lists first | the helper's `update` verb |
| progress while changing | `Get: <name>`, `[n/m] unpacking <name> <version>`, `configuring N package(s)...`, `Downloaded X MB in Y s`, then `N installed, N upgraded, N removed in Y s.` and `Done.` The download meter is drawn on stderr with `\r` | the progress bar of a deb job |
| `--` | clap accepts it | the helper always puts `--` before names |

forge's solver already refuses to remove an essential package or a held one (`removing X would remove Y, which
is essential`). The helper adds its own protected list on top (section 8).

forge has **no AppStream, no icons, no categories**. A Debian package list alone cannot tell an app from a
library: of Debian's 60,000 packages a few thousand are apps. That is what **Debian's AppStream (DEP-11)** is
for: `dists/<suite>/main/dep11/Components-<arch>.yml.gz` (one YAML document per component: `Type`, `ID`,
`Package`, `Name`, `Summary`, `Description`, `Categories`, `Keywords`, `Icon`, `Screenshots`, `Url`,
`Releases`...). Each text field is a map from language to text, with `C` for the default. Icons and screenshots
are single files below the file's `MediaBaseUrl` (`https://appstream.debian.org/media/<suite>`). Format
checked on the real trixie file on 2026-12-23 (first 90 KB of an 8 MB download, trimmed to a test fixture).
forge itself does not fetch these files; the Store does, over HTTPS only, and checks them against the
signed `InRelease` (section 5.3).

**Flathub.** The format is checked on the real file: `https://dl.flathub.org/repo/appstream/x86_64/appstream.xml.gz`
(11.8 MB compressed on 2026-12-23, about 50 MB of XML, thousands of `<component>` elements, most of the size
being translations). Per component: `<id>`, `<name>`, `<summary>`, `<description>` (HTML-ish `<p>`, `<ul>`),
`<icon type="cached|remote|stock">`, `<categories>`, `<keywords>`, `<screenshots>` (a `source` image and
`thumbnail` images with sizes), `<url type="homepage">`, `<developer><name>`, `<project_license>`,
`<releases>`, `<content_rating>`, `<custom><value key="flathub::verification::verified">`, and
`<bundle type="flatpak" runtime=...>app/<id>/<arch>/<branch></bundle>`. Elements with `xml:lang` are
translations.

**flatpak** has the same data signed and in place once a user remote exists: `flatpak update --appstream` writes
`~/.local/share/flatpak/appstream/flathub/<arch>/active/appstream.xml.gz` and `.../icons/<size>/<id>.png`,
verified by ostree against the remote's GPG key. **The Store reads that file** instead of downloading the XML
itself: signature checking is flatpak's, offline use is free, and there is no second copy of the catalogue.
Sizes come from `flatpak remote-ls --user --app --columns=application,version,download-size,installed-size
flathub` (one call for every app) and permissions from `flatpak remote-info --user --show-metadata flathub <id>`
(a key file; `[Context]` and `[Session Bus Policy]`), on the app page only.

**The shell** (read before designing): `appimages.rs` is the template: a `Panel` (layer surface with a
see-through cover that takes outside clicks, blur, shadow, joined to the bar's frame), a `State`, a `paint()`
that fills a pixel buffer and returns a list of hit rectangles, `Glide` scrolling, hover state, a two-press
confirmation for deletion, background jobs reporting over a `calloop` channel and a spinner timer. Text goes
through `Painter::text_k` and `crate::i18n` (English text is the key). Text boxes use `typed::edit`
and `Painter::typed`. Icons: `icons::Icons` (the icon theme) and `icons::file` (a picture file at a size).
Every internet request goes through `net.rs` (`net::curl()`), which fails at once when Settings → General →
Internet lookups is off; a unit test (`net::only_here`) forbids `Command::new("curl")` anywhere else. The
shell is a **polkit agent** (`polkit.rs`) and already depends on `polkitd` and `curl`.

## 3. Architecture

```
parallax-bar (user, in the shell)                        root                     user
 ┌────────────────────────────────────────────────┐
 │ storeui.rs  the window: screens, painting, keys │
 │ store/      catalogue, search, installed state, │
 │             jobs, cache, curated list           │
 └──────┬─────────────┬──────────────┬─────────────┘
        │ curl (net.rs)│ flatpak --user│ pkexec
        ▼             ▼              ▼
  Debian mirror   Flathub        /usr/libexec/parallax/parallax-store-helper
  (DEP-11, TLS)   (via flatpak)        │  validated args, clean env, /usr/bin/forge
  curated list                         ▼
  (TLS, signed)                  forge --yes install|remove|upgrade ... -- names
```

- `store/` is a module of the shell crate: it must run without a window, without network and without root in
  unit tests. Every outside program is run through one small trait (`Runner`) that tests replace with
  canned output.
- `parallax-store-helper` is a **separate crate with no dependencies at all** (standard library only), because
  it runs as root. Its validation code (`store/names.rs`) is the single piece shared with the shell, included
  by path into both, so the two cannot disagree about what a package name is.
- Nothing is executed from downloaded data. Downloaded data is parsed as text: XML and YAML for the catalogue,
  JSON for the curated list, PNG/JPEG for pictures (the shell's decoders). The only programs that fetch and
  run code are forge (Debian packages, checked by forge against signed lists) and flatpak (ostree, signed).

## 4. Screens

A window of **1040 x 720** (the shell zooms menus down on small screens as it does for Settings), a rail of
four entries on the left (188 px: Home, Installed, Updates, Settings), the content on the right, a search box always at the top of the content.

| Screen | Content |
|---|---|
| **Home** | *Featured*: up to 6 large cards from the curated list (picture, name, one line, the Install button), with left and right arrows; *Collections*: a row of tiles per curated collection (e.g. "Create", "Play"); *Categories*: a grid of chips (Internet, Sound and video, Graphics, Games, Office, Development, Education, System, Utilities, Command-line tools; only those that have apps), each opens a result list. Without a curated list it shows *Popular picks* chosen by a fixed built-in list of well-known app ids that happen to exist in the catalogue, then the categories. |
| **Search** | Results list as you type (every key searches the in-memory catalogue: a few milliseconds), best matches first. A row: icon, name, one line of summary, source badges (Debian, Flatpak), and a button (Install, Open, Update, "Installing 40%"). A category chip filters. |
| **App page** | Large icon, name, developer, the **source switch** (Debian / Flatpak pills when both exist, with the reason for the default underneath), the main button (Install / Open / Update / Remove), a screenshot strip (thumbnails; a click or Left/Right selects one and shows its caption; no full-size view in part 1), the description, an information table: installed version, version, download size, installed size, licence, source, package, homepage, *Permissions* for Flatpaks (Network, Files: home, Devices, Sound, Display, "can talk to": ..., the broad ones marked), "Removing it also removes ..." for deb removals (from forge's dry run, shown after the first press of Remove), the owner's note from the curated list, verified publisher for Flathub ("Verified: jan.ai"). |
| **Installed** | Both sources in one list, sorted by name, filtered by the search box. Each row: Update (if one is waiting), Open, **Remove** (two presses: the first turns the button into "Remove?" for 4 s, the way the AppImages window asks for Delete). Packages that are not apps (no AppStream component) are not listed; a *Show system packages* switch in the settings adds a read-only list of the installed Debian packages (names and versions; removing one from there is not in part 1). |
| **Updates** | One list of everything that can be updated, both sources; **Update all** (one deb job through the helper, one Flatpak job); *Check now* (refreshes the Flatpak appstream and, through the helper, forge's lists, which asks for the password); libraries and system parts that have updates are counted ("and N other Debian packages") and are taken by **Update all**. |
| **Settings** | *Sources*: Debian (on/off), Flatpak (on/off); *Flathub*: remote present or not, with "Add Flathub for me" (`flatpak remote-add --user --if-not-exists`); *When both exist, prefer*: Automatic / Debian / Flatpak; *Update Flatpak apps by themselves* (daily, quietly); *Cache*: size, last refresh per source, *Refresh now*, *Clear*; *The curated list*: version (serial), date, "verified" or the reason it is not. |

Opened from: the launcher (a `parallax-store.desktop` entry, "Parallax Store", so the dock can pin it too), the command
`parallax store`, the shell's IPC `parallax msg store`, and Settings → Software ("The Parallax Store: Open"). An optional
argument opens a screen or an app: `parallax store updates|installed|settings`, `parallax store app <id>`. **Not in part 1**:
a bar module or island notice for waiting updates, and a start-menu rail button (the rail has a fixed set of five).

### Keyboard and accessibility

The shell draws everything itself, so there is **no AT-SPI tree and no screen reader support**. That is a
limit of the shell, not something this window can fix; it is said here so nobody believes otherwise. What the
window does give:

- every action reachable without a pointer: `Tab`/`Shift+Tab` move a visible focus ring over the buttons, rows,
  tiles and toggles in the order they are drawn (scrolling to keep it in view), `Enter` or `Space` presses what has
  it; any printable key is typed into the search box (it is always the keyboard's; on Home and Installed it
  starts a search or filters); `Esc` goes back one step (first a pending "Remove?", then the screen before, then
  an emptied search, then the window closes); `Alt+Left` also goes back; `Up`/`Down`/`PgUp`/`PgDn`/`Home`/`End`
  scroll; `Left`/`Right` turn the featured card on Home and pick a screenshot on an app's page (while the search box is empty);
  `Ctrl+1` to `Ctrl+4` pick Home, Installed, Updates, Settings;
- the two-press confirmation for Remove, and destructive actions that never act on one key press alone;
- text sized by the shell's scale and drawn in its theme colours (the shell's light, dark and high-contrast
  themes apply); status is never shown by colour alone (badges and buttons have words);
- animations follow the shell's Reduce motion setting (`draw::reduced_motion`, `Glide`).

## 5. Data model

### 5.1 Types (`store/model.rs`)

```
Source        = Deb | Flatpak
AppId         = the AppStream id, lower-cased and without ".desktop", for matching ("org.gnome.gitg")
Entry         (one app in one source; what a source's index holds)
  source, id (as the source spells it), pkg (deb package name / flatpak ref id), name, summary,
  developer, categories[] (XDG main categories), keywords[], icon (IconRef), version (candidate),
  license, homepage, verified (flathub), detail { offset, len } into the source's detail file
Detail        (read on the app page only, from the detail file)
  description (plain text with paragraph breaks and "• " bullets), screenshots[{url, w, h, caption}],
  releases[{version, date, notes}], content_rating, urls{}
App           (what the UI shows: one or two Entries merged)
  key, name, summary, entries: {deb: Option<Entry>, flatpak: Option<Entry>},
  curated: {featured, note, prefer, collections[]}, hidden
Installed     { source, pkg, version, held, update_to: Option<version> }
```

`IconRef` is `Cached(path)` (Flathub: a PNG flatpak already put in `.../active/icons/<size>/`),
`Remote(url)` (Debian: below `MediaBaseUrl`; Flathub as a fallback), `Stock(name)` (the shell's icon theme), or
`None` (a letter tile in the app's colour).

### 5.2 Sources

| Source | Catalogue | Installed state | Sizes | Icons / pictures |
|---|---|---|---|---|
| Flatpak | `~/.local/share/flatpak/appstream/flathub/<arch>/active/appstream.xml.gz`, streamed (never held whole) | `flatpak list --user --app --columns=application,version,branch,origin` (and `--system`: shown, not managed) | `flatpak remote-ls` columns; `remote-info` for one app | `active/icons/128x128/<id>.png` on disk; screenshots by `curl` into the cache |
| Debian | DEP-11 `Components-<arch>.yml.gz` of the components `main`, `contrib` and `non-free` (only `main` is required) of the system's suite (the first https `deb` line or deb822 stanza of `/etc/apt/sources.list` and `sources.list.d/*` names the archive and suite; else `https://deb.debian.org/debian` and `VERSION_CODENAME` of `/etc/os-release`), joined with `forge list --all` so only what the repositories really offer is shown, with its real version | `forge list --installed`, `forge list --upgradable` | `forge show <pkg>` on the app page | single files below `MediaBaseUrl`, by `curl` into the cache |

Only components of type `desktop-application` and `console-application` (the latter behind a *Command-line
tools* category) are catalogue entries. Runtimes, extensions, addons, fonts, drivers and codecs are not. Flathub
entries whose `<bundle>` is not an `app/` ref are skipped. A **language**: names, summaries and descriptions are
taken in the shell's language (`xml:lang`, or the DEP-11 language key: exact, then the base language, then
`C`/`en`) and stored as one string, so the cache is built per language; changing the shell's language marks
the index stale and rebuilds it from the raw downloads, which are kept (the Flathub file is flatpak's own;
the Debian file stays in the cache).

### 5.3 Trust of what is downloaded

- **curated list**: signed (section 6.4), checked with `gpgv` and the pinned key before it is read at all.
- **Debian DEP-11 files**: the base URL must be `https://`; `InRelease` is fetched too and checked with `gpgv`
  against `/usr/share/keyrings/debian-archive-keyring.gpg` (or the keyring named by the repository's
  `Signed-By`); the file's SHA-256 (computed with `sha256sum`) must equal the one `InRelease` lists for
  `main/dep11/Components-<arch>.yml.gz`. Failing any: the download is deleted and the previous index
  stays. It is metadata, never code, and an install is checked again by forge; the check stops a hostile
  mirror from putting a different description or a different package name behind a trusted app's name.
- **Flathub catalogue**: flatpak's, signed (ostree).
- **Pictures** (icons, screenshots): fetched over HTTPS only (`--proto =https --proto-redir =https`), size
  capped (`--max-filesize 8M`), only from the hosts the catalogue's own base URLs name (`dl.flathub.org`,
  `appstream.debian.org`, and the Debian mirror host), decoded by the shell's decoders after the file magic
  is checked (PNG, JPEG, WebP), never by an external program. A picture that does not decode is dropped.
- No download is executed or unpacked by the Store.

### 5.4 Merging and the source choice

Two entries are **the same app** when their ids are equal after lower-casing and removing a trailing
`.desktop`, or when the curated list links them (`links`: `{"deb": "firefox-esr", "flatpak": "org.mozilla.firefox"}`),
since Debian often spells a component differently. Hidden entries (curated `hide`: an app id, `deb:<pkg>`, or
`flatpak:<id>`) never reach the UI.

**Which source an app is installed from (the rule).** Applied in this order, the first that decides wins; the
app page always shows the choice and the reason in one line and lets the user change it for this app:

1. **Already installed**: the source it is installed from. The Store never offers a second install of an app
   it finds in one source; the other source is only mentioned ("Also available as Flatpak").
2. **The user's choice for this app** (`store.prefer.<key>` in the shell's settings, set with the source switch).
3. **The user's global choice** `store.preferSource` when it is `deb` or `flatpak` and that source has the app.
4. **The curated list's `prefer`** for the app (the owner's judgement: for example an app whose Debian version is
   too old to be useful, or one that is only maintained as a Flatpak).
5. **Debian**, if the app is in the Debian repositories: it is the distro's own tested build, shares libraries
   (smaller), is updated by forge with the rest of the system and by its security timer, and integrates with
   themes and portals without a sandbox.
6. **Flatpak**, otherwise.

If a source is switched off in Settings, only the other is considered. Sources are never mixed in one install.

### 5.5 Search and categories

Search runs in memory over the merged list. A query is split into words; every word must match somewhere.
Score per word: name equals (100), name starts with (70), a name word starts with (55), name contains (40),
keyword equals (35), keyword contains (20), summary contains (12), id contains (8), developer contains (8);
curated featured apps +10; an installed app +3; shorter names win ties; then alphabetical. At most 200 results
are kept. Matching is case-insensitive and ignores accents for Latin letters. Categories come from the XDG main
categories in the components (`AudioVideo`, `Audio`, `Video` -> *Sound and video*; `Development`; `Education`;
`Game`; `Graphics`; `Network` -> *Internet*; `Office`; `Science`; `Settings`/`System` -> *System*; `Utility`),
which the curated list can rename, reorder, give an icon, or extend.

## 6. The curated list

### 6.1 What it is for

The owner's say over the front page and over awkward cases, without a new Parallax release: which apps are
featured, how apps are grouped into collections, which apps are never shown (broken, duplicated, unsuitable
for the distro), which source wins when an app exists in both, and a short note on an app page.

### 6.2 Format (`store-curated.json`, schema 1)

```json
{
  "schema": 1,
  "product": "parallax-store",
  "serial": 3,
  "generated": "2026-12-23T12:00:00Z",
  "featured": [
    { "app": "org.gimp.GIMP", "blurb": "Edit photos and make images.",
      "blurb_i18n": { "de": "Fotos bearbeiten und Bilder gestalten." } }
  ],
  "collections": [
    { "id": "create", "title": "Create", "title_i18n": { "de": "Gestalten" }, "icon": "palette",
      "apps": ["org.gimp.GIMP", "org.inkscape.Inkscape", "org.blender.Blender"] }
  ],
  "categories": [
    { "id": "games", "title": "Games", "icon": "sports_esports", "match": ["Game"] }
  ],
  "hide": ["org.example.Broken", "deb:some-meta-package", "flatpak:org.example.Duplicate"],
  "prefer": { "org.mozilla.firefox": "flatpak" },
  "links": [ { "deb": "firefox-esr", "flatpak": "org.mozilla.firefox" } ],
  "notes": { "org.mozilla.firefox": "Parallax's default browser is the Flatpak: it updates the day Mozilla releases." }
}
```

Rules: `schema` greater than the client knows: ignored with a message ("update Parallax"). `product` must be
`parallax-store`. `serial` only goes up; the client keeps the highest serial it has accepted in
`~/.cache/parallax/store/curated.state.json` and refuses a validly signed list with a lower one (a replayed old
list). Every string is bounded (titles 60 characters, blurbs 160, notes 240, at most 12 featured, 24
collections of at most 40 apps, 400 hide entries, 200 links); text is shown as plain text, never as markup; an
entry that does not match its type is dropped, not fatal, so one typo does not blank the front page. Unknown
fields are ignored (room to grow without a schema bump). `*_i18n` maps use the shell's language codes
(`de`, `pt`, `zh-CN`); the English text is the default, as in the shell's own catalogues.

### 6.3 Where it lives and how it travels

- In the repository: `store/curated.json` (the file the owner edits), validated by `scripts/sign-store-curated.sh`
  (schema check, serial check against the previous, then `gpg --detach-sign` to `store/curated.json.sig`).
- Published as two assets named `store-curated.json` and `store-curated.json.sig`, **not tied to a Parallax
  release**: a rolling GitHub release with a fixed tag (proposed: `store-data`) whose two assets are replaced on
  each change, so changing the front page needs no new package. The base address is a setting, like
  `release_url`: `store_url=` in `/etc/parallax/update.conf` (written at package build time from
  `PARALLAX_STORE_URL`), `~/.config/parallax/update.conf` (wins), the environment `PARALLAX_STORE_URL` (wins
  over both). Empty: nothing is fetched. Proposed value:
  `https://github.com/noxilith/Parallax/releases/download/store-data`.
- The package carries a **baseline copy**: `/usr/share/parallax/store/curated.json` and `.sig` (taken from
  `store/` at build time if both files are there), so a first start, offline or with lookups off, still has
  a front page. The newer of baseline and cache (by `serial`) is used.

### 6.4 Signature

The same key and the same machinery as the update manifest: `gpgv --keyring
/usr/share/parallax/keyrings/parallax-release.gpg store-curated.json.sig store-curated.json`. It fits: the key is
already pinned in the package, offline, with a rotation story (two keys in one file); one more signed file
needs no new key. The list is **checked before it is parsed**; a list that fails the check is never read,
the UI says "The featured list could not be verified" once, and the previous valid list (cache or baseline)
stays. `gpgv` is added to Depends (it is small, and apt's own dependency on Debian).

## 7. Caching and offline use

`~/.cache/parallax/store/` (mode 0700; files 0600; created with the shell's `secure::private_dir`).

| File | What | Expires |
|---|---|---|
| `state.json` | last refresh time and last error per source, language of the indexes, sizes | never |
| `flatpak.index.json`, `flatpak.detail.jsonl` | the compact catalogue and the details file (one JSON line per app, found by offset) | rebuilt when flatpak's `appstream.xml.gz` changes (mtime and size) or the language changes |
| `debian.index.json`, `debian.detail.jsonl`, `debian-dep11-<component>.yml.gz` (`main`, `contrib`, `non-free`), `release/` | the same for Debian, the raw downloads, and the signed Release file they were checked against | the raw files after **7 days**, then fetched again; an index is rebuilt when a raw file or the language changed. forge's own lists decide, at every opening, which of the apps are really offered, and their version |
| `curated/curated.json`, `.sig`; the highest serial seen is in `state.json` | the newest verified list | after **6 hours** it is asked again; the cached one is used meanwhile and forever when offline |
| `icons/<source>/<name>.png`, `shots/<sha>.<ext>` | pictures | **14 days** since last use, and the folder is kept under **250 MB** (oldest unused first) |
| `sizes.json` | download and installed sizes for Flatpak (from `remote-ls`) | 24 hours |

Rules:

- **Stale cache beats nothing**: the window opens from whatever is cached, at once, and refreshes in the
  background. A visible line says how old: "Catalogue from 3 days ago".
- **Offline**: when `net::off()` is true (Settings → General → Internet lookups), or a request fails, nothing
  is asked of the network: the window works from the cache; pictures not yet cached are letter tiles / empty
  frames; the header says "Internet lookups are off" and the lists say what is not available. *Refresh now* and
  *Check now* are lookups too and are disabled while the switch is off: the shell's one door to the internet
  (`net.rs`) is the rule, with no exception for a button. Installing, removing and updating are **not** lookups:
  they are programs the user starts (flatpak, forge through the helper), as the About card says ("updates you
  start yourself aren't touched"), and they are never blocked by the switch; they need the network and fail
  with "There is no connection" if it is not there.
- **Background refresh** happens only when the window is open, at most once an hour (`state.last_attempt`), never when
  lookups are off; what is stale on disk is rebuilt without the network. The shell itself starts nothing at login for the
  Store, except the optional daily Flatpak update (below).
- **Auto-update of Flatpaks** (`store.autoUpdate`, default off): five minutes after the shell starts, and then once a day while it runs and lookups are
  on, `flatpak update --user -y --noninteractive`, quietly (the result goes to the shell's log; no notification in part 1). Debian packages
  are not updated by the Store on its own: forge's own timer (`forge-update.timer`, security updates) is the
  place for that.
- The raw downloads and indexes are all re-creatable; *Clear cache* deletes the folder.

## 8. Installing and removing Debian packages: the helper

### 8.1 Pieces

- `/usr/libexec/parallax/parallax-store-helper` (root:root 0755), crate `parallax/native/store-helper`.
- `/usr/share/polkit-1/actions/org.parallax.store.policy`, one action `org.parallax.store.run`: message
  "Parallax Store wants to change the software on this computer", `allow_any` `auth_admin`, `allow_inactive`
  `auth_admin`, `allow_active` `auth_admin_keep` (one password for a short while, so an install followed by an
  update does not ask twice), and `org.freedesktop.policykit.exec.path` = the helper's path,
  `org.freedesktop.policykit.exec.allow_gui` = `true`. pkexec finds the action by that path.
- The shell runs `pkexec /usr/libexec/parallax/parallax-store-helper <verb> [names...]` and reads the lines
  it prints. The shell's own polkit agent (`polkit.rs`) shows the password prompt in the shell's style.

### 8.2 Contract (the helper trusts nobody)

```
parallax-store-helper install  <name>...     forge --yes install -- <name>...
parallax-store-helper remove   <name>...     forge --yes remove  -- <name>...
parallax-store-helper upgrade  [<name>...]   no names: forge --yes upgrade   names: forge --yes install -- <name>...
                                             (only names that are installed; moves nothing else, never a release)
parallax-store-helper update                 forge --yes update --check   (refreshes the lists, changes nothing)
```

- **Verbs** are exactly those four, spelled exactly; anything else is exit 2. No option is accepted: an argument
  starting with `-` is refused (so `--purge`, `--release`, `--snapshot`, `-t` cannot be passed).
- **Names** (`store/names.rs`): 2 to 100 bytes; characters `a-z 0-9 + - .`; first character a letter or digit;
  must not end in `.`; **no `:`** (no architecture suffix), no `=` (no version), no `/` (no release), no `*` `?`
  `[` `]` `(` `)` `|` `^` `$` `\` (no globs or regexes), no whitespace, no NUL, no non-ASCII; no `.deb` ending (a
  path to a file); at most 32 names, no duplicates. These are Debian's own package name rules, tightened.
  Flatpak ids are validated by a different function (section 9) and never reach the helper.
- **Arguments** go to `std::process::Command` as separate `argv` entries, never through a shell.
- **Program**: `/usr/bin/forge`, an absolute path compiled in. No `PATH` lookup, no environment variable
  names another program. The helper does not read its environment: the child gets exactly
  `PATH=/usr/sbin:/usr/bin:/sbin:/bin`, `LANG=C.UTF-8`, `LC_ALL=C.UTF-8`, `DEBIAN_FRONTEND=noninteractive`,
  `HOME=/root`, nothing else (`FORGE_*` variables, which can point forge at other directories, are not passed). Its working
  directory is `/`. stdin is `/dev/null`. `umask 022`.
- **Removals are checked first** with `forge --dry-run --yes remove -- <names>`, parsed from `Will be removed (N):`.
  The helper refuses (exit 3) if: the dry run fails or its output cannot be recognised (fail closed); a package in
  the plan is on the **protected list** (below); the plan removes more than **40** packages; or a name asked for is
  not installed. forge's own refusal for essential and held packages is the first line of defence; this is the second.
  **Protected**: any package dpkg lists as `Essential: yes` or with Priority `required` or `important` (one
  `dpkg-query -W` call over the packages of the plan, `/usr/bin/dpkg-query` by absolute path); and `forge`, `parallax`, `parallax-*`, `dpkg`, `apt`,
  `apt-*`, `libc6`, `base-files`, `base-passwd`, `bash`, `dash`, `coreutils`, `util-linux`, `login`, `passwd`,
  `sudo`, `polkitd`, `pkexec`, `policykit-1`, `dbus`, `dbus-user-session`, `dbus-daemon`, `systemd`, `systemd-sysv`, `udev`,
  `init`, `grub-*`, `shim-*`, `linux-image-*`, `linux-base`, `initramfs-tools`, `sddm`, `umbriel*`, `xwayland`,
  `network-manager`, `pipewire`, `wireplumber`, `flatpak`, `gpgv`, `ca-certificates`, `curl`.
  The list lives in `store-helper/src/policy.rs` with a test per entry; it is conservative on purpose: what it
  blocks can still be removed in a terminal with forge.
- **Installs** are checked too: `forge --dry-run --yes install -- <names>`; refused (exit 3) if the plan
  removes anything protected (forge may remove conflicting packages on install) or removes more than 0 packages
  that are not in the request. The Store shows the plan before asking for the password.
- **Output**: everything forge prints is passed through line by line (stdout and stderr merged in order, the
  `\r` download meter turned into lines at most twice a second). The helper adds its own lines, prefixed
  `parallax-store-helper: `, and logs each request (verb, names, uid of the caller from `PKEXEC_UID`, result) to the
  **journal** with `logger`-compatible syslog priority through a datagram to `/dev/log`, tag
  `parallax-store-helper` (no dependency; if `/dev/log` is missing it logs to stderr).
- **Exit codes**: 0 done; 2 refused: bad verb or arguments (nothing was run); 3 refused by policy (protected or
  too many packages, not installed); 4 forge failed (the forge exit code is in the last line); 5 another forge or
  dpkg is running (forge says "another forge is running" or "another program is installing packages"; the helper does not wait,
  and does not try the lock itself: dpkg's lock is an fcntl lock a second look from here could not see); 6 could not start forge.
  pkexec's own: 126 the user dismissed the prompt or is not authorised, 127 not authorised / no agent.
- No `--purge`, no `autoremove`, no `hold`, no `snapshot`, no `fix`, no `full-upgrade`, no `.deb` files, no
  `-t release`: the helper cannot be turned into a general root shell for package management. (`forge fix`
  after an interrupted install is suggested to the user in text; it is not done for them in part 1.)

### 8.3 What a compromised user session could still do

The caller is any process of the user that can run `pkexec`, after authenticating as an administrator (or
within the 5-minute `auth_admin_keep` window): install any package that is in the enabled repositories, remove
any unprotected package, and upgrade. That is what the Store does for the user, so it is the cost of the design;
it cannot install code from outside the signed repositories, cannot add repositories, cannot pass options,
cannot touch files, and cannot run anything but forge.

## 9. Installing Flatpaks (no root)

- Always `--user`. **Install**: `flatpak install --user --noninteractive -y flathub -- <id>` (the
  remote name `flathub` is fixed; the command is `install [OPTION...] [REMOTE] REF...` and `--` is honoured),
  **remove** `flatpak uninstall --user --noninteractive -y -- <id>`, **update** `flatpak update --user --noninteractive -y [-- <id>]`.
  `--delete-data` is never passed on remove (user data is kept; the app page says so).
- Ids are validated (`names::flatpak_id`): 3 to 255 bytes, at least two dot-separated elements, each
  `[A-Za-z_][A-Za-z0-9_-]*`, no leading `-`. Branches other than the one the catalogue gave are never passed.
- If the user has no `flathub` remote: the Install button says "Set up Flathub first" and Settings offers
  `flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo`. It is
  done only when the user presses that button, in their name, and the result shown. Not done silently.
- Progress is parsed from flatpak's text (`Installing... 45%`, `Downloading... 3.2 MB/s`, `[n/m]` for a
  runtime and its app): the last percentage seen, else indeterminate. Cancelling sends SIGINT to the child;
  flatpak finishes or rolls back its transaction.
- The first install of an app often pulls a **runtime** (hundreds of MB). The Install button's tooltip and the
  app page say "needs N MB download" using flatpak's own figure (`remote-info`), and the job's first line says
  "Setting up the runtime".

## 10. Jobs, progress and errors

One **queue** for the window, items run in order, **at most one job per source at a time** (a deb job and a Flatpak
job can run together). A job: `{id, kind: Install|Remove|Update|UpdateAll|Refresh, source, target, state}`.

```
 Queued ──start──▶ Running ──ok──▶ Done
    │                 │──error──▶ Failed(kind, text)
    └──cancel──▶ Cancelled      └──cancel (Flatpak only, SIGINT)──▶ Cancelled
```

Deb jobs add a state before Running, `Authorising`, from starting `pkexec` until the helper's first line
arrives. A deb job is **not cancellable once running** (killing dpkg half way is worse than waiting); a queued
one is. A job never goes backwards. After Done or Failed, the installed-state cache is refreshed and the screen
redrawn.

Events from a job (`JobEvent`): `Started`, `Progress { percent: Option<u8>, text }`, `Line(text)`,
`Finished(Result<(), JobError>)`, sent over one channel to the UI's event loop (the same `calloop::channel`
pattern as the AppImages jobs). The UI shows, per job: the target name, a bar (determinate when a percentage is
known), the last line of text, and Cancel or Details; failures stay in the list with their text until dismissed.

Errors (`JobError { kind, text }`; messages go through `tr`):

| Kind | Recognised by | Message to the user |
|---|---|---|
| `AuthDismissed` | pkexec exit 126 | "Cancelled: the password was not entered." (not shown as a failure) |
| `NotAuthorised` | pkexec exit 127, helper not there | "You are not allowed to change software, or the helper is not installed." |
| `Refused` | helper exit 2 or 3 | the helper's own line ("it would remove X") |
| `Busy` | helper exit 5, or forge's lock message | "Another package manager is running. Try again in a moment." |
| `Network` | text: `Could not resolve`, `Connection`, `timed out`, `Network is unreachable`, flatpak `Unable to load summary` | "There is no connection. Nothing was changed." |
| `DiskFull` | `No space left`, `not enough free space` | "There is not enough free disk space." |
| `NotFound` | `no package called`, flatpak `No remote refs found` | "The app is no longer in the catalogue. Refresh and try again." |
| `Broken` | forge's `forge fix` hint, dpkg half-installed text | "A previous installation was interrupted. Run: forge fix" |
| `NoFlathub` | flatpak `No remote refs found` while no flathub remote | "Set up Flathub first (Settings)." |
| `Other` | anything else | the last line forge or flatpak printed, capped at 200 characters |

Nothing is retried automatically.

## 11. Security summary

- Names and ids are validated by one function each, at the UI, in `store/`, and again in the helper (root).
- Root only through the polkit-authorised helper: fixed verbs, validated names, no options, absolute program,
  scrubbed environment, no shell, journal log, protected list, size cap on removals.
- TLS only (`--proto =https --proto-redir =https`, `--tlsv1.2`, redirects limited to 3, `--max-filesize`, timeouts); no insecure
  flag anywhere; the curated list is signed; the Debian metadata is checked against the signed `InRelease`;
  Flathub's by flatpak/ostree.
- Downloaded data is data: parsed text, size-capped (a component's text is capped; a document that is too big
  is skipped; a file above 200 MB is refused), pictures decoded by the shell's own decoders only. No `eval`, no
  scripts, no `Exec=` lines read, no archive extraction by the Store.
- Cache files are private (0600 in a 0700 folder) and re-creatable; a cache file that does not parse is deleted
  and rebuilt, never trusted.
- The Store runs no code from the network. Flatpak apps run sandboxed by flatpak; their permissions are shown
  before installing (*Permissions*), and the broad ones (full home, full file system, `--device=all`, talking to
  the session bus unrestricted) are marked.
- Logging: the shell's log (`~/.local/state/parallax/shell.log`) receives job start and result lines, no secrets.

## 12. Translations

All new UI strings are plain English literals passed to the Painter's text calls or `tr`/`trf`, so the shell's
machinery picks them up (`python3 parallax/tools/i18n_check.py --extract`). `--sync` adds them to
`en.json` and, **empty**, to the other 16 catalogues (an empty entry shows English, never blank). Part 1 does
**not** translate them: that is for the people who translate the other catalogues. Dynamic sentences use `trf` with `{}`. Names
stay as they are (Flatpak, Flathub, Debian). The text that comes from the catalogues (names, summaries,
descriptions, curated blurbs and titles) is picked in the shell's language when the source has it (section 5.2) and
is otherwise English. Error text from forge and flatpak is shown as they print it (they print it in the helper's
`C.UTF-8` or the user's language).

## 13. Testing

Unit tests, no network, no root, no window (`cargo test store`): the XML pull parser and the Flathub parser against a trimmed
real sample; the YAML subset and the DEP-11 parser against a trimmed real sample; forge and flatpak output
parsers against fixtures written from forge's source (these were **not captured from a running forge**: see
section 14); the curated list (valid, invalid, hostile); merging, same-app matching, the source-choice rule
(each rule and their order); search ranking; categories; name and id validation including hostile input; the
helper's argument parser, protected list and removal-plan parser (a fake `forge` script stands in); job state
machine transitions and error classification; cache expiry (injected clock); progress parsing. The helper
crate has its own `cargo test`. `cargo test store_ui` paints every screen into a buffer with a fake catalogue
and checks that hit rectangles exist and stay inside the window. `scripts/check-deb-tree.py` checks the
packaging of the new files.

## 14. What needs facts only the user's machine can give

Already checked on the development computer (2026-12-23, read-only): the **Flathub catalogue**. flatpak's own
`~/.local/share/flatpak/appstream/flathub/x86_64/active/appstream.xml.gz` (11.2 MB) was read by the Store's parser:
**3,419 apps in 0.4 s** (release build), an index of 1.8 MB and a details file of 5.5 MB, a search in under a
millisecond, 34 apps without an icon, 50 command-line apps; `flatpak list --columns=...` prints tab-separated
without a header there, as the parser expects (flatpak 1.16.6). Everything below could not be checked here.

1. **forge's real output**. The `forge` installed on the development computer is the older one (its `list` has no
   `--installed`, `--all` or `--upgradable`, and it has no global `--dry-run`), not forge 0.1.0 of SingularitySYS V2
   that this design was written for (`/home/noxilith/Projects/forge`), and it has no package lists. The forge fixtures
   (`testdata/store/forge-*.txt`) were written from the new forge's source, not captured. On a V2 system check
   `forge list --all` (is `[installed]` appended?), `forge list --upgradable` as a normal user, `forge --dry-run --yes
   remove -- <name>` as root, `forge show`'s sizes, `forge update --check` as root, and the messages when another dpkg
   holds the lock. Compare with `parallax/native/bar/testdata/store/`.
2. **Debian's AppStream on the distribution's mirror**: does SingularitySYS's repository carry
   `dists/<suite>/main/dep11/Components-amd64.yml.gz` and a signed `InRelease` that lists it (a derivative may drop it)?
   Is `/usr/share/keyrings/debian-archive-keyring.gpg` there, or what keyring signs its Release file? The real trixie
   file's format was read (a trimmed piece is the test fixture) but the full 8 MB file was not parsed here: the
   estimate is a few seconds in a debug build and about a second in a release build. If the Debian side is not there
   the Store shows Flatpaks only and says so.
3. **The user's Flatpak setup**: a user `flathub` remote (present on the development computer), the progress text of
   `flatpak install` when it is not on a terminal (the parser takes the last `NN%` and an `n/m`), `flatpak remote-info
   --show-metadata` for permissions, `flatpak remote-ls` column names on the installed version.
4. **pkexec in the Umbriel session**: that the shell's polkit agent answers pkexec, that the action file is found by
   `exec.path`, how the prompt reads, whether `auth_admin_keep` really spares the second prompt, and which users polkit
   asks for (the `sudo` group, `wheel`, or root's password).
5. **Timing and memory** of the Debian index build and the resident size of the window on the target hardware.
6. **How it looks and feels**: the layout and its fit in all 17 languages (the English screens were drawn into
   pictures and looked at; no compositor was started), the animations, the focus ring, scrolling, with a real compositor.
7. **The release key**: `packaging/keyrings/parallax-release.gpg` is in the tree; signing `store/curated.json` needs the
   private half (offline, the owner's: `scripts/sign-store-curated.sh --sign KEYID`). Until the owner has signed a list the Store
   shows no featured list (Popular picks instead).
8. **The value of `store_url`**, and the rolling release `store-data` it points to, which only the owner can create.

## 15. What part 1 does and does not do

Done: this design; catalogue parsing (Flathub XML, Debian DEP-11 YAML), the curated list (parse, validate, signature
check by `gpgv`, serial rule), merge, source choice, search, categories; installed-state queries; the job queue and
its progress and error reading; the root helper, its polkit action and its Debian packaging; the window with Home,
Search, App page, Installed, Updates and Settings, keyboard use, offline behaviour, the launcher entry, the
`parallax store` command, the Settings button, i18n entries (English only, see section 12).

Not done in part 1: screenshots shown full size (the strip shows thumbnails; a click selects, no lightbox), ratings
and reviews (neither source has them), a bar module or island notice for waiting updates, per-app data deletion on
remove, repair (`forge fix`) from the window, removing a system package from the read-only list, system (not
`--user`) Flatpak management, other Flatpak remotes (only `flathub`), `.deb` or `.flatpakref` files dropped on the
window, purge of configuration, forge snapshots, a notification when the daily Flatpak update ran, translations of the
new strings, a screen reader, moving the window by dragging its header (the AppImages window can be), the installer
(`install.sh`, from a tree) setting up the root helper (only the package does: from a tree, Debian packages cannot
be installed from the Store, Flatpaks can).

Verified without a compositor (what `cargo test store` and the helper's `cargo test` run): every parser against real
trimmed data, every rule of the design above, the helper against a fake forge, the job state machine, and every screen
painted into a buffer (`PARALLAX_STORE_DUMP=dir cargo test dump_screens -- --ignored` writes them as pictures).
