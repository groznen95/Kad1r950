//! An emergency beacon (ELT, EPIRB, PLB) heard on 121.5 MHz: its audio is a tone sweeping over at least 700 Hz between
//! 300 and 1600 Hz, two to four times a second, always the same way (ITU-R M.690-3; down, on nearly all of them).
//!
//! The loudest of [`BINS`] tones is noted every [`FRAME`] samples. A beacon is a track of [`KEPT`] of them (2 s) that
//! repeats itself at one of those rates, covers the width, and between its jumps moves one way only: a siren goes both
//! ways, speech and noise don't repeat.

/// Where it is listened for: the aeronautical emergency frequency.
pub const FREQ: crate::freq::Freq10 = 12_150_000;
/// The tones looked for: 300 to 1600 Hz, 100 Hz apart.
const BINS: usize = 14;
/// 2 cos(2 pi f / 6000 Hz) of each.
const COEF: [f32; BINS] = [1.90211, 1.82709, 1.73205, 1.61802, 1.48629, 1.33826, 1.17557, 1.00000, 0.81347, 0.61803, 0.41582, 0.20906, 0.00000, -0.20906];
/// Samples a frame, after the 4:1 step from 24 kHz: 16 ms.
const FRAME: usize = 96;
const KEPT: usize = 128;
/// The sweep's length in frames: 4.2 to 1.8 a second.
const PERIODS: core::ops::RangeInclusive<usize> = 15..=34;
/// The track is looked at this often, frames (half a second).
const EVERY: u8 = 32;
/// No tone stands out.
const NONE: u8 = 0xFF;

pub struct Elt {
    s: [[f32; 2]; BINS],
    sum: i32,
    n: u16,
    track: [u8; KEPT],
    due: u8,
    heard: bool,
}

impl Elt {
    pub const fn new() -> Self {
        Elt { s: [[0.0; 2]; BINS], sum: 0, n: 0, track: [NONE; KEPT], due: EVERY, heard: false }
    }

    /// Audio at 24 kHz; true once, when a beacon is known.
    pub fn feed(&mut self, block: &[i16]) -> bool {
        let mut now = false;
        for &x in block {
            self.sum += x as i32;
            self.n += 1;
            if self.n % 4 != 0 {
                continue;
            }
            let v = self.sum as f32;
            self.sum = 0;
            for (s, c) in self.s.iter_mut().zip(COEF) {
                *s = [v + c * s[0] - s[1], s[0]];
            }
            if self.n as usize == FRAME * 4 {
                self.n = 0;
                now |= self.frame();
            }
        }
        now
    }

    fn frame(&mut self) -> bool {
        let (mut best, mut at, mut all) = (0.0, NONE, 0.0);
        for (i, (s, c)) in self.s.iter_mut().zip(COEF).enumerate() {
            let p = s[0] * s[0] + s[1] * s[1] - c * s[0] * s[1];
            *s = [0.0; 2];
            all += p;
            if p > best {
                (best, at) = (p, i as u8);
            }
        }
        self.track.rotate_left(1);
        self.track[KEPT - 1] = if best * 3.0 > all { at } else { NONE };
        self.due -= 1;
        if self.due > 0 {
            return false;
        }
        self.due = EVERY;
        let was = self.heard;
        self.heard |= self.sweeping();
        self.heard && !was
    }

    fn sweeping(&self) -> bool {
        let t = &self.track;
        let pairs = |lag: usize| t.iter().zip(&t[lag..]).filter(|(&a, &b)| a != NONE && b != NONE);
        // repeating: three frames in four as one sweep before, within 100 Hz
        // (and not sooner: a faster sweep repeats after two of its own too)
        let same = |p: usize| pairs(p).filter(|(&a, &b)| a.abs_diff(b) <= 1).count() * 4 >= (KEPT - p) * 3;
        let repeats = PERIODS.into_iter().any(same) && !(6..*PERIODS.start() - 1).any(same);
        // wide: a twelfth of the frames or more at each end of six tones (700 Hz fills no more: the outer two half)
        let at_most = |k: u8| t.iter().filter(|&&b| b <= k).count() * 12 >= KEPT;
        let at_least = |k: u8| t.iter().filter(|&&b| b != NONE && b >= k).count() * 12 >= KEPT;
        let wide = (0..BINS as u8 - 5).any(|k| at_most(k) && at_least(k + 5));
        // one way: the small steps (over 3 frames) nearly all up or nearly all down
        let steps = |up: bool| pairs(3).filter(|(&a, &b)| a.abs_diff(b) <= 4 && if up { b > a } else { b < a }).count();
        let (u, d) = (steps(true), steps(false));
        repeats && wide && u.max(d) * 3 >= KEPT && u.min(d) * 6 <= u.max(d)
    }
}

impl Default for Elt {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    const FS: f32 = 24_000.0;

    /// `secs` of a tone whose frequency at t is `f(t)`, on for `duty` of each cycle, in noise of `noise`.
    fn tone(secs: f32, duty: f32, noise: f32, f: impl Fn(f32) -> f32) -> Vec<i16> {
        let (mut ph, mut r) = (0.0f32, 1u32);
        (0..(secs * FS) as usize)
            .map(|i| {
                ph = (ph + f(i as f32 / FS) / FS).fract();
                r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let n = (r >> 16) as f32 / 32_768.0 - 1.0;
                (if ph < duty { 5000.0 } else { -5000.0 } + n * noise) as i16
            })
            .collect()
    }

    /// Whether it is taken for a beacon, and how often it says so.
    fn heard(x: &[i16]) -> usize {
        let mut e = Elt::new();
        x.chunks(192).filter(|b| e.feed(b)).count()
    }

    #[test]
    fn beacons() {
        for (hi, lo) in [(1600.0, 300.0), (1300.0, 500.0), (1500.0, 700.0), (1000.0, 300.0), (400.0, 1500.0)] {
            for rate in [2.0, 2.6, 3.3, 4.0] {
                for (duty, noise) in [(0.5, 0.0), (0.34, 2000.0), (0.66, 9000.0)] {
                    let x = tone(5.0, duty, noise, |t| hi + (lo - hi) * (t * rate).fract());
                    assert_eq!(heard(&x), 1, "{hi}-{lo} Hz, {rate} a second, duty {duty}, noise {noise}");
                }
            }
        }
    }

    #[test]
    fn not_beacons() {
        let no = |what: &str, x: Vec<i16>| assert_eq!(heard(&x), 0, "{what}");
        no("a steady tone", tone(20.0, 0.5, 1000.0, |_| 1000.0));
        no("a siren", tone(20.0, 0.5, 1000.0, |t| 500.0 + 1000.0 * (2.0 * (t * 3.0).fract() - 1.0).abs()));
        no("two tones", tone(20.0, 0.5, 1000.0, |t| if (t * 3.0).fract() < 0.5 { 600.0 } else { 1400.0 }));
        no("a slow sweep", tone(20.0, 0.5, 1000.0, |t| 1600.0 - 1300.0 * (t * 0.7).fract()));
        no("a fast sweep", tone(20.0, 0.5, 1000.0, |t| 1600.0 - 1300.0 * (t * 8.0).fract()));
        no("a narrow sweep", tone(20.0, 0.5, 1000.0, |t| 1200.0 - 300.0 * (t * 3.0).fract()));
        no("noise", tone(60.0, 0.5, 60_000.0, |_| 0.0));
        no("silence", std::vec![0; 480_000]);
    }
}
