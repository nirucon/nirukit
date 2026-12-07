# Changelog

## Unreleased

- The CI downstream job also builds, tests and compares NIRUFM,
  NIRUEDITVIEW, NIRUPRODRIVE, NIRUTODAY and NIRUFLOW, now that their
  releases build on 0.4.0: eleven apps in all. `tools/downstream.sh`
  checks all eleven by default.
- `tools/downstream.sh` uses two Xvfb displays, `DOWNSTREAM_DISPLAY`
  (default 90) and the next one, and waits for each to be free, instead of
  a new number for every run.
- A failed downstream run keeps only the golden images, their logs and the
  diffs (not the app binaries), for one day.

## Unreleased (core1)

What NIRUBAR and NIRUNOTIFY need to take their fonts and glyphs from the
text layer while they keep blending text into X pixmaps themselves; all
additive, nothing changes for the apps already on NIRUKIT. The display
branch's `Text::has`, `Text::descent`, `Text::draw_subpixel` and `toml`
feature are cherry-picked here unchanged.

- `Text::glyph(c, size) -> Option<Glyph>`: the cached coverage mask of a
  character (`x`, `y`, `w`, `h`, `coverage`), the same mask `Text::draw`
  puts down, for an app that blends glyphs over a known background and
  uploads them itself.
- `Text::ink_width(c, size)`: the unrounded width of a glyph's ink (NIRUBAR
  gives an icon wider than 1.1 cells two cells).
- `Text::with_symbols(pattern, files)`: another fallback font for the
  characters the font lacks than the suite's symbol fonts (NIRUBAR: a Nerd
  Fonts symbols package or Font Awesome), still loaded only on first need.
- `Text::without_symbols()`: no fallback font at all; a missing character
  is the font's own missing-glyph box (NIRUNOTIFY).
- A font file is mapped once per process (keyed by device, inode, size and
  change time): an app that builds a new `Text` at every reload no longer
  adds a mapping each time.
- The cached `fc-match` answer is used only while it is newer than
  fontconfig's cache folders (`$XDG_CACHE_HOME/fontconfig`,
  `/var/cache/fontconfig`, `/usr/lib/fontconfig/cache`): a font installed
  after the first start is found at the next start, as it was when the
  core apps ran `fc-match` every time. Two or three `stat` calls.
- Golden images of NIRUBAR (`golden/nirubar.sh`, 21 images: the bar with
  fixture modules in text and icons, with the given font and the one
  fontconfig picks, three panels and a live theme change, in three themes)
  and of NIRUNOTIFY (`golden/nirunotify.sh`, 15 images: a stack of
  notifications, missing glyphs, the volume and brightness OSD and a live
  theme change, in three themes); both recipes are in `tools/golden.sh`.
  Both set `DBUS_SESSION_BUS_ADDRESS=disabled:` (or run their own
  `dbus-run-session`), so no session bus is autolaunched.

## Unreleased (display)

What NIRUDISPLAY needs, all additive: nothing changes for the apps already
on NIRUKIT.

- `Text::draw_subpixel`: text laid out like `Text::draw`, but each glyph
  at its exact pen position (to a sixteenth of a pixel, masks cached per
  character, size and sixteenth) instead of a whole pixel: the look of an
  app that rasterised whole strings with `ab_glyph`.
- `Text::has(c)`: whether the font or its symbol fallback can draw `c`
  (a check mark falls back to plain text on a font without one), and
  `Text::descent(size)`, the font's descent, for a text box as tall as
  the old one.
- `Pointer::Move`: the four-way arrow (fleur) over something that can be
  dragged around; the cursor is made with the others at the start.
- The `toml` feature (default, so nothing changes for the other apps): an
  app without it (`default-features = false`) reads the theme files with a
  small parser of the TOML subset they use (`flat_toml`: tables, strings,
  numbers, booleans; arrays, inline tables and multi-line strings are
  skipped) and is about 200 KB smaller. NIRUDISPLAY has no other use for a
  TOML parser.
- Golden images of NIRUDISPLAY (`golden/nirudisplay.sh`, also a recipe in
  `tools/golden.sh`): 36 images (12 views in three themes) against a still
  stand-in for `niructl display` with three screens, one rotated, an
  internal panel, a missing one and three profiles.

## 0.4.0

What the file manager family needs (NIRUFM, NIRUEDITVIEW, NIRUPRODRIVE,
NIRUTODAY and NIRUFLOW), all additive: nothing changes for the apps already
on NIRUKIT, and every new `App` method has a default. All five have golden
recipes (`tools/golden.sh`); they join the CI downstream job once their
releases build on 0.4.0.

### For NIRUPRODRIVE

What NIRUPRODRIVE needs, without changing anything for the apps already on
NIRUKIT:

- `theme::configured_font_size(base)`: NIRUWM's `font_size` in points, for
  an app that scales its whole layout by it rather than take
  `Theme::font_px`. `load_from` reads the size the same way as before.
- Golden images of NIRUPRODRIVE (`golden/niruprodrive.sh`, also a recipe in
  `tools/golden.sh`): sign-in, waiting for the browser, the Drive (top and a
  folder with a public link), the unlink question, a row's menu, Transfers,
  Backup and the add-a-folder field, in three themes, from the stand-in for
  the Proton Drive CLI with fixed dates (27 images).

### For NIRUTODAY

What NIRUTODAY needs, without changing anything for the apps already on
NIRUKIT (the new `App` method has a default):

- `App::take_fullscreen` and `X::set_fullscreen`: the app can ask the
  window manager for full screen (`_NET_WM_STATE_FULLSCREEN`) and to leave
  it. The atom is asked for only then, so other apps start as before.
- `Opts::class` (and `Spec::class`) may be "name\0Class" to give
  `WM_CLASS` a different class from the instance (NIRUTODAY keeps
  "nirutoday", "NIRUTODAY"); a plain "name" sets both as before.
- `X::set_icon` with no sizes leaves `_NET_WM_ICON` unset instead of
  writing an empty property (no app on NIRUKIT passes none).
- Golden images for NIRUTODAY (`golden/nirutoday.sh`, 24 images: the page
  in three sizes, scrolled, tomorrow's prices, a news tab, help and zoom, in
  three themes, from saved answers with the clock stopped).

### For NIRUFM

What NIRUFM needs, all additive (nothing changes for the apps already on
NIRUKIT):

- `canvas::Image`, a premultiplied RGBA picture, with
  `Canvas::image` (drawn at a point, optionally faded) and
  `Canvas::image_scaled` (stretched into a rectangle, nearest sampling):
  icons, thumbnails and the gallery. Both are clipped to the tile like
  every other operation (a test checks that tile by tile equals whole).
- `Canvas::dashed`: a dashed one-pixel frame (a rubber band's edge).
- `Text::offset_at` and `Text::char_at`: where a click in a text field
  puts the cursor, and which character a double-click is on.
- `theme::builtin_colors`: the five base colours of a built-in theme, for
  an app that derives its own palette from them; `theme::parse_hex` and
  `theme::read_toml` are public.
- Golden images for NIRUFM (`golden/nirufm.sh`, 36 images: the icon,
  thumbnail, compact and list views, two panes, the context menu,
  renaming, the keys, properties, the preview, typing to filter and the
  gallery, in three themes) on a still fake home under `/dev/shm`.

### For NIRUFLOW

What NIRUFLOW needs, again without changing anything for the apps already
on NIRUKIT (both new `App` methods have defaults):

- `App::pointer_mods` and `shell::Mods`: the modifier keys held at a
  button press or release, told right before `App::mouse` or
  `App::release` (Ctrl+click and Shift+click in tables).
- `App::take_icon`: new window icons from the app, for an icon that
  follows more than the desktop palette `Opts::icon` is given (NIRUFLOW's
  own theme setting).
- Uses `theme::builtin_colors` (from the NIRUFM part) for its own palette.
- Golden images and the downstream check cover NIRUFLOW (39 images: every
  page, a storage scan of a fake home, a selected row, the confirmation
  dialog and the theme list, in three themes).

### For NIRUEDITVIEW

What NIRUEDITVIEW needs, without changing anything for the apps already
on NIRUKIT:

- `Text::matching(pattern, files)`: a font other than the suite's
  monospace one (the first `fc-match` answer for `pattern`, cached like
  the monospace font's, else the first of `files` that loads).
- `Text::draw_with`: lay out text like `Text::draw` but hand each covered
  pixel to a closure, to draw into a picture of the app's own.
- `App::opened`: the window exists and is not mapped yet (more atoms,
  `XdndAware`, another `WM_CLASS`).
- `App::event`: every X event reaches the app first; `Some(redraw)` means
  it was handled and the shell leaves it alone (files dropped on the
  window, a picture on the CLIPBOARD, keys with their raw modifier state,
  full screen). Both have defaults that do nothing.
- Golden images cover NIRUEDITVIEW (42 images: pictures, the gallery,
  the slideshow, the edit tools, PDFs, the pages view and a form, in three
  themes).

## 0.3.0

What NIRUSEC and NIRUGAME need, again without changing anything for the
apps already on NIRUKIT:

- `widgets`: the immediate-mode widget layer of the tools ported from egui
  (labels, buttons, check boxes, radio buttons, drop-downs, text fields,
  sections, scroll regions, tooltips, a modal layer, ARGB images). A frame
  ends in a display list (`Display`) that is painted tile by tile.
  `Widgets` runs a `WidgetApp` in the NIRUKIT event loop.
- The CLIPBOARD in `x` (own, request, answer TARGETS / UTF8_STRING /
  STRING) and in `shell` (`App::take_copy`, `App::take_paste`,
  `App::pasted`).
- `Pointer::Text`, the I-beam over text fields.
- Golden images and the downstream check cover NIRUSEC (27 images) and
  NIRUGAME (15 images).

## 0.2.0

What NIRUSID needs, all optional for the apps already on NIRUKIT (every
new `App` method has a default):

- `App::release`: a mouse button was let go (the end of a drag).
- `App::take_raise` and `X::activate`: a second start can bring the
  running window to the front.
- `App::full_redraw`: the next paints cover the whole window, the place to
  forget what a full redraw rebuilds (click targets).
- `Canvas::round_fill` and `Canvas::round_frame`, clipped to the tile like
  every other operation (a test checks that tile by tile equals whole).
- Golden images and the downstream check cover NIRUSID (24 images: the
  library, a folder, search, help, settings and the other views in three
  themes).

## 0.1.0

- First release: `canvas`, `text`, `pixfont`, `theme`, `x` and `shell` from
  the copies in NIRUSETTINGS, NIRUSTORE and NIRUSYS (the newest of each),
  plus `app` for what used to be hard-coded per app (trace and timing
  switches, request property, font cache folder).
- Golden-image harness (`tools/golden.sh`, `tools/golden-compare.py`) and a
  downstream check that builds and compares every app that uses NIRUKIT.
