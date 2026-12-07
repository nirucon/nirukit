# Moving the file manager family onto the NIRUKIT X layer

NIRUFM, NIRUPRODRIVE and NIRUEDITVIEW each still carry an X layer of their
own next to NIRUKIT (`src/x.rs` and parts of `src/app.rs`). The X layer of
the `x-layer` branch (`x`, `clip`, `xdnd`, `tray`, `shell`) holds the same
protocol code, lifted from these apps. This page maps every function they
have today to the NIRUKIT call that replaces it, so the move can be done
step by step. Where NIRUKIT behaves differently, it says so under
"Differences".

Names used below: `x: &mut nirukit::x::X`, `ext = x.ext()` (the atoms of
selections, drag and drop and the tray, interned once in one round trip),
`clip` = `nirukit::clip`, `xdnd` = `nirukit::xdnd`, `tray` =
`nirukit::tray`.

## Common to all three

| App today | NIRUKIT |
| --- | --- |
| `Atoms { uri_list, gnome_copied, png, text, xdnd_*, dnd_prop, tray, tray_opcode, manager, xembed_info, net_wm_window_type_popup }` | `x.ext()`: `ext.uri_list`, `ext.gnome_copied`, `ext.png`, `ext.text`, `ext.xdnd_aware` ... `ext.xdnd_move`, `ext.dnd_prop`, `ext.tray_selection`, `ext.tray_opcode`, `ext.manager`, `ext.xembed_info`, `ext.net_wm_window_type_popup_menu` |
| `wm_protocols`, `wm_delete`, `net_wm_name`, `net_wm_icon`, `net_wm_pid`, `utf8`, `niruwm_theme`, `clipboard`, `targets` | `x.atoms.*` (same names) |
| `sel_prop` (`_NIRUFM_SELECTION`) | `x.atoms.sel_prop` (`_NIRUKIT_SELECTION`); only the app's own window, so the name does not matter to others |
| `dnd_prop` (`_NIRUFM_DND`, `_NIRUPRODRIVE_DND`, `_NIRUEDITVIEW_DND`) | `ext.dnd_prop` (`_NIRUKIT_DND`), same reason |
| `send_client(to, kind, [..])` for XDND | `x.send_xdnd(to, &xdnd::Msg::...)`; the data words are the same (unit tests in `xdnd.rs` pin each app's messages) |
| `parse_uris(data)` | `clip::parse_uri_list(data)` returns `(paths, cut)`; take `.0` where only paths were used |
| `file_uri(path)` | `clip::file_uri(path)` (byte for byte NIRUFM's escaping) |
| `XdndAware` property on the window | `x.set_xdnd_aware(win)` (version 5), in `App::opened` |
| `present(win, &cv)` for small windows (menu, tray, label) | `x.put_canvas(win, &cv)` (the same `PutImage` slices), or `App::paint_window` when the shell paints it |
| `WM_CLASS` "app\0APP" | `Opts::class: "app\0APP"` (main window; further windows of kind `Normal` and `Tray` get the same) |

## NIRUFM

NIRUFM has its own event loop on its own `X`. The X layer can be taken in
two steps: first replace `src/x.rs` calls one by one with the NIRUKIT
helpers on a NIRUKIT `X` (`X::open_with`), keeping the loop; then move the
loop onto `shell::run` (its `event` hook gets every event first, as
NIRUEDITVIEW does).

| `src/x.rs` / `src/app.rs` today | NIRUKIT |
| --- | --- |
| `X::open(w, h, title)` | `shell::Opts { class: "nirufm\0NIRUFM", .. }` or `X::open_with(c, screen, &Spec { kind: Kind::Normal, .. })`, then `x.set_xdnd_aware(x.win)` |
| `X::set_title`, `set_icon`, `map`, `root_theme`, `keysym`, `present` | `X::set_title`, `set_icon`, `map`, `root_theme`, `keysym`, the shell's tiled `present` |
| `X::toggle_fullscreen(on)` | `x.set_fullscreen(on)` or `App::take_fullscreen` |
| `X::own_clipboard()` + `answer(&e, &files, cut)` | `x.own_selection(x.atoms.clipboard, clip::Offer::files(&ext, &files, cut))`; requests are answered by `x.serve(&e)` (the shell does it). TARGETS stay `TARGETS, x-special/gnome-copied-files, text/uri-list, UTF8_STRING, STRING` |
| `answer_text(&e, text)` (text from a field) | `x.own_selection(clipboard, clip::Offer::text(&ext, &text))` |
| `owns_clipboard()` | `x.owns(x.atoms.clipboard)` |
| `request_clipboard(target)` | `x.request_selection(x.atoms.clipboard, target, x11rb::CURRENT_TIME)` |
| `Event::SelectionNotify` then `pasted(target, property)` + `take_selection()` | on the shell: `App::pasted_data(selection, target, data)` (`data == None` is NIRUFM's `property == NONE`: try `text/uri-list` after `gnome-copied-files`, as now); own loop: `x.receive(&ev, Some(x.atoms.sel_prop))` gives `Recv::Done(Received { target, data, .. })` |
| `drag_motion`: `set_selection_owner(XdndSelection)`, `XdndTypeList = [uri_list, utf8]`, `grab()` | `let src = xdnd::Source::start(x, x.win, &[ext.uri_list, ext.utf8], clip::Offer::files(&ext, &files, false), &[x.win])` |
| `drag_motion`: `xdnd_target`, leave old, enter new, position with copy or move (Shift) | `src.motion(x, rx, ry, if shift { ext.xdnd_move } else { ext.xdnd_copy })` returns `Over::Internal(x.win)` (NIRUFM's own window: the existing `drop_at` code), `Over::Other(w)` or `Over::Nothing` |
| `DragOut { target, accepted }` | `src.target`, `src.accepted` |
| `release`: own window, `XdndDrop` when accepted, else `XdndLeave` | `src.release(x)`: `Released::Internal(w)` (own window), `Dropped(w)`, `Refused`, `Nowhere` |
| `dropped_files` (keep answering `XdndSelection` until `XdndFinished`) | not needed: the offer on `XdndSelection` stays until `src.handle` sees `XdndFinished` (`SourceEv::Finished`) |
| `drag_cancel` | `src.cancel(x)` |
| `xdnd_message(XdndStatus)` | `src.handle(x, &ev)` gives `SourceEv::Status { accept, action }` |
| `xdnd_message(XdndFinished)` | `SourceEv::Finished { .. }` |
| `xdnd_message(XdndEnter)` + `DragIn { files_offered }` | `tgt.handle(x, &ev)` gives `DropEv::Enter { win }`; `tgt.offers(ext.uri_list)` |
| `xdnd_message(XdndPosition)` + `to_window` | `DropEv::Position { x, y, action, .. }` (window coordinates); `move_offered` is `action == ext.xdnd_move`; answer `tgt.status(x, at.is_some(), true, if move { ext.xdnd_move } else { ext.xdnd_copy })` (bit 1 set as now) |
| `xdnd_message(XdndLeave)` | `DropEv::Leave` |
| `xdnd_message(XdndDrop)`: convert or `XdndFinished` refused | `DropEv::Drop { time }`: `tgt.fetch(x, ext.uri_list, time)` or `tgt.finish(x, false, 0)` |
| `drop_data(property)` | `DropEv::Data { data, .. }` then `tgt.finish(x, ok, action)` |
| `label_window`, `show_label(w, x, y, cv)`, `hide_label` | `xdnd::Label { show(x, lx, ly, Some(&cv) or None), hide(x) }`; `label_text` is `label.text` |
| the label's picture in `drag_label` | `xdnd::label_canvas(&mut text, &label, small, pad, u, p.surface, p.accent, ink)` with `u = (2.0 * s).max(2.0)` and `ink` = `p.muted` or `p.foreground` as now |
| `grab()`, `ungrab()` | `x.grab_drag(win)`, `x.ungrab()` (done by `Source::start`, `release`, `cancel`) |
| `to_window(x, y)` | `x.to_window(x.win, x, y)` |
| `crate::ops::decode_path` (for URIs) | `clip::percent_decode` (bytes; no panic on a multi-byte character after `%`) |

Differences:

- `parse_uri_list` keeps the path of `file://host/path` for any host;
  NIRUFM took `host/path` as a relative path for hosts other than
  `localhost` (a bug, never seen with local file managers).
- The main window of `Kind::Normal` does not ask for `KeyRelease` (NIRUFM
  asks for it but does not use it) and asks for visibility and property
  events as well.

## NIRUPRODRIVE

NIRUPRODRIVE also runs its own loop: a hidden main window, the tray icon
and a pop-up menu. Each maps to a NIRUKIT window.

| `src/x.rs` / `src/app.rs` today | NIRUKIT |
| --- | --- |
| `X::open()` main window (820x540, class "niruprodrive\0NIRUPRODRIVE") | `Opts`/`Spec` with that class and size |
| tray window (`_XEMBED_INFO`, class, pid, name) | `let mut tray = tray::Tray::new(x, "niruprodrive")?` (same 18x18 window, events and properties; also selects `StructureNotify` on the root for `MANAGER`) |
| menu window (override redirect, save-under, `_NET_WM_WINDOW_TYPE_POPUP_MENU`) | `let menu = x.open_sub(&SubSpec { kind: SubKind::Popup, pos: (0, 0), size: (1, 1), title: "" })?` |
| `dock()` | `tray.dock(x)` |
| `docked` | `tray.docked` |
| `tray_size()` (a `GetGeometry` per paint) | `tray.size(x)` (kept from `ConfigureNotify`, no round trip) |
| `draw_tray`: canvas, `present(tray, &cv)`, tooltip `_NET_WM_NAME` | `tray.paint(x, |cv| icons::draw_cloud(cv, ..))`, `tray.set_tooltip(x, &tip)` |
| `Event::Expose`/`MapNotify`/`ConfigureNotify` of the tray | `tray.handle(x, &ev) == Some(TrayEv::Paint)` |
| `Event::ReparentNotify` back to the root | `TrayEv::Undocked` (unmapped, as now) |
| `ClientMessage` `MANAGER` for this tray | `TrayEv::Docked` (docked again) |
| `ButtonPress` on the tray (1 toggles, 3 menu at root x, y) | `TrayEv::Click { button, x, y }` |
| `show_menu(x, y, w, h)` (configure, raise, map, grab pointer up to 20 tries and keyboard) | `x.show_sub(menu, Some((x, y)), Some((w, h)))` then `x.grab_popup(menu)` |
| `hide_menu()` | `x.ungrab()` then `x.hide_sub(menu)` |
| `present(menu, &cv)` in `draw_menu` | `x.put_canvas(menu, &cv)` (own loop) or `App::paint_window(menu, f)` (shell) |
| `own_clipboard()` (CLIPBOARD and PRIMARY) + `answer(&e, &text)` with `TEXT` | `for s in [x.atoms.clipboard, AtomEnum::PRIMARY.into()] { x.own_selection(s, clip::Offer::text_with_text(&ext, &clip))?; }`; TARGETS stay `TARGETS, UTF8_STRING, STRING, TEXT`, `TEXT` answered as `STRING` |
| `xdnd()`: `XdndEnter` with `offered_types` | `tgt.handle` gives `DropEv::Enter`; `drop_from = Some((tgt.source, tgt.offers(ext.uri_list)))` |
| `XdndPosition`: status `[win, ok, 0, 0, ok ? copy : 0]` | `DropEv::Position`: `tgt.status(x, ok, false, if ok { ext.xdnd_copy } else { 0 })` |
| `XdndLeave` | `DropEv::Leave` |
| `XdndDrop`: `request_drop(time)` or `XdndFinished` refused | `DropEv::Drop { time }`: `tgt.fetch(x, ext.uri_list, time)` or `tgt.finish(x, false, 0)` |
| `dropped(property)` + `take_drop()` | `DropEv::Data { data, .. }`, then `tgt.finish(x, ok, ext.xdnd_copy)` |
| `screen_size()` | `x.screen_size()` |
| `fd()`, `poll()`, `flush()` | `x.c` (own loop) or the shell |

Stays in the app (not X layer code shared with others yet): `show()` and
`hide()` (moving the window to the current workspace, the ICCCM withdraw
with a synthetic `UnmapNotify`), `visible_here()`, and its own `keysym`
(Shift only; NIRUKIT's `X::keysym` also reads Caps Lock and AltGr, so keep
the app's function, as NIRUEDITVIEW keeps its own).

Differences:

- `parse_uri_list` also takes bare absolute paths and a
  `gnome-copied-files` header line; neither comes from a browser drop.
- `root_theme`: NIRUPRODRIVE trims trailing NULs and blanks; NIRUKIT's does
  not. Trim in the app (`.map(|s| s.trim_end_matches('\0').trim().to_string())`)
  if a theme name with them must keep working.

## NIRUEDITVIEW

NIRUEDITVIEW already runs on `shell::run` and handles these events in its
`event` hook; only `src/x.rs` goes.

| `src/x.rs` / `src/app.rs` today | NIRUKIT |
| --- | --- |
| `Atoms::intern(x)` | `x.ext()` (in `opened`) |
| `Atoms::setup`: no icon, class "nirueditview\0NIRUEDITVIEW", `XdndAware` | `Opts { class: "nirueditview\0NIRUEDITVIEW", icon: \|_\| Vec::new() }` (no sizes: no icon property is written, so the delete is not needed), `x.set_xdnd_aware(x.win)` in `opened` |
| `Win::apply` full screen | `App::take_fullscreen` |
| `Win::claim_clipboard` + `answer(x, a, e, png, text)` | in `App::update`: `x.own_selection(x.atoms.clipboard, if text.is_empty() { clip::Offer::png(&ext, png) } else { clip::Offer::text(&ext, &text) })`; the shell answers requests, so the `SelectionRequest` arm goes |
| `XdndPosition`: status `[win, 1, 0, 0, copy]` | `DropEv::Position`: `tgt.status(x, true, false, ext.xdnd_copy)` |
| `XdndDrop`: `request_drop(time)` and `XdndFinished` at once | `DropEv::Drop { time }`: `tgt.fetch(x, ext.uri_list, time)`; finishing on `DropEv::Data` (`tgt.finish(x, true, ext.xdnd_copy)`) is what XDND asks for; to keep today's exact order, call `finish` right after `fetch` (the data still arrives) |
| `SelectionNotify` on `dnd_prop` + `take_drop` + `parse_uris` | `DropEv::Data { data, .. }` and `clip::parse_uri_list(&data.unwrap_or_default()).0` |
| `send_client` | `x.send_xdnd` |
| `keysym` (no Caps Lock or AltGr) | stays in the app |

Differences:

- A picture larger than one request (16 MiB with BIG-REQUESTS) was
  refused; it now goes with INCR, so large copies paste in other programs.

## Checking a migration

Golden images (`tools/golden.sh APP ..`) must match as before. The X
protocol is covered by `tools/xvfb-tests.sh` (drag and drop between two
windows, selections with INCR also against xclip, a fake tray); for a
migrated app, also drop a file from another file manager on it, drag a file
out of it to another program, copy and paste files and a picture with
another program, and check the tray icon in NIRUBAR.
