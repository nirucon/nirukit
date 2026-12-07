# NIRUKIT

The shared X11 toolkit of the NIRUX GUI apps. One fix here reaches every app
that uses it with its next release, instead of being copied by hand into
each app.

| Module | What it does |
| --- | --- |
| `canvas` | A tile of the window picture (0x00RRGGBB): clipped fills, lines, blends. |
| `text` | The suite's monospace font, memory-mapped, cached glyph masks; the `fc-match` answer is cached between starts. |
| `pixfont` | The 8x8 retro pixel font. |
| `theme` | The live NIRUX theme, read the way NIRUWM reads it. Without the default `toml` feature a small parser of the subset the theme files use reads them (about 200 KB less binary). |
| `x` | The window, shared-memory upload, the keyboard map, the single-instance claim, the CLIPBOARD. |
| `shell` | The event loop and the `App` trait: damage-only redraws, live theme reload, no wake-up while idle. |
| `widgets` | Immediate-mode widgets (buttons, drop-downs, text fields, scroll regions, a modal layer) painted from a display list; `Widgets` runs them in the event loop. |
| `app` | The program's name and what follows from it: `NAME_TRACE`, `NAME_TIMING`, `_NAME_OPEN`, `~/.cache/name`. |

```toml
[dependencies]
nirukit = { git = "https://github.com/nirucon/nirukit", tag = "v0.3.0" }
```

```rust
fn main() {
    nirukit::app::init("niruthing");
    // ... build an App and call nirukit::shell::run
}
```

## Apps on NIRUKIT

NIRUSETTINGS, NIRUSTORE, NIRUSYS, NIRUSID, NIRUSEC, NIRUGAME and NIRUTODAY. The other GUI apps follow in the order
NIRUSETTINGS, NIRUSTORE, NIRUSYS, NIRUSID, NIRUSEC, NIRUGAME and NIRUFLOW. The other GUI apps follow in the order
NIRUSETTINGS, NIRUSTORE, NIRUSYS, NIRUSID, NIRUSEC, NIRUGAME and NIRUEDITVIEW. The other GUI apps follow in the order
of the NIRUX roadmap (phase 2).

## Golden images

Every change is checked against the apps that use it (`tools/downstream.sh`,
also in CI). Each app is built with the NIRUKIT its `Cargo.lock` pins and
with the change, both builds pass the app's own tests, and screenshots of
both in a private Xvfb must match:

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
