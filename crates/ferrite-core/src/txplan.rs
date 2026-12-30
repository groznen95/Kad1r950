//! Where transmit is allowed (manual chapter 15): each region's amateur bands (TX-1), the bands in 18-64 MHz (TX-4), the
//! emergency frequencies (TX-3) and the reasons a transmission is refused (TX-20). Plain tables and checks, so
//! the UI can say why before keying and the Radio task can apply the same rules when it keys (TX-17).

use crate::freq::{mhz, Freq10};

/// Region (MENU 0 9 4, setup page 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Region {
    Us,
    Canada,
    Uk,
    Europe,
    Australia,
    NewZealand,
    Japan,
    Other,
    /// After Other: the stored value is 1 + the index in [`Region::ALL`], so a new region goes last (decision 542).
    China,
    /// IARU Region 2 outside the US and Canada (decision 557), stored as 10.
    LatinAmerica,
    /// Stored as 11 (decision 557).
    Philippines,
    /// Stored as 12.
    Russia,
}

impl Region {
    pub const ALL: [Region; 12] = [
        Region::Us,
        Region::Canada,
        Region::Uk,
        Region::Europe,
        Region::Australia,
        Region::NewZealand,
        Region::Japan,
        Region::Other,
        Region::China,
        Region::LatinAmerica,
        Region::Philippines,
        Region::Russia,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Region::Us => "the US",
            Region::Canada => "Canada",
            Region::Uk => "the UK",
            Region::Europe => "Europe",
            Region::Australia => "Australia",
            Region::NewZealand => "New Zealand",
            Region::Japan => "Japan",
            Region::Other => "this region",
            Region::China => "China",
            Region::LatinAmerica => "Latin America",
            Region::Philippines => "the Philippines",
            Region::Russia => "Russia",
        }
    }

    /// The Americas' broadcast plan: FM de-emphasis 75 us (BCR-32) and MW on 10 kHz (HF-34).
    pub fn americas(self) -> bool {
        matches!(self, Region::Us | Region::Canada | Region::LatinAmerica)
    }

    /// Weather radio and SAME exist only here (WX-1, WX-3).
    pub fn has_weather(self) -> bool {
        matches!(self, Region::Us | Region::Canada)
    }
}

/// One transmit band: its name and edges (10 Hz units).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TxBand {
    pub name: &'static str,
    pub lo: Freq10,
    pub hi: Freq10,
}

const fn b(name: &'static str, lo: Freq10, hi: Freq10) -> TxBand {
    TxBand { name, lo, hi }
}

/// A region's amateur bands in 18-64 MHz (TX-4), as stock's HF work mode allows transmit on all of 18-64 MHz:
/// 17 m, 15 m, 12 m and 10 m everywhere, and 6 m by the region's allocation: 50-54 MHz in the Americas, Australia,
/// New Zealand, Japan, China and the Philippines, 50-52 MHz in the UK, Europe and elsewhere (IARU Region 1's common part).
pub fn hf(r: Region) -> &'static [TxBand] {
    const HF4: [TxBand; 4] = [
        b("17 m", mhz(18) + 6_800, mhz(18) + 16_800),
        b("15 m", mhz(21), mhz(21) + 45_000),
        b("12 m", mhz(24) + 89_000, mhz(24) + 99_000),
        b("10 m", mhz(28), mhz(29) + 70_000),
    ];
    const W54: [TxBand; 5] = [HF4[0], HF4[1], HF4[2], HF4[3], b("6 m", mhz(50), mhz(54))];
    const W52: [TxBand; 5] = [HF4[0], HF4[1], HF4[2], HF4[3], b("6 m", mhz(50), mhz(52))];
    match r {
        Region::Us
        | Region::Canada
        | Region::LatinAmerica
        | Region::Australia
        | Region::NewZealand
        | Region::Japan
        | Region::China
        | Region::Philippines => &W54,
        Region::Uk | Region::Europe | Region::Russia | Region::Other => &W52,
    }
}

/// A region's VHF/UHF amateur bands (TX-1's table): 2 m, 1.25 m where it exists, 70 cm.
pub fn bands(r: Region) -> &'static [TxBand] {
    const US: [TxBand; 3] = [b("2 m", mhz(144), mhz(148)), b("1.25 m", mhz(222), mhz(225)), b("70 cm", mhz(420), mhz(450))];
    const CA: [TxBand; 3] = [b("2 m", mhz(144), mhz(148)), b("1.25 m", mhz(219), mhz(225)), b("70 cm", mhz(430), mhz(450))];
    const AU: [TxBand; 2] = [b("2 m", mhz(144), mhz(148)), b("70 cm", mhz(420), mhz(450))];
    const NZ: [TxBand; 2] = [b("2 m", mhz(144), mhz(148)), b("70 cm", mhz(430), mhz(440))];
    const LA: [TxBand; 3] = [b("2 m", mhz(144), mhz(148)), b("1.25 m", mhz(220), mhz(225)), b("70 cm", mhz(430), mhz(440))];
    const ITU: [TxBand; 2] = [b("2 m", mhz(144), mhz(146)), b("70 cm", mhz(430), mhz(440))];
    match r {
        Region::Us => &US,
        Region::Canada => &CA,
        Region::LatinAmerica => &LA,
        Region::Australia => &AU,
        Region::NewZealand | Region::China => &NZ,
        Region::Uk | Region::Europe | Region::Japan | Region::Philippines | Region::Russia | Region::Other => &ITU,
    }
}

/// The emergency frequencies, each ±25 kHz (TX-3): 406.0-406.1, 243.0 and 121.5 MHz.
pub fn emergency(f: Freq10) -> bool {
    const M: Freq10 = 2_500;
    (mhz(406) - M..=mhz(406) + 10_000 + M).contains(&f)
        || (mhz(243) - M..=mhz(243) + M).contains(&f)
        || (mhz(121) + 50_000 - M..=mhz(121) + 50_000 + M).contains(&f)
}

/// Why a transmission is refused (TX-20, HF-24, XB-14), each with the fix the refused screen names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// Outside the region's bands (with Extend TX off).
    OutOfBand,
    /// Outside what the calibration and hardware allow (Extend TX on, or nowhere at all).
    NotCalibrated,
    RxOnlyChannel,
    /// Busy lockout: the channel is in use.
    Busy,
    Battery,
    /// The calibration sector or the MCU check failed (TX-13 to TX-15).
    Locked,
    /// Another transmission is in progress.
    InProgress,
    /// Automatic transmit without a callsign.
    NoCallsign,
    /// This build has no transmit code.
    RxOnlyBuild,
    /// HF mode on an SI4732 frequency or mode (HF-24).
    ReceiveOnlyHere,
    /// The crossband repeater is running (XB-14).
    Crossband,
    /// The TX frequency needs the band relay in the other state from RX (a split or shift across 64 MHz): the
    /// relay is never switched at key-up (TX-37).
    RelayMismatch,
    /// The slot is in AM: the BK4829 has no AM modulator (TX-20).
    AmRxOnly,
    /// The slot is in WFM: broadcast FM on the SI4732, receive only (BCR-33, TX-20.6).
    WfmRxOnly,
    /// An emergency frequency without a person's second PTT (TX-3, TX-35).
    Emergency,
    /// The timeout ended the last transmission and PTT is still held (TX-30).
    ReleasePtt,
    /// No PTT input has read released since power-on (SAFE-14).
    PttAtBoot,
    /// The duty limit: the transmitter is cooling (TX-31).
    Hot,
    /// The SI4732 is still playing a broadcast at key-up (TX-24: the UI stops it first, BCR-29; the Radio task's
    /// backstop, TX audit F11).
    Broadcast,
    /// TX-52: Console is connected over the cable (a link session there): the radio's own PTT doesn't key.
    Cable,
}

/// TX-37: a pair is allowed only when RX and TX need the band relay in the same state.
pub fn relay_ok(rx: Freq10, tx: Freq10) -> bool {
    crate::freq::needs_relay(rx) == crate::freq::needs_relay(tx)
}

/// Where transmit may go: the region's bands (TX-1) and its amateur bands in 18-64 MHz (TX-4), or, with Extend TX,
/// any frequency the hardware covers as stock's windows draw it (TX-41): all of 18-64 MHz as stock's HF work mode,
/// 136-174, 200-260 and 400-520 MHz. The calibration's own windows are intersected after this, in the Radio task's
/// sequencer (`TxCal::in_window`, `txseq::Req::cal_window`): the UI doesn't read them.
pub fn check(f: Freq10, region: Region, extend: bool) -> Result<(), Refusal> {
    if RU_LOCK {
        return ru_band(f).filter(|&b| b == RuBand::Lpd || !lpd_only()).map(|_| ()).ok_or(Refusal::OutOfBand);
    }
    if extend {
        // Calibration ∩ hardware: the TX chips' ranges; 18-64 MHz is stock's HF-mode window (CB included).
        let hw = [(18, 64), (136, 174), (200, 260), (400, 520)].iter().any(|&(lo, hi)| (mhz(lo)..mhz(hi)).contains(&f));
        return if hw { Ok(()) } else { Err(Refusal::NotCalibrated) };
    }
    if bands(region).iter().chain(hf(region)).any(|b| (b.lo..b.hi).contains(&f)) {
        Ok(())
    } else {
        Err(Refusal::OutOfBand)
    }
}

/// This build transmits only on [`ru_band`]'s channels: no setting, region or Extend TX opens anything else.
pub const RU_LOCK: bool = cfg!(feature = "ru-lock");

/// [`ru_low`] until 0 8 9 is set, on LPD and PMR: a hundredth and a half of Low's drive (about 1 W on 70 cm) for 10 mW
/// and 0.5 W. Below saturation the power falls faster than the drive, so it is divided by at least as much.
/// shortcut: worked out, not measured on a radio: 0 8 9 is there to set both by a power meter.
pub const RU_LOW: [u8; 2] = [1, 50];

// "Loktionov" mode (0 9 3 4: 0 or 1), then the permitted powers on LPD and PMR (0 8 9). The radio: one global, written by
// the UI task, read by it and the Radio task. On the PC, one per thread, as `ferrite_ui::theme`.
const RU_SET: u32 = u32::from_le_bytes([0, RU_LOW[0], RU_LOW[1], 0]);
#[cfg(target_os = "none")]
static RU: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(RU_SET);
#[cfg(not(target_os = "none"))]
std::thread_local! {
    static RU: core::cell::Cell<u32> = const { core::cell::Cell::new(RU_SET) };
}

/// The settings [`RU_LOCK`] goes by: [`check`] allows LPD's channels only, and [`ru_low`] on LPD and PMR.
pub fn set_ru(lpd_only: bool, low: [u8; 2]) {
    let v = u32::from_le_bytes([lpd_only as u8, low[0].clamp(1, 100), low[1].clamp(1, 100), 0]);
    #[cfg(target_os = "none")]
    RU.store(v, core::sync::atomic::Ordering::Relaxed);
    #[cfg(not(target_os = "none"))]
    RU.set(v);
}

fn ru_set() -> [u8; 4] {
    #[cfg(target_os = "none")]
    return RU.load(core::sync::atomic::Ordering::Relaxed).to_le_bytes();
    #[cfg(not(target_os = "none"))]
    RU.get().to_le_bytes()
}

pub fn lpd_only() -> bool {
    ru_set()[0] != 0
}

/// The permitted power's PA drive on `f`, percent of Low's; 100 where Low is within the rule.
pub fn ru_low(f: Freq10) -> u8 {
    match ru_band(f) {
        Some(RuBand::Lpd) if RU_LOCK => ru_set()[1],
        Some(RuBand::Pmr) if RU_LOCK => ru_set()[2],
        _ => 100,
    }
}

/// A licence-free service in Russia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuBand {
    Cb,
    Lpd,
    Pmr,
}

/// The licence-free service whose channel centre `f` is, if any (government decree 1800 of Oct 20, 2021, the
/// exemptions from registration): 4, CB 26.960-27.410 MHz without five centres, up to 4 W; 13, 433.075-434.750 MHz, up
/// to 10 mW; 18, 446.0-446.1 MHz, up to 0.5 W. Channel centres only, so a signal can't sit across a band's edge.
pub fn ru_band(f: Freq10) -> Option<RuBand> {
    const NOT_CB: [Freq10; 5] = [2_699_500, 2_704_500, 2_709_500, 2_714_500, 2_719_500];
    let on = |lo: Freq10, hi: Freq10, step: Freq10| (lo..=hi).contains(&f) && (f - lo).is_multiple_of(step);
    if on(2_696_500, 2_740_500, 1_000) && !NOT_CB.contains(&f) {
        Some(RuBand::Cb)
    } else if on(43_307_500, 43_475_000, 2_500) {
        Some(RuBand::Lpd)
    } else if on(44_600_625, 44_609_375, 1_250) {
        Some(RuBand::Pmr)
    } else {
        None
    }
}

impl RuBand {
    pub fn name(self) -> &'static str {
        match self {
            RuBand::Cb => "CB",
            RuBand::Lpd => "LPD",
            RuBand::Pmr => "PMR",
        }
    }
}

/// Channel `n` (1 up) of a service as other radios number it, if there is one: LPD 1-68, PMR 1-8, CB 1-40.
pub fn ru_freq(b: RuBand, n: u8) -> Option<Freq10> {
    /// CB channel n is 26.965 MHz and this many 10 kHz steps: 23 is above 24 and 25, five centres aren't used.
    #[rustfmt::skip]
    const CB: [u8; 40] = [
        0, 1, 2, 4, 5, 6, 7, 9, 10, 11, 12, 14, 15, 16, 17, 19, 20, 21, 22, 24,
        25, 26, 29, 27, 28, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44,
    ];
    let k = n.checked_sub(1)?;
    let f = match b {
        RuBand::Cb => 2_696_500 + *CB.get(k as usize)? as Freq10 * 1_000,
        RuBand::Lpd => 43_307_500 + k as Freq10 * 2_500,
        RuBand::Pmr => 44_600_625 + k as Freq10 * 1_250,
    };
    (ru_band(f) == Some(b)).then_some(f)
}

/// The licence-free channel whose centre `f` is, by its number.
pub fn ru_channel(f: Freq10) -> Option<(RuBand, u8)> {
    let b = ru_band(f)?;
    (1..=68).find(|&n| ru_freq(b, n) == Some(f)).map(|n| (b, n))
}

/// LPD and PMR key at one of two powers: limited to the band's rule, or the radio's full power (High).
pub fn ru_two_powers(f: Freq10) -> bool {
    RU_LOCK && matches!(ru_band(f), Some(RuBand::Lpd | RuBand::Pmr))
}

/// CB and PMR channels are 10 and 12.5 kHz apart: always narrow FM there.
pub fn ru_narrow(f: Freq10) -> bool {
    RU_LOCK && matches!(ru_band(f), Some(RuBand::Cb | RuBand::Pmr))
}

/// The region's band nearest f, for "outside the 70 cm band in Canada (430-450)".
pub fn nearest(f: Freq10, region: Region) -> TxBand {
    let d = |b: &TxBand| if f < b.lo { b.lo - f } else { f.saturating_sub(b.hi) };
    *bands(region).iter().chain(hf(region)).min_by_key(|b| d(b)).unwrap_or(&hf(region)[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Russian channels, edges and the five CB centres left out.
    #[test]
    fn ru_channels() {
        let all: std::vec::Vec<_> = (mhz(18)..mhz(520)).filter_map(ru_band).collect();
        let n = |b| all.iter().filter(|&&x| x == b).count();
        assert_eq!((n(RuBand::Cb), n(RuBand::Lpd), n(RuBand::Pmr)), (40, 68, 8));
        assert_eq!(ru_band(mhz(27) + 13_500), Some(RuBand::Cb));
        assert_eq!(ru_band(mhz(433) + 7_500), Some(RuBand::Lpd));
        assert_eq!(ru_band(mhz(434) + 75_000), Some(RuBand::Lpd));
        assert_eq!(ru_band(mhz(446) + 625), Some(RuBand::Pmr));
        // every channel has its number, and the well-known ones theirs
        assert!((mhz(18)..mhz(520)).all(|f| ru_band(f).is_some() == ru_channel(f).is_some()));
        let named = [(mhz(433) + 25_000, (RuBand::Lpd, 8)), (mhz(446) + 1_875, (RuBand::Pmr, 2)), (mhz(27) + 13_500, (RuBand::Cb, 15)), (mhz(27) + 25_500, (RuBand::Cb, 23)), (mhz(27) + 40_500, (RuBand::Cb, 40))];
        named.into_iter().for_each(|(f, c)| assert_eq!(ru_channel(f), Some(c)));
        for f in [0, mhz(26) + 99_500, mhz(27) + 41_500, mhz(434) + 77_500, mhz(446), mhz(446) + 10_625] {
            assert_eq!(ru_band(f), None, "{f}");
        }
    }

    /// Locked, no region and no Extend TX opens anything but the channels: every 10 Hz step the radio can key.
    #[cfg(feature = "ru-lock")]
    #[test]
    fn ru_lock_holds() {
        for f in (mhz(18)..mhz(64)).chain(mhz(136)..mhz(174)).chain(mhz(200)..mhz(260)).chain(mhz(400)..mhz(520)) {
            let ok = ru_band(f).is_some();
            assert!(check(f, Region::Us, true).is_ok() == ok && check(f, Region::Europe, false).is_ok() == ok, "{f}");
        }
        for (r, extend) in Region::ALL.into_iter().flat_map(|r| [(r, false), (r, true)]) {
            for f in [mhz(28) + 40_000, mhz(145) + 50_000, mhz(156) + 80_000, mhz(223), mhz(433), mhz(446), mhz(462) + 56_250] {
                assert_eq!(check(f, r, extend), Err(Refusal::OutOfBand), "{r:?} {f}");
            }
        }
    }

    /// "Loktionov" mode: LPD's 68 channels and nothing else.
    #[cfg(feature = "ru-lock")]
    #[test]
    fn lpd_only_holds() {
        set_ru(true, RU_LOW);
        for f in (mhz(18)..mhz(64)).chain(mhz(136)..mhz(174)).chain(mhz(200)..mhz(260)).chain(mhz(400)..mhz(520)) {
            assert_eq!(check(f, Region::Us, true).is_ok(), ru_band(f) == Some(RuBand::Lpd), "{f}");
        }
        set_ru(false, RU_LOW);
        assert!(check(mhz(446) + 625, Region::Russia, false).is_ok());
    }

    /// TX-1.1: the region's band plan: inside it transmit is allowed, outside it refused.
    #[test]
    fn region_plans() {
        assert_eq!(check(mhz(146) + 52_000, Region::Us, false), Ok(()));
        assert_eq!(check(mhz(420) + 50_000, Region::Canada, false), Err(Refusal::OutOfBand));
        assert_eq!(check(mhz(420) + 50_000, Region::Us, false), Ok(()));
        assert_eq!(check(mhz(147), Region::Uk, false), Err(Refusal::OutOfBand));
        assert_eq!(check(mhz(28) + 40_000, Region::Japan, false), Ok(()));
        assert_eq!(check(mhz(162) + 55_000, Region::Us, true), Ok(()));
        assert_eq!(nearest(mhz(420) + 50_000, Region::Canada).name, "70 cm");
    }

    /// TX-9, TX-10.4, TX-10.5, SAFE-12.4: 1.25 m transmits like any band where the region has it (the US 222-225,
    /// Canada 219-225); Extend TX opens stock's 200-260 MHz window, 243.0 MHz included (its double PTT is TX-3's, in
    /// the sequencer), and stops at 260 MHz.
    #[test]
    fn band_125m_as_stock() {
        assert_eq!(check(mhz(223) + 50_000, Region::Us, false), Ok(()));
        assert_eq!(check(mhz(219) + 50_000, Region::Canada, false), Ok(()));
        assert_eq!(check(mhz(219) + 50_000, Region::Us, false), Err(Refusal::OutOfBand));
        assert_eq!(check(mhz(223) + 50_000, Region::Uk, false), Err(Refusal::OutOfBand), "no 1.25 m in the UK");
        assert_eq!(check(mhz(243), Region::Us, true), Ok(()));
        assert_eq!(check(mhz(200), Region::Uk, true), Ok(()));
        assert_eq!(check(mhz(260), Region::Us, true), Err(Refusal::NotCalibrated), "stock's window ends at 260");
    }

    /// TX-4, TX-41, SAFE-12.4: the region's amateur bands in 18-64 MHz (17 m to 6 m, 6 m by the region's allocation); with
    /// Extend TX, all of 18-64 MHz as stock's HF work mode, CB included; below 18 MHz never.
    #[test]
    fn hf_as_stock() {
        for f in [mhz(18) + 10_000, mhz(21) + 20_000, mhz(24) + 94_000, mhz(28) + 40_000, mhz(51)] {
            assert_eq!(check(f, Region::Uk, false), Ok(()), "{f}");
        }
        assert_eq!(check(mhz(52) + 52_500, Region::Us, false), Ok(()), "6 m: 50-54 in the US");
        assert_eq!(check(mhz(53), Region::Japan, false), Ok(()), "and Japan");
        assert_eq!(check(mhz(52) + 52_500, Region::Europe, false), Err(Refusal::OutOfBand), "50-52 in Europe");
        assert_eq!(check(mhz(27) + 18_500, Region::Us, false), Err(Refusal::OutOfBand), "CB: Extend TX only");
        assert_eq!(check(mhz(21) + 45_000, Region::Us, false), Err(Refusal::OutOfBand), "15 m's top edge");
        assert_eq!(check(mhz(27) + 18_500, Region::Us, true), Ok(()), "CB with Extend TX, as stock");
        assert_eq!(check(mhz(18), Region::Us, true), Ok(()));
        assert_eq!(check(mhz(64) - 1, Region::Us, true), Ok(()));
        assert_eq!(check(mhz(18) - 1, Region::Us, true), Err(Refusal::NotCalibrated), "below 18 MHz: never");
        assert_eq!(check(mhz(64), Region::Us, true), Err(Refusal::NotCalibrated), "64-136 MHz: never");
        assert_eq!(check(mhz(121) + 50_000, Region::Us, true), Err(Refusal::NotCalibrated), "airband");
        assert_eq!(nearest(mhz(55), Region::Us).name, "6 m");
    }

    #[test]
    fn emergency_frequencies() {
        assert!(emergency(mhz(121) + 50_000));
        assert!(emergency(mhz(243) + 2_000));
        assert!(emergency(mhz(406) + 5_000));
        assert!(!emergency(mhz(121) + 60_000));
        assert!(!emergency(mhz(146) + 52_000));
    }

    #[test]
    fn relay_pairs() {
        assert!(relay_ok(mhz(446), mhz(146) + 52_000), "cross-band, same relay state");
        assert!(!relay_ok(mhz(146) + 52_000, mhz(50) + 12_500), "2 m RX, 6 m TX");
        assert!(!relay_ok(mhz(28) + 40_000, mhz(146) + 52_000), "10 m RX, 2 m TX");
        assert!(relay_ok(mhz(28) + 40_000, mhz(29) + 60_000));
    }

    /// WX-3: weather radio and SAME only in the US and Canada; every region has a name for the refused screen.
    #[test]
    fn region_names_and_weather() {
        let names: std::vec::Vec<&str> = Region::ALL.iter().map(|r| r.name()).collect();
        assert_eq!(names, ["the US", "Canada", "the UK", "Europe", "Australia", "New Zealand", "Japan", "this region", "China", "Latin America", "the Philippines", "Russia"]);
        let wx: std::vec::Vec<Region> = Region::ALL.into_iter().filter(|r| r.has_weather()).collect();
        assert_eq!(wx, [Region::Us, Region::Canada]);
    }

    /// TX-1.1: each region's VHF/UHF plan, edges included at the bottom and excluded at the top.
    #[test]
    fn every_region_plan() {
        let plan = |r| bands(r).iter().map(|b| (b.name, b.lo, b.hi)).collect::<std::vec::Vec<_>>();
        assert_eq!(plan(Region::Australia), [("2 m", mhz(144), mhz(148)), ("70 cm", mhz(420), mhz(450))]);
        assert_eq!(plan(Region::NewZealand), [("2 m", mhz(144), mhz(148)), ("70 cm", mhz(430), mhz(440))]);
        assert_eq!(plan(Region::Other), [("2 m", mhz(144), mhz(146)), ("70 cm", mhz(430), mhz(440))]);
        // China (decision 542): 2 m 144-148, 70 cm 430-440, 6 m 50-54.
        assert_eq!(plan(Region::China), [("2 m", mhz(144), mhz(148)), ("70 cm", mhz(430), mhz(440))]);
        assert_eq!(check(mhz(147), Region::China, false), Ok(()));
        assert_eq!(check(mhz(440), Region::China, false), Err(Refusal::OutOfBand));
        assert_eq!(check(mhz(53), Region::China, false), Ok(()), "6 m: 50-54");
        assert_eq!(check(mhz(430), Region::NewZealand, false), Ok(()));
        assert_eq!(check(mhz(440), Region::NewZealand, false), Err(Refusal::OutOfBand));
        assert_eq!(check(mhz(147), Region::Australia, false), Ok(()));
        assert_eq!(nearest(mhz(1), Region::Other).name, "17 m", "below everything: the lowest band");
        assert_eq!(b("x", 1, 2), TxBand { name: "x", lo: 1, hi: 2 });
    }

    /// TX-1.1, TX-4 (decision 557): Latin America transmits on 6 m 50-54, 2 m 144-148, 1.25 m 220-225 and 70 cm
    /// 430-440 MHz; the Philippines on 6 m 50-54, 2 m 144-146 and 70 cm 430-440 MHz, no 1.25 m. Both keep 17 m to
    /// 10 m as every region does.
    #[test]
    fn latin_america_and_philippines_plans() {
        let plan = |r| bands(r).iter().map(|b| (b.name, b.lo, b.hi)).collect::<std::vec::Vec<_>>();
        let la = Region::LatinAmerica;
        assert_eq!(plan(la), [("2 m", mhz(144), mhz(148)), ("1.25 m", mhz(220), mhz(225)), ("70 cm", mhz(430), mhz(440))]);
        for (f, ok) in [
            (mhz(50), true),
            (mhz(54) - 1, true),
            (mhz(54), false),
            (mhz(144), true),
            (mhz(148) - 1, true),
            (mhz(148), false),
            (mhz(220), true),
            (mhz(220) - 1, false),
            (mhz(225) - 1, true),
            (mhz(225), false),
            (mhz(430), true),
            (mhz(430) - 1, false),
            (mhz(440) - 1, true),
            (mhz(440), false),
            (mhz(28) + 40_000, true),
        ] {
            assert_eq!(check(f, la, false).is_ok(), ok, "Latin America {f}");
        }
        let ph = Region::Philippines;
        assert_eq!(plan(ph), [("2 m", mhz(144), mhz(146)), ("70 cm", mhz(430), mhz(440))]);
        for (f, ok) in [
            (mhz(50), true),
            (mhz(54) - 1, true),
            (mhz(54), false),
            (mhz(144), true),
            (mhz(146) - 1, true),
            (mhz(146), false),
            (mhz(223) + 50_000, false),
            (mhz(430), true),
            (mhz(440) - 1, true),
            (mhz(440), false),
            (mhz(21) + 20_000, true),
        ] {
            assert_eq!(check(f, ph, false).is_ok(), ok, "Philippines {f}");
        }
        assert_eq!(nearest(mhz(223), ph).name, "2 m", "no 1.25 m: the nearest band");
    }

    /// SETUP-3 (decisions 542, 557): a region is stored as 1 + its index in `ALL`, so the order there never changes:
    /// China 9, Latin America 10, the Philippines 11, Russia 12.
    #[test]
    fn stored_order_is_fixed() {
        let at = |r| Region::ALL.iter().position(|&x| x == r).unwrap() + 1;
        assert_eq!((at(Region::Us), at(Region::Other), at(Region::China)), (1, 8, 9));
        assert_eq!((at(Region::LatinAmerica), at(Region::Philippines), at(Region::Russia)), (10, 11, 12));
    }
}
