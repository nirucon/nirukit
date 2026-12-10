//! Left and right levels from NIRUAUVI's shared service, and the ballistics
//! of an analog VU meter and its peak lamp (the `hifi` lock layout and
//! screensaver scene).
//!
//! [`Levels`] asks the service for levels only (no bands), in stereo, at
//! [`FPS`] frames a second, and keeps the recent frames on the audio's own
//! time line (the capture time each frame carries), like the spectrum in
//! [`super::cava`]: the caller samples them at `now - delay` on its own even
//! clock, interpolated, so the needles move evenly whatever the frames'
//! arrival pattern (the sound server hands audio over in blocks). A frame
//! without new audio (the same capture time) replaces the last one.
//!
//! Power: in silence the service sends one silent frame and then nothing;
//! the reader thread then sleeps in `poll`, and wakes the caller through
//! [`Levels::wake_fd`] only on the first sound after the caller said it is
//! [`Levels::set_quiet`]. With the display off the caller drops the
//! connection (the service leaves three seconds after its last consumer).
//!
//! Without NIRUAUVI there are no levels: the caller shows resting needles.
//! CAVA's mono spectrum is never used to fake a stereo pair.
//!
//! [`Needle`] is a second-order meter movement: the standard VU response
//! (99 % of a step in 300 ms) with a slight overshoot (about 1.3 %, a
//! damping ratio of 0.81), stepped in small sub-steps so the motion is the
//! same at any repaint rate. [`Lamp`] is a peak lamp with a short hold and
//! a soft fade.

use std::{
    collections::VecDeque,
    io::{Read, Write},
    os::{
        fd::{AsRawFd, RawFd},
        unix::net::UnixStream,
    },
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Frames a second asked of the service.
pub const FPS: u8 = 60;
/// The paint interval while the needles move.
pub const FRAME: Duration = Duration::from_nanos(1_000_000_000 / FPS as u64);
/// Recent frames kept for interpolation.
const HISTORY: usize = 16;
/// 0 VU: an RMS of -14 dBFS, as NIRUAMP's meters.
pub const ZERO_VU_RMS: f32 = 0.199_526_23;
/// The scale ends at +3 VU: 1.413 times 0 VU.
pub const FULL_SCALE_VU: f32 = 1.412_537_5;
/// The peak lamp lights at a sample peak of -2 dBFS.
pub const PEAK_LAMP: f32 = 0.794_328_2;

/// RMS and peak per channel, the newest frame's lag and capture time.
type Interpolated = ([f32; 2], [f32; 2], Option<Duration>, Instant);

/// One frame on the audio time line.
#[derive(Clone, Copy, Debug)]
struct Timed {
    at: Instant,
    captured_ns: u64,
    lag: Option<Duration>,
    rms: [f32; 2],
    peak: [f32; 2],
}

/// The recent frames, oldest first.
#[derive(Clone, Debug, Default)]
struct History {
    frames: VecDeque<Timed>,
    /// The service sends two channels.
    stereo: bool,
}

impl History {
    fn push(&mut self, f: Timed) {
        if let Some(last) = self.frames.back_mut() {
            if f.captured_ns != 0 && f.captured_ns == last.captured_ns {
                last.rms = f.rms;
                last.peak = f.peak;
                return;
            }
        }
        let at = self.frames.back().map_or(f.at, |last| f.at.max(last.at));
        if self.frames.len() == HISTORY {
            self.frames.pop_front();
        }
        self.frames.push_back(Timed { at, ..f });
    }

    /// The levels at audio time `t`, interpolated between the frames
    /// around it; the newest frame's lag and capture time.
    fn at(&self, t: Instant) -> Option<Interpolated> {
        let newest = self.frames.back()?;
        let info = (newest.lag, newest.at);
        if t >= newest.at {
            return Some((newest.rms, newest.peak, info.0, info.1));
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
                let lerp =
                    |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
                // Peaks are not smoothed away: the louder of the two.
                let peak = [
                    earlier.peak[0].max(later.peak[0]),
                    earlier.peak[1].max(later.peak[1]),
                ];
                return Some((lerp(earlier.rms, later.rms), peak, info.0, info.1));
            }
            later = earlier;
        }
        Some((later.rms, later.peak, info.0, info.1))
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

/// What the meters read at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// RMS per channel, 0..1 of full scale.
    pub rms: [f32; 2],
    /// Sample peak per channel, 0..1.
    pub peak: [f32; 2],
    /// Two real channels (a mono source shows the same on both).
    pub stereo: bool,
    /// Caught up with the newest frame: nothing newer to show.
    pub caught_up: bool,
}

/// The connection to the service and its reader thread.
struct Reader {
    fd: RawFd,
    stop: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    quiet: Arc<AtomicBool>,
    signalled: Arc<AtomicBool>,
    history: Arc<Mutex<History>>,
    silent: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Reader {
    fn start(wake: Option<UnixStream>) -> Option<Self> {
        if !niruauvi_core::client::available() {
            return None;
        }
        let hello = niruauvi_core::Hello {
            bands: 0,
            fps: FPS,
            stereo: true,
            ..Default::default()
        };
        let mut client = niruauvi_core::Client::connect(&hello).ok()?;
        let fd = client.fd();
        let stop = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        let quiet = Arc::new(AtomicBool::new(false));
        let signalled = Arc::new(AtomicBool::new(false));
        let silent = Arc::new(AtomicBool::new(true));
        let history = Arc::new(Mutex::new(History::default()));
        let (st, en, q, sg, si, hi) = (
            Arc::clone(&stop),
            Arc::clone(&ended),
            Arc::clone(&quiet),
            Arc::clone(&signalled),
            Arc::clone(&silent),
            Arc::clone(&history),
        );
        let mut wake = wake;
        let thread = thread::Builder::new()
            .name("niru-levels".into())
            .spawn(move || {
                loop {
                    if st.load(Ordering::Relaxed) {
                        break;
                    }
                    // Blocks until a frame comes, the service leaves or the
                    // socket is shut down: no wake-up in silence.
                    let frame = match client.wait(Duration::from_secs(3600)) {
                        Ok(Some(f)) => f,
                        Ok(None) => continue,
                        Err(_) => break,
                    };
                    let ch = |v: &[f32], c: usize| -> f32 {
                        v.get(c)
                            .or_else(|| v.first())
                            .copied()
                            .unwrap_or(0.0)
                            .clamp(0.0, 1.0)
                    };
                    let quiet_frame = frame.silent;
                    let captured = if quiet_frame { 0 } else { frame.captured_ns };
                    let lag = (captured > 0)
                        .then(|| monotonic_ns().saturating_sub(captured))
                        .filter(|ns| *ns < 200_000_000)
                        .map(Duration::from_nanos);
                    let now = Instant::now();
                    let at = lag.and_then(|l| now.checked_sub(l)).unwrap_or(now);
                    let timed = Timed {
                        at,
                        captured_ns: captured,
                        lag,
                        rms: [ch(&frame.rms, 0), ch(&frame.rms, 1)],
                        peak: [ch(&frame.peak, 0), ch(&frame.peak, 1)],
                    };
                    if let Ok(mut h) = hi.lock() {
                        h.stereo = frame.channels >= 2;
                        h.push(timed);
                    }
                    si.store(quiet_frame, Ordering::Release);
                    if !quiet_frame
                        && q.swap(false, Ordering::AcqRel)
                        && !sg.swap(true, Ordering::AcqRel)
                    {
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
            fd,
            stop,
            ended,
            quiet,
            signalled,
            history,
            silent,
            thread: Some(thread),
        })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wakes the reader's poll; the reader owns and closes the socket.
        // SAFETY: shutdown on a descriptor the reader keeps open.
        unsafe { libc::shutdown(self.fd, libc::SHUT_RDWR) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Stereo levels from NIRUAUVI, sampled on the caller's clock.
pub struct Levels {
    reader: Option<Reader>,
    wake: Option<(UnixStream, UnixStream)>,
    delay: super::cava::Delay,
    last: Option<Instant>,
    retry: Instant,
    wanted: bool,
}

impl Default for Levels {
    fn default() -> Self {
        Self::new()
    }
}

impl Levels {
    /// Nothing is connected until [`Levels::want`] says there is sound to
    /// show.
    pub fn new() -> Self {
        let wake = UnixStream::pair().ok().and_then(|(read, write)| {
            read.set_nonblocking(true).ok()?;
            write.set_nonblocking(true).ok()?;
            Some((read, write))
        });
        Self {
            reader: None,
            wake,
            delay: super::cava::Delay::new(),
            last: None,
            retry: Instant::now(),
            wanted: false,
        }
    }

    /// Whether NIRUAUVI can be used at all (the spectrum source is not
    /// `cava` and the program or its socket is there).
    pub fn available() -> bool {
        super::cava::source() != super::cava::Source::Cava && niruauvi_core::client::available()
    }

    /// Connect while `on` (a stream plays and the display is on), drop the
    /// connection otherwise. A failed connection is retried at most every
    /// two seconds.
    pub fn want(&mut self, on: bool) {
        self.wanted = on;
        if !on {
            self.reader = None;
            return;
        }
        if let Some(r) = self.reader.as_ref() {
            if r.ended.load(Ordering::Acquire) {
                self.reader = None;
            }
        }
        if self.reader.is_none() && Instant::now() >= self.retry && Self::available() {
            let writer = self.wake.as_ref().and_then(|(_, w)| w.try_clone().ok());
            self.reader = Reader::start(writer);
            self.retry = Instant::now() + Duration::from_secs(2);
        }
    }

    /// Connected to the service.
    pub fn connected(&self) -> bool {
        self.reader
            .as_ref()
            .is_some_and(|r| !r.ended.load(Ordering::Acquire))
    }

    /// The service has said "silence" and sent nothing since.
    pub fn silent(&self) -> bool {
        self.reader
            .as_ref()
            .is_none_or(|r| r.silent.load(Ordering::Acquire))
    }

    /// Readable when sound returns after [`Levels::set_quiet`], or when the
    /// service went away.
    pub fn wake_fd(&self) -> Option<RawFd> {
        self.wake.as_ref().map(|(r, _)| r.as_raw_fd())
    }

    /// Drain the wake-up.
    pub fn woke(&mut self) {
        if let Some((read, _)) = self.wake.as_mut() {
            let mut buf = [0u8; 16];
            while matches!(read.read(&mut buf), Ok(n) if n > 0) {}
        }
        if let Some(r) = self.reader.as_ref() {
            r.signalled.store(false, Ordering::Release);
        }
        if self.wanted {
            // Reconnect when the service went away.
            self.want(true);
        }
    }

    /// The caller stopped painting: wake it on the next sound.
    pub fn set_quiet(&self, quiet: bool) {
        if let Some(r) = self.reader.as_ref() {
            r.quiet.store(quiet, Ordering::Release);
        }
    }

    /// The levels at `now`, one presentation delay back on the audio time
    /// line. Zero without a connection.
    pub fn sample(&mut self, now: Instant) -> Sample {
        let dt = self
            .last
            .map_or(0.0, |l| now.saturating_duration_since(l).as_secs_f32())
            .clamp(0.0, 0.2);
        self.last = Some(now);
        let Some(r) = self.reader.as_ref() else {
            return Sample {
                caught_up: true,
                ..Sample::default()
            };
        };
        let Ok(h) = r.history.lock() else {
            return Sample::default();
        };
        let target = now.checked_sub(self.delay.get()).unwrap_or(now);
        match h.at(target) {
            Some((rms, peak, lag, newest)) => {
                self.delay.update(lag, dt);
                let silent = r.silent.load(Ordering::Acquire);
                Sample {
                    rms: if silent { [0.0; 2] } else { rms },
                    peak: if silent { [0.0; 2] } else { peak },
                    stereo: h.stereo,
                    caught_up: target >= newest,
                }
            }
            None => Sample {
                caught_up: true,
                ..Sample::default()
            },
        }
    }
}

/// The needle's place on the scale (0 rest, 1 at +3 VU) for an RMS level.
pub fn deflection(rms: f32) -> f32 {
    (rms.max(0.0) / ZERO_VU_RMS / FULL_SCALE_VU).min(1.2)
}

/// Where `vu` (in VU, -20 to +3) is printed on the scale (0..1).
pub fn scale_at(vu: f32) -> f32 {
    10f32.powf(vu / 20.0) / FULL_SCALE_VU
}

/// A meter movement: position and velocity on the 0..1 scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Needle {
    pub x: f32,
    pub v: f32,
}

impl Needle {
    /// Natural frequency (rad/s) and damping ratio: 99 % of a step in
    /// 300 ms, about 1.3 % overshoot.
    pub const OMEGA: f32 = 13.43;
    pub const ZETA: f32 = 0.81;
    /// The pin past +3 VU, and the rest pin.
    pub const STOP: f32 = 1.06;
    /// The largest integration step.
    const SUB: f32 = 0.002;

    /// Move towards `target` for `dt` seconds; true while it still moves.
    pub fn step(&mut self, target: f32, dt: f32) -> bool {
        let target = target.clamp(0.0, Self::STOP);
        let mut left = dt.clamp(0.0, 0.25);
        while left > 0.0 {
            let h = left.min(Self::SUB);
            let a = Self::OMEGA * Self::OMEGA * (target - self.x)
                - 2.0 * Self::ZETA * Self::OMEGA * self.v;
            self.v += a * h;
            self.x += self.v * h;
            // The pins: a soft bounce.
            if self.x < 0.0 {
                self.x = 0.0;
                self.v = -self.v * 0.25;
            } else if self.x > Self::STOP {
                self.x = Self::STOP;
                self.v = -self.v * 0.25;
            }
            left -= h;
        }
        let still = (self.x - target).abs() < 0.0005 && self.v.abs() < 0.004;
        if still {
            self.x = target;
            self.v = 0.0;
        }
        !still
    }
}

/// A peak lamp: lit at once, held, then fading.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lamp {
    pub glow: f32,
    hold: f32,
}

impl Lamp {
    const HOLD: f32 = 0.12;
    const FADE: f32 = 0.25;

    /// Follow `peak` for `dt` seconds; true while it changes.
    pub fn step(&mut self, peak: f32, dt: f32) -> bool {
        let before = self.glow;
        if peak >= PEAK_LAMP {
            self.glow = 1.0;
            self.hold = Self::HOLD;
        } else if self.hold > 0.0 {
            self.hold -= dt;
        } else {
            self.glow = (self.glow - dt / Self::FADE).max(0.0);
        }
        self.glow != before || self.hold > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_needle_has_vu_ballistics() {
        let mut n = Needle::default();
        let mut t = 0.0;
        let mut reached = None;
        let mut max: f32 = 0.0;
        while t < 1.5 {
            n.step(0.7, 1.0 / 240.0);
            t += 1.0 / 240.0;
            max = max.max(n.x);
            if reached.is_none() && n.x >= 0.7 * 0.99 {
                reached = Some(t);
            }
        }
        let reached = reached.unwrap();
        assert!((0.27..=0.33).contains(&reached), "99 % after {reached}");
        let overshoot = max / 0.7 - 1.0;
        assert!((0.005..=0.02).contains(&overshoot), "overshoot {overshoot}");
        assert_eq!(n.x, 0.7);
        assert!(!n.step(0.7, 0.016));
    }

    #[test]
    fn the_motion_does_not_depend_on_the_repaint_rate() {
        let run = |dt: f32| {
            let mut n = Needle::default();
            let mut t = 0.0;
            while t < 0.2 - 1e-6 {
                n.step(0.8, dt);
                t += dt;
            }
            n.x
        };
        assert!((run(1.0 / 60.0) - run(1.0 / 144.0)).abs() < 0.01);
    }

    #[test]
    fn the_scale_is_a_vu_scale() {
        assert!((scale_at(3.0) - 1.0).abs() < 1e-4);
        assert!((scale_at(0.0) - 0.708).abs() < 0.001);
        assert!((deflection(ZERO_VU_RMS) - scale_at(0.0)).abs() < 1e-4);
        assert!(scale_at(-20.0) < 0.08);
        assert_eq!(deflection(0.0), 0.0);
    }

    #[test]
    fn the_lamp_holds_then_fades() {
        let mut l = Lamp::default();
        assert!(l.step(0.9, 0.016));
        assert_eq!(l.glow, 1.0);
        for _ in 0..5 {
            l.step(0.1, 0.016);
        }
        assert_eq!(l.glow, 1.0, "held");
        for _ in 0..40 {
            l.step(0.1, 0.016);
        }
        assert_eq!(l.glow, 0.0);
        assert!(!l.step(0.1, 0.016));
    }

    #[test]
    fn history_interpolates_on_capture_time() {
        let t0 = Instant::now();
        let mut h = History::default();
        let f = |ms: u64, v: f32, ns: u64| Timed {
            at: t0 + Duration::from_millis(ms),
            captured_ns: ns,
            lag: None,
            rms: [v, v / 2.0],
            peak: [v, v],
        };
        h.push(f(0, 0.0, 1));
        h.push(f(20, 1.0, 2));
        // The same capture time replaces the last frame.
        h.push(f(25, 0.8, 2));
        assert_eq!(h.frames.len(), 2);
        let (rms, _, _, _) = h.at(t0 + Duration::from_millis(10)).unwrap();
        assert!((rms[0] - 0.4).abs() < 1e-3, "{rms:?}");
        let (rms, _, _, newest) = h.at(t0 + Duration::from_millis(40)).unwrap();
        assert_eq!(rms, [0.8, 0.4]);
        assert_eq!(newest, t0 + Duration::from_millis(20));
    }

    #[test]
    fn without_the_service_the_levels_rest() {
        let mut l = Levels::new();
        let s = l.sample(Instant::now());
        assert_eq!(s.rms, [0.0; 2]);
        assert!(s.caught_up && !l.connected() && l.silent());
    }
}
