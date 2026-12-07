//! Draws the shared look (the help overlay, a toast, an empty state and
//! the focus ring) in three themes into PPM pictures, to look at a change:
//!
//!     cargo run --example look -- OUT_DIR [FONT_FILE]
use nirukit::canvas::{Canvas, Rect};
use nirukit::keys::{Help, Keymap, Standard};
use nirukit::look;
use nirukit::shell::Frame;
use nirukit::text::Text;
use std::io::Write;

#[derive(Clone, Copy, PartialEq, Debug)]
enum A {
    Help,
    Close,
    Quit,
    Find,
    New,
    Open,
    Rename,
}

fn save(cv: &Canvas, w: i32, h: i32, path: &std::path::Path) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    write!(f, "P6\n{w} {h}\n255\n")?;
    for y in 0..h {
        for x in 0..w {
            let c = cv.get(x, y);
            f.write_all(&[(c >> 16) as u8, (c >> 8) as u8, c as u8])?;
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    nirukit::app::init("nirukit-look");
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&out)?;
    let mut text = Text::new(args.next().as_deref())?;
    let map = Keymap::new()
        .standard(Standard {
            help: A::Help,
            close: A::Close,
            quit: Some(A::Quit),
            close_window: None,
            find: Some(A::Find),
        })
        .section("Notes")
        .bind("Ctrl+N", A::New, "Write a new note")
        .bind("Enter, ~KP_Enter", A::Open, "Open the selected note")
        .bind("F2, Ctrl+R", A::Rename, "Rename the selected note");
    let empty_dir = out.join("no-config");
    let (w, h) = (720, 460);
    for name in ["niru-noir", "niru-nord", "niru-carl-larsson"] {
        let theme = nirukit::theme::load_from(&empty_dir, Some(name));
        let p = theme.palette.clone();
        let mut cv = Canvas::new(w, h);
        cv.fill(Rect::new(0, 0, w, h), p.background);
        let mut f = Frame {
            cv: &mut cv,
            text: &mut text,
            theme: &theme,
        };
        let key = map.key_for(A::New).unwrap_or_default();
        look::empty_state(
            &mut f,
            Rect::new(0, 0, w, h / 2),
            &look::empty_text("notes", &key, "write one"),
            Some("Notes are kept in ~/Notes"),
        );
        let field = Rect::new(40, h / 2 + 20, 240, 32);
        f.cv.round_fill(field, 6, p.surface);
        look::focus_ring(f.cv, field, &p);
        let err = look::Problem::new("save the note", "No space left on device")
            .next("Free some space and try again");
        look::toast(
            &mut f,
            Rect::new(0, 0, w, h),
            &err.to_string(),
            look::Tone::Error,
        );
        save(&cv, w, h, &out.join(format!("look-{name}.ppm")))?;
        let mut cv = Canvas::new(w, h);
        cv.fill(Rect::new(0, 0, w, h), p.background);
        let mut help = Help::default();
        help.show();
        help.paint(
            &mut Frame {
                cv: &mut cv,
                text: &mut text,
                theme: &theme,
            },
            Rect::new(0, 0, w, h),
            "NIRUKIT keys",
            &map,
        );
        save(&cv, w, h, &out.join(format!("help-{name}.ppm")))?;
    }
    Ok(())
}
