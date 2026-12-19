# Changelog

## 0.16.0 (2026-12-19)

### Added

- `retro::haxxrain`: the calm variant's steady time-away line under the
  clock. `Scene::with_afk_line()` and `Scene::set_away(text)` (as
  `afk_clock_text` writes it, "AFK 00:42", the afkclock format) in the date's dimmer tone
  and the clock's font; on the lock's prompt it stands at a fixed place
  under the clock, on the screensaver and the lock's other monitors it
  moves only with the logo and the clock as one block. Redrawn only when
  the minute turns.
- For NIRULOGIN's `haxxrain-calm` look: `Scene::with_logo_top(y)` places
  the logo (and the calm clock) of a `Role::Logo` scene, `block_bottom()`
  says where the program's own parts may start, `keep_clear(rect)` keeps
  the rain out of an area (its cells stay the ground and no changed
  rectangle reaches into it), and `calm_logo_block(w, h)` gives the logo
  size and block height before the scene exists.
- For the boot look (NIRUSPLASH, through `nirulock --boot-look`):
  `chrome::Logo::png(s)` gives the logo at rest as a PNG (RGBA, `s`
  pixels a logical pixel), `chrome::png_rgba` writes any RGBA picture as
  a PNG without a dependency, and `haxxrain::Colours::logo_png(s)` and
  `boot_look_toml()` give the logo and the colours of a theme as the lock
  screen has them.
- Cargo feature `haxxrain`: only `retro::haxxrain` and what it draws with
  (`paint`, `palette`, `text`), without the audio, quote and music parts
  and without extra dependencies.

Nothing existing changed (`Facts` is as it was): apps on 0.15 build
unchanged.

## 0.15.0 (2026-12-16)

NIRUX ready, the 8-bit start screen of NIRULOCK and NIRUSCREENSAVER.

- `retro::ready`: a 40 x 25 text screen in NIRUX's 8x8 pixel font inside a
  border (`off`, `narrow`, `wide`), the NIRUX logo in quarter blocks, the
  banner (`**** NIRUX BASIC V0.15 ****`, from `NIRUX_VERSION` or the
  installed generation), the figures line (the old one, or this machine's
  memory and uptime with `real_figures`) and `READY.`. Colours `theme`
  (the accent as the border, the theme's dark background and foreground),
  `classic`, `amber`, `green` and `mono`. The lock (`Role::Prompt`) runs
  `PRINT TI$:PRINT AFK$` (the time each second, the time away) and asks
  `LOGIN USER` / `PASSWORD? ****` with a blinking block cursor; a wrong
  password prints `?SYNTAX ERROR` and `READY.`, other status lines print
  as BASIC errors (`?CAPS LOCK IS ON`). The screensaver (`Role::Saver`)
  types `LIST` and `RUN` once a minute: a small program, the time, the
  time away and the day's quote (`Facts::quote`), scrolling like the old
  machines. `[ready]` settings: `palette`, `border`, `crt`, `logo`,
  `afk`, `banner`, `real_figures` (`Settings::from_value`).
- The screen is composed as cells, compared with the shown cells, and only
  the cells that changed are drawn in font pixels; those reach the picture
  scaled (crt `off`) or through a small CRT (`subtle`, `strong`: barrel
  curvature, scanlines, a vignette, the tube's bezel), computed only for
  the changed rectangles with integer colour arithmetic. Lock and
  screensaver draw the same header to the pixel (the burn-in shift is
  the same in both: one font pixel every 10 minutes), so the screensaver
  turns into the lock without a jump. The cursor's blink is on the
  second, so the lock wakes twice a second.

## 0.14.0 (2026-12-15)

haxxrain smooth on a slow CPU, and `haxxrain-calm`.

- `retro::paint::Upload`: puts a scene's changed rectangles on the
  backing pixmap through MIT-SHM: two segments the picture's size take
  turns (private 0600, removed as soon as the server has attached them
  read-only). `begin()` at the start of a frame asks the server, without
  waiting, to confirm what it has read; a segment is written again only
  after that answer, which by then has long come, so a frame never waits
  and never writes pixels the server may still read. No image bytes go
  over the X socket. Falls back to `put` for good without MIT-SHM, on a
  refused attach (a remote display), another byte order or with
  `NIRU_NO_SHM` set; `shared()` tells which. The pixels are the same
  either way.
- `retro::haxxrain::Scene::new_calm` (`haxxrain-calm`): the same rain and
  logo without the decoded bands; on the logo's monitors (`Role::Saver`,
  `Role::Logo`) the clock (HH:MM, `Facts::time`) under the logo in the
  retro font, forming, dissolving and moving with it. `is_calm()`.
  `Scene::new` draws exactly as before (checked frame by frame against
  0.13.0 at 1920x1200, 1366x768 and 3840x2160).

## 0.13.0 (2026-12-14)

Breaking for `retro::haxxrain` callers (NIRULOCK, NIRUSCREENSAVER).

- `retro::haxxrain` texts: the host name is gone from the rain's bits and
  the decoded band. The lock's texts are "NIRUX", "A MINIMAL X11 DESKTOP"
  and the time away; the clock stays in the lock's prompt only. The
  screensaver's texts are "NIRUX", "A MINIMAL X11 DESKTOP", the clock
  (HH:MM) and the time away.
- `Facts`: `host` and `show_host` removed, `afk` added (the ready text,
  empty for none). `texts(time, afk)`.
- `afk_text(seconds)`: "AFK 17 MIN", from one hour "AFK 1 H 05 MIN", all in
  the 8x8 retro font's letters.
- `last_input_unix(x_idle)`, `last_input_from`, `now_unix` and
  `LAST_INPUT_ENV` (`NIRU_LAST_INPUT`): when the person last gave input, in
  Unix seconds. NIRUIDLE sets the variable for the screensaver and the idle
  lock it starts; without it the X server's idle time at the start is
  used. Callers read it once and count the wall clock from there, so a
  laptop's sleep counts as time away.

## 0.12.0 (2026-12-13)

Additive. NIRUX haxxrain, a lock look and screensaver scene shared by
NIRULOCK 0.44.0 and NIRUSCREENSAVER 0.27.0, and the chrome NIRUX logo for
every program that shows it.

- `chrome` (no feature needed): the NIRUX logo of NIRULOGIN's `chrome` look
  (the letter grid from NIRUX IV), its palette from the theme's accent
  (`chrome::Pal::new`; the NIRUX amber when the accent is grey), bevel,
  outline and drop shadow as a grid of logical pixels (`chrome::Logo`), and
  the glint (`glint_at`, `glint_columns`: the columns one glint position can
  change, so a glint redraws only its strip). NIRULOGIN keeps its own copy
  for now.
- `retro::haxxrain`: binary rain, 0 and 1 in the suite's monospace, whose
  bits are the real ASCII of "NIRUX", "A MINIMAL X11 DESKTOP", the time and
  the host name, one text per drop, read top down. Columns vary in speed,
  drop length and brightness; the head is nearly white and the tail fades
  through the accent to a dark ground (never a fixed green). Now and then a
  band locks: the rain there dims, the bits resolve into one of the texts in
  the 8x8 retro font, it glides slowly sideways and dissolves back. The
  chrome logo forms out of the rain and glints every twenty seconds.
  `Role::Prompt` puts the lock's prompt (tagline, clock, date, password
  field, status lines) under the logo in the retro font with the rain
  dimmed behind it; `Role::Saver` dissolves the logo and forms it elsewhere
  every 150 seconds. 15 frames a second; only cells whose bit, shade or
  overlay changed are drawn again (shaded glyphs are rendered once); a still
  rain with reduced motion. About 0.2 ms a frame at 1366x768 on othala.
- `encode`/`decode` and `texts` for the rain's bits, with tests: the four
  texts round trip, a column spells its text, the same seed composes the
  same picture however the frames fall, the band's lifecycle, only changed
  cells are sent, typing redraws only the field, a glint only its strip.

## 0.11.0 (2026-12-12)

Additive. Nirufont is the suite's font, with the old fonts as fallback.

- `look::MONO_PATTERN` (what `Text::new(None)` loads) and `look::SANS_PATTERN`
  start with Nirufont Mono and Nirufont Sans. The fonts before them stay in
  the patterns (JetBrains Mono, its Nerd Font, DejaVu Sans Mono; Inter, Noto
  Sans, DejaVu Sans), so a computer without Nirufont draws as before. A
  `font_path` the user set still wins.
- Icons: a Nirufont icon (Supplementary Private Use Area-B, U+100000 and up,
  Solid at + 0x8000) the main font lacks comes from Nirufont Icons, so a
  user's own monospace still shows the suite's icons. `Text::icon_or(icon,
  fallback)` gives the icon when it can be drawn, else the app's old glyph
  or letter. `Text::is_nirufont`, `look::nirufont` and
  `text::is_nirufont_icon` tell the cases apart.
- `nirukit::icons` re-exports the `nirufont-icons` map (Nirufont 0.1.0):
  `icons::BATTERY_60`, `icons::by_name`, `icons::solid`, `icons::cells`.
- `look::runes(carved)`: Nirufont Elderfuthark Carved or Line, `None` when
  it is not installed (show the transliteration then).

## 0.10.1 (2026-12-11)

Additive. One source of truth for where characters sit on a line.

- `retro::text::TextRenderer::pen_offsets` and `pen_x`: the whole-pixel pen
  position before each character of a line (and after the last), exactly
  where `draw_left` draws it. A program that types a line one character at
  a time, or puts a cursor in a column, places cells with these, so a cell
  drawn alone and the whole line drawn at once land on the same pixels.
  Placing column `c` at `c * width("#")` rounds every advance up and drifted
  up to a character to the right on a long line (the NIRUX ascii banner in
  NIRULOCK after a repaint during the typing).
- The private `pens` used by every draw call now derives from `pen_offsets`.

## 0.10.0 (2026-12-10)

Additive. Three scenes shared by NIRULOCK 0.42.0 and NIRUSCREENSAVER 0.25.0.

- `retro::hifi`: a 1970s hi-fi rack drawn at any scale: two VU meters with
  a second-order needle movement (about 300 ms to settle, about 1 %
  overshoot, simulated in 2 ms steps), PEAK lamps, and a cassette deck
  whose reels turn at a constant tape speed while music plays. Only a thin
  band along each moving needle, the lamps, reels and counter are redrawn.
- `retro::levels`: NIRUAUVI's per-channel RMS and peak levels (a `Hello`
  with no bands), placed on the capture time line and interpolated at the
  draw clock; quiet while nothing plays. No fake stereo from CAVA.
- `retro::board`: a split-flap board with a drum of characters (Swedish
  letters included), a cascading flip from a row's first changed flap,
  English and Swedish labels, and private generic texts unless details are
  asked for.
- `retro::agenda`: the next timed event from NIRUBAR's calendar cache
  (NIRUBAR's ICS and time zone code); never fetches, never reads a feed
  address.
- `retro::noir`: a 1940s film noir room at 24 fps: rain drops with trails,
  the blinds' stripes, a passing car's light, a typewriter quote, grain,
  flicker and vignette; the grain changes every other frame and only the
  moving parts are redrawn in between.
- `retro::media`: the MPRIS follower moved here from NIRUSCREENSAVER, with
  an optional wake-up socket.
- `retro::sounds`: a synthesised rain loop and flap rattle, written to the
  runtime directory and played once or in a loop.
- `retro::audio`: extra process ids to leave out of music detection
  (`Exclusions::set_extra`), for a scene's own sounds.
- Golden images of NIRULOCK's and NIRUSCREENSAVER's new scenes.

## 0.9.0 (2026-12-10)

Additive. The NIRUAUVI spectrum of NIRULOCK and NIRUSCREENSAVER moves as
smoothly as CAVA's did, with less than half the delay.

- NIRUAUVI frames come at 60 fps (was 30) and the spectrum is painted on an
  even 60 fps clock of its own while music plays (`Cava::next_frame`),
  instead of whenever a frame arrives. Frames are placed on the audio time
  line by their capture time: the sound server hands over audio in blocks
  that do not match the frame rate, so some frames held no new audio and
  the next twice as much. Duplicates are dropped and the heights are
  interpolated between the frames around the shown moment, a few
  milliseconds behind the newest sound.
- `retro::cava::Smoothing` (`calm`, `balanced`, `direct`) with
  `set_smoothing` and `smoothing`, and `Glide`, the motion: a light blur
  with the neighbouring bars, an adaptive settle (a beat passes at once, the
  flicker of the analysis drifts), a 12 ms attack and a gravity fall. The
  NIRUAUVI path had only the attack/release easing on near-raw frames,
  without CAVA's own noise reduction: frame to frame it moved eight times
  as much as CAVA. Measured in a private PipeWire with the same music-like
  signal: `calm` (default) jerk 0.0026 against CAVA's 0.0045 and the old
  path's 0.038, a beat shown after 40 ms (CAVA 88 ms), frame interval
  deviation p95 0.10 ms (CAVA 0.50 ms). CAVA keeps its own smoothing.
- The reader no longer wakes the caller for every frame, only for the first
  sound after a pause; when nothing moves and no new frame has come the
  clock stops. Silence still costs no repaints.
- `paint` builds the panel in a buffer kept between calls, a row at a time,
  and hands it to the X server without a per-pixel conversion: the lock's
  CPU at 60 fps is lower than it was at 30 (4.3 % against 5.5 % of one core,
  `ascii-cava` at 1920x1080).
- The bar colour tiers blend over 0.08 of the height, so a bar at a tier's
  edge no longer flickers between two colours.
- `NIRU_CAVA_TRACE` starts with `# monotonic_ns N`, the CLOCK_MONOTONIC
  time of its zero.

## 0.8.0 (2026-12-10)

Additive. With the `retro` feature the spectrum of NIRULOCK and
NIRUSCREENSAVER can come from NIRUAUVI's shared service.

- `retro::cava::Source` (`auto`, `niruauvi`, `cava`) with `set_source` and
  `source`. `auto`, the default, uses NIRUAUVI when it is installed (one
  shared capture, levelled bands, no child process, no frames in silence)
  and CAVA otherwise, or when the service cannot be reached. CAVA stays the
  fallback; nothing is removed.
- `retro` now depends on `niruauvi-core` (the frame client only: no FFT and
  no libpulse).

## 0.7.0 (2026-12-08)

Additive.

- `search`: the suite's one search engine, moved here from NIRULAUNCHER so
  NIRULAUNCHER, NIRUPANEL and NIRUSETTINGS give the same answers: diacritic
  folding, the match order of a word (exact, prefix, word, substring,
  metadata, fuzzy), `Fields`/`Query`/`Index` (fields built once per row),
  launch frecency (`Usage`, the history file helpers), favourites and the
  "Recent" block, `Kind` and `best_of` (one order across kinds of rows) and
  `highlight`.

## 0.6.1 (2026-12-08)

Additive: nothing changes for an app that does not ask for
it, and at scale 1 nothing changes at all.

- The shell reads the UI scale (`NIRU_UI_SCALE`, `ui_scale` in
  `appearance.toml`, `Xft.dpi` / 96) before it creates the window, so
  `look::scale()` is right in `App::opened` and at the first `resize`
  (it was read right after the window was created).
- `App::logical_size()` (default false): an app whose `Opts::size` and
  `Opts::min` are logical pixels says so, and the shell creates the window
  at that size times the scale, centred where `Opts::pos` centred the
  unscaled one and kept on the screen. The first frame then has the right
  size: no configure in `opened` and no resize right after mapping (the
  workaround NIRUWALLPAPER has).
- `shell::scaled_geometry`: that rule as a function (size, minimum,
  position, screen, scale), for apps with their own event loop.
- Tests: an Xvfb test opens a window at `NIRU_UI_SCALE=2` with logical and
  with device sizes and checks the window's geometry and that the app is
  told one size only.

## 0.6.0 (2026-12-07)

One key standard and one look across the suite (NIRUX roadmap phase 5).
All additive: nothing that 0.5.0 had changes its signature, and at scale 1
nothing changes its pixels.

### `keys`: the in-app key standard

- The standard keys every app answers the same way: `?` and `F1` show the
  keys, `Esc` closes the top layer (a pop-up, the search, a dialog, then the
  window of a transient app), `Ctrl+Q` quits, `Ctrl+W` closes the window
  (quits a single-window app), `/` and `Ctrl+F` find.
- `Keymap<A>`: an app's key table, each entry with its keys, the app's own
  action and a line of help, in sections. `Keymap::standard` binds the
  standard keys to the app's actions with the standard help text;
  `Keymap::bind("F2, Ctrl+R", ..)` takes several keys, so the keys an app
  had before the standard stay as aliases (a `~` before a key hides it
  from the help). `lookup` says what a key event means, `keys_for` and
  `key_for` give the keys of an action for a hint, `help` the table for
  the overlay, `problems` the keys that cannot be read or are bound twice
  (for an app's test).
- `Chord` (`parse`, `matches`, `label`): `Ctrl+Shift+N`, `?`, `F1`, `Esc`.
  A typed character matches whatever Shift took to type it (`?` on any
  layout); Super is never an in-app key.
- `Help`: the help overlay drawn from the key table (so the help and the
  bindings cannot drift apart): a card in the middle of the window, every
  key taken while it is open, `Esc`, `?`, `F1`, `q` or a click outside
  closes it, it scrolls when the window is short.
- `keys::sym`: the keysyms the standard and most apps name.

### `look`: one look

- Fonts: `MONO_PATTERN` (the suite's monospace font, as before) and
  `SANS_PATTERN`, with `look::mono()` and `look::sans()`.
- HiDPI: `look::scale()`, `px()` and `pxf()`: the factor of every
  dimension. `NIRU_UI_SCALE` (0.75 to 2.5, `1` turns it off), else
  `ui_scale` at the top of `~/.config/niruwm/appearance.toml` (a number,
  or `"auto"` for the monitor's physical size from RandR, rounded to a
  quarter), else `Xft.dpi` / 96, else 1: the rule NIRUBAR and NIRULAUNCHER
  already follow, plus the setting. The shell finds it at start and again
  when the X resources change (the app gets `resize` and a full redraw);
  an app with its own event loop calls `look::detect_scale`. The physical
  size is used only when asked for, so a laptop does not change its look
  by itself.
- The focus ring (`focus_ring`, `focus_ring_rect` and its constants), the
  card (`card`), the toast (`toast`, `toast_rect`, `toast_bounds`, `Tone`,
  `toast_duration`: bottom centre, the same everywhere), empty states
  (`empty_state`, `empty_text`: "No notes yet: press Ctrl+N to write
  one") and errors (`could_not`, `Problem`: "Could not save the note: no
  space left on device. Free some space and try again."). The widget
  layer's focus ring uses the same constants (scaled).
- `cargo run --example look -- OUT_DIR` draws the help overlay, a toast,
  an empty state and the focus ring in three themes, to look at a change.

### Keyboard layout and the CLIPBOARD

Already in 0.5.0 and unchanged: the shell reads the keyboard map again on
`MappingNotify` (a layout change) and tells the app (`App::keyboard`), and
the CLIPBOARD and every selection go with INCR both ways.

## 0.5.0

What NIRUBAR, NIRUNOTIFY, NIRULAUNCHER, NIRULOGIN, NIRULOCK,
NIRUSCREENSAVER, NIRUDISPLAY, NIRUDICTATE, NIRU Theme Selector and NIRU
Wallpaper need to move onto NIRUKIT, and the X layer the
file manager family (NIRUFM, NIRUPRODRIVE, NIRUEDITVIEW) carried on its
own. All additive for the apps already on NIRUKIT: every new `App` method
has a default, nothing that 0.4.0 had changes its signature or its pixels,
and the golden images of all eleven apps from 0.4.0 match. Two cargo
features: `toml` (default) and `retro`.

### One text API

The text helpers several apps asked for at once are one set
(`src/text.rs` has the table):

- `Text::draw` (whole-pixel pen and glyphs, top of the line, rounded
  width) and `Text::draw_with` (the same into a callback), as in 0.4.0.
- `Text::draw_at(canvas, x, baseline, ...)`: the pen starts at a
  fractional `x`, glyphs on whole pixels, returns the unrounded advance.
  `Text::draw` is now this with whole numbers (the same arithmetic, the
  same pixels).
- `Text::draw_subpixel(canvas, x, baseline, ...)` and
  `Text::draw_subpixel_with(x, baseline, ..., put)` (into a callback): the
  pen and each glyph to a sixteenth of a pixel both ways (masks cached
  per character, size and sixteenth across and down); one layout for
  both.
- `Text::draw_precise` and `Text::width_precise`: kerning, each glyph
  outlined at its exact fractional position (nothing cached), main font
  only, for the few words of an overlay.
- `Text::metrics(px)` returns `Metrics { ascent, descent, line_gap }`,
  unrounded (`Size` keeps them in whole pixels).
- For apps that blend text themselves: `Text::glyph(c, size)` hands out
  the cached mask `draw` puts down (`Glyph`), `Text::ink_width` the
  unrounded width of a glyph's ink, `Text::has` whether a character can be
  drawn at all, `Text::covers` whether the font itself (not the fallback)
  has it.
- The fallback font: the suite's symbol fonts by default,
  `Text::with_symbols(pattern, files)` for another,
  `Text::without_symbols()` for none (`fc-match` is then never run for a
  missing character).

### Event loop and tools

- The poll timeout is rounded up to whole milliseconds: rounded down, the
  loop spun for the last fraction of a millisecond before every deadline
  (a tick, the theme reload).
- `tools/downstream.sh` fails with a clear message when cargo does not use
  the NIRUKIT under test (it moves the app's lock to it with `cargo update
  -p nirukit`, whatever tag the app pins, and puts the app's `Cargo.lock`
  back afterwards); a busy `DOWNSTREAM_DISPLAY` fails instead of another
  display being picked; the recipes with a fixed sandbox path get a
  `GOLDEN_ROOT` of their own per app and run; every recipe starts Xvfb with
  `-noreset`.
- The CI downstream job checks all eleven apps (NIRUFM, NIRUEDITVIEW,
  NIRUPRODRIVE, NIRUTODAY and NIRUFLOW joined after 0.4.0) and lists the ten
  apps that move to NIRUKIT with this release; until an app's main depends
  on NIRUKIT it is reported as SKIP (`DOWNSTREAM_UNMIGRATED`), from then on
  it is checked like the others. It uses two Xvfb displays,
  `DOWNSTREAM_DISPLAY` (default 90) and the next one. A failed run keeps
  only images, diffs and logs, for one day. CI also runs clippy and the
  tests without the `toml` feature and with `retro`, and the MSRV job
  builds all three configurations.
- `golden/nirusec.sh` gives NIRUSEC test-only host probes and a stopped
  clock, so two runs are identical.

### For NIRUFM, NIRUPRODRIVE and NIRUEDITVIEW (the X layer)

The X layer the file manager family carried on its own (NIRUFM,
NIRUPRODRIVE, NIRUEDITVIEW), lifted into NIRUKIT as general APIs. All
additive: every new `App` method has a default, single-window apps change
nothing, and the new atoms are asked for only when first used.
`docs/x-layer-migration.md` maps each app's functions to the new calls.

- Further windows owned by one app: `X::open_sub` with `SubSpec` and
  `SubKind` (`Normal`, `Popup`, `Label`, `Tray`), `X::show_sub`,
  `hide_sub`, `close_sub`, `damage`, `take_damaged`, `sub_event`, `sub`,
  `subs`, `is_sub`, `put_canvas`, `set_title_of`, `grab_popup`,
  `grab_drag`, `ungrab`, `to_window`, `screen_size`, `screen_no`, `atom`.
  The shell keeps their size, map state and damage, paints damaged ones
  through `App::paint_window` and gives their input to `App::sub_mouse`,
  `sub_release`, `sub_key` and `sub_close`; their events no longer reach
  the main window's handlers. `App::update(x)` runs once per pass of the
  loop, the place to use the X side.
- Selections beyond text (`clip`): `Offer` (`text`, `text_with_text`,
  `files`, `png`, `add`, `alias`), `X::own_selection`,
  `own_selection_with`, `set_offer`, `clear_offer`, `offer`, `owns`,
  `serve`, `answer_offer`, `notify_selection`, `request_selection`,
  `request_selection_on`, `receive` (`Recv`, `Received`), `serve_incr`,
  `set_incr_above`, `want_property_events`. Data above one request goes
  with INCR both ways (20 MiB tested against xclip both ways). The shell's
  text clipboard (`take_copy`, `take_paste`, `pasted`) now runs on it:
  the same targets and answers as before, and text larger than one request
  is no longer lost. `App::pasted_data` gets answers to
  `X::request_selection`.
- File lists: `clip::file_uri`, `uri_list`, `gnome_copied_files`,
  `paths_text`, `percent_decode`, `parse_uri_list` (with the cut flag).
- Drag and drop (`xdnd`, XDND 5): `Msg` (decode, encode), `Target`
  (`handle` with `DropEv`, `offers`, `status`, `fetch`, `finish`),
  `Source` (`start`, `motion` with `Over`, `handle` with `SourceEv`,
  `release` with `Released`, `cancel`), `X::set_xdnd_aware`, `send_xdnd`,
  `xdnd_msg`, `xdnd_target`, `xdnd_types`; the drag label `Label` and
  `label_canvas` (NIRUFM's look).
- System tray (`tray`): `Tray::new`, `dock`, `handle` with `TrayEv`
  (`Docked`, `Undocked`, `Paint`, `Click`, `Hover`), `size`, `paint` with a
  drawing callback, `set_tooltip`.
- `X::ext()` and `Ext`: the atoms of all of the above, in one round trip
  on first use.
- Tests: unit tests for the file list formats, offers and every XDND
  message (as each app sent them); Xvfb integration tests
  (`tests/x_layer.rs`, run by `tools/xvfb-tests.sh`, skipped without
  `NIRUKIT_XVFB`): a drag and drop between two windows of one program, a
  refused and a cancelled drag, selections with INCR, xclip both ways, a
  fake system tray, and the shell painting a pop-up and a second window.

### For NIRUBAR and NIRUNOTIFY

What both need to take their fonts and glyphs from the text layer while
they keep blending text into X pixmaps themselves.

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

### For NIRULAUNCHER and NIRULOGIN

- `Text::glyph`, `Text::covers`, `Text::draw_subpixel_with`,
  `Text::metrics` and `Text::without_symbols` (see "One text API").
- Golden images of NIRULOGIN (`golden/nirulogin.sh`, also a recipe in
  `tools/golden.sh`): every look in three themes against the fake greetd
  of the NIRULOGIN checkout: the start screen, a wrong password, the
  power-off question and Caps Lock (60 images). Each start gets a time
  zone where it is 12:00, so two runs show the same clock.
- Golden images of NIRULAUNCHER (`golden/nirulauncher.sh`, also a recipe
  in `tools/golden.sh`): 45 images (13 launcher views and NIRUPANEL with
  and without a search, in three themes) with still stand-ins for its
  providers; `GOLDEN_FONT` sets its `font_path`.

### For NIRULOCK and NIRUSCREENSAVER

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

### For NIRUDISPLAY

What NIRUDISPLAY needs, all additive: nothing changes for the apps already
on NIRUKIT.

- `Text::draw_subpixel`: text laid out like `Text::draw_at`, but each
  glyph at its pen position to a sixteenth of a pixel (masks cached per
  character, size and sixteenth) instead of a whole pixel: the look of an
  app that rasterised whole strings with `ab_glyph`.
- `Text::has(c)`: whether the font or its symbol fallback can draw `c`
  (a check mark falls back to plain text on a font without one).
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

### For NIRU Theme Selector and NIRU Wallpaper

What NIRU Theme Selector and NIRU Wallpaper need, all additive: nothing
changes for the apps already on NIRUKIT, and both new `App` methods have
defaults.

- Uses `Text::draw_subpixel` and `Text::metrics` (see "One text API"):
  labels with their glyphs at fractional pen positions, on a box of the
  font's ascent and descent, as both apps drew them with `ab_glyph`
  themselves.
- `App::wake_fd` and `App::fd_ready`: a descriptor of the app's own for the
  loop to wait on as well (NIRU Theme Selector's inotify watch of the files
  `niructl` changes, with its own debounce and folder rules).
- Golden images of NIRU Theme Selector (`golden/niruthemeselector.sh`, 39
  images: the grid, another theme's preview, Signature pictures, typing to
  filter, the hidden chip, an invalid theme, help, the import form, Browse,
  the remove question, focus, the compact and the too-small layout, in
  three themes, from a stand-in for `niructl` with fixed test pictures).
- Golden images of NIRU Wallpaper (`golden/niruwallpaper.sh`, 30 images:
  the grid, a chosen picture with its preview, focus, the end of the grid,
  Signature pictures, help, My wallpapers, "Add pictures", two screens and
  a small window, in three themes, from a stand-in for `niructl` with fixed
  test pictures and `NIRU_RANDR_EMU` screens).

### For NIRUDICTATE

What NIRUDICTATE needs, all additive: nothing changes for the apps already
on NIRUKIT (no `App` method, no existing signature or behaviour changes).

- `overlay`: an on-screen overlay on the caller's own connection, for a
  service with its own event loop. `overlay::Picture` is a premultiplied
  ARGB picture (anti-aliased rounded rectangles, circles, precise text,
  BGRA bytes); `overlay::Overlay` is a 32-bit override-redirect window at
  the bottom centre of the monitor the pointer is on, raised, never
  focused, clicks pass through it; with a compositor it is translucent,
  without one it is shaped to the opaque pixels. Its atoms are asked for in
  one round trip and the pointer and the monitors in another (four round
  trips before, in NIRUDICTATE's copy).
- `Canvas::round_rect_aa` and `Canvas::line_aa`: an anti-aliased rounded
  rectangle (a signed distance per pixel, with an alpha) and a round-capped
  line at fractional window coordinates, for layouts in logical points
  scaled by a HiDPI factor. Clipped to the tile like every other operation
  (a test checks that tile by tile equals whole).
- `Text::draw_at`, `Text::metrics`, `Text::draw_precise` and
  `Text::width_precise` (see "One text API").
- x11rb's `randr` and `shape` features (for `overlay`).
- Golden images of NIRUDICTATE (`golden/nirudictate.sh`, also a recipe in
  `tools/golden.sh`): the overlay in ten states through the app's test hook
  (`nirudictate --golden STATE`), shaped and translucent over picom, and
  every tab of the control panel, the service idle, an open drop-down list
  and the narrow layout, in three themes (96 images).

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
