//! Optional spectrum for the idle and lock screens, from NIRUAUVI's shared
//! service or from CAVA.
//!
//! [`Source::Auto`] (the default; apps set it from their `spectrum_source`
//! setting with [`set_source`]) uses NIRUAUVI when it is installed: one
//! capture shared with every other visualiser, levelled bands (auto
//! sensitivity and a noise floor in the service), no child process, and no
//! frames at all in silence. Otherwise, or when the service cannot be
//! reached, CAVA as before.
//!
//! CAVA is started as a child process with a temporary config that emits raw
//! 16-bit mono bars on stdout at a fixed sensitivity; the level normalization
//! CAVA's `autosens` would do happens here, with a noise floor (see [`Gain`]). The rendering is done here, in the same 24/32-bit
//! pixel format as the text renderer, so the bars follow the active NIRUX theme
//! without requiring a compositor or a second window.
//!
//! Power: the spectrum pauses whenever it cannot be seen or has nothing to
//! show. With the display off (DPMS not `On`) the CAVA child is stopped and
//! reaped and one static frame is drawn; it restarts as soon as the display
//! is on again. While the display is on but every bar has been silent for
//! two seconds, the repaint stops after one flat frame, and the reader
//! thread wakes the caller on the first non-silent sample. While there is
//! sound the reader wakes the caller on every frame, which is painted at
//! once (see [`next_frame`]): each CAVA frame is shown exactly once. CAVA's own
//! `sleep_timer` stops its FFT during the same silence. The DPMS watch and
//! the [`PowerGate`] state machine below are self-contained so that
//! NIRUSCREENSAVER can copy this file verbatim.

use super::{palette::Palette, Surface};
use std::{
    fs,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, RawFd},
        unix::{net::UnixStream, process::CommandExt},
    },
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{
        dpms::{self, ConnectionExt as _},
        xproto::{ConnectionExt, ImageFormat, ImageOrder},
        Event,
    },
};

pub const BARS: usize = 48;

const CAVA_CONFIG: &str = "\
[general]\n\
bars = 48\n\
framerate = 30\n\
autosens = 0\n\
sensitivity = 100\n\
sleep_timer = 2\n\
\n\
[output]\n\
method = raw\n\
raw_target = /dev/stdout\n\
data_format = binary\n\
bit_format = 16bit\n\
channels = mono\n\
\n\
[smoothing]\n\
noise_reduction = 77\n";

/// The latest complete CAVA frame: the raw bars, a count of the frames read
/// so far (0 before the first) and when it arrived.
#[derive(Clone, Default)]
struct Latest {
    bars: Vec<u16>,
    seq: u64,
    at: Option<Instant>,
    /// The bars are display heights from NIRUAUVI (0..65535 = 0..1), not
    /// CAVA levels: they skip [`Gain`].
    scaled: bool,
}

/// NIRUAUVI frames per second: the panel is drawn at this rate while music
/// plays (see [`Cava::next_frame`]), and the service's frames come on the
/// same even clock.
pub const AUVI_FPS: u8 = 60;
/// The paint interval of the NIRUAUVI spectrum.
pub const AUVI_FRAME: Duration = Duration::from_nanos(1_000_000_000 / AUVI_FPS as u64);
/// How many recent NIRUAUVI frames are kept for [`History::at`].
const HISTORY: usize = 12;

/// How the NIRUAUVI spectrum moves: the `spectrum_smoothing` setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Smoothing {
    /// Small movements settle slowly, beats still rise at once: the
    /// default, calmest picture (about 40 ms from sound to bar).
    Calm,
    /// More of the music's detail, a little more restless.
    Balanced,
    /// Almost the analysis as it is: the least delay and the most motion.
    Direct,
}

impl Smoothing {
    /// `calm`, `balanced` or `direct`.
    pub fn parse(s: &str) -> Option<Smoothing> {
        match s.trim().to_ascii_lowercase().as_str() {
            "calm" => Some(Smoothing::Calm),
            "balanced" => Some(Smoothing::Balanced),
            "direct" => Some(Smoothing::Direct),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Smoothing::Calm => "calm",
            Smoothing::Balanced => "balanced",
            Smoothing::Direct => "direct",
        }
    }

    /// The motion of this setting (chosen by measurement, see
    /// [`Motion`]).
    pub fn motion(self) -> Motion {
        match self {
            Smoothing::Calm => Motion {
                attack: 0.012,
                settle_fast: 0.008,
                settle_slow: 0.40,
                settle_width: 0.30,
                gravity: 3.5,
                blur: 0.45,
            },
            Smoothing::Balanced => Motion {
                attack: 0.012,
                settle_fast: 0.008,
                settle_slow: 0.18,
                settle_width: 0.20,
                gravity: 4.5,
                blur: 0.35,
            },
            Smoothing::Direct => Motion {
                attack: 0.010,
                settle_fast: 0.0,
                settle_slow: 0.0,
                settle_width: 0.0,
                gravity: 6.0,
                blur: 0.20,
            },
        }
    }
}

static SMOOTHING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Choose the motion of every NIRUAUVI spectrum (the app's
/// `spectrum_smoothing` setting); it applies from the next frame on.
/// Default: [`Smoothing::Calm`]. CAVA keeps its own smoothing.
pub fn set_smoothing(s: Smoothing) {
    SMOOTHING.store(s as u8, Ordering::Relaxed);
}

pub fn smoothing() -> Smoothing {
    match SMOOTHING.load(Ordering::Relaxed) {
        1 => Smoothing::Balanced,
        2 => Smoothing::Direct,
        _ => Smoothing::Calm,
    }
}

/// One NIRUAUVI frame on the audio's own time line.
#[derive(Clone, Debug)]
struct Timed {
    /// When the newest sample analysed was captured.
    at: Instant,
    /// The same as the service's CLOCK_MONOTONIC time (0: unknown), to
    /// recognise a frame without new audio exactly.
    captured_ns: u64,
    /// How long after that the frame arrived (`None`: unknown, the silent
    /// frame).
    lag: Option<Duration>,
    heights: [f32; BARS],
}

/// The recent NIRUAUVI frames, oldest first, at most one per capture time.
#[derive(Clone, Debug, Default)]
struct History {
    frames: std::collections::VecDeque<Timed>,
}

impl History {
    /// Add a frame that arrived at `arrived`, `lag` after its newest sample.
    /// A frame without new audio (the same capture time as the last one,
    /// which happens when the sound server hands over audio in larger
    /// blocks than one frame) replaces the last one instead of standing
    /// for a moment of its own.
    fn push(
        &mut self,
        arrived: Instant,
        captured_ns: u64,
        lag: Option<Duration>,
        heights: [f32; BARS],
    ) {
        if let Some(last) = self.frames.back_mut() {
            if captured_ns != 0 && captured_ns == last.captured_ns {
                last.heights = heights;
                return;
            }
        }
        let at = lag
            .and_then(|lag| arrived.checked_sub(lag))
            .unwrap_or(arrived);
        // Never back in time: the silent frame (no capture time) after a
        // frame with a large lag.
        let at = self.frames.back().map_or(at, |last| at.max(last.at));
        if self.frames.len() == HISTORY {
            self.frames.pop_front();
        }
        self.frames.push_back(Timed {
            at,
            captured_ns,
            lag,
            heights,
        });
    }

    fn newest(&self) -> Option<&Timed> {
        self.frames.back()
    }

    /// The heights at audio time `t`: between the two frames around it,
    /// interpolated linearly, so the picture moves evenly whatever the
    /// frames' arrival pattern. Before the oldest frame the oldest, after
    /// the newest the newest.
    fn at(&self, t: Instant, out: &mut [f32; BARS]) -> bool {
        let Some(newest) = self.frames.back() else {
            return false;
        };
        if t >= newest.at {
            *out = newest.heights;
            return true;
        }
        let mut later = newest;
        for earlier in self.frames.iter().rev().skip(1) {
            if earlier.at <= t {
                let span = later.at.saturating_duration_since(earlier.at).as_secs_f32();
                let u = if span > 0.0 {
                    (t.saturating_duration_since(earlier.at).as_secs_f32() / span).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                for ((o, a), b) in out.iter_mut().zip(&earlier.heights).zip(&later.heights) {
                    *o = a + (b - a) * u;
                }
                return true;
            }
            later = earlier;
        }
        *out = later.heights;
        true
    }
}

/// The parameters of [`Glide`]: times in seconds, heights in 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// Rise time constant of a bar towards its settled level.
    pub attack: f32,
    /// The settled level follows the analysis with a time constant between
    /// `settle_fast` (for a change of `settle_width` or more: a beat) and
    /// `settle_slow` (for a small change: the flicker of the analysis).
    /// 0 for no settling.
    pub settle_fast: f32,
    pub settle_slow: f32,
    pub settle_width: f32,
    /// Fall acceleration in heights per second squared: a bar falls the
    /// faster the longer it falls, like CAVA's gravity.
    pub gravity: f32,
    /// How much of each bar's neighbours' mean is mixed into it (0..1).
    pub blur: f32,
}

/// The motion of the NIRUAUVI spectrum, free of I/O so that it can be
/// tested. Each repaint calls [`Glide::step`] with the heights at its audio
/// time and the real time since the last repaint, so the motion is the same
/// at any repaint rate and a late repaint moves as far as it should.
///
/// Three stages, per bar: a light blur with the neighbours (noise in one
/// band is not music); an adaptive settle, which follows big changes almost
/// at once and lets small ones drift over a few hundred milliseconds, so a
/// beat is immediate and the analysis' flicker is calm; then a fast attack
/// for rising bars and gravity for falling ones.
#[derive(Debug)]
pub struct Glide {
    motion: Motion,
    target: [f32; BARS],
    settled: [f32; BARS],
    shown: Vec<f32>,
    fall: [f32; BARS],
    /// The next step starts from flat bars after a pause.
    resume: bool,
}

impl Default for Glide {
    fn default() -> Self {
        Self::new(Smoothing::Calm.motion())
    }
}

impl Glide {
    /// Values closer than this have arrived.
    const EPSILON: f32 = 0.002;

    pub fn new(motion: Motion) -> Self {
        Self {
            motion,
            target: [0.0; BARS],
            settled: [0.0; BARS],
            shown: vec![0.0; BARS],
            fall: [0.0; BARS],
            resume: true,
        }
    }

    pub fn set_motion(&mut self, motion: Motion) {
        self.motion = motion;
    }

    pub fn shown(&self) -> &[f32] {
        &self.shown
    }

    /// Every bar flat (a pause); the next step eases up from there.
    pub fn flat(&mut self) {
        self.target = [0.0; BARS];
        self.settled = [0.0; BARS];
        self.fall = [0.0; BARS];
        self.shown.iter_mut().for_each(|v| *v = 0.0);
        self.resume = true;
    }

    /// Move towards `heights` (0..1 per bar) over `dt` seconds. True when
    /// nothing moves any more, so the repaint can wait for new sound.
    pub fn step(&mut self, heights: &[f32; BARS], dt: f32) -> bool {
        let m = self.motion;
        let dt = if std::mem::take(&mut self.resume) {
            AUVI_FRAME.as_secs_f32()
        } else {
            dt.clamp(0.0005, 0.1)
        };
        let n = BARS;
        for i in 0..n {
            let left = heights[i.saturating_sub(1)];
            let right = heights[(i + 1).min(n - 1)];
            self.target[i] = heights[i] * (1.0 - m.blur) + 0.5 * (left + right) * m.blur;
        }
        let attack = 1.0 - (-dt / m.attack.max(1e-4)).exp();
        let mut still = true;
        for i in 0..n {
            let target = self.target[i];
            let settled = &mut self.settled[i];
            if m.settle_fast > 0.0 {
                let d = target - *settled;
                let x = d / m.settle_width.max(1e-3);
                let tau = m.settle_fast + (m.settle_slow - m.settle_fast) * (-x * x).exp();
                *settled += d * (1.0 - (-dt / tau).exp());
                if (target - *settled).abs() < Self::EPSILON {
                    *settled = target;
                } else {
                    still = false;
                }
            } else {
                *settled = target;
            }
            let goal = *settled;
            let shown = &mut self.shown[i];
            if goal >= *shown {
                self.fall[i] = 0.0;
                *shown += (goal - *shown) * attack;
                if goal - *shown < Self::EPSILON {
                    *shown = goal;
                } else {
                    still = false;
                }
            } else {
                self.fall[i] += m.gravity * dt;
                *shown = (*shown - self.fall[i] * dt).max(goal);
                if *shown - goal < Self::EPSILON {
                    *shown = goal;
                    self.fall[i] = 0.0;
                } else {
                    still = false;
                }
            }
            if *shown < 0.002 && goal < 0.002 {
                *shown = 0.0;
            }
        }
        still
    }
}

/// The presentation delay of the NIRUAUVI spectrum: how far behind the
/// newest captured sound the picture runs. It is the largest recent lag
/// between a frame's newest sample and its arrival (a few milliseconds)
/// plus a margin, so the frame after a shown moment has usually arrived
/// and the motion is interpolated. It rises at once and comes down by half
/// a millisecond a second, too little to see.
///
/// When the sound server hands over audio in blocks longer than a frame,
/// the next frame has sometimes not arrived yet and the newest is held for
/// a moment. Waiting for it every time (a delay of one block plus a frame,
/// about 35 ms at a 512 quantum) measured 16 % less jerk for 12 ms more
/// latency; the glide's settle hides the short holds, so the short delay
/// is the better trade.
#[derive(Clone, Copy, Debug)]
pub struct Delay {
    secs: f32,
}

impl Default for Delay {
    fn default() -> Self {
        Self::new()
    }
}

impl Delay {
    const MARGIN: f32 = 0.003;
    const DRIFT: f32 = 0.0005;
    const MAX: f32 = 0.06;

    pub fn new() -> Self {
        Self {
            secs: 0.002 + Self::MARGIN,
        }
    }

    pub fn get(&self) -> Duration {
        Duration::from_secs_f32(self.secs)
    }

    /// A frame arrived `lag` after its newest sample; `dt` seconds passed
    /// since the last update.
    pub fn update(&mut self, lag: Option<Duration>, dt: f32) {
        let want = lag.map_or(0.0, |l| l.as_secs_f32() + Self::MARGIN);
        self.secs = want.max(self.secs - Self::DRIFT * dt).clamp(0.0, Self::MAX);
    }
}

fn monotonic_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime writes the timespec it is given.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// Where the spectrum comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// NIRUAUVI's shared service when it is installed, else CAVA.
    Auto,
    Niruauvi,
    Cava,
}

impl Source {
    /// `auto`, `niruauvi` or `cava`.
    pub fn parse(s: &str) -> Option<Source> {
        match s {
            "auto" => Some(Source::Auto),
            "niruauvi" => Some(Source::Niruauvi),
            "cava" => Some(Source::Cava),
            _ => None,
        }
    }
}

static SOURCE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Choose the source for every spectrum started from now on (the app's
/// `spectrum_source` setting). Default: [`Source::Auto`].
pub fn set_source(s: Source) {
    SOURCE.store(s as u8, Ordering::Relaxed);
}

pub fn source() -> Source {
    match SOURCE.load(Ordering::Relaxed) {
        1 => Source::Niruauvi,
        2 => Source::Cava,
        _ => Source::Auto,
    }
}

/// A running CAVA child (or a NIRUAUVI connection) and the latest complete
/// frame it produced.
struct Visualizer {
    /// The CAVA child; `None` for NIRUAUVI.
    child: Option<Child>,
    /// The NIRUAUVI socket, shut down to stop its reader.
    auvi_fd: Option<RawFd>,
    /// The NIRUAUVI reader has ended (the service went away).
    ended: Arc<AtomicBool>,
    latest: Arc<Mutex<Latest>>,
    stop: Arc<AtomicBool>,
    /// Set while the caller has stopped repainting for silence; the reader
    /// then signals `wake` on the first non-silent frame instead of on every
    /// frame.
    quiet: Arc<AtomicBool>,
    /// Set by the reader when it signals `wake`, cleared by the caller once
    /// it has drained it: at most one wake-up byte is ever pending.
    signalled: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    path: PathBuf,
    /// NIRUAUVI's recent frames on the audio time line (empty for CAVA).
    history: Arc<Mutex<History>>,
}

impl Visualizer {
    fn start(wake: Option<UnixStream>) -> Option<Self> {
        let auvi = match source() {
            Source::Cava => false,
            Source::Niruauvi => true,
            Source::Auto => niruauvi_core::client::available(),
        };
        if auvi {
            if let Some(v) = Self::start_auvi(wake.as_ref().and_then(|w| w.try_clone().ok())) {
                return Some(v);
            }
        }
        Self::start_cava(wake)
    }

    /// Frames from the NIRUAUVI service: 48 mono bands at [`AUVI_FPS`],
    /// already levelled (auto sensitivity, noise floor), kept with their
    /// capture times for [`History::at`]. The caller repaints on its own
    /// even clock, so while there is sound the reader only stores frames; it
    /// wakes the caller only for the first sound after a silence pause. In
    /// silence the service sends one silent frame and then nothing, so the
    /// reader sleeps.
    fn start_auvi(wake: Option<UnixStream>) -> Option<Self> {
        let hello = niruauvi_core::Hello {
            bands: BARS as u16,
            fps: AUVI_FPS,
            stereo: false,
            ..Default::default()
        };
        let mut client = niruauvi_core::Client::connect(&hello).ok()?;
        let fd = client.fd();
        let latest = Arc::new(Mutex::new(Latest::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let quiet = Arc::new(AtomicBool::new(false));
        let signalled = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        let history = Arc::new(Mutex::new(History::default()));
        let (l, st, q, sg, en, hi) = (
            Arc::clone(&latest),
            Arc::clone(&stop),
            Arc::clone(&quiet),
            Arc::clone(&signalled),
            Arc::clone(&ended),
            Arc::clone(&history),
        );
        let mut wake = wake;
        let reader = thread::Builder::new()
            .name("niru-auvi-reader".into())
            .spawn(move || {
                let mut frame = [0u16; BARS];
                let mut heights = [0f32; BARS];
                loop {
                    if st.load(Ordering::Relaxed) {
                        break;
                    }
                    // Blocks until a frame comes, the service leaves or the
                    // socket is shut down by Drop: no wake-up in silence.
                    let got = match client.wait(Duration::from_secs(3600)) {
                        Ok(Some(f)) => {
                            heights = [0.0; BARS];
                            for ((v, h), b) in
                                frame.iter_mut().zip(heights.iter_mut()).zip(f.channel(0))
                            {
                                *h = b.clamp(0.0, 1.0);
                                *v = (*h * 65535.0) as u16;
                            }
                            // The capture time is CLOCK_MONOTONIC, like
                            // Instant; a silent frame has none.
                            let captured = if f.silent { 0 } else { f.captured_ns };
                            let lag = (captured > 0)
                                .then(|| monotonic_ns().saturating_sub(captured))
                                .filter(|ns| *ns < 200_000_000)
                                .map(Duration::from_nanos);
                            Some((captured, lag))
                        }
                        Ok(None) => None,
                        Err(_) => break,
                    };
                    let Some((captured, lag)) = got else {
                        continue;
                    };
                    let now = Instant::now();
                    if let Ok(mut h) = hi.lock() {
                        h.push(now, captured, lag, heights);
                    }
                    if let Ok(mut g) = l.lock() {
                        g.bars.clear();
                        g.bars.extend_from_slice(&frame);
                        g.seq += 1;
                        g.at = Some(now);
                        g.scaled = true;
                    }
                    // Sound wakes the caller only out of a silence pause;
                    // while it plays, the caller's clock paints.
                    let signal = if silent_frame(&frame) {
                        false
                    } else {
                        q.swap(false, Ordering::AcqRel)
                    };
                    if signal && !sg.swap(true, Ordering::AcqRel) {
                        if let Some(w) = wake.as_mut() {
                            let _ = w.write(&[1]);
                        }
                    }
                }
                en.store(true, Ordering::Release);
                if let Some(w) = wake.as_mut() {
                    let _ = w.write(&[1]);
                }
            })
            .ok()?;
        Some(Self {
            child: None,
            auvi_fd: Some(fd),
            ended,
            latest,
            stop,
            quiet,
            signalled,
            reader: Some(reader),
            path: PathBuf::new(),
            history,
        })
    }

    fn start_cava(wake: Option<UnixStream>) -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "niru-cava-{}-{}-{stamp}.conf",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, CAVA_CONFIG).ok()?;
        let mut command = Command::new("cava");
        command
            .arg("-p")
            .arg(&path)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Stop CAVA if this process dies without dropping the visualizer
        // (killed, or `process::exit`). With `sleep_timer` a silent CAVA no
        // longer writes, so it would not die of SIGPIPE and could linger.
        // SAFETY: prctl is async-signal-safe and touches no Rust state.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM, 0, 0, 0);
                Ok(())
            });
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(_) => {
                let _ = fs::remove_file(&path);
                return None;
            }
        };
        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&path);
            return None;
        };
        let latest = Arc::new(Mutex::new(Latest::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let quiet = Arc::new(AtomicBool::new(false));
        let signalled = Arc::new(AtomicBool::new(false));
        let thread_signalled = Arc::clone(&signalled);
        let thread_latest = Arc::clone(&latest);
        let thread_stop = Arc::clone(&stop);
        let thread_quiet = Arc::clone(&quiet);
        let mut wake = wake;
        let config = path.clone();
        let reader = thread::Builder::new()
            .name("niru-cava-reader".into())
            .spawn(move || {
                let mut bytes = [0u8; BARS * 2];
                let mut frame = [0u16; BARS];
                let mut config = Some(config);
                loop {
                    if thread_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if stdout.read_exact(&mut bytes).is_err() {
                        break;
                    }
                    // CAVA has read its config once it produces a frame; remove
                    // it now, so not even a killed lock leaves it behind.
                    if let Some(config) = config.take() {
                        let _ = fs::remove_file(config);
                    }
                    // CAVA writes 16-bit values in native byte order.
                    for (value, pair) in frame.iter_mut().zip(bytes.chunks_exact(2)) {
                        *value = u16::from_ne_bytes([pair[0], pair[1]]);
                    }
                    if let Ok(mut guard) = thread_latest.lock() {
                        guard.bars.clear();
                        guard.bars.extend_from_slice(&frame);
                        guard.seq += 1;
                        guard.at = Some(Instant::now());
                    }
                    // Every frame is painted when it arrives, so each one is
                    // shown exactly once; during a silence pause only sound
                    // wakes the caller.
                    let signal = if silent_frame(&frame) {
                        !thread_quiet.load(Ordering::Acquire)
                    } else {
                        thread_quiet.store(false, Ordering::Release);
                        true
                    };
                    if signal && !thread_signalled.swap(true, Ordering::AcqRel) {
                        if let Some(wake) = wake.as_mut() {
                            let _ = wake.write(&[1]);
                        }
                    }
                }
            })
            .ok();
        if reader.is_none() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&path);
            return None;
        }
        Some(Self {
            child: Some(child),
            auvi_fd: None,
            ended: Arc::new(AtomicBool::new(false)),
            latest,
            stop,
            quiet,
            signalled,
            reader,
            path,
            history: Arc::new(Mutex::new(History::default())),
        })
    }

    fn is_running(&mut self) -> bool {
        if self.stop.load(Ordering::Relaxed) || self.ended.load(Ordering::Acquire) {
            return false;
        }
        match self.child.as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(None)),
            None => true,
        }
    }

    fn latest(&self) -> Latest {
        self.latest
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// NIRUAUVI frames come with capture times and are painted on the
    /// caller's clock; CAVA frames are painted as they arrive.
    fn paced(&self) -> bool {
        self.auvi_fd.is_some()
    }

    /// The frames' heights at audio time `t` and the newest frame's lag and
    /// capture time.
    fn heights_at(&self, t: Instant, out: &mut [f32; BARS]) -> Option<(Option<Duration>, Instant)> {
        let h = self.history.lock().ok()?;
        let newest = h.newest()?;
        let info = (newest.lag, newest.at);
        h.at(t, out).then_some(info)
    }
}

impl Drop for Visualizer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(c) = self.child.as_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(fd) = self.auvi_fd {
            // Wakes the reader's poll; the reader owns and closes the socket.
            // SAFETY: shutdown on a descriptor the reader keeps open.
            unsafe { libc::shutdown(fd, libc::SHUT_RDWR) };
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if self.child.is_some() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// CAVA plus a short attack/release filter, so pauses and beats do not make the
/// bars jump between adjacent frames.
pub struct Cava {
    visualizer: Option<Visualizer>,
    spectrum: Spectrum,
    last: Instant,
    next_retry: Instant,
    gate: PowerGate,
    /// Read end of the reader's silence wake-up; the write end is cloned
    /// into each reader thread.
    wake: Option<(UnixStream, UnixStream)>,
    trace: Option<Trace>,
    /// The sequence number and arrival of the raw frame shown last.
    shown_seq: u64,
    shown_at: Option<Instant>,
    /// NIRUAUVI: the motion, the presentation delay, the next repaint on
    /// the even clock, and whether the picture has stopped moving with no
    /// newer frame to show.
    glide: Glide,
    delay: Delay,
    due: Option<Instant>,
    still: bool,
    heights: [f32; BARS],
    /// The shown bars are the glide's (NIRUAUVI), not the CAVA easing's.
    glide_shown: bool,
}

impl Default for Cava {
    fn default() -> Self {
        Self::new()
    }
}

impl Cava {
    pub fn new() -> Self {
        let now = Instant::now();
        let wake = UnixStream::pair().ok().and_then(|(read, write)| {
            read.set_nonblocking(true).ok()?;
            write.set_nonblocking(true).ok()?;
            Some((read, write))
        });
        let visualizer = Visualizer::start(Self::writer(&wake));
        Self {
            visualizer,
            spectrum: Spectrum::new(),
            last: now,
            next_retry: now + Duration::from_secs(2),
            gate: PowerGate::new(),
            wake,
            trace: Trace::from_env(),
            shown_seq: 0,
            shown_at: None,
            glide: Glide::new(smoothing().motion()),
            delay: Delay::new(),
            due: None,
            still: false,
            heights: [0.0; BARS],
            glide_shown: false,
        }
    }

    fn writer(wake: &Option<(UnixStream, UnixStream)>) -> Option<UnixStream> {
        wake.as_ref().and_then(|(_, write)| write.try_clone().ok())
    }

    /// True while the spectrum should be repainted with every CAVA frame: a
    /// CAVA child is believed to be running, the display is on and there is
    /// sound.
    pub fn animating(&self) -> bool {
        self.visualizer.is_some() && self.gate.activity() == Activity::Live
    }

    /// When the spectrum needs its next repaint while [`Cava::animating`].
    /// NIRUAUVI: on an even [`AUVI_FRAME`] clock while the bars move, else
    /// [`STALL_AFTER`] after the last repaint (new sound wakes the caller
    /// through [`Cava::wake_fd`]). CAVA: now when a raw frame has arrived
    /// that is not shown yet, otherwise [`STALL_AFTER`] after the last
    /// repaint (CAVA has stopped writing).
    pub fn next_frame(&self) -> Instant {
        match self.visualizer.as_ref() {
            Some(v) if v.paced() => {
                if self.still {
                    self.last + STALL_AFTER
                } else {
                    self.due.unwrap_or(self.last)
                }
            }
            v => {
                let latest = v.map_or(0, |v| v.latest().seq);
                next_frame(self.last, self.shown_seq, latest)
            }
        }
    }

    /// The descriptor to wait on while the display is on: readable when a
    /// new frame arrives, and during a silence pause on the first non-silent
    /// one only.
    pub fn wake_fd(&self) -> Option<RawFd> {
        if self.gate.activity() == Activity::DisplayOff {
            return None;
        }
        self.wake.as_ref().map(|(read, _)| read.as_raw_fd())
    }

    /// Consume a wake-up from the reader; sound after a silence pause
    /// resumes the repaint.
    pub fn woke(&mut self) {
        if let Some((read, _)) = self.wake.as_mut() {
            let mut buf = [0u8; 16];
            while matches!(read.read(&mut buf), Ok(n) if n > 0) {}
        }
        // Drained first: a frame stored after this signals again, and one
        // stored before it is read by the repaint that follows.
        let sound = self.visualizer.as_ref().is_some_and(|visualizer| {
            visualizer.signalled.store(false, Ordering::Release);
            !silent_frame(&visualizer.latest().bars)
        });
        if sound {
            let now = Instant::now();
            self.gate.sample(false, now);
            // Back on the even clock from this moment.
            if self.still {
                self.still = false;
                self.due = Some(now);
            }
        }
    }

    /// Follow the display power state. Off stops and reaps the CAVA child;
    /// on starts it again immediately.
    pub fn set_display(&mut self, on: bool) {
        if !self.gate.display(on) {
            return;
        }
        if on {
            self.last = Instant::now();
            if self.visualizer.is_none() {
                self.visualizer = Visualizer::start(Self::writer(&self.wake));
                self.next_retry = Instant::now() + Duration::from_secs(2);
            }
        } else {
            // Drop kills and reaps the child and joins the reader.
            self.visualizer = None;
        }
        self.spectrum.flat();
        self.glide.flat();
        self.still = false;
        self.due = None;
    }

    /// Latest smoothed bar heights in the range 0.0..=1.0. Flat while paused.
    pub fn values(&mut self) -> &[f32] {
        let now = Instant::now();
        if self.gate.activity() == Activity::DisplayOff {
            self.last = now;
            self.spectrum.flat();
            self.glide.flat();
            return self.traced(now, 'O');
        }
        self.maintain(now);
        let latest = self
            .visualizer
            .as_ref()
            .map(Visualizer::latest)
            .unwrap_or_default();
        self.shown_seq = latest.seq;
        self.shown_at = latest.at;
        self.glide_shown = latest.scaled;
        let raw = latest.bars;
        if self.gate.sample(silent_frame(&raw), now) && self.gate.activity() == Activity::Silent {
            if let Some(visualizer) = self.visualizer.as_ref() {
                visualizer.quiet.store(true, Ordering::Release);
                // A sample that arrived between the read above and the flag
                // would otherwise be missed until the next one.
                if !silent_frame(&visualizer.latest().bars) {
                    self.gate.sample(false, now);
                    visualizer.quiet.store(false, Ordering::Release);
                }
            }
        }
        let dt = now
            .saturating_duration_since(self.last)
            .as_secs_f32()
            .clamp(0.0, 0.2);
        self.last = now;
        if self.gate.activity() == Activity::Silent {
            // The release has already brought every bar down during the
            // silence window, so this flat frame is not a visible step.
            self.spectrum.flat();
            self.glide.flat();
            self.still = false;
            self.due = None;
            return self.traced(now, 'S');
        }
        if latest.scaled {
            return self.glided(now, dt);
        }
        self.spectrum.frame(&raw, dt);
        self.traced(now, 'L')
    }

    /// The NIRUAUVI picture at `now`: the frames' heights one presentation
    /// delay ago, interpolated on the audio time line, moved by the glide.
    fn glided(&mut self, now: Instant, dt: f32) -> &[f32] {
        self.glide.set_motion(smoothing().motion());
        let delay = self.delay.get();
        let target = now.checked_sub(delay).unwrap_or(now);
        let mut heights = self.heights;
        let newest = self
            .visualizer
            .as_ref()
            .and_then(|v| v.heights_at(target, &mut heights));
        self.heights = heights;
        let still = self.glide.step(&self.heights, dt);
        if let Some((lag, _)) = newest {
            self.delay.update(lag, dt);
        }
        // Caught up with the newest frame and nothing moves: wait for sound.
        let caught_up = newest.is_none_or(|(_, at)| target >= at);
        self.still = still && caught_up;
        if let Some(v) = self.visualizer.as_ref() {
            // While still, the reader wakes the caller on the next sound.
            v.quiet.store(self.still, Ordering::Release);
            if self.still && !silent_frame(&v.latest().bars) && v.latest().seq != self.shown_seq {
                // A frame came between the read and the flag.
                self.still = false;
                v.quiet.store(false, Ordering::Release);
            }
        }
        self.due = Some(next_due(self.due, now));
        self.traced(now, 'L')
    }

    /// The shown bars, written to the `NIRU_CAVA_TRACE` file when set.
    fn traced(&mut self, now: Instant, state: char) -> &[f32] {
        let shown = if self.glide_shown {
            self.glide.shown()
        } else {
            self.spectrum.shown()
        };
        if let Some(trace) = self.trace.as_mut() {
            let age = self.shown_at.map(|at| now.saturating_duration_since(at));
            trace.frame(now, state, self.shown_seq, age, shown);
        }
        shown
    }

    fn maintain(&mut self, now: Instant) {
        if let Some(visualizer) = self.visualizer.as_mut() {
            if !visualizer.is_running() {
                self.visualizer = None;
                self.next_retry = now + Duration::from_secs(2);
            }
        }
        if self.visualizer.is_none() && now >= self.next_retry {
            self.visualizer = Visualizer::start(Self::writer(&self.wake));
            self.next_retry = now + Duration::from_secs(2);
        }
    }
}

/// Optional per-frame record of the shown bar heights, for measuring motion
/// and frame pacing: `NIRU_CAVA_TRACE=/path` appends one line per frame with
/// the milliseconds since start, the activity (`L`ive, `S`ilent, display
/// `O`ff), the sequence number of the raw CAVA frame shown (repeated and
/// skipped frames show as equal or jumping numbers), how many milliseconds
/// ago that frame arrived (`-` before the first) and the 48 heights. It holds
/// nothing but those numbers.
struct Trace {
    out: io::BufWriter<fs::File>,
    start: Instant,
}

impl Trace {
    fn from_env() -> Option<Self> {
        use std::os::unix::fs::OpenOptionsExt;
        let path = std::env::var_os("NIRU_CAVA_TRACE").filter(|p| !p.is_empty())?;
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)
            .ok()?;
        let start = Instant::now();
        let mut out = io::BufWriter::new(file);
        // CLOCK_MONOTONIC at `start` (what `Instant` reads on Linux), so a
        // trace can be lined up with an audio test signal's onsets.
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: clock_gettime writes the timespec it is given.
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
        let ns = ts.tv_sec as i128 * 1_000_000_000 + ts.tv_nsec as i128;
        let _ = writeln!(out, "# monotonic_ns {ns}");
        Some(Self { out, start })
    }

    fn frame(&mut self, now: Instant, state: char, seq: u64, age: Option<Duration>, shown: &[f32]) {
        let ms = now.saturating_duration_since(self.start).as_secs_f64() * 1000.0;
        let age = age.map_or_else(
            || "-".to_string(),
            |age| format!("{:.3}", age.as_secs_f64() * 1000.0),
        );
        let mut line = format!("{ms:.3} {state} {seq} {age}");
        for value in shown {
            line.push_str(&format!(" {value:.4}"));
        }
        line.push('\n');
        let _ = self.out.write_all(line.as_bytes());
        let _ = self.out.flush();
    }
}

/// The shown bar heights: the [`Gain`]-normalized CAVA levels eased with a
/// fast attack and a slower release. Free of I/O so that it can be tested.
///
/// Every change of the shown bars, including the first frame after a
/// silence pause or a display wake-up, goes through the same easing, so the
/// bars always rise from where they were instead of snapping to a frame.
#[derive(Debug)]
pub struct Spectrum {
    shown: Vec<f32>,
    gain: Gain,
    /// Set by a flat (paused) frame: the next frame eases over one nominal
    /// frame interval, whatever time passed during the pause.
    resume: bool,
}

impl Default for Spectrum {
    fn default() -> Self {
        Self::new()
    }
}

impl Spectrum {
    /// The nominal frame interval (CAVA and the repaint run at 30 fps).
    pub const FRAME: f32 = 1.0 / 30.0;
    /// Attack and release time constants, in seconds: the NIRUAMP envelope.
    const ATTACK: f32 = 0.045;
    const RELEASE: f32 = 0.14;

    pub fn new() -> Self {
        Self {
            shown: vec![0.0; BARS],
            gain: Gain::new(),
            resume: true,
        }
    }

    pub fn shown(&self) -> &[f32] {
        &self.shown
    }

    /// A paused frame: every bar flat. The level reference is kept.
    pub fn flat(&mut self) -> &[f32] {
        self.shown.iter_mut().for_each(|v| *v = 0.0);
        self.resume = true;
        &self.shown
    }

    /// Ease towards one raw CAVA frame that arrived `dt` seconds after the
    /// last one.
    pub fn frame(&mut self, raw: &[u16], dt: f32) -> &[f32] {
        let dt = if self.resume { Self::FRAME } else { dt };
        let targets = self.gain.targets(raw, dt);
        self.ease(&targets, dt)
    }

    /// Ease towards one NIRUAUVI frame: display heights already levelled by
    /// the service (0..65535 = 0..1), so no [`Gain`].
    pub fn frame_scaled(&mut self, heights: &[u16], dt: f32) -> &[f32] {
        let targets: Vec<f32> = heights.iter().map(|v| f32::from(*v) / 65535.0).collect();
        self.ease(&targets, dt)
    }

    fn ease(&mut self, targets: &[f32], dt: f32) -> &[f32] {
        let dt = if std::mem::take(&mut self.resume) {
            Self::FRAME
        } else {
            dt
        };
        // Same attack/release envelope as NIRUAMP: fast up, slower down, at
        // the same 30 fps sampling interval.
        let attack = 1.0 - (-dt / Self::ATTACK).exp();
        let release = 1.0 - (-dt / Self::RELEASE).exp();
        for (index, shown) in self.shown.iter_mut().enumerate() {
            let target = targets.get(index).copied().unwrap_or(0.0);
            let factor = if target >= *shown { attack } else { release };
            *shown += (target - *shown) * factor;
            if *shown < 0.002 {
                *shown = 0.0;
            }
        }
        &self.shown
    }
}

/// Raw 16-bit bars below this are noise, not sound (about -66 dB). An idle
/// stream measured 4 at most; quiet music is in the hundreds.
const SILENCE_FLOOR: u16 = 32;

/// A frame with every bar below the noise floor.
fn silent_frame(frame: &[u16]) -> bool {
    frame.iter().all(|value| *value < SILENCE_FLOOR)
}

/// Level normalization in place of CAVA's `autosens`.
///
/// With `autosens` CAVA raises its gain without limit during silence until
/// the noise of an idle stream fills the panel, so "no audio" looked like
/// sound and the spectrum never paused. CAVA now runs at a fixed sensitivity
/// and this scales the bars instead: the loudest recent bar is shown where
/// `autosens` put it (about 85 % before the 0.62 curve), the reference decays slowly
/// so quiet passages grow, and the gain is capped so that anything below the
/// noise floor stays flat.
///
/// Two details keep the motion continuous. A soft knee above the noise floor
/// lets a bar grow from zero instead of appearing at a few percent of the
/// panel. And the reference only decays while there is sound: silence keeps
/// the level of the last music, and a fresh start uses a typical music
/// level, so the first frames after a pause are not drawn at full gain.
#[derive(Debug)]
pub struct Gain {
    peak: f32,
}

impl Default for Gain {
    fn default() -> Self {
        Self::new()
    }
}

impl Gain {
    /// The smallest reference, which caps the gain.
    const PEAK_MIN: f32 = 400.0;
    /// The reference before any sound: a quiet music level, about -24 dB.
    const PEAK_START: f32 = 4000.0;
    /// Where the loudest recent bar is drawn.
    const HEADROOM: f32 = 0.85;
    /// Time constant of the reference's decay, in seconds.
    const DECAY: f32 = 4.0;
    /// Width of the soft knee above [`SILENCE_FLOOR`], in raw units: a bar
    /// reaches its full curve at four times the floor.
    const KNEE: f32 = 3.0 * SILENCE_FLOOR as f32;

    pub fn new() -> Self {
        Self {
            peak: Self::PEAK_START,
        }
    }

    /// Bar heights in 0.0..=1.0 for one raw frame, `dt` seconds after the last.
    pub fn targets(&mut self, raw: &[u16], dt: f32) -> Vec<f32> {
        let max = raw.iter().copied().max().map(f32::from).unwrap_or(0.0);
        self.peak = if max > self.peak {
            max
        } else if max < f32::from(SILENCE_FLOOR) {
            // Silence says nothing about how loud the next sound will be.
            self.peak
        } else {
            (self.peak * (-dt / Self::DECAY).exp()).max(Self::PEAK_MIN)
        };
        raw.iter().map(|value| self.level(*value)).collect()
    }

    /// One bar: the 0.62 curve of the normalized level, faded in by a
    /// smoothstep over the knee so it is continuous (and flat) at the floor.
    fn level(&self, value: u16) -> f32 {
        if value < SILENCE_FLOOR {
            return 0.0;
        }
        let curve = (f32::from(value) * Self::HEADROOM / self.peak)
            .min(1.0)
            .powf(0.62);
        let knee = (f32::from(value - SILENCE_FLOOR) / Self::KNEE).min(1.0);
        curve * knee * knee * (3.0 - 2.0 * knee)
    }
}

/// With no new CAVA frame for this long the spectrum is repainted anyway, so
/// the silence window and a dead child are still noticed.
pub const STALL_AFTER: Duration = Duration::from_millis(100);

/// The repaint cadence, free of I/O so that it can be tested: a frame is
/// due at once when CAVA's latest frame (`latest`, counted from 1) is not the
/// one shown last, else [`STALL_AFTER`] after the last repaint at `last`.
/// Painting on arrival instead of on a timer of its own shows every frame
/// exactly once: CAVA's 30 fps clock (29.8 frames a second measured) and a
/// separate 30.000 fps timer drift apart, and the timer then repeats a frame
/// every second or so and delays the rest by up to a frame.
pub fn next_frame(last: Instant, shown: u64, latest: u64) -> Instant {
    // 0 is a child that has not written yet, never a new frame.
    if latest != shown && latest != 0 {
        last
    } else {
        last + STALL_AFTER
    }
}

/// The even repaint clock of the NIRUAUVI spectrum: one [`AUVI_FRAME`]
/// after the last due time. A repaint before that (a full frame for some
/// other reason) keeps the clock; one that fell a whole interval behind
/// starts it again from now.
pub fn next_due(due: Option<Instant>, now: Instant) -> Instant {
    match due {
        Some(due) if due > now + Duration::from_millis(2) => due,
        Some(due) if due + AUVI_FRAME > now => due + AUVI_FRAME,
        _ => now + AUVI_FRAME,
    }
}

/// How long every bar must stay silent before the repaint stops.
pub const SILENCE_AFTER: Duration = Duration::from_secs(2);
/// The DPMS state is polled at most this often when the server cannot send
/// DPMS events.
pub const DPMS_POLL: Duration = Duration::from_secs(2);

/// What the spectrum is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    /// Sound and a lit display: repaint with every CAVA frame (30 fps).
    Live,
    /// The display is on but there has been no sound for [`SILENCE_AFTER`]:
    /// one flat frame, then no repaints until a non-silent sample.
    Silent,
    /// DPMS is not `On`: CAVA is stopped and one static frame is shown.
    DisplayOff,
}

/// The pause state machine, free of I/O so that it can be tested.
#[derive(Debug)]
pub struct PowerGate {
    display_on: bool,
    silent: bool,
    silent_since: Option<Instant>,
}

impl Default for PowerGate {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerGate {
    pub fn new() -> Self {
        Self {
            display_on: true,
            silent: false,
            silent_since: None,
        }
    }

    pub fn activity(&self) -> Activity {
        if !self.display_on {
            Activity::DisplayOff
        } else if self.silent {
            Activity::Silent
        } else {
            Activity::Live
        }
    }

    /// Record the display power state. Returns true when it changed. Turning
    /// the display on starts a fresh silence window.
    pub fn display(&mut self, on: bool) -> bool {
        if on == self.display_on {
            return false;
        }
        self.display_on = on;
        self.silent = false;
        self.silent_since = None;
        true
    }

    /// Record whether the latest sample was silent. Returns true when the
    /// activity changed between `Live` and `Silent`.
    pub fn sample(&mut self, silent: bool, now: Instant) -> bool {
        if !self.display_on {
            return false;
        }
        if !silent {
            self.silent_since = None;
            return std::mem::replace(&mut self.silent, false);
        }
        let since = *self.silent_since.get_or_insert(now);
        if !self.silent && now.saturating_duration_since(since) >= SILENCE_AFTER {
            self.silent = true;
            return true;
        }
        false
    }
}

/// Watches the display power (DPMS) state.
///
/// DPMS 1.2 servers send `DPMSInfoNotify`; older servers are polled with
/// `DPMSInfo`, at most every [`DPMS_POLL`] and immediately on input (input is
/// what wakes a display). A server without DPMS counts as always on.
pub struct DisplayPower {
    available: bool,
    events: bool,
    on: bool,
    next_poll: Instant,
    last_input_check: Option<Instant>,
}

impl DisplayPower {
    pub fn new<C: RequestConnection>(c: &C) -> Self {
        let version = c
            .dpms_get_version(1, 2)
            .ok()
            .and_then(|cookie| cookie.reply().ok());
        let available = version.is_some();
        let events = version
            .as_ref()
            .is_some_and(|v| (v.server_major_version, v.server_minor_version) >= (1, 2))
            && c.dpms_select_input(dpms::EventMask::INFO_NOTIFY)
                .ok()
                .and_then(|cookie| cookie.check().ok())
                .is_some();
        let mut power = Self {
            available,
            events,
            on: true,
            next_poll: Instant::now() + DPMS_POLL,
            last_input_check: None,
        };
        if available {
            power.on = Self::query(c).unwrap_or(true);
        }
        power
    }

    /// How the state is followed; for the diagnostic log.
    pub fn mode(&self) -> &'static str {
        match (self.available, self.events) {
            (false, _) => "no DPMS",
            (true, true) => "DPMS events",
            (true, false) => "DPMS polling",
        }
    }

    pub fn on(&self) -> bool {
        self.on
    }

    fn query<C: RequestConnection>(c: &C) -> Option<bool> {
        let info = c.dpms_info().ok()?.reply().ok()?;
        Some(!info.state || info.power_level == dpms::DPMSMode::ON)
    }

    fn set(&mut self, on: Option<bool>) -> Option<bool> {
        let on = on?;
        (on != std::mem::replace(&mut self.on, on)).then_some(on)
    }

    /// A DPMS event; returns the new state when it changed.
    pub fn event(&mut self, event: &Event) -> Option<bool> {
        match event {
            Event::DpmsInfoNotify(e) => {
                self.set(Some(!e.state || e.power_level == dpms::DPMSMode::ON))
            }
            _ => None,
        }
    }

    /// Poll when due (servers without events); returns a changed state.
    pub fn poll<C: RequestConnection>(&mut self, c: &C, now: Instant) -> Option<bool> {
        if !self.available || self.events || now < self.next_poll {
            return None;
        }
        self.next_poll = now + DPMS_POLL;
        self.set(Self::query(c))
    }

    /// Input arrived. While the display is off, check at once (at most every
    /// 250 ms), so the spectrum is back within a second of waking.
    pub fn input<C: RequestConnection>(&mut self, c: &C, now: Instant) -> Option<bool> {
        if !self.available || self.on {
            return None;
        }
        if self
            .last_input_check
            .is_some_and(|last| now.saturating_duration_since(last) < Duration::from_millis(250))
        {
            return None;
        }
        self.last_input_check = Some(now);
        self.set(Self::query(c))
    }

    /// When the next poll is due, for the event loop's timeout.
    pub fn deadline(&self) -> Option<Instant> {
        (self.available && !self.events).then_some(self.next_poll)
    }
}

fn split(colour: u32) -> (u32, u32, u32) {
    ((colour >> 16) & 255, (colour >> 8) & 255, colour & 255)
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let (ar, ag, ab) = split(a);
    let (br, bg, bb) = split(b);
    let channel =
        |a: u32, b: u32| (f32::from(a as u8) * (1.0 - t) + f32::from(b as u8) * t).round() as u32;
    (channel(ar, br) << 16) | (channel(ag, bg) << 8) | channel(ab, bb)
}

/// Lift a theme colour towards white by `t`, independent of hue. This is the
/// same peak/glow derivation NIRUAMP uses for its visualizer.
fn lighten(colour: u32, t: f32) -> u32 {
    mix(colour, 0xffffff, t)
}

/// Keep the visualizer recognisably part of the current NIRUX theme: dim low
/// bars, focus-coloured mid bars, and a light focus peak for loud bars.
/// The tiers meet in short blends (0.04 either side of 0.45 and 0.82), so a
/// bar that hovers at a tier's edge changes its colour a little instead of
/// flickering between two.
fn bar_colour(pal: &Palette, value: f32) -> u32 {
    const BLEND: f32 = 0.04;
    let led = lighten(pal.focus, 0.30);
    let led_dim = mix(led, mix(pal.background, pal.foreground, 0.065), 0.80);
    let peak = lighten(pal.focus, 0.55);
    let edge = |at: f32| ((value - (at - BLEND)) / (2.0 * BLEND)).clamp(0.0, 1.0);
    if value >= 0.82 - BLEND {
        mix(pal.focus, peak, edge(0.82))
    } else if value > 0.45 - BLEND {
        mix(led_dim, pal.focus, edge(0.45))
    } else {
        led_dim
    }
}

/// Paint one spectrum panel into the screen's backing pixmap.
///
/// The panel is painted up to 60 times a second, so the picture is built
/// in a buffer kept between calls, a row at a time, and handed to the X
/// server in the server's byte order without a per-pixel conversion.
pub fn paint(
    surface: &impl Surface,
    pal: &Palette,
    x: i16,
    y: i16,
    width: u16,
    height: u16,
    values: &[f32],
) -> super::Result<()> {
    thread_local! {
        static PIXELS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let w = usize::from(width);
    let h = usize::from(height);
    if w == 0 || h == 0 {
        return Ok(());
    }
    let order = surface.conn().setup().image_byte_order;
    // Pixels as the server reads them: swapped once here when its byte
    // order is not ours, so the buffer can go out as it is.
    let native = if cfg!(target_endian = "little") {
        ImageOrder::LSB_FIRST
    } else {
        ImageOrder::MSB_FIRST
    };
    let px = |c: u32| if order == native { c } else { c.swap_bytes() };
    PIXELS.with(|cell| {
        let mut pixels = cell.borrow_mut();
        pixels.clear();
        pixels.resize(w * h, px(pal.background));
        draw_panel(&mut pixels, w, h, pal, values, px);
        // SAFETY: u32 has no padding and u8 no alignment requirement; the
        // slice covers exactly the vector's initialised pixels.
        let bytes =
            unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), pixels.len() * 4) };
        surface.conn().put_image(
            ImageFormat::Z_PIXMAP,
            surface.back(),
            surface.gc(),
            width,
            height,
            x,
            y,
            0,
            surface.depth(),
            bytes,
        )?;
        Ok(())
    })
}

/// The panel's pixels (background already filled): guides, baseline and
/// bars. `px` puts a colour in the server's byte order.
fn draw_panel(
    pixels: &mut [u32],
    w: usize,
    h: usize,
    pal: &Palette,
    values: &[f32],
    px: impl Fn(u32) -> u32,
) {
    // Faint horizontal guides keep the panel readable even during silence.
    let guide = px(mix(pal.border, pal.background, 0.60));
    for numerator in 1..=3 {
        let row = h * numerator / 4;
        if row < h {
            pixels[row * w..(row + 1) * w].fill(guide);
        }
    }
    pixels[(h - 1) * w..].fill(px(mix(pal.focus, pal.background, 0.35)));

    let count = values.len();
    if count == 0 {
        return;
    }
    let gap = if w >= 600 { 2 } else { 1 };
    let usable = w.saturating_sub(gap * count.saturating_sub(1));
    let bar_width = (usable / count).max(1);
    let used = bar_width * count + gap * count.saturating_sub(1);
    let start = (w.saturating_sub(used)) / 2;
    let max_bar = h.saturating_sub(4).max(1);
    let cap = px(lighten(pal.focus, 0.20));
    for (index, &value) in values.iter().enumerate() {
        let value = value.clamp(0.0, 1.0);
        if value <= 0.001 {
            continue;
        }
        let bar_height = ((value * max_bar as f32).round() as usize).clamp(1, max_bar);
        let left = start + index * (bar_width + gap);
        let right = (left + bar_width).min(w);
        if left >= right {
            continue;
        }
        let top = h - 2 - bar_height;
        let colour = px(bar_colour(pal, value));
        for row in top..h - 2 {
            let line = &mut pixels[row * w + left..row * w + right];
            // Rounded shoulders: the two top rows skip their corners.
            if bar_height > 4 && row < top + 2 {
                let n = line.len();
                if n > 2 {
                    line[1..n - 1].fill(colour);
                }
            } else {
                line.fill(colour);
            }
        }
        if value > 0.18 {
            pixels[top * w + left..top * w + right].fill(cap);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_pauses_after_the_window_and_sound_resumes() {
        let start = Instant::now();
        let mut gate = PowerGate::new();
        assert_eq!(gate.activity(), Activity::Live);
        assert!(!gate.sample(true, start));
        assert!(!gate.sample(true, start + Duration::from_millis(1900)));
        assert_eq!(gate.activity(), Activity::Live);
        assert!(gate.sample(true, start + SILENCE_AFTER));
        assert_eq!(gate.activity(), Activity::Silent);
        assert!(gate.sample(false, start + Duration::from_secs(5)));
        assert_eq!(gate.activity(), Activity::Live);
    }

    #[test]
    fn a_single_sound_sample_restarts_the_silence_window() {
        let start = Instant::now();
        let mut gate = PowerGate::new();
        gate.sample(true, start);
        gate.sample(false, start + Duration::from_millis(1500));
        assert!(!gate.sample(true, start + Duration::from_millis(2500)));
        assert_eq!(gate.activity(), Activity::Live);
        assert!(gate.sample(true, start + Duration::from_millis(4500)));
    }

    #[test]
    fn display_off_wins_and_on_starts_fresh() {
        let start = Instant::now();
        let mut gate = PowerGate::new();
        gate.sample(true, start);
        gate.sample(true, start + SILENCE_AFTER);
        assert_eq!(gate.activity(), Activity::Silent);
        assert!(gate.display(false));
        assert!(!gate.display(false));
        assert_eq!(gate.activity(), Activity::DisplayOff);
        // Samples while off change nothing.
        assert!(!gate.sample(false, start + Duration::from_secs(3)));
        assert_eq!(gate.activity(), Activity::DisplayOff);
        assert!(gate.display(true));
        assert_eq!(gate.activity(), Activity::Live);
    }

    #[test]
    fn a_new_frame_is_due_at_once_and_a_stall_falls_back_to_a_timer() {
        let last = Instant::now();
        // A frame that is not shown yet is due now (or already overdue).
        assert_eq!(next_frame(last, 4, 5), last);
        assert_eq!(next_frame(last, 4, 7), last);
        // A restarted child counts from 1 again: still a new frame.
        assert_eq!(next_frame(last, 812, 1), last);
        assert_eq!(next_frame(last, 812, 0), last + STALL_AFTER);
        // Nothing new: wait, but not forever.
        assert_eq!(next_frame(last, 5, 5), last + STALL_AFTER);
        assert_eq!(next_frame(last, 0, 0), last + STALL_AFTER);
        assert!(STALL_AFTER > Duration::from_millis(66));
    }

    /// CAVA at 29.8 frames a second against a 30.000 fps timer: the timer
    /// repeats frames; painting on arrival shows each one exactly once.
    #[test]
    fn painting_on_arrival_never_repeats_or_skips_a_frame() {
        let start = Instant::now();
        let arrivals: Vec<Instant> = (1..=300u32)
            .map(|n| start + Duration::from_secs_f64(f64::from(n) / 29.8))
            .collect();
        let latest_at = |t: Instant| arrivals.iter().filter(|a| **a <= t).count() as u64;
        // The old independent timer.
        let mut repeats = 0;
        let mut shown = 0;
        let mut t = start + Duration::from_millis(5);
        while t < *arrivals.last().unwrap() {
            let latest = latest_at(t);
            repeats += u32::from(latest == shown);
            shown = latest;
            t += Duration::from_micros(33_333);
        }
        assert!(repeats >= 1, "the beat repeats frames");
        // Paint on arrival: the loop wakes for each frame.
        let mut shown = 0;
        let mut last = start;
        let mut painted = Vec::new();
        for at in &arrivals {
            let latest = latest_at(*at);
            if next_frame(last, shown, latest) <= *at {
                shown = latest;
                last = *at;
                painted.push(shown);
            }
        }
        assert_eq!(painted, (1..=300).collect::<Vec<u64>>());
    }

    fn frame(v: f32) -> [f32; BARS] {
        [v; BARS]
    }

    #[test]
    fn smoothing_parses_and_defaults_to_calm() {
        assert_eq!(Smoothing::parse("calm"), Some(Smoothing::Calm));
        assert_eq!(Smoothing::parse(" Balanced "), Some(Smoothing::Balanced));
        assert_eq!(Smoothing::parse("DIRECT"), Some(Smoothing::Direct));
        assert_eq!(Smoothing::parse("smooth"), None);
        for s in [Smoothing::Calm, Smoothing::Balanced, Smoothing::Direct] {
            assert_eq!(Smoothing::parse(s.as_str()), Some(s));
        }
        assert_eq!(smoothing(), Smoothing::Calm);
    }

    /// The sound server hands over audio in blocks: some frames carry no
    /// new audio and the next one twice as much. On the audio time line the
    /// duplicate disappears and the picture moves evenly.
    #[test]
    fn history_interpolates_on_capture_time_and_drops_duplicates() {
        let t0 = Instant::now();
        let ms = |n: u64| Duration::from_millis(n);
        let mut h = History::default();
        // Captured at 0, 0 (no new audio), 33, 50 ms.
        h.push(t0 + ms(2), 1_000, Some(ms(2)), frame(0.0));
        h.push(t0 + ms(18), 1_000, Some(ms(18)), frame(0.1));
        h.push(t0 + ms(34), 34_001_000, Some(ms(1)), frame(0.6));
        h.push(t0 + ms(51), 51_001_000, Some(ms(1)), frame(0.8));
        assert_eq!(h.frames.len(), 3, "the duplicate replaced its twin");
        let mut out = [0.0; BARS];
        assert!(h.at(t0 + ms(11), &mut out));
        // Between 0.1 at 0 ms and 0.6 at 33 ms.
        assert!(
            (out[0] - (0.1 + 0.5 * 11.0 / 33.0)).abs() < 1e-3,
            "{}",
            out[0]
        );
        h.at(t0 + ms(40), &mut out);
        assert!(
            (out[0] - (0.6 + 0.2 * 7.0 / 17.0)).abs() < 1e-3,
            "{}",
            out[0]
        );
        // Past the newest: held; before the oldest: the oldest.
        h.at(t0 + ms(90), &mut out);
        assert_eq!(out[0], 0.8);
        h.at(t0, &mut out);
        assert_eq!(out[0], 0.1);
        // The silent frame has no capture time and never goes back in time.
        h.push(t0 + ms(52), 0, None, frame(0.0));
        assert!(h.newest().unwrap().at >= t0 + ms(50));
        for _ in 0..40 {
            h.push(t0 + ms(60), 0, None, frame(0.0));
        }
        assert_eq!(h.frames.len(), HISTORY);
    }

    #[test]
    fn the_delay_covers_the_largest_recent_lag_and_drifts_down_slowly() {
        let mut d = Delay::new();
        d.update(Some(Duration::from_millis(1)), 0.016);
        let first = d.get();
        assert!(first < Duration::from_millis(6), "starts small: {first:?}");
        d.update(Some(Duration::from_millis(9)), 0.016);
        assert!(d.get() >= Duration::from_millis(12));
        for _ in 0..60 {
            d.update(Some(Duration::from_millis(1)), 1.0 / 60.0);
        }
        let later = d.get();
        assert!(
            later < Duration::from_millis(12) && later > Duration::from_millis(11),
            "{later:?}"
        );
        d.update(Some(Duration::from_secs(1)), 0.016);
        assert!(d.get() <= Duration::from_millis(60), "capped");
    }

    #[test]
    fn the_glide_rises_fast_falls_with_gravity_and_comes_to_rest() {
        for s in [Smoothing::Calm, Smoothing::Balanced, Smoothing::Direct] {
            let mut g = Glide::new(s.motion());
            // A beat: from nothing to 0.8 in one frame reaches most of it
            // within 40 ms whatever the smoothing.
            let mut t = 0.0;
            while t < 0.040 {
                g.step(&frame(0.8), 1.0 / 60.0);
                t += 1.0 / 60.0;
            }
            assert!(g.shown()[10] > 0.6, "{s:?}: {}", g.shown()[10]);
            for _ in 0..60 {
                g.step(&frame(0.8), 1.0 / 60.0);
            }
            assert!((g.shown()[10] - 0.8).abs() < 0.01);
            // Silence: the fall speeds up and the bars come to rest.
            let mut prev = g.shown()[10];
            let mut steps = Vec::new();
            let mut n = 0;
            while !g.step(&frame(0.0), 1.0 / 60.0) {
                steps.push(prev - g.shown()[10]);
                prev = g.shown()[10];
                n += 1;
                assert!(n < 240, "{s:?} settles");
            }
            assert_eq!(g.shown()[10], 0.0);
            assert!(steps.len() > 4);
            assert!(steps[3] > steps[1], "{s:?} accelerates: {steps:?}");
        }
    }

    /// Flicker of the analysis (small changes every frame) moves the calm
    /// bars much less than direct ones; a big change still gets through.
    #[test]
    fn calm_settles_flicker_but_not_beats() {
        // Noise of +-0.12 around 0.5 in every band, a new value every
        // frame; the motion's jerk (second differences) over two seconds.
        let flicker = |s: Smoothing| {
            let mut g = Glide::new(s.motion());
            let mut seed = 0x9e37_79b9_7f4a_7c15u64;
            let mut jerk = 0.0;
            let (mut a, mut b) = (0.0, 0.0);
            for k in 0..240 {
                let mut f = [0.0; BARS];
                for v in f.iter_mut() {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    *v = 0.5 + 0.24 * ((seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5);
                }
                g.step(&f, 1.0 / 60.0);
                let c = g.shown()[5];
                if k > 120 {
                    jerk += (c - 2.0 * b + a).abs();
                }
                (a, b) = (b, c);
            }
            jerk
        };
        let calm = flicker(Smoothing::Calm);
        let direct = flicker(Smoothing::Direct);
        assert!(calm < direct / 4.0, "calm {calm} direct {direct}");
        let mut g = Glide::new(Smoothing::Calm.motion());
        for _ in 0..60 {
            g.step(&frame(0.2), 1.0 / 60.0);
        }
        for _ in 0..3 {
            g.step(&frame(0.9), 1.0 / 60.0);
        }
        assert!(g.shown()[5] > 0.65, "{}", g.shown()[5]);
    }

    #[test]
    fn the_glide_moves_the_same_at_any_repaint_rate() {
        let run = |fps: f32| {
            let mut g = Glide::new(Smoothing::Calm.motion());
            for _ in 0..(fps as usize / 2) {
                g.step(&frame(0.7), 1.0 / fps);
            }
            for _ in 0..(fps as usize / 5) {
                g.step(&frame(0.1), 1.0 / fps);
            }
            g.shown()[0]
        };
        assert!(
            (run(60.0) - run(25.0)).abs() < 0.04,
            "{} {}",
            run(60.0),
            run(25.0)
        );
    }

    #[test]
    fn the_repaint_clock_is_even_and_restarts_when_far_behind() {
        let t0 = Instant::now();
        let first = next_due(None, t0);
        assert_eq!(first, t0 + AUVI_FRAME);
        // A repaint 1 ms late keeps the clock.
        let second = next_due(Some(first), first + Duration::from_millis(1));
        assert_eq!(second, first + AUVI_FRAME);
        // An extra repaint before the due time keeps it too.
        assert_eq!(
            next_due(Some(second), first + Duration::from_millis(3)),
            second
        );
        // A long stall starts the clock again.
        let late = second + Duration::from_millis(100);
        assert_eq!(next_due(Some(second), late), late + AUVI_FRAME);
    }

    #[test]
    fn silent_frames_allow_noise_below_the_floor() {
        assert!(silent_frame(&[0; BARS]));
        assert!(silent_frame(&[SILENCE_FLOOR - 1; BARS]));
        assert!(silent_frame(&[]));
        let mut frame = [0u16; BARS];
        frame[7] = 180;
        assert!(!silent_frame(&frame));
    }

    #[test]
    fn gain_normalizes_like_autosens_but_keeps_noise_flat() {
        let mut gain = Gain::new();
        // Loud and quiet music end up at the same height once settled.
        let loud = gain.targets(&[20_000, 2_000, 0], 0.033);
        assert!((loud[0] - Gain::HEADROOM.powf(0.62)).abs() < 1e-4);
        assert!(loud[1] > 0.0 && loud[1] < loud[0]);
        assert_eq!(loud[2], 0.0);
        for _ in 0..30 * 60 {
            gain.targets(&[2_000, 200, 0], 0.033);
        }
        let quiet = gain.targets(&[2_000, 200, 0], 0.033);
        assert!((quiet[0] - Gain::HEADROOM.powf(0.62)).abs() < 1e-3);
        // Noise never grows into bars, however long it lasts.
        for _ in 0..30 * 120 {
            gain.targets(&[4, 9, SILENCE_FLOOR - 1], 0.033);
        }
        assert!(gain
            .targets(&[4, 9, SILENCE_FLOOR - 1], 0.033)
            .iter()
            .all(|v| *v == 0.0));
        // The gain is capped: a sound just above the floor stays small.
        let faint = gain.targets(&[SILENCE_FLOOR + 8, 0, 0], 0.033);
        assert!(faint[0] > 0.0 && faint[0] < 0.05);
    }

    /// A music frame with a spread of levels, like a real spectrum.
    fn music() -> Vec<u16> {
        (0..BARS)
            .map(|i| (20_000 - i * 400) as u16)
            .collect::<Vec<_>>()
    }

    /// Check one rise from flat bars to a steady `target`: every frame is a
    /// step of at most 55 % of the target, never backwards, and the bars
    /// settle within a few frames like the 0.17 envelope.
    fn assert_eased_rise(frames: &[Vec<f32>], target: &[f32]) {
        let mut previous = vec![0.0; BARS];
        for (n, frame) in frames.iter().enumerate() {
            for i in 0..BARS {
                let step = frame[i] - previous[i];
                assert!(step >= -1e-6, "frame {n} bar {i} fell during a rise");
                assert!(
                    step <= 0.55 * target[i] + 1e-6,
                    "frame {n} bar {i} jumped {step} of {}",
                    target[i]
                );
            }
            previous.clone_from(frame);
        }
        for i in 0..BARS {
            assert!((previous[i] - target[i]).abs() <= 0.05 * target[i] + 1e-3);
        }
    }

    #[test]
    fn music_after_a_silence_pause_eases_up_instead_of_snapping() {
        let mut spectrum = Spectrum::new();
        for _ in 0..90 {
            spectrum.frame(&music(), Spectrum::FRAME);
        }
        let target = spectrum.shown().to_vec();
        // The silence window: CAVA's bars fall to nothing, the release
        // follows them down, then the repaint pauses on a flat frame.
        for _ in 0..60 {
            spectrum.frame(&[0; BARS], Spectrum::FRAME);
        }
        assert!(spectrum.shown().iter().all(|v| *v == 0.0));
        spectrum.flat();
        // Seconds pass while paused; the first frame after the wake-up
        // still eases over one frame interval.
        let frames: Vec<Vec<f32>> = (0..6)
            .map(|n| {
                let dt = if n == 0 { 0.2 } else { Spectrum::FRAME };
                spectrum.frame(&music(), dt).to_vec()
            })
            .collect();
        // The 0.17 envelope: 1 - e^(-33/45), about 52 % per frame.
        let first = 1.0 - (-Spectrum::FRAME / Spectrum::ATTACK).exp();
        assert!((frames[0][0] - first * target[0]).abs() < 0.01 * target[0]);
        assert_eased_rise(&frames, &target);
    }

    #[test]
    fn the_first_frames_and_a_display_wake_up_ease_too() {
        let mut spectrum = Spectrum::new();
        let frames: Vec<Vec<f32>> = (0..6)
            .map(|_| spectrum.frame(&music(), 0.2).to_vec())
            .collect();
        let mut settled = Spectrum::new();
        for _ in 0..90 {
            settled.frame(&music(), Spectrum::FRAME);
        }
        // Only the first frame is held to one frame interval; a late frame
        // after that legitimately moves further, so compare the first.
        assert!(frames[0][0] <= 0.55 * settled.shown()[0]);
        spectrum.flat();
        let frames: Vec<Vec<f32>> = (0..6)
            .map(|_| spectrum.frame(&music(), Spectrum::FRAME).to_vec())
            .collect();
        assert_eased_rise(&frames, settled.shown());
    }

    #[test]
    fn bars_near_the_floor_are_small_and_grow_continuously_from_zero() {
        let mut gain = Gain::new();
        // A long quiet passage drives the gain to its maximum.
        for _ in 0..30 * 60 {
            gain.targets(&[SILENCE_FLOOR + 4; BARS], 0.033);
        }
        assert_eq!(gain.peak, Gain::PEAK_MIN);
        assert_eq!(gain.level(SILENCE_FLOOR - 1), 0.0);
        assert_eq!(gain.level(SILENCE_FLOOR), 0.0);
        assert!(gain.level(SILENCE_FLOOR + 8) < 0.01);
        assert!(gain.level(2 * SILENCE_FLOOR) < 0.08);
        let mut previous = 0.0;
        for value in SILENCE_FLOOR..=2_000 {
            let level = gain.level(value);
            assert!(level >= previous, "not monotonic at {value}");
            assert!(
                level - previous < 0.01,
                "a step of {} at {value}",
                level - previous
            );
            previous = level;
        }
        // During music the gain is lower, so the knee only touches bars
        // below a few percent of the panel.
        let mut gain = Gain::new();
        gain.targets(&[20_000], 0.033);
        assert!(gain.level(4 * SILENCE_FLOOR) < 0.05);
    }

    #[test]
    fn silence_keeps_the_level_reference() {
        let mut gain = Gain::new();
        assert_eq!(gain.peak, Gain::PEAK_START);
        gain.targets(&music(), 0.033);
        assert_eq!(gain.peak, 20_000.0);
        for _ in 0..30 * 600 {
            gain.targets(&[0; BARS], 0.033);
        }
        assert_eq!(gain.peak, 20_000.0);
        // Sound decays it as before, so quiet passages still grow.
        gain.targets(&[2_000], 1.0);
        assert!(gain.peak < 20_000.0);
    }
}
