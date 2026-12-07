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

## Unreleased (core2)

What NIRULAUNCHER and NIRULOGIN need, all additive: nothing changes
for the apps already on NIRUKIT. The display branch's additions are
cherry-picked here, not written again.

- `Text::glyph(c, size)` and `Glyph`: the cached coverage mask of a
  character (from the fallback font when the font lacks it), placed from
  the pen on the baseline, for an app that blends text itself.
  NIRULAUNCHER uploads each glyph to an X pixmap over a known background.
  Written to match the core1 branch's work in progress for NIRUBAR
  (same names and code), so the two should merge as one.
- `Text::covers(c)`: whether the font itself, not its symbol fallback,
  has `c` (NIRULAUNCHER's recent-row mark is a plain `+` on a font
  without `↺`; `Text::has` also counts the fallback).
- `Text::draw_subpixel_with(x, baseline, s, size, put)`: text from a pen
  at fractions of a pixel both ways (to a sixteenth, masks cached per
  character, size and sixteenth across and down; the display branch's
  `draw_subpixel` keys are the ones with no step down), handing each
  covered pixel to `put` like `Text::draw_with`; returns the unrounded
  advance. The look of a program that put each `ab_glyph` outline at its
  exact position on a picture of its own: NIRULOGIN.
- `Text::v_metrics(size)`: ascent, descent and line gap, unrounded.
- `Text::without_fallback()`: no symbol fallback, so `fc-match` is never
  run for a missing character (the font's own box is drawn, as before).
  For the login greeter, which must not start other programs.
- Golden images of NIRULOGIN (`golden/nirulogin.sh`, also a recipe in
  `tools/golden.sh`): every look in three themes against the fake greetd
  of the NIRULOGIN checkout: the start screen, a wrong password, the
  power-off question and Caps Lock (60 images). Each start gets a time
  zone where it is 12:00, so two runs show the same clock.
- Golden images of NIRULAUNCHER (`golden/nirulauncher.sh`, also a recipe
  in `tools/golden.sh`): 45 images (13 launcher views and NIRUPANEL with
  and without a search, in three themes) with still stand-ins for its
  providers; `GOLDEN_FONT` sets its `font_path`.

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
