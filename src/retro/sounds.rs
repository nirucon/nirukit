//! Sounds the scenes make, synthesised (no recordings ship): the `noir`
//! layout's rain on a window and the `board` layout's flaps.
//!
//! Each is a WAV file in memory; [`file`] writes one once into the user's
//! runtime directory (mode 0600) so a player can read it.

use std::path::PathBuf;

pub const RATE: u32 = 44_100;

/// A 16-bit stereo WAV file of `left`/`right` samples in -1..1.
pub fn wav(left: &[f32], right: &[f32]) -> Vec<u8> {
    let n = left.len().min(right.len());
    let data = (n * 4) as u32;
    let mut out = Vec::with_capacity(44 + n * 4);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..n {
        for v in [left[i], right[i]] {
            let s = (v.clamp(-1.0, 1.0) * 32767.0) as i16;
            out.extend_from_slice(&s.to_le_bytes());
        }
    }
    out
}

/// A small, fast random number generator (xorshift), so a sound is the
/// same every time.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// Rain on a window, 24 seconds that loop without a seam: a soft wash of
/// filtered noise, drops ticking on the glass, now and then a heavier drip
/// from the sill. Quiet: about -30 dBFS RMS.
pub fn rain() -> Vec<u8> {
    let n = (RATE * 24) as usize;
    let mut chans = [vec![0f32; n], vec![0f32; n]];
    for (c, out) in chans.iter_mut().enumerate() {
        let mut noise = Noise(0x9e37_79b9 ^ (c as u32 * 7919 + 1));
        // The wash: noise through two one-pole low-passes and a high-pass,
        // with a slow swell.
        let (mut lp1, mut lp2, mut hp_in, mut hp) = (0f32, 0f32, 0f32, 0f32);
        for (i, o) in out.iter_mut().enumerate() {
            let x = noise.next();
            lp1 += (x - lp1) * 0.22;
            lp2 += (lp1 - lp2) * 0.35;
            hp = 0.995 * (hp + lp2 - hp_in);
            hp_in = lp2;
            let t = i as f32 / n as f32;
            let swell = 0.85 + 0.15 * (t * std::f32::consts::TAU * 2.0).sin();
            *o = hp * 0.11 * swell;
        }
        // Drops: short resonant ticks of random pitch and loudness.
        let mut pick = Noise(0x1234_5678 ^ (c as u32 * 104_729 + 3));
        let drops = 24 * 26;
        for _ in 0..drops {
            let at = ((pick.next() * 0.5 + 0.5) * n as f32) as usize;
            let f = 1800.0 + (pick.next() * 0.5 + 0.5) * 3600.0;
            let a = 0.02 + (pick.next() * 0.5 + 0.5).powi(3) * 0.09;
            let decay = 0.004 + (pick.next() * 0.5 + 0.5) * 0.008;
            let len = (decay * 6.0 * RATE as f32) as usize;
            for k in 0..len {
                let t = k as f32 / RATE as f32;
                let v = (t * f * std::f32::consts::TAU).sin() * (-t / decay).exp() * a;
                out[(at + k) % n] += v;
            }
        }
        // Heavier drips from the sill, lower and rounder, a few a loop.
        for _ in 0..10 {
            let at = ((pick.next() * 0.5 + 0.5) * n as f32) as usize;
            let f0 = 520.0 + (pick.next() * 0.5 + 0.5) * 380.0;
            let len = (0.09 * RATE as f32) as usize;
            for k in 0..len {
                let t = k as f32 / RATE as f32;
                // A falling pitch, like a drop landing in a puddle.
                let f = f0 * (1.0 + 0.6 * (-t / 0.02).exp());
                let v = (t * f * std::f32::consts::TAU).sin() * (-t / 0.025).exp() * 0.07;
                out[(at + k) % n] += v;
            }
        }
    }
    wav(&chans[0], &chans[1])
}

/// The flaps of one row falling: a rattle of small plastic clacks, about
/// 0.7 seconds, thinning out at the end.
pub fn flaps() -> Vec<u8> {
    let n = (RATE as f32 * 0.75) as usize;
    let mut chans = [vec![0f32; n], vec![0f32; n]];
    let mut pick = Noise(0xc0ff_ee11);
    let clacks = 46;
    for k in 0..clacks {
        let u = k as f32 / clacks as f32;
        // Dense at first, then fewer: the cascade's flaps come to rest.
        let at = (u.powf(1.35) * 0.62 + (pick.next() * 0.5 + 0.5) * 0.02) * RATE as f32;
        let pan = pick.next() * 0.35 + (u - 0.5) * 0.5;
        let a = 0.08 + (pick.next() * 0.5 + 0.5) * 0.08;
        let f = 2400.0 + pick.next() * 600.0;
        let len = (0.012 * RATE as f32) as usize;
        let mut noise = Noise(0x55aa ^ (k as u32 * 31 + 7));
        for j in 0..len {
            let t = j as f32 / RATE as f32;
            let body = (t * f * std::f32::consts::TAU).sin() * 0.6 + noise.next() * 0.4;
            let v = body * (-t / 0.0022).exp() * a;
            let i = at as usize + j;
            if i < n {
                chans[0][i] += v * (1.0 - pan).min(1.0);
                chans[1][i] += v * (1.0 + pan).min(1.0);
            }
        }
    }
    wav(&chans[0], &chans[1])
}

/// Write `bytes` as `name` in `$XDG_RUNTIME_DIR/nirukit/` (once; an
/// existing file of the same size is kept) and return its path.
pub fn file(name: &str, bytes: impl FnOnce() -> Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)?;
    let dir = base.join("nirukit");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .ok()?;
    let path = dir.join(name);
    let data = bytes();
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == data.len() as u64) {
        return Some(path);
    }
    let tmp = dir.join(format!("{name}.new.{}", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .ok()?;
    std::io::Write::write_all(&mut f, &data).ok()?;
    std::fs::rename(&tmp, &path).ok()?;
    Some(path)
}

/// Play `path` once with the first audio player found (`pw-play` first),
/// without output; the player dies with the caller. Its stream carries
/// the player's process id, so the audio detector can leave it out
/// ([`super::audio::Exclusions::set_extra`]).
pub fn play_once(
    players: &super::music::Players,
    path: &std::path::Path,
) -> Option<std::process::Child> {
    use std::os::unix::process::CommandExt;
    let (player, program) = players.audio.first()?.clone();
    let (prog, args) = super::music::audio_command(player, &program, path);
    let mut command = std::process::Command::new(prog);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // SAFETY: prctl is async-signal-safe and touches no Rust state.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM, 0, 0, 0);
            Ok(())
        });
    }
    command.spawn().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(wav: &[u8]) -> f32 {
        let s: Vec<f32> = wav[44..]
            .chunks(2)
            .map(|c| f32::from(i16::from_le_bytes([c[0], c[1]])) / 32768.0)
            .collect();
        (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn rain_is_quiet_and_loops() {
        let r = rain();
        assert_eq!(&r[..4], b"RIFF");
        assert_eq!(r.len(), 44 + RATE as usize * 24 * 4);
        let db = 20.0 * rms(&r).log10();
        assert!((-38.0..-22.0).contains(&db), "{db}");
        // No click at the seam: the last and first samples are close.
        let first = i16::from_le_bytes([r[44], r[45]]);
        let last = i16::from_le_bytes([r[r.len() - 4], r[r.len() - 3]]);
        assert!(
            (i32::from(first) - i32::from(last)).abs() < 2500,
            "{first} {last}"
        );
        // Same every time.
        assert_eq!(r, rain());
    }

    #[test]
    fn flaps_are_short() {
        let f = flaps();
        assert!(f.len() < 44 + RATE as usize * 4);
        let peak = f[44..]
            .chunks(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
            .max()
            .unwrap();
        assert!(peak > 3000 && peak < 30000, "{peak}");
    }
}
