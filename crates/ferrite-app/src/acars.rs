//! ACARS's lists (chapter 27b): the newest messages heard since power-on, joined and kept in RAM by
//! [`ferrite_core::acars::Log`] ([`AcarsLive`], held beside the APRS task's lists in the store's `extra`,
//! [`crate::data::Data`]; the store keeps those with words in flash, [`crate::data::Data::acars_old`]),
//! the frequencies the screen offers, and the sample traffic the simulator and the bench builds' `acars feed` give
//! (ACARS-8).
//!
//! ACARS-11: while the screen is open the Radio task's ACARS mode has the VHF chip on [`App::acars_pick`] (one of
//! [`FREQS`], or the active slot's frequency, ACARS-3.1) in AM ([`crate::screens::activity::Mode::Acars`]); the DSP task's decoder (`ferrite_core::acarsrx`) runs once the
//! radio says it listens there ([`App::acars_decoding`]), and the UI task hands each frame to [`App::acars_heard`]
//! and calls [`App::acars_tick`] each turn.

use core::cell::RefCell;
use ferrite_core::acars::{self, Frame, Log, Msg};
use ferrite_core::freq::Freq10;
use ferrite_core::txplan::Region;

/// Messages kept (newest first) and the bytes of text they share, the two messages being joined's text too
/// (ACARS-2.4): one joined message of eight blocks ([`ferrite_core::acars::JOIN_MAX`], 1760 characters) with a few
/// others. About 3.2 KB of RAM, no more than when two blocks were the most joined (the `log_ram` test).
pub const KEEP: usize = 16;
pub const POOL: usize = 2400;
pub type AcarsLog = Log<KEEP, POOL>;

/// ACARS-3: the frequencies ◀▶ step through (10 Hz units), the first the default: 131.550 worldwide, then North
/// America's others, Japan's and Europe's; Europe's 131.825 and 131.525 come last, so a stored choice (an index)
/// keeps its frequency.
pub const FREQS: [Freq10; 9] = [13_155_000, 13_172_500, 13_002_500, 12_912_500, 13_045_000, 13_145_000, 13_690_000, 13_182_500, 13_152_500];

/// ACARS-3.1: the setting's stop after [`FREQS`]: the active slot's frequency (a VFO or a channel), any frequency.
pub const SLOT: u8 = FREQS.len() as u8;

/// ACARS-3.2 (decision 490): how many of your own frequencies the settings keep ([`crate::settings::Settings::acars_own`]);
/// the setting's index for the first, after [`SLOT`] (so the indices stored before stay), and for the last.
pub const OWN: usize = 8;
pub const OWN_BASE: u8 = SLOT + 1;
pub const OWN_END: u8 = OWN_BASE + OWN as u8 - 1;
/// ACARS-3.2: where your own may be: the VHF airband, 118.000 to 137.000 MHz (10 Hz units).
pub const OWN_RANGE: core::ops::RangeInclusive<Freq10> = 11_800_000..=13_700_000;

/// ACARS-3.2: one of your own as typed (Ferrite Console's Radio Settings › ACARS frequencies): MHz ("131.125"), or
/// empty for none (0); else why not.
pub fn own_parse(text: &[u8]) -> Result<Freq10, &'static str> {
    if text.trim_ascii().is_empty() {
        return Ok(0);
    }
    match crate::chfield::parse_mhz(text.trim_ascii()) {
        Some(f) if OWN_RANGE.contains(&f) => Ok(f),
        Some(_) => Err("in the airband: 118.000 to 137.000 MHz"),
        None => Err("a frequency in MHz, as 131.125"),
    }
}

/// ACARS-3.2: one of your own as the radio shows it ("131.125"; empty for none), for Ferrite Console.
pub fn own_text(f: Freq10) -> ferrite_ui::text::Buf<16> {
    let mut b = ferrite_ui::text::Buf::new();
    if f != 0 {
        crate::screens::lists::mhz_text(f, &mut b);
    }
    b
}

/// ACARS-12 (decision 490): a scan waits this long on a frequency once the radio listens there, ...
pub const SCAN_DWELL_MS: u32 = 2500;
/// ... this long after a frame heard there, ...
pub const SCAN_HOLD_MS: u32 = 4000;
/// ... and while its squelch is open, but not past this long without a frame (a carrier that never ends).
pub const SCAN_OPEN_MAX_MS: u32 = 15_000;
/// A frequency the radio never says it listens on (no VHF receiver) is left after this long.
pub const SCAN_TUNE_MAX_MS: u32 = 5000;

/// ACARS-12: a scan running (RAM only: the frequency picked, the setting, never moves).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Scan {
    /// The place in the scan's set ([`scan_set`]) and its frequency.
    pub pos: u8,
    pub freq: Freq10,
    /// A frame heard on this frequency: the wait after the mark is [`SCAN_HOLD_MS`], else [`SCAN_DWELL_MS`].
    held: bool,
    /// The log's frames counted as last seen (a new frame moves it).
    frames: u16,
    /// When the scan moved here; when the radio first listened here or the last frame came (0: not yet); the last
    /// moment something kept it here.
    at: u32,
    base: u32,
    mark: u32,
}

/// ACARS-3, ACARS-3.1, ACARS-3.2: the setting's stops in ◀▶'s order: the fixed list, your own set, then the slot's.
fn stops(own: &[u32; OWN], f: &mut dyn FnMut(u8)) {
    (0..SLOT).for_each(&mut *f);
    (0..OWN as u8).filter(|&i| own[i as usize] != 0).for_each(|i| f(OWN_BASE + i));
    f(SLOT);
}

/// The ones of [`FREQS`] a scan walks with the region Russia: the worldwide one and Europe's (the others are North
/// America's and Japan's).
const FREQS_RU: [Freq10; 4] = [13_155_000, 13_172_500, 13_152_500, 13_182_500];

/// ACARS-12: the scan's frequency `k` (None past the end): your own when two or more are set, else the fixed list
/// (in Russia [`FREQS_RU`]).
pub fn scan_set(own: &[Freq10; OWN], region: Region, k: usize) -> Option<Freq10> {
    if own.iter().filter(|&&f| f != 0).count() >= 2 {
        own.iter().copied().filter(|&f| f != 0).nth(k)
    } else if region == Region::Russia {
        FREQS_RU.get(k).copied()
    } else {
        FREQS.get(k).copied()
    }
}

/// ACARS-3: the setting after `cur` (`d` 1) or before it (-1), wrapping; an unset own frequency counts as the first.
#[inline(never)]
pub fn step(own: &[u32; OWN], cur: u8, d: i32) -> u8 {
    let (mut list, mut n) = ([0u8; SLOT as usize + 1 + OWN], 0);
    stops(own, &mut |i| {
        list[n] = i;
        n += 1;
    });
    let at = list[..n].iter().position(|&i| i == cur).unwrap_or(0) as i32;
    list[(at + d).rem_euclid(n as i32) as usize]
}

/// A flight or an aircraft as compared: no hyphens (the aircraft's own address has none), nor zeros before the number
/// (SU0123 is SU123).
fn bare(s: &[u8]) -> impl Iterator<Item = u8> + '_ {
    let mut n = 0;
    s.iter().copied().filter(move |&c| {
        let keep = c != b'-' && !(c == b'0' && n == 2);
        n += keep as usize;
        keep
    })
}

/// Where an aircraft last said it was, for the map.
#[derive(Clone, Copy)]
pub struct Plane {
    /// Its registration as the map knows it (0: none here).
    pub key: u16,
    /// Its flight, else its registration.
    name: [u8; 8],
    /// From the PC (the link's `PLANES`), not heard: its altitude (10 m) and speed (km/h).
    pub net: Option<(i16, u16)>,
    pub pos: crate::data::Pos,
    pub at_s: u32,
    /// In the PC's words (`PLANE_INFO`): its type and route, or what is wrong.
    pub info: ferrite_ui::text::Buf<INFO>,
}

impl Plane {
    pub fn name(&self) -> &[u8] {
        acars::field(&self.name)
    }

    /// How long after its place (s) it is dimmed, and gone: the PC says each every few seconds.
    pub fn ages(&self) -> (u32, u32) {
        if self.net.is_some() { (60, 180) } else { (600, 3600) }
    }
}

/// The aircraft kept: a new one takes the place of the one heard longest ago.
pub const PLANES: usize = 20;
/// The longest [`Plane::info`].
pub const INFO: usize = 28;
/// The pages of airports' weather and forecasts kept, and the longest text of one.
pub const AIRPORTS: usize = 15;
pub const WEATHER: usize = 230;

/// The messages heard since power-on.
pub struct AcarsLive {
    log: RefCell<AcarsLog>,
    planes: RefCell<[Plane; PLANES]>,
    /// Airports' weather from the PC: the airport and the time, then a line each.
    weather: RefCell<[ferrite_ui::text::Buf<WEATHER>; AIRPORTS]>,
}

impl Default for AcarsLive {
    fn default() -> Self {
        Self::new()
    }
}

impl AcarsLive {
    pub const fn new() -> Self {
        const NONE: Plane = Plane { key: 0, name: [0; 8], net: None, pos: crate::data::Pos { lat: 0, lon: 0 }, at_s: 0, info: ferrite_ui::text::Buf::new() };
        AcarsLive { log: RefCell::new(Log::new()), planes: RefCell::new([NONE; PLANES]), weather: RefCell::new([const { ferrite_ui::text::Buf::new() }; AIRPORTS]) }
    }

    /// A frame's bytes after SOH, heard at `now_s` on `freq` (ACARS-2.1). A frame that doesn't parse is
    /// dropped; one with a bad CRC is mended where one or two bits are wrong ([`acars::mend`]; the characters' wrong
    /// parity stays counted), else kept, marked.
    pub fn frame(&self, bytes: &[u8], freq: Freq10, now_s: u32) -> Result<(), acars::Error> {
        let mut f = acars::parse(bytes)?;
        if !f.crc_ok {
            let mut b = [0u8; ferrite_core::acarsrx::FRAME_MAX];
            let n = bytes.len().min(b.len());
            b[..n].copy_from_slice(&bytes[..n]);
            if acars::mend(&mut b[..n]) {
                match acars::parse(&b[..n]) {
                    Ok(m) if m.crc_ok => {
                        let parity = f.parity;
                        f = m;
                        f.parity = parity;
                    }
                    _ => {}
                }
            }
        }
        self.push(&f, freq, now_s);
        Ok(())
    }

    #[inline(never)]
    fn push(&self, f: &Frame, freq: Freq10, now_s: u32) {
        self.log.borrow_mut().push(f, freq, now_s);
        self.place(f, now_s);
    }

    /// The aircraft's place, if it says so here: from its message's first block (the later ones of a route hold
    /// waypoints, without the word that says so).
    fn place(&self, f: &Frame, now_s: u32) {
        if !f.crc_ok || f.up() || f.msgno[3] != b'A' {
            return;
        }
        let Some((lat, lon)) = acars::position(f.text()) else { return };
        self.put_plane(acars::field(&f.flight).trim_ascii(), f.reg(), crate::data::Pos { lat, lon }, None, now_s);
    }

    /// An aircraft's place: heard, or from the PC.
    pub fn put_plane(&self, flight: &[u8], reg: &[u8], pos: crate::data::Pos, net: Option<(i16, u16)>, now_s: u32) {
        let key = crate::screens::aprs::call_key(reg);
        let by = if flight.is_empty() { reg } else { flight };
        let mut name = [0; 8];
        name.iter_mut().zip(by).for_each(|(d, &c)| *d = c);
        let mut l = self.planes.borrow_mut();
        // its own place, else a free one, else the oldest's
        if let Some(p) = l.iter_mut().min_by_key(|p| (p.key != key, p.key != 0, p.at_s)) {
            let info = if p.key == key { p.info } else { Default::default() };
            *p = Plane { key, name, net, pos, at_s: now_s, info };
        }
    }

    /// Aircraft `key`'s [`Plane::info`]. False: none such here.
    pub fn set_info(&self, key: u16, text: &[u8]) -> bool {
        self.planes.borrow_mut().iter_mut().find(|p| p.key == key && key != 0).map(|p| p.info.set(text)).is_some()
    }

    pub fn planes(&self) -> impl Iterator<Item = Plane> + '_ {
        (0..PLANES).map(|i| self.planes.borrow()[i]).filter(|p| p.key != 0)
    }

    /// How many airports' weather is here (the PC sends them from the first on).
    pub fn airports(&self) -> usize {
        self.weather.borrow().iter().take_while(|t| !t.is_empty()).count()
    }

    pub fn weather(&self, i: u8) -> ferrite_ui::text::Buf<WEATHER> {
        self.weather.borrow().get(i as usize).copied().unwrap_or_default()
    }

    /// Airport `i`'s weather; an empty one takes it off. False: no such place.
    pub fn set_weather(&self, i: u8, text: &[u8]) -> bool {
        self.weather.borrow_mut().get_mut(i as usize).map(|t| t.set(text)).is_some()
    }

    /// Time passes: a message whose last block is overdue is kept as it is (ACARS-2.4).
    pub fn tick(&self, now_s: u32) {
        self.log.borrow_mut().tick(now_s);
    }

    pub fn len(&self) -> u16 {
        self.log.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many of those here the store has in flash too: its newest.
    pub fn stored(&self) -> u16 {
        self.log.borrow().stored()
    }

    /// Message `seq` is in the flash now.
    pub fn set_stored(&self, seq: u16) {
        self.log.borrow_mut().set_stored(seq);
    }

    pub fn version(&self) -> u32 {
        self.log.borrow().version
    }

    /// Frames heard, those with a bad CRC, and copies dropped.
    pub fn counts(&self) -> (u16, u16, u16) {
        let l = self.log.borrow();
        (l.frames, l.bad, l.dups)
    }

    /// Message `i` (0 the newest), its text copied into `text` (cut to its length); the text's length.
    pub fn get(&self, i: u16, text: &mut [u8]) -> Option<(Msg, usize)> {
        let l = self.log.borrow();
        let (m, t) = l.get(i)?;
        let n = t.len().min(text.len());
        text[..n].copy_from_slice(&t[..n]);
        Some((m, n))
    }

    /// Where message `i`'s aircraft says it is ([`acars::position`]): only from the aircraft itself and with its CRC good.
    pub fn pos(&self, i: u16) -> Option<crate::data::Pos> {
        let l = self.log.borrow();
        let (_, t) = l.get(i).filter(|(m, _)| m.crc_ok() && !m.up())?;
        acars::position(t).map(|(lat, lon)| crate::data::Pos { lat, lon })
    }

    /// The log itself, to read a message's text where it is (up to [`ferrite_core::acars::JOIN_MAX`]: too long to
    /// copy onto the stack). Nothing may be heard while it is held.
    pub fn log(&self) -> core::cell::Ref<'_, AcarsLog> {
        self.log.borrow()
    }

    pub fn clear(&self) {
        self.log.borrow_mut().clear();
        self.planes.borrow_mut().iter_mut().for_each(|p| p.key = 0);
    }
}

impl crate::App {
    /// ACARS-11: the decoder wanted: the ACARS mode running and the radio listening on the frequency picked.
    pub fn acars_decoding(&self, live: &ferrite_core::msg::LiveAll) -> bool {
        let want = self.acars_freq();
        let on = self.radio.mode == crate::screens::activity::Mode::Acars;
        want != 0 && on && matches!(live.mode, ferrite_core::msg::ModeLive::Acars { freq, .. } if freq == want)
    }

    /// ACARS-11: the frequency the radio is to listen on: ACARS-11.1's bench override, the scan's (ACARS-12), or
    /// the one picked.
    pub fn acars_freq(&self) -> Freq10 {
        match (self.radio.acars_test, self.radio.acars_scan) {
            (0, Some(s)) => s.freq,
            (0, None) => self.acars_pick(),
            (f, _) => f,
        }
    }

    /// ACARS-3: the frequency picked with ◀▶: one of [`FREQS`], the active slot's ([`SLOT`], ACARS-3.1), or one of
    /// your own (ACARS-3.2: as last read from the store, [`App::acars_own_load`]; 0 until then, so the radio waits;
    /// one since unset reads the default).
    pub fn acars_pick(&self) -> Freq10 {
        let i = self.set.acars_freq;
        match FREQS.get(i as usize) {
            Some(&f) => f,
            None if i == SLOT => self.slot(self.active).freq(),
            None => self.radio.acars_own_f,
        }
    }

    /// ACARS-3.1: picked on the active slot's frequency while that is outside the airband ([`OWN_RANGE`]): the radio
    /// still listens there (the owner's choice), and the screen warns "not airband".
    pub fn acars_slot_off_band(&self) -> bool {
        self.set.acars_freq == SLOT && !OWN_RANGE.contains(&self.slot(self.active).freq())
    }

    /// ACARS-3.2: the store's list `own` seen (read when the ACARS screen needs it, or just written): the frequency
    /// picked, when it is one of them, kept (4 bytes; the list itself stays in flash).
    pub fn acars_own_load(&mut self, own: &[Freq10; OWN]) {
        let i = self.set.acars_freq.wrapping_sub(OWN_BASE) as usize;
        self.radio.acars_own_f = match own.get(i) {
            Some(&f) if f != 0 => f,
            Some(_) => FREQS[0],
            None => 0,
        };
    }

    /// ACARS-12: SIDE2 on the ACARS screen starts a scan (the store's list read once), or stops it (back on the
    /// frequency picked).
    pub fn acars_scan_toggle(&mut self, st: &impl crate::chan::ChannelStore) {
        self.radio.acars_scan = match self.radio.acars_scan {
            Some(_) => None,
            None => {
                let freq = scan_set(&st.data().acars_own(), self.set.tx_region(), 0).unwrap_or(FREQS[0]);
                Some(Scan { pos: 0, freq, held: false, frames: u16::MAX, at: self.now, base: 0, mark: 0 })
            }
        };
    }

    /// ACARS-12: one turn of a scan: it waits on a frequency [`SCAN_DWELL_MS`] once the radio listens there, while
    /// the squelch is open (up to [`SCAN_OPEN_MAX_MS`] without a frame), and [`SCAN_HOLD_MS`] after each frame
    /// heard; then on to the next, round the set. It ends with the ACARS mode.
    pub fn acars_scan_tick(&mut self, live: &ferrite_core::msg::LiveAll, st: &impl crate::chan::ChannelStore) {
        let on = self.radio.mode == crate::screens::activity::Mode::Acars;
        if on && self.set.acars_freq >= OWN_BASE && self.radio.acars_own_f == 0 {
            self.acars_own_load(&st.data().acars_own()); // ACARS-3.2: read as the screen opens
        }
        let Some(mut s) = self.radio.acars_scan else { return };
        if !on || self.radio.acars_test != 0 {
            self.radio.acars_scan = None;
            return;
        }
        let now = self.now;
        let frames = st.data().acars().map_or(0, |l| l.counts().0);
        let listening = self.acars_decoding(live);
        if s.frames == u16::MAX {
            s.frames = frames;
        }
        let next = if !listening {
            s.base == 0 && now.wrapping_sub(s.at) >= SCAN_TUNE_MAX_MS
        } else {
            if s.base == 0 {
                (s.base, s.mark) = (now | 1, now);
            }
            if frames != s.frames {
                (s.frames, s.base, s.mark, s.held) = (frames, now | 1, now, true);
            }
            if matches!(live.mode, ferrite_core::msg::ModeLive::Acars { open: true, .. }) && now.wrapping_sub(s.base) < SCAN_OPEN_MAX_MS {
                s.mark = now;
            }
            now.wrapping_sub(s.mark) >= if s.held { SCAN_HOLD_MS } else { SCAN_DWELL_MS }
        };
        if next {
            let own = st.data().acars_own();
            let (pos, freq) = match scan_set(&own, self.set.tx_region(), s.pos as usize + 1) {
                Some(f) => (s.pos + 1, f),
                None => (0, scan_set(&own, self.set.tx_region(), 0).unwrap_or(FREQS[0])),
            };
            s = Scan { pos, freq, held: false, frames, at: now, base: 0, mark: 0 };
        }
        self.radio.acars_scan = Some(s);
    }

    /// Follows a flight or an aircraft from now on (empty: none): its messages get a dot in the list, a toast and the
    /// alert tone ([`crate::screens::acars::follow_tick`]); those listed already don't sound.
    pub(crate) fn acars_follow(&mut self, who: &[u8], st: &impl crate::chan::ChannelStore) {
        self.set.acars_track.set(who);
        self.radio.acars_hit = self.acars_followed(st).map_or(0, |(_, m)| m.seq);
        self.show_toast(b"Following", if who.is_empty() { b"off" } else { who }, false);
    }

    /// Whether a message is the flight's or aircraft's followed (its CRC good: the letters are as sent).
    pub(crate) fn acars_follows(&self, m: &Msg) -> bool {
        let who = || bare(self.set.acars_track.as_bytes());
        m.crc_ok() && who().next().is_some() && [m.flight(), m.reg()].iter().any(|s| bare(s).eq(who()))
    }

    /// The newest message listed of the one followed.
    pub(crate) fn acars_followed(&self, st: &impl crate::chan::ChannelStore) -> Option<(u16, Msg)> {
        let l = st.data().acars().filter(|_| !self.set.acars_track.is_empty())?;
        (0..l.len()).find_map(|i| l.get(i, &mut []).map(|(m, _)| (i, m)).filter(|(_, m)| self.acars_follows(m)))
    }

    /// ACARS-11: a frame heard (its bytes after SOH, to the CRC), into the list as heard now on the frequency the
    /// radio listens on.
    pub fn acars_heard(&self, st: &impl crate::chan::ChannelStore, bytes: &[u8]) {
        if let Some(live) = st.data().acars() {
            let _ = live.frame(bytes, self.acars_freq(), self.up_s());
        }
    }

    /// ACARS-2.4: time passes for the messages waiting for their next block.
    pub fn acars_tick(&self, st: &impl crate::chan::ChannelStore) {
        if let Some(live) = st.data().acars() {
            live.tick(self.up_s());
        }
    }
}

/// The sample traffic (ACARS-8): made-up messages in the right format, Canadian and US carriers near Vancouver.
/// One uplink, one with a bad CRC, one of two blocks, one ground station's squitter (ACARS-7.1). Each with how long before the feed it came. Linked into the
/// firmware only by the bench builds' `acars feed`.
pub mod sample {
    use super::AcarsLive;
    use ferrite_core::acars::{encode, Fields, DEL, NAK};

    const fn down(reg: &'static [u8], label: &[u8; 2], block: u8, msgno: &'static [u8], flight: &'static [u8], text: &'static [u8]) -> Fields<'static> {
        Fields { mode: b'2', reg, ack: NAK, label: *label, block, msgno, flight, text, more: false }
    }

    const fn up(reg: &'static [u8], label: &[u8; 2], block: u8, text: &'static [u8]) -> Fields<'static> {
        Fields { mode: b'2', reg, ack: b'3', label: *label, block, msgno: b"", flight: b"", text, more: false }
    }

    const fn more(f: Fields<'static>) -> Fields<'static> {
        Fields { more: true, ..f }
    }

    /// (seconds before the feed, the frame, its CRC spoiled), oldest first.
    pub static FRAMES: [(u16, Fields<'static>, bool); 12] = [
        (600, up(b"", b"SQ", b'A', b"02XSYVRCYVR04912N12311WV136975/"), false),
        (540, down(b"C-FWSX", b"QB", b'2', b"M11A", b"WS1702", b"OFF 0706 CYVR/CYYC"), false),
        (420, down(b"C-FGKZ", b"H1", b'5', b"M03A", b"AC0322", b"REQ WX UPDATE CYYZ AND ALTN CYOW"), false),
        (240, down(b"C-GKQB", b"80", b'1', b"M22A", b"PD0442", b"POS N4912.3 W12241.8,FL120,CYVR/CYYJ,ETA 0731"), false),
        (418, more(down(b"C-FIUA", b"H1", b'3', b"M01A", b"AC0115", b"POSN49123W123158,0712,350,CYVR,KSFO,")), false),
        (417, down(b"C-FIUA", b"H1", b'4', b"M01B", b"AC0115", b"FOB 182,SAT -52,WIND 270/085,NO DELAY EXPECTED"), false),
        (160, up(b"C-GWSZ", b"RA", b'B', b"METAR CYVR 240700Z 09008KT 15SM -RA BKN030 07/05 A2990"), false),
        (120, down(b"C-GWSZ", &[b'_', DEL], b'6', b"M02A", b"WS0123", b""), false),
        (95, down(b"N37502", b"5Z", b'7', b"M14A", b"UA0947", b"/ IN KSFO 0711 FUEL 042"), false),
        (70, down(b"N619AS", b"H1", b'8', b"M31A", b"AS0207", b"POSN47271W122187,0713,280,KSEA,KLAX"), true),
        (40, down(b"C-GTSF", b"SA", b'9', b"M07A", b"TS0811", b"0EV071240V"), false),
        (10, Fields { mode: b'2', reg: b"C-FJZS", ack: NAK, label: *b"Q0", block: b'1', msgno: b"", flight: b"", text: b"", more: false }, false),
    ];

    /// The first `n` sample frames, heard as if `now_s` was when the last came; the frames put in.
    pub fn feed(live: &AcarsLive, n: usize, freq: ferrite_core::freq::Freq10, now_s: u32) -> usize {
        let mut order: [usize; FRAMES.len()] = core::array::from_fn(|i| i);
        // oldest first, so the newest is at the top
        order.sort_unstable_by_key(|&i| core::cmp::Reverse(FRAMES[i].0));
        let mut b = [0u8; 256];
        let mut put = 0;
        for &i in order.iter().filter(|&&i| i < n) {
            let (ago, f, bad) = &FRAMES[i];
            let len = encode(f, &mut b);
            if *bad {
                b[len - 3] ^= 0x5A; // the CRC's first byte
            }
            if live.frame(&b[..len], freq, now_s.wrapping_sub(*ago as u32)).is_ok() {
                put += 1;
            }
        }
        live.tick(now_s);
        put
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ACARS-8: the samples are eleven messages, the two blocks joined, two uplinks (one a squitter), one with a bad
    /// CRC, all parsed.
    #[test]
    fn the_samples_make_eleven_messages() {
        let live = AcarsLive::new();
        assert_eq!(sample::feed(&live, 99, FREQS[0], 1000), 12);
        assert_eq!(live.len(), 11);
        let mut t = [0u8; 512];
        let all: std::vec::Vec<_> = (0..11).map(|i| live.get(i, &mut t).unwrap().0).collect();
        assert_eq!(all.iter().filter(|m| m.up()).count(), 2);
        assert_eq!(all.iter().filter(|m| !m.crc_ok()).count(), 1);
        assert_eq!(all.iter().filter(|m| m.blocks == 2).count(), 1);
        let (m, n) = live.get(0, &mut t).unwrap();
        assert_eq!((m.reg(), n, m.at_s), (&b"C-FJZS"[..], 0, 990));
        // the newest heard again at once: a copy (ACARS-2.3)
        let mut b = [0u8; 64];
        let k = sample::FRAMES.len() - 1;
        let n = ferrite_core::acars::encode(&sample::FRAMES[k].1, &mut b);
        live.frame(&b[..n], FREQS[0], 1001).unwrap();
        assert_eq!((live.len(), live.counts()), (11, (13, 1, 1)));
        // one bit wrong in its registration: mended, so the same copy again, not a bad message
        b[3] ^= 4;
        live.frame(&b[..n], FREQS[0], 1002).unwrap();
        assert_eq!((live.len(), live.counts()), (11, (14, 1, 2)));
    }

    /// ACARS-2.4: joining eight blocks costs no RAM: the joined text is in the pool, and the log is no bigger than
    /// when two blocks were joined in buffers of their own (3232 bytes; 3216 now, Dec 4, 2026). The host's
    /// layout is the radio's: no field is wider than 4 bytes.
    #[test]
    fn log_ram() {
        std::println!("AcarsLog: {} bytes", core::mem::size_of::<AcarsLog>());
        assert!(core::mem::size_of::<AcarsLog>() <= 3232, "{}", core::mem::size_of::<AcarsLog>());
    }
}
