# Changelog

## Unreleased (retro)

The roughly 7 900 lines of SID, CAVA, quote and text code that NIRULOCK and
NIRUSCREENSAVER carried as verbatim copies (kept in step by the saver's
`tests/twin-drift.sh`) now live here once, behind a cargo feature. Additive:
nothing changes for the apps already on NIRUKIT, and an app without the
feature compiles none of it.

- Cargo feature `retro` (`nirukit = { ..., features = ["retro"] }`, adds
  x11rb's `dpms`) with the module `retro`:
  - `retro::Surface`: the trait the parts draw through (connection, GC,
    backing pixmap, depth); each app implements it for its window.
  - `retro::Error` and `retro::Result`: the error of the parts, as text.
  - `retro::cava`: the CAVA spectrum (child process, silence pause, DPMS
    watch, `NIRU_CAVA_TRACE` frame trace) and its LED painter.
  - `retro::visual`: the panel, spectrum while music plays, quotes otherwise.
  - `retro::quotes`: the quote collections and their layout; the built-in
    Havamal and Stoic collections and their `SOURCES.md` are in `quotes/`.
  - `retro::audio`: the "is music playing" detector.
  - `retro::music`, `retro::sid`, `retro::reason`: the pause-music player
    and its settings, SID headers and song lengths, lock reasons.
  - `retro::palette`: the screen palette.
  - `retro::text::TextRenderer`: the X11 text renderer of both programs
    (glyph masks blended on upload), with both programs' extras
    (`composite` from the saver, `blend_into` and `spaced_width` from the
    lock).
  - `retro::sid::audio_info_line` is public outside tests (the saver's tests
    use it).
- `pixfont::plain` (text the 8x8 font can show: Swedish and other marked
  letters lose their marks, typographic quotes and dashes become ASCII,
  the rest is dropped) and `pixfont::runs` (the lit cells of a text as
  runs), from NIRULOCK; the glyphs were already the same.
- The 91 unit tests of the moved modules came along, plus tests for the text
  renderer's colour helpers; CI runs clippy and the tests with `--features
  retro` too, and the MSRV job builds it.
- Golden recipes for NIRULOCK (`golden/nirulock.sh`, 30 images: the lock
  layouts that use these parts, a typed password, three palettes) and
  NIRUSCREENSAVER (`golden/niruscreensaver.sh`, 27 images: the clock layouts
  with quotes and a fixture CAVA, dark and dark-sid (cropped to the line,
  which they place at random), c64 and photos).
  Both fix the clock face at 12:00 through `TZ` (no sound server, reduced
  motion, one fixed quote).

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
