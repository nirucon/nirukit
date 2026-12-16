# NIRUKIT

The shared X11 toolkit of the NIRUX GUI apps. One fix here reaches every app
that uses it with its next release, instead of being copied by hand into
each app.

| Module | What it does |
| --- | --- |
| `canvas` | A tile of the window picture (0x00RRGGBB): clipped fills, lines, blends. |
| `text` | The suite's monospace font, memory-mapped (each file once per process), cached glyph masks (also handed out with `Text::glyph` to apps that blend text themselves); the `fc-match` answer is cached between starts until fontconfig's own caches change. Text at whole pixels (`draw`), from a fractional pen (`draw_at`), with pen and glyphs to a sixteenth of a pixel (`draw_subpixel`, `draw_subpixel_with`) or exact with kerning (`draw_precise`); unrounded `metrics`. |
| `pixfont` | The 8x8 retro pixel font. |
| `chrome` | The NIRUX logo in shaded chrome letters (the NIRUX games' title logo and NIRULOGIN's `chrome` look): the letter grid, a palette from the theme's accent (the NIRUX amber when the accent is grey), bevel, outline, drop shadow and the glint, as plain colours with no X server needed. |
| `theme` | The live NIRUX theme, read the way NIRUWM reads it. Without the default `toml` feature a small parser of the subset the theme files use reads them (about 200 KB less binary). |
| `overlay` | An overlay that clicks pass through: a 32-bit picture at the bottom centre of the screen, translucent with a compositor, shaped without. |
| `x` | The window, shared-memory upload, the keyboard map, the single-instance claim, the CLIPBOARD, further windows (pop-ups, a drag label, a tray icon, a second window). |
| `clip` | Selections beyond text: files, PNG and any target, with INCR both ways; the `text/uri-list` and `x-special/gnome-copied-files` formats. |
| `xdnd` | Drag and drop with other programs (XDND 5), as source and target, and the drag label. |
| `tray` | An icon in the system tray of a bar (XEmbed, `_NET_SYSTEM_TRAY_Sn`). |
| `shell` | The event loop and the `App` trait: damage-only redraws, live theme reload, no wake-up while idle. |
| `widgets` | Immediate-mode widgets (buttons, drop-downs, text fields, scroll regions, a modal layer) painted from a display list; `Widgets` runs them in the event loop. |
| `retro` | Cargo feature `retro` only: the spectrum (NIRUAUVI's shared service, or CAVA as the fallback), quote panel and collections, audio detector, pause-music player (SID, audio files), palette and X11 text renderer of NIRULOCK and NIRUSCREENSAVER, and their shared scenes (`hifi` with NIRUAUVI's stereo levels, `board` with NIRUBAR's calendar cache, `noir`, `haxxrain`: binary rain behind the chrome logo, `ready`: an 8-bit start screen with BASIC's READY. and an optional CRT look), drawn through the `retro::Surface` trait. Apps without the feature compile none of it. |
| `app` | The program's name and what follows from it: `NAME_TRACE`, `NAME_TIMING`, `_NAME_OPEN`, `~/.cache/name`. |

```toml
[dependencies]
nirukit = { git = "https://github.com/nirucon/nirukit", tag = "v0.5.0" }
```

```rust
fn main() {
    nirukit::app::init("niruthing");
    // ... build an App and call nirukit::shell::run
}
```

## The X layer

What the file manager family did with X on its own, as general APIs (see
`docs/x-layer-migration.md` for the move of each app):

- Further windows: `X::open_sub(&SubSpec { kind, pos, size, title })` with
  `SubKind::Normal` (a second managed window), `Popup` (a menu;
  `X::grab_popup` holds pointer and keys), `Label` (follows the pointer)
  or `Tray`. `X::show_sub`, `hide_sub`, `close_sub`, `damage`,
  `put_canvas`. In the shell, `App::paint_window(win, frame)` paints a
  damaged window whole, `App::sub_mouse`, `sub_release`, `sub_key` and
  `sub_close` get its input, and `App::update(x)` is called once per pass
  to use the X side. Single-window apps change nothing.
- Selections: `clip::Offer::text`, `text_with_text`, `files` (copy or cut)
  and `png`, or any target with `Offer::add`;
  `X::own_selection(selection, offer)` owns and `X::serve` answers
  (TARGETS, the targets, refusals), with INCR above one request.
  `X::request_selection(selection, target, time)` asks and `X::receive`
  reads the answer, INCR pieces too; on the shell it comes to
  `App::pasted_data`.
- Drag and drop: `xdnd::Target` (`handle` gives `DropEv::Enter`,
  `Position`, `Leave`, `Drop`, `Data`; answer with `status`, `fetch`,
  `finish`) and `xdnd::Source` (`start` with the types and an `Offer`,
  `motion`, `handle`, `release`, `cancel`); `xdnd::Msg` encodes and
  decodes the messages; `xdnd::Label` and `xdnd::label_canvas` show what
  a drag carries.
- Tray: `tray::Tray::new(x, title)`, `dock`, `handle` (`TrayEv::Docked`,
  `Undocked`, `Paint`, `Click`, `Hover`), `paint(x, |canvas| ..)`,
  `set_tooltip`.

`tools/xvfb-tests.sh [DISPLAY_NUMBER]` runs the integration tests in a
private Xvfb: a drag between two windows of one program, a refused and a
cancelled drag, 20 MiB over INCR between two connections and both ways with
xclip, a fake tray docking, painting and losing the icon, and the shell
painting a pop-up and a second window.

## Apps on NIRUKIT

NIRUSETTINGS, NIRUSTORE, NIRUSYS, NIRUSID, NIRUSEC, NIRUGAME, NIRUFM,
NIRUEDITVIEW, NIRUPRODRIVE, NIRUTODAY and NIRUFLOW build on NIRUKIT; with
0.5.0 NIRUBAR, NIRUNOTIFY, NIRULAUNCHER, NIRULOGIN, NIRULOCK,
NIRUSCREENSAVER, NIRUDISPLAY, NIRUDICTATE, NIRU Theme Selector and NIRU
Wallpaper join them, and NIRUFM, NIRUPRODRIVE and
NIRUEDITVIEW move onto its X layer. The other GUI apps follow in the order
of the NIRUX roadmap (phase 2).

## Golden images

Every change is checked against the apps that use it (`tools/downstream.sh`,
also in CI). Each app is built with the NIRUKIT its `Cargo.lock` pins and
with the change (the run fails when cargo does not use the change), both
builds pass the app's own tests, and screenshots of both in a private Xvfb
must match:

- NIRUSETTINGS: 11 views, pixel for pixel.
- NIRUSTORE: 11 views in three themes; only the live clock may differ.
- NIRUSYS: main window, help, widget and mini strip in three themes, on a
  still fake computer; only the clock and uptime digits may differ.
- NIRUSID: 24 views (library, folder, search, help, settings, the lists)
  in three themes with the test tunes.
- NIRUSEC: every view, the firewall scrolled and a drop-down open, in three
  themes, with the test-only fixture helper (27 images).
- NIRUGAME: the library views with box art, in three themes, from a fake
  game library (15 images).
- NIRUPRODRIVE: sign-in, the Drive, a row's menu, the unlink question,
  Transfers, Backup and the add-a-folder field in three themes, from the
  stand-in for the Proton Drive CLI with fixed dates (27 images).
- NIRUTODAY: the page in three window sizes, scrolled, tomorrow's prices, a
  news tab, help and zoom, in three themes, from saved answers with the
  clock stopped (24 images, pixel for pixel).
- NIRUFM: the icon, thumbnail, compact and list views, two panes, the
  context menu, renaming, the keys, properties, the preview, filtering and
  the gallery, in three themes, on a still fake home (36 images).
- NIRUFLOW: every page, a storage scan of a fake home, a selected row, the
  confirmation dialog and the theme list, in three themes (39 images); only
  the disk line of the overview may differ.
- NIRUEDITVIEW: a picture with help, details, the gallery, the slideshow,
  light, straighten and crop, the empty window, a PDF with find and the
  pages view, and a form being filled in, in three themes (42 images).
- NIRUDISPLAY: the screens, help, the keyboard focus, a mode list, another
  screen selected and moved, the close question, the save-as field, a
  profile that needs a missing screen, the identify overlay and the compact
  and too-small layouts, in three themes, against a still stand-in for
  `niructl display` (36 images).
- NIRU Theme Selector: the grid, another theme's preview, the Signature
  pictures, filtering, the hidden chip, an invalid theme, help, importing,
  Browse, removing, focus and the compact layouts, in three themes, from a
  stand-in for `niructl` with fixed test pictures (39 images).
- NIRU Wallpaper: the grid, a chosen picture with its preview, focus, the
  end of the grid, Signature pictures, help, My wallpapers, "Add pictures",
  two screens and a small window, in three themes, from a stand-in for
  `niructl` with fixed test pictures and screens (30 images).
- NIRULOCK: the lock layouts that use the retro parts and a typed password,
  in three palettes, with the clock face stopped at 12:00 (39 images).
- NIRUSCREENSAVER: the clock layouts with quotes and a fixture CAVA, dark
  and dark-sid, c64, photos, hifi, board and noir, in three palettes (36 images).
- NIRUBAR: the bar with fixture modules in text and icons, with the given
  font and the one fontconfig picks, three panels and a live theme change,
  in three themes (21 images).
- NIRUNOTIFY: a stack of notifications, missing glyphs, the volume and
  brightness OSD and a live theme change, in three themes (15 images).
- NIRUDICTATE: the overlay in ten states (test hook, shaped and over
  picom) and every tab of the control panel, the service idle, an open
  drop-down list and the narrow layout, in three themes (96 images).
- NIRULAUNCHER: the Apps view with and without a query, Actions with and
  without a query, Keys, Themes, Emoji, Colors, Settings, Manual, Power,
  Bar and Screensaver, and NIRUPANEL with and without a search, in three
  themes, with still stand-ins for its providers (45 images); only
  NIRUPANEL's live clock and SYSTEM card may differ.
- NIRULOGIN: every look (ascii, classic, chrome, deck, studio) in three
  themes against the fake greetd of its checkout: the start screen, a wrong
  password, the power-off question and Caps Lock (60 images). Each start
  gets a time zone where it is 12:00, so the clock matches; only the
  blinking cursor's cell may differ.

A binary may not grow by more than 10 %.

```sh
tools/downstream.sh ~/Projects            # all apps
tools/golden.sh nirusys ../nirusys BIN OUT
tools/golden-compare.py REF NEW --diff DIFF_DIR
```

## License

MIT
