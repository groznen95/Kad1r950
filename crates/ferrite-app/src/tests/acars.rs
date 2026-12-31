//! ACARS (chapter 27b, on trial): the screen's keys, pages and readback over the sample traffic.

use super::*;
use crate::data::Data;
use crate::sample::Sample;
use crate::screens::acars::Acars;
use crate::term::cmd::Line;
use std::string::String;

/// An app on the sample records (eleven ACARS messages), kept for the whole test.
struct A {
    app: App,
    s: Sample,
    t: u32,
    live: LiveAll,
}

impl A {
    fn new() -> Self {
        let mut app = App::new(crate::tests::set(), crate::tests::alert());
        app.set.backlight = 0;
        while app.pop_cmd().is_some() {}
        let mut a = A { app, s: Sample::new(), t: 1000, live: LiveAll::default() };
        a.wait(100);
        a
    }

    fn tap(&mut self, k: Key) {
        self.app.key_down(k, self.t, &self.s);
        self.t += 100;
        self.app.tick(self.t, &self.live, &self.s);
        self.app.key_up(k, self.t, &self.s);
        self.t += 50;
        self.app.tick(self.t, &self.live, &self.s);
    }

    fn wait(&mut self, ms: u32) {
        let end = self.t + ms;
        while self.t < end {
            self.t += 100;
            self.app.tick(self.t, &self.live, &self.s);
        }
    }

    fn acars(&self) -> Acars {
        match self.app.screen() {
            Screen::Acars(a) => a,
            s => panic!("not on ACARS: {s:?}"),
        }
    }

    fn render(&mut self) -> FrameBuffer {
        let mut fb = FrameBuffer::new();
        let dev = Device { clock_min: Some(19 * 60 + 6), gps: GpsState::Fix, battery_pct: 80, ..Default::default() };
        self.app.render(&mut fb, &self.live, &dev, &self.s);
        fb
    }

    /// The readback's `acars` line.
    fn line(&self) -> String {
        self.starts("acars")
    }

    /// The readback's line that starts with `w`.
    fn starts(&self, w: &str) -> String {
        let mut l = Line::new();
        let mut i = 0;
        while crate::uistate::line(&self.app, &self.s, &Device::default(), &self.live, i, &mut l) {
            let s = String::from_utf8_lossy(l.as_bytes()).into_owned();
            if s.starts_with(w) {
                return s;
            }
            i += 1;
        }
        panic!("no {w} line")
    }
}

/// ACARS-1, ACARS-9: MENU 0 3 8 opens the list on the newest message (the readback says so); BACK leaves it.
#[test]
fn the_menu_path_opens_the_list() {
    let mut a = A::new();
    for k in [Key::Menu, Key::Digit(0), Key::Digit(3), Key::Digit(8)] {
        a.tap(k);
    }
    let s = a.acars();
    assert!(!s.detail && !s.strip && s.cur.sel == 0);
    a.render();
    assert!(a.line().starts_with("acars page=\"list\" n=11 sel=0 freq=\"131.550\" strip=0 airlines=0"), "{}", a.line());
    a.tap(Key::Exit);
    assert!(!matches!(a.app.screen(), Screen::Acars(_)));
}

/// ACARS-3: ◀▶ on the list step through the frequencies and wrap; the setting keeps the choice.
#[test]
fn arrows_pick_the_frequency() {
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    a.tap(Key::Right);
    assert_eq!(a.app.set.acars_freq, 1);
    assert!(a.line().contains("freq=\"131.725\""), "{}", a.line());
    a.tap(Key::Left);
    a.tap(Key::Left);
    a.tap(Key::Left); // past the active slot's (ACARS-3.1)
    assert_eq!(a.app.set.acars_freq as usize, crate::acars::FREQS.len() - 1);
    assert!(a.line().contains("freq=\"131.525\""), "{}", a.line());
    let mut s = Settings::DEFAULT;
    s.acars_freq = 200;
    s.sanitize();
    assert_eq!(s.acars_freq, 0, "a damaged record's index reads the default");
}

/// ACARS-3: Europe's 131.825 and 131.525 are on the list, after the first seven (a stored choice keeps its
/// frequency): ◀ from the default (past the active slot's, ACARS-3.1) reaches 131.525, then 131.825, then 136.900.
#[test]
fn acars_3_europe_frequencies() {
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    a.tap(Key::Left);
    let first = [13_155_000, 13_172_500, 13_002_500, 12_912_500, 13_045_000, 13_145_000, 13_690_000];
    assert_eq!(crate::acars::FREQS[..7], first, "the stored indices 0-6 keep their frequencies");
    for want in ["131.525", "131.825", "136.900"] {
        a.tap(Key::Left);
        assert!(a.line().contains(&std::format!("freq=\"{want}\"")), "{}", a.line());
    }
}

/// ACARS-3.2: your own frequencies (the store's list, set from Ferrite Console) come after the fixed list, the unset
/// skipped, then the slot's; the radio listens on the one picked, read from the store as the screen opens (no other
/// frequency first); one since unset reads the default; an index past the last reads the default.
#[test]
fn acars_3_2_own_frequencies_follow_the_fixed_list() {
    use crate::acars::{OWN_BASE, SLOT};
    use ferrite_core::msg::RadioCmd;
    let mut a = A::new();
    a.s.data().request(crate::data::Op::AcarsOwn([12_935_000, 13_112_500, 0, 13_165_000, 0, 0, 0, 0]));
    a.app.open(crate::screens::nav::Dest::Acars);
    a.app.set.acars_freq = SLOT - 1;
    let mut seen = Vec::new();
    for _ in 0..5 {
        a.tap(Key::Right);
        seen.push(a.app.set.acars_freq);
    }
    assert_eq!(seen, [OWN_BASE, OWN_BASE + 1, OWN_BASE + 3, SLOT, 0]);
    a.tap(Key::Left);
    a.tap(Key::Left);
    assert_eq!(a.app.set.acars_freq, OWN_BASE + 3);
    assert_eq!(a.app.acars_freq(), 13_165_000);
    assert!(a.line().contains("freq=\"131.650\""), "{}", a.line());
    // closed and opened again: the list is read from the store, and the radio goes straight there
    a.tap(Key::Exit);
    a.wait(200);
    assert_eq!(a.app.radio.acars_own_f, 0, "nothing kept while the screen is shut");
    while a.app.pop_cmd().is_some() {}
    a.app.open(crate::screens::nav::Dest::Acars);
    a.wait(200);
    let mut cmds = Vec::new();
    while let Some(c) = a.app.pop_cmd() {
        cmds.push(c);
    }
    let rx: Vec<_> = cmds.iter().filter(|c| matches!(c, RadioCmd::AcarsRx(_))).collect();
    assert_eq!(rx, [&RadioCmd::AcarsRx(13_165_000)], "{cmds:?}");
    // one since unset (a later write) reads the default
    a.s.data().request(crate::data::Op::AcarsOwn([0; 8]));
    a.tap(Key::Exit);
    a.app.open(crate::screens::nav::Dest::Acars);
    a.wait(200);
    assert_eq!(a.app.acars_freq(), 13_155_000);
    let mut s = Settings::DEFAULT;
    s.acars_freq = OWN_BASE + 7;
    s.sanitize();
    assert_eq!(s.acars_freq, OWN_BASE + 7);
    s.acars_freq = OWN_BASE + 8;
    s.sanitize();
    assert_eq!(s.acars_freq, 0);
    // as Console takes them typed
    use crate::acars::own_parse;
    assert_eq!(own_parse(b"131.125"), Ok(13_112_500));
    assert_eq!(own_parse(b" 129.35 "), Ok(12_935_000));
    assert_eq!(own_parse(b""), Ok(0));
    assert!(own_parse(b"146.520").is_err());
    assert!(own_parse(b"abc").is_err());
    assert_eq!(crate::acars::own_text(13_112_500).as_bytes(), b"131.125");
    assert!(crate::acars::own_text(0).as_bytes().is_empty());
}

/// The radio's side for a scan test: the ACARS mode listening where the App asks, the squelch as given.
fn follow(a: &mut A, ms: u32, open: bool) {
    let end = a.t + ms;
    while a.t < end {
        a.live.mode = ferrite_core::msg::ModeLive::Acars { freq: a.app.acars_freq(), rssi: -100, open };
        a.t += 100;
        a.app.tick(a.t, &a.live, &a.s);
    }
}

/// ACARS-12: SIDE2 scans your own frequencies (two or more set): 2.5 s on each once the radio listens there, on
/// while the squelch is open, 4 s after a frame heard, round the set; ◀▶ or SIDE2 stop it, back on the frequency
/// picked (the setting never moves); leaving the screen ends it.
#[test]
fn acars_12_side2_scans() {
    use ferrite_core::msg::RadioCmd;
    let mut a = A::new();
    a.s.data().request(crate::data::Op::AcarsOwn([12_935_000, 0, 13_112_500, 0, 0, 0, 0, 0]));
    a.app.open(crate::screens::nav::Dest::Acars);
    follow(&mut a, 300, false);
    a.tap(Key::Side(2));
    assert_eq!(a.app.acars_freq(), 12_935_000);
    a.render();
    assert!(a.line().contains("scan=\"129.350\""), "{}", a.line());
    follow(&mut a, 2000, false);
    assert_eq!(a.app.acars_freq(), 12_935_000, "still within the 2.5 s");
    follow(&mut a, 800, false);
    assert_eq!(a.app.acars_freq(), 13_112_500, "on to the next");
    // the squelch open keeps it there
    follow(&mut a, 6000, true);
    assert_eq!(a.app.acars_freq(), 13_112_500);
    // a frame: 4 s more after it
    let mut b = [0u8; 64];
    let k = ferrite_core::acars::encode(
        &ferrite_core::acars::Fields { mode: b'2', reg: b"N12345", ack: ferrite_core::acars::NAK, label: *b"Q0", block: b'A', ..Default::default() },
        &mut b,
    );
    a.app.acars_heard(&a.s, &b[..k - 1]);
    follow(&mut a, 3500, false);
    assert_eq!(a.app.acars_freq(), 13_112_500, "held after the frame");
    let (m, _) = a.s.data().acars().unwrap().get(0, &mut []).unwrap();
    assert_eq!(m.freq, 13_112_500, "heard on the frequency scanned");
    follow(&mut a, 700, false);
    assert_eq!(a.app.acars_freq(), 12_935_000, "round the set");
    while a.app.pop_cmd().is_some() {}
    a.tap(Key::Side(2));
    assert!(a.app.radio.acars_scan.is_none());
    assert_eq!((a.app.set.acars_freq, a.app.acars_freq()), (0, 13_155_000), "back on the one picked");
    let mut cmds = Vec::new();
    while let Some(c) = a.app.pop_cmd() {
        cmds.push(c);
    }
    assert!(cmds.contains(&RadioCmd::AcarsRx(13_155_000)), "{cmds:?}");
    // ◀▶ stop it too; BACK ends it
    a.tap(Key::Side(2));
    a.tap(Key::Right);
    assert!(a.app.radio.acars_scan.is_none());
    assert_eq!(a.app.set.acars_freq, 1);
    a.tap(Key::Side(2));
    a.tap(Key::Exit);
    follow(&mut a, 200, false);
    assert!(a.app.radio.acars_scan.is_none());
}

/// ACARS-12: with fewer than two of your own set the scan walks the fixed list; a carrier that never ends holds it
/// only 15 s.
#[test]
fn acars_12_scan_the_fixed_list() {
    let mut a = A::new();
    a.s.data().request(crate::data::Op::AcarsOwn([12_935_000, 0, 0, 0, 0, 0, 0, 0]));
    a.app.open(crate::screens::nav::Dest::Acars);
    a.tap(Key::Side(2));
    assert_eq!(a.app.acars_freq(), crate::acars::FREQS[0]);
    follow(&mut a, 3000, false);
    assert_eq!(a.app.acars_freq(), crate::acars::FREQS[1]);
    follow(&mut a, 14_000, true);
    assert_eq!(a.app.acars_freq(), crate::acars::FREQS[1], "held while open");
    follow(&mut a, 4000, true);
    assert_eq!(a.app.acars_freq(), crate::acars::FREQS[2], "but not for ever");
}

/// In Russia the scan walks the worldwide frequency and Europe's only, round and round.
#[test]
fn acars_scan_in_russia() {
    let mut a = A::new();
    a.app.set.set_region(Some(ferrite_core::txplan::Region::Russia));
    a.app.open(crate::screens::nav::Dest::Acars);
    a.tap(Key::Side(2));
    for f in [13_155_000, 13_172_500, 13_152_500, 13_182_500, 13_155_000] {
        assert_eq!(a.app.acars_freq(), f);
        follow(&mut a, 3000, false);
    }
}

/// ACARS-3.1: after the list, ◀▶ stop on the active slot's frequency (any: 131.125 here, on no list): the radio
/// listens there, the readback names the slot, a message heard keeps that frequency, and the choice is kept (a
/// damaged index past it reads the default).
#[test]
fn acars_3_1_the_active_slots_frequency() {
    use ferrite_core::msg::{ModeLive, RadioCmd};
    let mut a = A::new();
    a.app.slots[0].vfo = 13_112_500;
    a.app.open(crate::screens::nav::Dest::Acars);
    a.wait(200);
    a.tap(Key::Left);
    assert_eq!(a.app.set.acars_freq, crate::acars::SLOT);
    assert_eq!(a.app.acars_freq(), 13_112_500);
    a.render();
    assert!(a.line().contains("freq=\"131.125\" slot=\"A\""), "{}", a.line());
    let mut cmds = Vec::new();
    while let Some(c) = a.app.pop_cmd() {
        cmds.push(c);
    }
    assert!(cmds.contains(&RadioCmd::AcarsRx(13_112_500)), "{cmds:?}");
    a.live.mode = ModeLive::Acars { freq: 13_112_500, rssi: -110, open: false };
    a.wait(100);
    assert!(a.app.acars_decoding(&a.live));
    let mut b = [0u8; 64];
    let k = ferrite_core::acars::encode(
        &ferrite_core::acars::Fields { mode: b'2', reg: b"N12345", ack: ferrite_core::acars::NAK, label: *b"Q0", block: b'A', ..Default::default() },
        &mut b,
    );
    a.app.acars_heard(&a.s, &b[..k - 1]);
    let (m, _) = a.s.data().acars().unwrap().get(0, &mut []).unwrap();
    assert_eq!(m.freq, 13_112_500, "heard on the slot's frequency");
    a.tap(Key::Right);
    assert_eq!(a.app.set.acars_freq, 0, "and on round to 131.550");
    let mut s = Settings::DEFAULT;
    s.acars_freq = crate::acars::SLOT;
    s.sanitize();
    assert_eq!(s.acars_freq, crate::acars::SLOT);
    s.acars_freq = crate::acars::OWN_END + 1;
    s.sanitize();
    assert_eq!(s.acars_freq, 0);
}

/// ACARS-4, ACARS-7: ▲▼ move, OK opens the message, ◀▶ step to the next and back, BACK returns to the list where
/// it was; the readback names its fields.
#[test]
fn ok_opens_a_message_and_arrows_step() {
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    for _ in 0..7 {
        a.tap(Key::Down);
    }
    assert_eq!(a.acars().cur.sel, 7);
    a.tap(Key::Menu);
    assert!(a.acars().detail);
    let l = a.line();
    assert!(l.contains("page=\"message\"") && l.contains("flight=\"AC0115\" reg=\"C-FIUA\" label=\"H1\" up=0 crc=1 blocks=2"), "{l}");
    a.tap(Key::Left);
    assert_eq!(a.acars().cur.sel, 6);
    a.tap(Key::Right);
    a.tap(Key::Right);
    assert_eq!(a.acars().cur.sel, 8);
    a.tap(Key::Exit);
    let s = a.acars();
    assert!(!s.detail && s.cur.sel == 8);
}

/// ACARS-7.1: a ground station's squitter (ferrite#401's) shows its airport codes, not an airline; one whose text
/// doesn't decode shows none, rather than wrong ones.
#[test]
fn acars_7_1_a_squitter_shows_its_airport() {
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    let mut b = [0u8; 256];
    for (k, text) in [&b"02XSDTMEDLW05131N00737EV136975/"[..], b"02XSDTM EDLW05131N"].into_iter().enumerate() {
        let f = ferrite_core::acars::Fields { mode: b'2', reg: b"", ack: ferrite_core::acars::NAK, label: *b"SQ", block: b'A' + k as u8, msgno: b"", flight: b"", text, more: false };
        let n = ferrite_core::acars::encode(&f, &mut b);
        a.app.acars_heard(&a.s, &b[..n - 1]);
    }
    a.render();
    a.tap(Key::Down);
    a.tap(Key::Menu);
    a.render();
    assert!(a.line().contains("label=\"SQ\" up=1") && a.line().contains("airport=\"DTM EDLW\""), "{}", a.line());
    a.tap(Key::Left);
    a.render();
    assert!(a.line().contains("airport=\"-\""), "{}", a.line());
    // the sample's squitter, the oldest: ▲ from the newest wraps to it
    a.tap(Key::Exit);
    a.tap(Key::Up);
    a.tap(Key::Menu);
    a.render();
    assert!(a.line().contains("airport=\"YVR CYVR\""), "{}", a.line());
}

/// ACARS-7: ▲▼ scroll a long text a line at a time and stop at its end; the next message starts at the top.
#[test]
fn a_long_text_scrolls() {
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    a.tap(Key::Menu);
    for _ in 0..20 {
        a.tap(Key::Down);
    }
    a.render();
    a.render();
    // the newest (a link test) has no text: nothing to scroll
    assert_eq!(a.acars().line, 0);
    // 21 lines: a line feed every 10 characters (ACARS text often has its own lines)
    let mut long = [b'W'; 400];
    for k in (9..400).step_by(10) {
        long[k] = b'\n';
    }
    let f = ferrite_core::acars::Fields { mode: b'2', reg: b"C-FTJO", ack: ferrite_core::acars::NAK, label: *b"H1", block: b'1', msgno: b"M09A", flight: b"AC0001", text: &long[..210], more: false };
    let mut b = [0u8; 300];
    let n = ferrite_core::acars::encode(&f, &mut b);
    a.s.acars().unwrap().frame(&b[..n], 0, a.t / 1000).unwrap();
    a.tap(Key::Left); // (the page stayed on its message: the new one is before it)
    assert_eq!(a.acars().cur.sel, 0);
    a.tap(Key::Down);
    a.tap(Key::Down);
    a.render();
    assert_eq!(a.acars().line, 2);
    for _ in 0..20 {
        a.tap(Key::Down);
    }
    a.render();
    let end = a.acars().line;
    assert!(end > 2 && end < 21, "held at the text's end: {end}");
    a.tap(Key::Right);
    assert_eq!(a.acars().line, 0);
}

/// ACARS-5: # puts slot B's strip over the list (one row fewer) and takes it away; the selection stays shown.
#[test]
fn hash_toggles_the_strip() {
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    for _ in 0..9 {
        a.tap(Key::Down);
    }
    a.tap(Key::Hash);
    let s = a.acars();
    assert!(s.strip && s.cur.top > 0, "the 10th row is off a 9-row page (compact rows, ACARS-4): {s:?}");
    let fb = a.render();
    // the strip's background under the status bar
    assert_eq!(fb.at(120, ferrite_ui::widgets::SBAR_H + 2), ferrite_ui::gfx::SURFACE);
    a.tap(Key::Hash);
    assert!(!a.acars().strip);
}

/// ACARS-4: with no messages the list says so; ACARS-6: without the airline table the raw code is shown.
#[test]
fn an_empty_list_and_no_airline_table() {
    let mut a = A::new();
    a.s.acars().unwrap().clear();
    a.app.open(crate::screens::nav::Dest::Acars);
    a.render();
    assert!(a.line().contains("n=0"));
    a.tap(Key::Menu);
    assert!(!a.acars().detail, "nothing to open");
    // the sample store has no flash: no table, so the flight's own code
    let mut b = [0u8; 300];
    let f = ferrite_core::acars::Fields { mode: b'2', reg: b"C-FTJO", ack: ferrite_core::acars::NAK, label: *b"H1", block: b'1', msgno: b"M09A", flight: b"AC0001", text: b"HELLO", more: false };
    let n = ferrite_core::acars::encode(&f, &mut b);
    a.s.acars().unwrap().frame(&b[..n], 0, 1).unwrap();
    a.render();
    assert!(a.line().contains("airlines=0") && a.line().contains("n=1"));
}

/// ACARS-11: the screen runs the Radio task's ACARS mode on the frequency picked: AcarsRx(131.550) as it opens, ◀▶
/// retunes, BACK stops it (AcarsRx(0)). The decoder runs once the radio says it listens there (the header and the
/// readback say so), and a frame heard goes into the list.
#[test]
fn the_screen_tunes_the_radio_and_frames_come_in() {
    use ferrite_core::msg::{ModeLive, RadioCmd};
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    a.wait(200);
    let mut cmds = Vec::new();
    while let Some(c) = a.app.pop_cmd() {
        cmds.push(c);
    }
    assert!(cmds.contains(&RadioCmd::AcarsRx(13_155_000)), "{cmds:?}");
    assert!(!a.app.acars_decoding(&a.live), "not before the radio listens");
    a.render();
    assert!(a.line().ends_with("radio=0"), "{}", a.line());
    a.live.mode = ModeLive::Acars { freq: 13_155_000, rssi: -110, open: false };
    a.wait(100);
    assert!(a.app.acars_decoding(&a.live));
    a.render();
    assert!(a.line().ends_with("radio=1"), "{}", a.line());
    let n = a.s.data().acars().unwrap().len();
    let mut b = [0u8; 64];
    let k = ferrite_core::acars::encode(
        &ferrite_core::acars::Fields { mode: b'2', reg: b"C-GKOA", ack: ferrite_core::acars::NAK, label: *b"Q0", block: b'A', ..Default::default() },
        &mut b,
    );
    a.app.acars_heard(&a.s, &b[..k - 1]);
    assert_eq!(a.s.data().acars().unwrap().len(), n + 1, "the frame is in the list");
    a.tap(Key::Right);
    let mut cmds = Vec::new();
    while let Some(c) = a.app.pop_cmd() {
        cmds.push(c);
    }
    assert!(cmds.contains(&RadioCmd::AcarsRx(13_172_500)), "◀▶ retunes: {cmds:?}");
    assert!(!a.app.acars_decoding(&a.live), "the radio still on the old frequency");
    a.tap(Key::Exit);
    let mut cmds = Vec::new();
    while let Some(c) = a.app.pop_cmd() {
        cmds.push(c);
    }
    assert!(cmds.contains(&RadioCmd::AcarsRx(0)), "BACK stops it: {cmds:?}");
}

/// ACARS-4.2: * shows only the messages with text (the samples' link test and ack hidden), the header counting
/// them; * again shows all. The choice is kept in the settings; OK and ▲▼ skip the hidden ones.
#[test]
fn star_hides_the_messages_without_text() {
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    a.render();
    assert!(a.line().contains("n=11 sel=0") && a.line().contains("text=0"), "{}", a.line());
    a.tap(Key::Star);
    assert!(a.app.set.acars_text);
    a.render();
    // the newest (C-FJZS's link test) is hidden: the first shown is selected
    let s = a.acars();
    assert_eq!(s.cur.sel, 1, "{}", a.line());
    assert!(a.line().contains("text=1"), "{}", a.line());
    let mut seen = std::vec::Vec::new();
    for _ in 0..12 {
        let i = a.acars().cur.sel;
        seen.push(i);
        assert!(a.s.data().acars().unwrap().get(i, &mut [0u8; 1]).unwrap().1 > 0, "message {i} has text");
        a.tap(Key::Down);
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), 9, "nine of the eleven have text: {seen:?}");
    a.tap(Key::Star);
    assert!(!a.app.set.acars_text);
    assert_eq!(a.acars().cur.sel, 0);
}

/// ACARS-3: the header follows the radio: opened before the radio listens it says so, and it redraws as soon as
/// the radio reports (it waited for the next message or minute before).
#[test]
fn the_header_redraws_when_the_radio_listens() {
    use ferrite_core::msg::ModeLive;
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    a.wait(200);
    a.render();
    a.render();
    let head = |fb: &FrameBuffer| {
        let y = crate::screens::lists::HEAD_Y as usize;
        fb.writes[y * 240..(y + 20) * 240].iter().filter(|&&w| w > 0).count()
    };
    assert_eq!(head(&a.render()), 0, "nothing changed: nothing drawn");
    a.live.mode = ModeLive::Acars { freq: 13_155_000, rssi: -110, open: false };
    assert!(head(&a.render()) > 0, "the header drawn again");
}

/// ACARS-4.3: a data report (an H1 #DFB from the aircraft's data unit, as the black radio heard WS1057 send) is
/// in the list as its kind and size, its page names the kind and keeps the raw text; * hides it with the messages
/// without text (ACARS-4.2).
#[test]
fn a_data_report_shows_its_kind_not_its_hex() {
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    let mut b = [0u8; 256];
    let f = ferrite_core::acars::Fields {
        mode: b'2',
        reg: b"C-FKWJ",
        ack: ferrite_core::acars::NAK,
        label: *b"H1",
        block: b'5',
        msgno: b"D01A",
        flight: b"WS1057",
        text: b"#DFB50101C-FKWJB737-800261125WS1057KLASCYVR0710WJX79B",
        more: false,
    };
    let k = ferrite_core::acars::encode(&f, &mut b);
    a.app.acars_heard(&a.s, &b[..k - 1]);
    let (m, _) = a.s.data().acars().unwrap().get(0, &mut []).unwrap();
    assert!(m.is_data() && m.has_text());
    a.render();
    a.tap(Key::Menu);
    a.render();
    assert!(a.line().contains("flight=\"WS1057\"") && a.line().contains("data=1"), "{}", a.line());
    a.tap(Key::Exit);
    a.tap(Key::Star);
    a.render();
    assert_ne!(a.acars().cur.sel, 0, "hidden under *: {}", a.line());
}

/// ACARS-4.2, the reboot receiving ACARS (Nov 27, 2026): with * on and no message with text (an empty list, then
/// link tests, acks or data reports heard) the list showed its empty page; before, the render stepped the
/// selection off the hidden message, found none to step to and drew again, for ever (the stack overflowed).
#[test]
fn star_with_no_message_to_show() {
    use ferrite_core::acars::{encode, Fields, NAK};
    let mut a = A::new();
    a.s.acars().unwrap().clear();
    a.app.open(crate::screens::nav::Dest::Acars);
    a.tap(Key::Star);
    assert!(a.app.set.acars_text);
    a.render();
    let mut b = [0u8; 300];
    // a link test (no text), then an ADS-C report (data, not words): neither is shown under *
    let link = Fields { mode: b'2', reg: b"C-FJZS", ack: NAK, label: *b"Q0", block: b'1', ..Default::default() };
    let ads = Fields { mode: b'2', reg: b"C-FTJO", ack: NAK, label: *b"B6", block: b'2', msgno: b"M01A", flight: b"AC0001", text: b"/ADS.C-FTJO0123", more: false };
    for (k, f) in [link, ads].iter().enumerate() {
        let n = encode(f, &mut b);
        a.s.acars().unwrap().frame(&b[..n], 0, 2 + k as u32).unwrap();
        a.render();
        assert!(a.line().contains(&std::format!("n={}", k + 1)), "{}", a.line());
        for key in [Key::Down, Key::Up, Key::Menu, Key::Hash, Key::Hash] {
            a.tap(key);
            a.render();
        }
        assert!(!a.acars().detail, "nothing shown to open");
    }
}

/// ACARS-3.1: the slot's stop is plain on screen: "Slot A" before its frequency; outside the airband (the active
/// slot on a UHF channel, as after a power-off with ACARS on the slot's stop) the radio still listens there, and the
/// header's state says "not airband" instead of "listening". Back in the airband the warning goes.
#[test]
fn acars_3_1_slot_named_and_warned_outside_the_airband() {
    use ferrite_core::msg::RadioCmd;
    let mut a = A::new();
    a.app.slots[0].vfo = 44_600_625;
    a.app.set.acars_freq = crate::acars::SLOT;
    a.app.open(crate::screens::nav::Dest::Acars);
    a.wait(200);
    assert_eq!(a.app.acars_freq(), 44_600_625, "not blocked: it listens on the slot's frequency");
    let mut cmds = Vec::new();
    while let Some(c) = a.app.pop_cmd() {
        cmds.push(c);
    }
    assert!(cmds.contains(&RadioCmd::AcarsRx(44_600_625)), "{cmds:?}");
    a.render();
    assert!(a.line().contains("slot=\"A\" warn=\"not airband\""), "{}", a.line());
    let mut f = ferrite_ui::text::Buf::<16>::new();
    crate::screens::acars::freq_text(&a.app, &mut f);
    assert!(f.as_bytes().starts_with(b"Slot A 446.0"), "{:?}", core::str::from_utf8(f.as_bytes()));
    a.app.slots[0].vfo = 13_112_500;
    a.wait(100);
    a.render();
    assert!(!a.line().contains("warn="), "in the airband: no warning: {}", a.line());
}

/// APRS-3.2's fix for the ACARS list (ferrite#574, Discord report on 0.9.12): opened empty, messages then heard one
/// by one. The first ones clear "No messages yet" (it stayed under them), and the list, drawn a change at a time,
/// is what it draws from scratch.
#[test]
fn acars_list_clears_the_empty_note() {
    let mut app = App::new(crate::tests::set(), crate::tests::alert());
    app.set.backlight = 0;
    let s = Sample::blank();
    let live = LiveAll::default();
    let dev = Device::default();
    app.tick(1000, &live, &s);
    app.open(crate::screens::nav::Dest::Acars);
    let mut fb = FrameBuffer::new();
    app.render(&mut fb, &live, &dev, &s);
    for n in 1..4 {
        crate::acars::sample::feed(&s.acars, n, crate::acars::FREQS[0], 0);
        app.tick(1000 + n as u32 * 100, &live, &s);
        app.render(&mut fb, &live, &dev, &s);
        let mut fresh = FrameBuffer::new();
        app.drawn.screen = None;
        app.drawn.sbar = None;
        app.render(&mut fresh, &live, &dev, &s);
        let diff = (0..fb.px.len()).filter(|&i| fb.px[i] != fresh.px[i]).count();
        assert_eq!(diff, 0, "{n} heard: as drawn from scratch");
    }
}

/// A downlink of `flight` heard now, its CRC good or not.
fn hear(a: &mut A, flight: &[u8], reg: &[u8], text: &[u8], good: bool) {
    hear_as(a, *b"H1", flight, reg, text, good);
}

fn hear_as(a: &mut A, label: [u8; 2], flight: &[u8], reg: &[u8], text: &[u8], good: bool) {
    let f = ferrite_core::acars::Fields { mode: b'2', reg, ack: ferrite_core::acars::NAK, label, block: b'1', msgno: b"M09A", flight, text, more: false };
    let mut b = [0u8; 300];
    let n = ferrite_core::acars::encode(&f, &mut b);
    if !good {
        b[n - 3] ^= 0x5A; // (the CRC's first byte: past mending)
    }
    a.app.acars_heard(&a.s, &b[..n]);
    a.wait(100);
}

/// The alert tones since last asked, and the toast up.
fn told(a: &mut A) -> (usize, String) {
    let mut n = 0;
    while let Some(c) = a.app.pop_cmd() {
        n += matches!(c, ferrite_core::msg::RadioCmd::Beep { hz: crate::ALERT_HZ, .. }) as usize;
    }
    let s = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let t = a.app.toast.take().map_or(String::new(), |t| std::format!("{} / {}", s(t.head.as_bytes()), s(t.body.as_bytes())));
    (n, t)
}

/// Hold MENU, "Follow this flight": the next message of the flight selected sounds the alert tone once and says where
/// the aircraft is; those listed already, another flight's and one with a bad CRC don't, until its good copy comes. A
/// flight or an aircraft can be typed, without the hyphen or the zeros it is sent with or without; "Stop following".
#[test]
fn follow_a_flight() {
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    let hold = |a: &mut A, rows: usize| {
        a.app.key_down(Key::Menu, a.t, &a.s);
        a.wait(1000);
        a.app.key_up(Key::Menu, a.t, &a.s);
        assert!(matches!(a.app.screen(), Screen::Options(_)));
        (0..rows).for_each(|_| a.tap(Key::Down));
        a.tap(Key::Menu);
    };
    (0..7).for_each(|_| a.tap(Key::Down)); // AC0115
    told(&mut a);
    let here = a.s.fix().unwrap();
    a.s.fix.set(Some(crate::data::Fix { pos: crate::data::Pos { lat: 490_000_000, lon: -1_232_000_000 }, ..here }));
    hold(&mut a, 0);
    assert_eq!(a.app.set.acars_track.as_bytes(), b"AC0115");
    assert_eq!(told(&mut a), (0, "Following / AC0115".into()), "listed already");
    hear(&mut a, b"AC0116", b"C-FIUB", b"POSN49123W123158", true);
    hear(&mut a, b"AC0115", b"C-FIUA", b"POSN49123W123158", false);
    assert_eq!(told(&mut a), (0, String::new()));
    a.render();
    hear(&mut a, b"AC0115", b"C-FIUA", b"POSN49123W123158", true);
    assert_eq!(told(&mut a), (1, "AC0115 / N 23.3km".into()), "0.205 degrees north, 0.063 west");
    a.wait(5000);
    assert_eq!(told(&mut a), (0, String::new()), "once");
    // typed: RA73001 as RA-73001 is sent; AC115 is AC0115
    for (typed, flight, reg) in [("RA73001", &b"SU0123"[..], &b"RA-7300"[..]), ("AC115", b"AC0115", b"C-FXXX")] {
        hold(&mut a, 1);
        assert!(matches!(a.app.screen(), Screen::Text(_)));
        a.app.text = ferrite_ui::text::Buf::from(typed.as_bytes());
        a.tap(Key::Menu);
        a.acars();
        assert_eq!(told(&mut a).1, std::format!("Following / {typed}"));
        if typed == "RA73001" {
            hear(&mut a, flight, reg, b"ONE", true);
            assert_eq!(told(&mut a).0, 0, "RA-7300 isn't RA-73001");
            hear(&mut a, flight, b"RA73001", b"TWO", true);
        } else {
            hear(&mut a, flight, reg, b"NO PLACE", true);
        }
        assert_eq!(told(&mut a), (1, std::format!("{} / Message to/from crew", String::from_utf8_lossy(flight))));
    }
    hold(&mut a, 2);
    assert_eq!(told(&mut a).1, "Following / off");
    hear(&mut a, b"AC0115", b"C-FIUA", b"THREE", true);
    assert_eq!(told(&mut a), (0, String::new()));
}

/// What a message followed is, when it doesn't say where: its label's meaning, else (too long for the toast's line after
/// a flight or an aircraft) the tag.
#[test]
fn follow_toast_fits() {
    let mut a = A::new();
    a.app.open(crate::screens::nav::Dest::Acars);
    a.app.set.acars_track.set(b"RA-73001");
    for l in ferrite_core::acars::LABELS.split_terminator('\0') {
        for flight in [b"SU0123", b"      "] {
            hear_as(&mut a, l.as_bytes()[..2].try_into().unwrap(), flight, b"RA73001", b"X", true);
            let t = a.app.toast.take().expect(l);
            assert!(ferrite_ui::widgets::toast_fits(t.head.as_bytes(), t.body.as_bytes(), true), "{l}");
        }
    }
}

/// Hold MENU, "Map": each aircraft once, where it last said it was, its flight, distance and age; one not heard for an
/// hour is off it, a bad CRC and a ground station's words put none on it; OK opens the aircraft's newest message, and
/// BACK from the map is the list.
#[test]
fn aircraft_on_the_map() {
    let mut a = A::new();
    a.s.acars.clear();
    a.app.open(crate::screens::nav::Dest::Acars);
    let here = a.s.fix().unwrap();
    a.s.fix.set(Some(crate::data::Fix { pos: crate::data::Pos { lat: 490_000_000, lon: -1_230_000_000 }, ..here }));
    let map = |a: &mut A| {
        a.app.key_down(Key::Menu, a.t, &a.s);
        a.wait(1000);
        a.app.key_up(Key::Menu, a.t, &a.s);
        a.tap(Key::Digit(5));
        assert_eq!(a.app.screen().name(), "Map");
    };
    let line = |a: &mut A| {
        a.render();
        a.starts("map ")
    };
    map(&mut a);
    assert!(line(&mut a).starts_with("map show=aircraft rings=\"50 100 150 km\" aircraft=0 channels=0"), "{}", line(&mut a));
    a.tap(Key::Menu);
    a.tap(Key::Right);
    a.tap(Key::Hash);
    assert!(line(&mut a).contains("show=aircraft"), "the filter isn't its");
    a.tap(Key::Exit);
    hear(&mut a, b"AC0115", b"C-FIUA", b"POSN49123W123158", true);
    hear(&mut a, b"AC0116", b"C-FIUB", b"POSN49123W123158", false);
    hear(&mut a, b"      ", b"C-FIUC", b"POSN52000W123000", true);
    hear(&mut a, b"AC0115", b"C-FIUA", b"POSN49300W123000", true);
    hear(&mut a, b"AC0115", b"C-FIUA", b"NO PLACE", true);
    map(&mut a);
    let l = line(&mut a);
    assert!(l.starts_with("map show=aircraft rings=\"150 300 450 km\" aircraft=2 channels=0 farther=0 name=\"AC0115\" dist=\"56 km\" dir=\"N 0\u{b0}\""), "{l}");
    a.tap(Key::Right);
    assert!(line(&mut a).contains("name=\"C-FIUC\" dist=\"334 km\""), "{}", line(&mut a));
    a.tap(Key::Left);
    a.tap(Key::Menu);
    let (p, m) = (a.acars(), super::super::screens::acars::message(&a.s, a.acars().cur.sel, &mut []).unwrap().0);
    assert!(p.detail && m.flight() == b"AC0115", "its newest message: {m:?}");
    a.tap(Key::Exit);
    assert!(!a.acars().detail);
    map(&mut a);
    a.wait(3_595_000);
    hear(&mut a, b"      ", b"C-FIUC", b"POSN51000W123000", true);
    a.wait(10_000);
    let l = line(&mut a);
    assert!(l.contains("aircraft=1") && l.contains("name=\"C-FIUC\" dist=\"222 km\""), "an hour: {l}");
}

/// The airports on the aircraft's map: one mark for the channels at one place, an aircraft picked first, OK tunes.
#[test]
fn airports_on_the_map() {
    let mut a = A::new();
    a.s.acars.clear();
    a.app.open(crate::screens::nav::Dest::Acars);
    let here = a.s.fix().unwrap();
    let at = |lat, lon| crate::data::Pos { lat, lon };
    a.s.fix.set(Some(crate::data::Fix { pos: at(490_000_000, -1_230_000_000), ..here }));
    for (num, name, rx, p) in [(900, "YVR TOWER", 11_870_000, at(491_940_000, -1_231_840_000)), (901, "YVR GROUND", 12_170_000, at(491_940_000, -1_231_840_000)), (902, "HAM", 14_550_000, at(490_100_000, -1_230_000_000))] {
        let ch = crate::chan::channel(num, 0, rx, name, crate::slot::DEFAULT_CFG);
        a.s.apply(crate::chan::ChanWrite::PutPos { ch, pos: Some(p) });
    }
    a.app.open_screen(crate::Screen::Map(crate::screens::map::Map::at_plane(0)));
    a.render();
    let l = a.starts("map ");
    assert!(l.contains("150 km\" aircraft=0 channels=1 farther=0 name=\"YVR TOWER\"") && l.contains("118.700 MHz"), "{l}");
    hear(&mut a, b"AC0115", b"C-FIUA", b"POSN49300W123000", true);
    a.app.open_screen(crate::Screen::Map(crate::screens::map::Map::at_plane(0)));
    a.render();
    assert!(a.starts("map ").contains("aircraft=1 channels=1 farther=0 name=\"AC0115\""), "{}", a.starts("map "));
    a.tap(Key::Left);
    a.tap(Key::Menu);
    assert_eq!((a.app.screen().name(), a.app.slot(a.app.active).ch.map(|c| c.num)), ("Home", Some(900)));
}

/// With the GPS on Auto the ACARS screen wakes it, an aircraft's distance being from here; not with a fixed position.
#[test]
fn acars_needs_a_position() {
    let mut a = A::new();
    assert!(!crate::gpsdata::needs(&a.app, false, false).sat);
    a.app.open(crate::screens::nav::Dest::Acars);
    a.wait(100);
    assert!(crate::gpsdata::needs(&a.app, false, false).sat);
    a.app.set.fixed_on = true;
    assert!(!crate::gpsdata::needs(&a.app, false, false).sat);
}
