# Changelog

## Unreleased (fm-niruflow)

What NIRUFLOW needs, again without changing anything for the apps already
on NIRUKIT (both new `App` methods have defaults):

- `App::pointer_mods` and `shell::Mods`: the modifier keys held at a
  button press or release, told right before `App::mouse` or
  `App::release` (Ctrl+click and Shift+click in tables).
- `App::take_icon`: new window icons from the app, for an icon that
  follows more than the desktop palette `Opts::icon` is given (NIRUFLOW's
  own theme setting).
- `theme::base_colors`: the five base colours of a built-in theme, for an
  app that derives its own palette from the shared themes.
- Golden images and the downstream check cover NIRUFLOW (39 images: every
  page, a storage scan of a fake home, a selected row, the confirmation
  dialog and the theme list, in three themes).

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
