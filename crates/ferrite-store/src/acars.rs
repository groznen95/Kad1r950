//! The ACARS messages kept across restarts (ACARS_LOG): those with words, their CRC good
//! ([`Msg::worth_storing`]), each stored as it is heard. The newest are in RAM too
//! ([`ferrite_app::acars::AcarsLive`]), marked [`ferrite_core::acars::STORED`] there.
//!
//! A message is one to 16 records of a [`Ring`]: the parts of its text its own record has no room for, the last part
//! first, then its own record (part 0: the fields, then the text's start). So a message a power cut stops has no record
//! of its own and is passed over, and newest first each message is followed by its parts in order.

use crate::io::Flash;
use crate::logs::{Clock, Ring, CLOCK, REC};
use crate::{u16_at, u32_at, Nor, Result};
use core::cell::Cell;
use ferrite_app::acars::AcarsLive;
use ferrite_core::acars::{Msg, CUT, FIELDS};
use ferrite_core::layout::ACARS_LOG;

/// In a record: the part, then for part 0 the fields (the text's length first) and the text's start, else its text.
const PART: usize = 11;
const TEXT: usize = PART + 1 + FIELDS;
const END: usize = CLOCK;
/// The text a message's own record holds, and each part.
const OWN: usize = END - TEXT;
const MORE: usize = END - PART - 1;
/// No record has this number yet.
const NONE: u32 = u32::MAX;

/// The parts a text of `len` characters has past its message's own record.
fn parts(len: u16) -> u16 {
    len.saturating_sub(OWN as u16).div_ceil(MORE as u16)
}

pub struct Kept {
    ring: Ring,
    /// A write is queued; or one failed, and no more are tried until the next power-on.
    pub busy: Cell<bool>,
    /// The messages counted while these were the newest and the oldest record.
    count: Cell<(u32, u32, u16)>,
    /// The last one looked for: the newest record then, its place in the list and its own record's in the ring.
    last: Cell<(u32, u16, u16)>,
}

impl Kept {
    pub const fn new() -> Self {
        Kept { ring: Ring::new(ACARS_LOG.start, ACARS_LOG.end, END), busy: Cell::new(false), count: Cell::new((NONE, 0, 0)), last: Cell::new((NONE, 0, 0)) }
    }

    pub fn mount<N: Nor>(&self, f: &Flash<N>) -> Result {
        self.ring.mount(f)
    }

    pub fn clear<N: Nor>(&self, f: &Flash<N>) -> Result {
        self.ring.clear(f)?;
        self.forget();
        Ok(())
    }

    /// The area was erased behind its back (the reset).
    pub fn forget(&self) {
        self.ring.forget();
        self.count.set((NONE, 0, 0));
        self.last.set((NONE, 0, 0));
    }

    pub fn newest_time<N: Nor>(&self, f: &Flash<N>) -> Option<u32> {
        self.ring.newest_time(f)
    }

    /// Where message `j`'s own record is in the ring (both 0 for the newest); else how many messages there are.
    fn find<N: Nor>(&self, f: &Flash<N>, j: u16) -> core::result::Result<u16, u16> {
        let newest = self.ring.seq(0).ok_or(0u16)?;
        let (_, mut n, mut i) = Some(self.last.get()).filter(|l| l.0 == newest && l.1 <= j).unwrap_or_default();
        while i < self.ring.len() {
            if let Some(h) = self.ring.head(f, i).filter(|h| h[PART] == 0) {
                if n == j {
                    self.last.set((newest, n, i));
                    return Ok(i);
                }
                n += 1;
                i += parts(u16_at(&h, PART + 1));
            }
            i += 1;
        }
        Err(n)
    }

    /// The messages stored.
    pub fn len<N: Nor>(&self, f: &Flash<N>) -> u16 {
        let r = &self.ring;
        let (Some(new), Some(old)) = (r.seq(0), r.seq(r.len().wrapping_sub(1))) else { return 0 };
        let (a, b, n) = self.count.get();
        if (a, b) == (new, old) {
            return n;
        }
        let n = self.find(f, u16::MAX).unwrap_or_else(|n| n);
        self.count.set((new, old, n));
        n
    }

    /// Message `j`, 0 the newest, as much of its text as `text` holds: the length copied, how long ago it was heard
    /// ([`ferrite_app::data::AGO_UNKNOWN`]) and the UTC second it was (0: no clock then).
    pub fn get<N: Nor>(&self, f: &Flash<N>, j: u16, text: &mut [u8], clock: Clock) -> Option<(Msg, usize, u32, u32)> {
        let i = self.find(f, j).ok()?;
        let b = self.ring.read(f, i)?;
        let mut m = Msg::from_bytes(b[PART + 1..TEXT].try_into().ok()?);
        let want = text.len().min(m.text_len() as usize);
        let mut n = want.min(OWN);
        text[..n].copy_from_slice(&b[TEXT..TEXT + n]);
        for part in 1..=parts(want as u16) {
            // (the oldest message's last parts may have gone with their sector)
            let Some(p) = self.ring.read(f, i + part).filter(|p| p[PART] == part as u8) else {
                m.flags |= CUT;
                break;
            };
            let k = (want - n).min(MORE);
            text[n..n + k].copy_from_slice(&p[PART + 1..PART + 1 + k]);
            n += k;
        }
        Some((m, n, self.ring.ago(&b, clock), if b[CLOCK] == 0 { u32_at(&b, 4) } else { 0 }))
    }

    /// The oldest message in RAM that isn't stored yet, stamped `t`, with the clock UTC or not. Its text is read from
    /// RAM for each record: it may be gone once the flash has taken the one before (then it isn't stored).
    pub fn put<N: Nor>(&self, f: &Flash<N>, live: &AcarsLive, t: u32, utc: bool) -> Result {
        let Some(seq) = live.log().to_store() else { return Ok(()) };
        let mut left = live.log().by_seq(seq).map_or(0, |(m, _)| 1 + parts(m.text_len()));
        while left > 0 {
            left -= 1;
            let Some(mut r) = live.log().by_seq(seq).map(|(m, text)| record(&m, text, left)) else { return Ok(()) };
            r[4..8].copy_from_slice(&t.to_le_bytes());
            r[CLOCK] = if utc { 0 } else { 0xFF };
            self.ring.append(f, &mut r)?;
        }
        live.set_stored(seq);
        Ok(())
    }
}

fn record(m: &Msg, text: &[u8], part: u16) -> [u8; REC as usize] {
    let mut r = [0xFF; REC as usize];
    r[PART] = part as u8;
    let (at, from) = if part == 0 { (TEXT, 0) } else { (PART + 1, OWN + (part as usize - 1) * MORE) };
    if part == 0 {
        r[PART + 1..TEXT].copy_from_slice(&m.to_bytes());
    }
    let t = text.get(from..).unwrap_or_default();
    let n = t.len().min(END - at);
    r[at..at + n].copy_from_slice(&t[..n]);
    r
}
