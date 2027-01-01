//! ACARS (MENU 0 3 8; chapter 27b, on trial; B26): the messages heard, newest first, a two-line row each (its
//! kind, the flight, the time; the airline, the aircraft and the label under it), and one message's page (every
//! field, the label's meaning, the airline's name, the text wrapped and scrolled). # puts the other slot (B) in a
//! one-line strip over the list; * shows only the messages with text (ACARS-4.2). While it is open the radio
//! listens (ACARS-11); the simulator and `acars feed` give it sample traffic.

use super::aprs::call_key;
use super::lists::*;
use super::shared::*;
use super::{Cx, Hints, View};
use crate::acars::SLOT;
use crate::chan::ChannelStore;
use crate::hints;
use crate::keys::{KeyEvent, Press};
use crate::{App, Screen};
use ferrite_core::acars::{data_kind, label, label_text, DataKind, Msg};
use ferrite_core::airlines::{self, Airline};
use ferrite_core::keys::Key;
use ferrite_ui::fonts::*;
use ferrite_ui::gfx::*;
use ferrite_ui::panel::{Panel, W};
use ferrite_ui::text::{Buf, Zero};
use ferrite_ui::widgets as w;
use ufmt::uwrite;

/// The airline table not looked at yet this time the screen is open (ACARS-6).
const UNCHECKED: u16 = u16::MAX;
/// The strip's height (ACARS-5): the slot's line and a rule under it.
const STRIP_H: i32 = 26;
/// The slot the strip shows: B, on the UHF chip, while the VHF chip listens for ACARS.
const STRIP_SLOT: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Acars {
    pub cur: Cursor,
    /// One message's page (the selected one).
    pub detail: bool,
    /// ACARS-5: slot B's strip over the list.
    pub strip: bool,
    /// The message page's first text line shown.
    pub line: u8,
    /// The airline table's rows ([`UNCHECKED`] until the first draw; 0: none).
    pub air: u16,
}

crate::screens::shared::mix_fields!(Acars { cur, detail, strip, line, air });

/// ACARS-1: the list, on the newest message; refused with the active slot on 18-64 MHz (ACARS-11.3).
pub fn open(app: &mut App) -> Screen {
    if app.relay_refuses(super::activity::Mode::Acars) {
        return app.screen;
    }
    Screen::Acars(Acars { cur: Cursor::default(), detail: false, strip: false, line: 0, air: UNCHECKED })
}

/// The messages listed: those in RAM, then the older ones the store has in flash.
pub(crate) fn count(st: &impl ChannelStore) -> u16 {
    st.data().acars().map_or(0, |a| a.len() + st.data().acars_stored().saturating_sub(a.stored()))
}

/// A message kept in flash: how long ago it was heard ([`crate::data::AGO_UNKNOWN`]) and the UTC second it was.
pub(crate) type Kept = (u32, u32);

/// Message `i` of the list, as much of its text as `text` holds: the length copied and, for one from the flash, how
/// long ago it was heard and the UTC second ([`crate::data::Data::acars_old`]).
pub(crate) fn message(st: &impl ChannelStore, i: u16, text: &mut [u8]) -> Option<(Msg, usize, Option<Kept>)> {
    let a = st.data().acars()?;
    match i.checked_sub(a.len()) {
        None => a.get(i, text).map(|(m, n)| (m, n, None)),
        Some(j) => st.data().acars_old(j + a.stored(), text).map(|(m, n, ago, utc)| (m, n, Some((ago, utc)))),
    }
}

/// Where message `i`'s aircraft says it is.
pub(crate) fn position(st: &impl ChannelStore, i: u16) -> Option<crate::data::Pos> {
    let a = st.data().acars()?;
    if i < a.len() {
        return a.pos(i);
    }
    let mut t = [0u8; ferrite_core::acars::TEXT_MAX];
    let (m, n, _) = message(st, i, &mut t)?;
    ferrite_core::acars::position(&t[..n]).filter(|_| !m.up()).map(|(lat, lon)| crate::data::Pos { lat, lon })
}

/// When a message was heard: the clock time, with the date if it is from the flash and not from today; without a clock
/// how long ago (true: that).
pub(crate) fn when(app: &App, clock: Option<u16>, m: &Msg, old: Option<(u32, u32)>, b: &mut Buf<12>) -> bool {
    let (ago, utc) = old.unwrap_or((app.up_s().wrapping_sub(m.at_s), 0));
    if clock.is_some_and(|c| old.is_none() || ago <= c as u32 * 60) {
        clock_text(clock, if old.is_none() { app.clock_age(m.at_s) } else { ago }, b);
    } else if utc != 0 {
        let ((d, mo), (min, _)) = (crate::gpsdata::local_date(utc, app.set.tz), crate::gpsdata::local_clock(utc, app.set.tz));
        b.clear();
        let _ = uwrite!(b, "{}.{} {}:{}", Zero(d as u32, 2), Zero(mo as u32, 2), min / 60, Zero((min % 60) as u32, 2));
    } else {
        age_text(ago, b);
        return ago != crate::data::AGO_UNKNOWN;
    }
    false
}

/// ACARS-4.2: the messages the list shows: all, or with `only` those with text (the flash has no others).
fn kept(st: &impl ChannelStore, only: bool) -> impl Fn(u16) -> bool + '_ {
    move |i| !only || st.data().acars().is_some_and(|a| i >= a.len() || a.get(i, &mut []).is_some_and(|(m, _)| m.has_text() && !m.is_data()))
}

/// ACARS-4.3: a data report's kind, "Aircraft data report" or "data (#T1B)", from its label and text's start.
fn data_text(m: &Msg, text: &[u8], b: &mut Buf<32>) -> bool {
    match data_kind(m.label, text) {
        Some(DataKind::Named(n)) => b.set(n.as_bytes()),
        Some(DataKind::Sub(c)) => {
            let _ = uwrite!(b, "data (#{})", Txt(&c));
        }
        None if m.is_data() => b.set(b"data"),
        None => return false,
    }
    true
}

/// ACARS-3: what the radio does, for the list's header: 2 a signal on the frequency shown, 1 listening there,
/// 0 not (yet) listening.
fn radio_state(app: &App, live: &ferrite_core::msg::LiveAll) -> u8 {
    match live.mode {
        ferrite_core::msg::ModeLive::Acars { freq, open, .. } if freq == app.acars_freq() => 1 + open as u8,
        _ => 0,
    }
}

/// ACARS-6: the flight's airline from the table in the SPI flash (None: no flight, no table, not in it).
fn airline(st: &impl ChannelStore, rows: u16, m: &Msg) -> Option<Airline> {
    let code = m.airline().filter(|_| rows != 0 && rows != UNCHECKED)?;
    airlines::lookup(&mut |a, b| st.data().data_read(a, b), rows, code)
}

/// The airline's name, else its code as sent (empty: no flight).
fn airline_text(st: &impl ChannelStore, rows: u16, m: &Msg, b: &mut Buf<32>) {
    b.clear();
    match airline(st, rows, m) {
        Some(a) => b.set(a.name()),
        None => b.set(&m.airline().unwrap_or_default()),
    }
    if b.as_bytes() == [0, 0] {
        b.clear();
    }
}

/// A label's tag in the list. In Russian they have words of their own: elsewhere "OFF" isn't "it took off".
fn tag(t: &'static str) -> &'static str {
    #[cfg(feature = "ru")]
    if !ferrite_ui::tr::english() {
        return match t {
            "OUT" => "ВЫР",
            "OFF" => "ВЗЛ",
            "ON" => "ПОС",
            "IN" => "СТН",
            "AIRL" => "А/К",
            "WX" => "МЕТЕО",
            "OOOI" => "ЭТАП",
            "ATC" => "УВД",
            "ATIS" => "АТИС",
            "ADS" => "АЗН",
            "PRT" => "ПЕЧ",
            "TEXT" => "ТЕКСТ",
            "TEST" => "ТЕСТ",
            "ETA" => "ПРИБ",
            "TIME" => "ВРЕМЯ",
            "DLAY" => "ЗАДЕР",
            "DIV" => "УХОД",
            "LINK" => "СВЯЗЬ",
            "SQ" => "МАЯК",
            "ACK" => "ОТВЕТ",
            t => t, // MIAM is its name
        };
    }
    t
}

/// What a message is of: its flight, else the aircraft.
fn title(m: &Msg) -> &[u8] {
    if m.flight().is_empty() { m.reg() } else { m.flight() }
}

/// Where message `i`'s aircraft is from here, "NE 123km" (empty: it doesn't say, or here isn't known).
fn place(app: &App, st: &impl ChannelStore, i: u16) -> Buf<12> {
    let mut b = Buf::new();
    let d = st.data();
    if let Some(f) = d.fix() {
        if let Some(p) = position(st, i) {
            let (m, deg) = dist_bearing(f.pos, p);
            place_text(m, deg, app.set.units, &mut b);
        }
    }
    b
}

/// Hold MENU, "Follow this flight": the message selected under the page.
pub(crate) fn follow_selected(app: &mut App, st: &impl ChannelStore) {
    let Screen::Acars(s) = app.screen else { return };
    let m = message(st, s.cur.sel, &mut []).map(|(m, ..)| m);
    match m.filter(|m| kept(st, app.set.acars_text)(s.cur.sel) && !title(m).is_empty()) {
        Some(m) => app.acars_follow(title(&m), st),
        None => app.show_toast(b"Nothing to follow", b"", false),
    }
}

/// Hold MENU, "Map": the aircraft that said where they are, the one of the message selected picked.
pub(crate) fn map_selected(app: &mut App, st: &impl ChannelStore) {
    let Screen::Acars(s) = app.screen else { return };
    let key = message(st, s.cur.sel, &mut []).map_or(0, |(m, ..)| call_key(m.reg()));
    app.open_screen(Screen::Map(super::map::Map::at_plane(key)));
}

/// OK on that map: the newest message of the aircraft `key`, on the list under the map.
pub(crate) fn open_plane(app: &mut App, st: &impl ChannelStore, key: u16) {
    let n = count(st);
    let Some(sel) = (0..n).find(|&i| message(st, i, &mut []).is_some_and(|(m, ..)| call_key(m.reg()) == key)) else {
        return app.show_toast(b"Message", b"left the list", false);
    };
    app.back();
    if let Screen::Acars(s) = app.screen {
        let cur = Cursor { sel, ..s.cur }.shown(n, s.rows(), &kept(st, app.set.acars_text));
        app.screen = Screen::Acars(Acars { cur, detail: true, line: 0, ..s });
    }
}

/// A new message of the flight followed: a toast (where it is, else what the message is) with the alert tone, the
/// screen lit. Each tick.
pub(crate) fn follow_tick(app: &mut App, st: &impl ChannelStore) {
    let Some((i, m)) = app.acars_followed(st) else { return };
    if core::mem::replace(&mut app.radio.acars_hit, m.seq) == m.seq {
        return;
    }
    let (at, lab) = (place(app, st, i), label(m.label));
    let body = match at.as_bytes() {
        b"" if w::toast_fits(title(&m), lab.meaning.as_bytes(), true) => lab.meaning.as_bytes(),
        b"" => tag(lab.tag).as_bytes(), // (a few meanings are too long for the line)
        at => at,
    };
    told(app, title(&m), body, true);
}

/// The toast with the alert tone, the screen lit.
fn told(app: &mut App, who: &[u8], what: &[u8], message: bool) {
    app.show_toast(who, what, message);
    app.wake(app.now);
    if app.set.alert_tones {
        app.out.push(ferrite_core::msg::RadioCmd::Beep { hz: crate::ALERT_HZ, ms: crate::ALERT_MS });
    }
}

/// The PC says aircraft `key` is worth a look (near, or the flight waited for; `what`: in distress): as a message of the flight followed.
pub(crate) fn plane_near(app: &mut App, st: &impl ChannelStore, key: u16, what: &[u8]) {
    let Some(p) = st.data().acars().and_then(|a| a.planes().find(|p| p.key == key)) else { return };
    let mut b = Buf::new();
    if let Some(f) = st.data().fix() {
        let (m, deg) = dist_bearing(f.pos, p.pos);
        place_text(m, deg, app.set.units, &mut b);
    }
    told(app, p.name(), if what.is_empty() { b.as_bytes() } else { what }, false);
}

/// The frequency picked (ACARS-3), as "131.550"; the active slot's (ACARS-3.1) after its name, "Slot A 131.125", so
/// it's plain the screen follows the slot; while a scan runs (ACARS-12), the one it is on.
pub(crate) fn freq_text(app: &App, b: &mut Buf<16>) {
    let scan = app.radio.acars_scan.is_some();
    if app.set.acars_freq == SLOT && !scan {
        b.push(b"Slot ");
        b.push(&[b'A' + app.active() % 3, b' ']);
    }
    let mut f = Buf::<16>::new();
    match if scan { app.acars_freq() } else { app.acars_pick() } {
        0 => {} // ACARS-3.2: one of your own, the store not read yet (one turn)
        n => mhz_text(n, &mut f),
    }
    b.push(f.as_bytes());
}

/// Text wrapped on words, and at each line feed, into lines `wd` px wide in BODY; `f(k, line)` for each.
/// Returns the lines.
#[inline(never)]
fn lines(text: &[u8], wd: i32, f: &mut dyn FnMut(i32, &[u8])) -> i32 {
    let mut k = 0;
    for para in text.split(|&c| c == b'\n') {
        let mut rest = para.trim_ascii_end();
        if rest.is_empty() && !para.is_empty() {
            continue;
        }
        loop {
            let cut = w::line_end(rest, &BODY, wd);
            f(k, &rest[..cut]);
            k += 1;
            rest = rest[cut..].strip_prefix(b" ").unwrap_or(&rest[cut..]);
            if rest.is_empty() {
                break;
            }
        }
    }
    k
}

impl Acars {
    fn list_y(self) -> i32 {
        HEAD_Y + if self.strip { STRIP_H } else { 0 }
    }

    fn rows(self) -> u16 {
        if self.strip { ROWS2C - 1 } else { ROWS2C }
    }

    /// ACARS-5: slot B's frequency, mode and state, one line under the status bar.
    fn strip(app: &mut App, lcd: &mut impl Panel, live: &ferrite_core::msg::LiveAll) {
        let s = STRIP_SLOT;
        let (state, c) = app.state(s, live);
        let mut t = Buf::<48>::new();
        t.push(w::freq3(app.shown_freq(s, live)).as_bytes());
        let cfg = app.slots[s as usize].cfg();
        let freq = t;
        let _ = uwrite!(t, " \u{b7} {}", crate::slot::MODES[cfg.mode as usize % crate::slot::MODES.len()]);
        // (the mode goes where the state is long: "446.888 · NFM" ran into "scanning")
        if 28 + text4_width(t.as_bytes(), &BODY_B) + 6 > W - 8 - text4_width(state.as_bytes(), &BODY) {
            t = freq;
        }
        // (R_HELP: the list's gate is R_LINE's number)
        if app.dirty(R_HELP, Mix::new().h(&t).h(&state).h(&c).get()) {
            let y = HEAD_Y;
            ferrite_ui::canvas::banded(lcd, 0, y, W, STRIP_H, SURFACE, move |lcd| {
                w::badge(lcd, 8, y + 6, s, false, SURFACE);
                lcd.text4(28, y + 17, t.as_bytes(), &BODY_B, TEXT, SURFACE);
                let sw = text4_width(state.as_bytes(), &BODY);
                lcd.text4(W - 8 - sw, y + 17, state.as_bytes(), &BODY, c, SURFACE);
                lcd.fill(0, y + STRIP_H - 1, W, 1, LINE);
            });
        }
    }

    /// ACARS-4: the list.
    #[inline(never)]
    fn render_list(self, app: &mut App, lcd: &mut impl Panel, cx: &Cx<impl ChannelStore>) {
        let st = cx.store;
        let n = count(st);
        let only = app.set.acars_text;
        let keep = kept(st, only);
        let shown = (0..n).filter(|&i| keep(i)).count();
        let (y0, vis) = (self.list_y(), self.rows());
        let mut l = Buf::<32>::new();
        let mut f = Buf::<16>::new();
        freq_text(app, &mut f);
        let _ = uwrite!(l, "{} AM \u{b7} {} {}", Txt(f.as_bytes()), shown, if only { "with text" } else if shown == 1 { "msg" } else { "msgs" });
        // ACARS-3: what the radio does: listening on the frequency shown (a signal now: "receiving"), or not
        // ACARS-3.1: on the slot's frequency outside the airband, a warning in its place (it still listens there)
        let off_band = app.acars_slot_off_band() && app.radio.acars_scan.is_none();
        let state: &[u8] = match (radio_state(app, cx.live), app.radio.acars_scan.is_some()) {
            _ if off_band => b"not airband",
            (2, _) => b"receiving",
            (_, true) => b"scanning", // ACARS-12: not "not listening" for each step's retune
            (1, false) => b"listening",
            _ => b"not listening",
        };
        if app.dirty(R_TOP, Mix::new().h(&l).h(&y0).h(state).get()) {
            head_at(lcd, y0, l.as_bytes(), state);
        }
        let top = y0 + LIST_Y - HEAD_Y; // under the heading's rule
        let rows = self.cur.rows(n, vis, &keep, |row, i| {
            let mut start = [0u8; 48];
            let Some((m, len, old)) = message(st, i, &mut start) else { return };
            let (mut sub, mut name, mut time) = (Buf::<64>::new(), Buf::<32>::new(), Buf::<12>::new());
            if !m.crc_ok() {
                sub.push("CRC bad \u{b7} ".as_bytes());
            }
            let at = place(app, st, i);
            if !at.is_empty() {
                let _ = uwrite!(sub, "{} \u{b7} ", Txt(at.as_bytes()));
            }
            let lab = label(m.label);
            if m.is_data() && data_text(&m, &start[..len], &mut name) {
                // ACARS-4.3: a data report: its kind and size, not its hex
                let _ = uwrite!(sub, "{} \u{b7} {} chars", Txt(name.as_bytes()), m.text_len());
            } else if len > 0 {
                // ACARS-4: the text's start, on one line (the airline and the aircraft are on its page)
                let t = start[..len].trim_ascii_start();
                for &c in t.iter().take(48) {
                    sub.push(&[if (0x20..0x7F).contains(&c) { c } else { b' ' }]);
                }
            } else if m.flight().is_empty() {
                // no flight: the aircraft is the title, what the message is under it
                if m.up() {
                    sub.push("from ground \u{b7} ".as_bytes());
                }
                sub.push(lab.meaning.as_bytes());
            } else {
                airline_text(st, self.air, &m, &mut name);
                let _ = uwrite!(sub, "{} \u{b7} {}", Txt(name.as_bytes()), Txt(m.reg()));
            }
            when(app, cx.dev.clock_min, &m, old, &mut time);
            // ACARS-4.1: a repeat's count before its label
            let mut lab_r = Buf::<8>::new();
            if m.repeats > 0 {
                let _ = uwrite!(lab_r, "{}x ", m.repeats as u16 + 1);
            }
            lab_r.push(&label_text(m.label));
            let r = Row2 {
                tag: tag(lab.tag).as_bytes(),
                title: title(&m),
                big: true,
                right: time.as_bytes(),
                sub: sub.as_bytes(),
                sub_right: lab_r.as_bytes(),
                sub_c: if m.crc_ok() { 0 } else { RED },
                dot: app.acars_follows(&m),
                selected: i == self.cur.sel,
                compact: true,
                ..Row2::default()
            };
            if app.dirty(R_ROW + row, Mix::new().h(&r).get() ^ top as u32) {
                row2(lcd, top + row as i32 * ROW2C_H, &r, app.cue());
            }
        });
        // APRS-3.2's fix for this list too (ferrite#574): the empty note's blank rows cleared again when the first
        // messages come, and the note drawn again when the list empties
        app.rows_end_at(lcd, rows, vis, top, ROW2C_H);
        let more = self.cur.more(n, vis, rows, &keep);
        app.scroll_cue(lcd, (0, vis as usize), top, vis as i32 * ROW2C_H, more, self.cur.top as u32, vis as u32, shown as u32);
        if n == 0 {
            app.empty(lcd, b"No messages yet", b"They show here as they're heard");
        } else if shown == 0 {
            app.empty(lcd, b"No messages with text", b"* shows them all");
        }
    }

    /// ACARS-7: one message.
    fn render_detail(self, app: &mut App, lcd: &mut impl Panel, cx: &Cx<impl ChannelStore>) {
        layout::render_detail(self, app, lcd, cx)
    }
}

// The drawing, one file per UI (ui/UI-LAYERS.md). Its contract: `render_detail` (a message's detail page).
super::layout!("acars");

impl View for Acars {
    fn name(self) -> &'static str {
        if self.detail { "ACARS message" } else { "ACARS" }
    }

    fn title(self, _: &App, b: &mut Buf<10>) {
        b.set(b"ACARS");
    }

    fn own_arrows(self) -> bool {
        true
    }

    fn options(self, app: &mut App) -> bool {
        app.open_screen(super::opts::Of::Acars.screen());
        true
    }

    fn key(self, app: &mut App, e: KeyEvent, st: &impl ChannelStore) {
        use Press::*;
        let n = count(st);
        let keep = kept(st, app.set.acars_text);
        match (e.key, e.press, self.detail) {
            (Key::Up | Key::Down, Short | Repeat, _) => self.knob(app, if e.key == Key::Up { -1 } else { 1 }, st),
            // ACARS-3: ◀▶ step through the frequencies, your own (ACARS-3.2), then the active slot's (ACARS-3.1); the
            // radio retunes (App::reconcile_mode). A scan stops first (ACARS-12).
            (Key::Left | Key::Right, Short | Repeat, false) => {
                let d = if e.key == Key::Left { -1 } else { 1 };
                app.radio.acars_scan = None;
                let own = st.data().acars_own();
                app.set.acars_freq = crate::acars::step(&own, app.set.acars_freq, d);
                app.acars_own_load(&own);
            }
            // ACARS-12: SIDE2 scans the ACARS frequencies, and stops (SCAN-1's key)
            (Key::Side(2), Short, _) => app.acars_scan_toggle(st),
            // ACARS-7: ◀▶ the newer and older message
            (Key::Left | Key::Right, Short | Repeat, true) if n > 0 => {
                let d = if e.key == Key::Left { -1 } else { 1 };
                let cur = self.cur.step(d, n, self.rows(), &keep);
                app.screen = Screen::Acars(Acars { cur, line: 0, ..self });
            }
            (Key::Menu, Short, false) if self.cur.sel < n && keep(self.cur.sel) => app.screen = Screen::Acars(Acars { detail: true, line: 0, ..self }),
            (Key::Hash, Short, false) => app.screen = Screen::Acars(Acars { strip: !self.strip, cur: self.cur.shown(n, if self.strip { ROWS2C } else { ROWS2C - 1 }, &keep), ..self }),
            // ACARS-4.2: * shows only the messages with text, or all again (kept in the settings)
            (Key::Star, Short, false) => {
                app.set.acars_text = !app.set.acars_text;
                let cur = Cursor::first(n, &kept(st, app.set.acars_text));
                app.screen = Screen::Acars(Acars { cur, ..self });
            }
            (Key::Exit, Short, true) => app.screen = Screen::Acars(Acars { detail: false, ..self }),
            (Key::Exit, Short, false) => app.back(),
            _ => {}
        }
    }

    fn knob(self, app: &mut App, d: i32, st: &impl ChannelStore) {
        if self.detail {
            // ACARS-7: the text scrolls a line a click (held at its end when drawn)
            app.screen = Screen::Acars(Acars { line: (self.line as i32 + d).clamp(0, 255) as u8, ..self });
        } else {
            let cur = self.cur.step(d, count(st), self.rows(), &kept(st, app.set.acars_text));
            app.screen = Screen::Acars(Acars { cur, ..self });
        }
    }

    fn render(self, app: &mut App, lcd: &mut impl Panel, cx: &Cx<impl ChannelStore>) {
        let st = cx.store;
        if self.air == UNCHECKED {
            // ACARS-6: the table is checked once each time the screen opens (Console may have written it)
            let me = Acars { air: airlines::check(&mut |a, b| st.data().data_read(a, b)).unwrap_or(0), ..self };
            app.screen = Screen::Acars(me);
            return me.render(app, lcd, cx);
        }
        // DISP-31: a message gone from the log takes its page's rows with it
        let gone = self.detail && message(st, self.cur.sel, &mut []).is_none();
        // (and a fresh page when * filters: a list that fits after it has no scroll cue, and clearing the cue took the
        // rows' last 3 px with it)
        app.page(lcd, (self.detail, self.strip, app.set.acars_text, gone));
        if self.strip && !self.detail {
            Self::strip(app, lcd, cx.live);
        }
        // everything else changes with the messages, the selection, the frequency or the age shown
        let ver = (st.data().acars().map_or(0, |a| a.version()), count(st));
        let now_s = app.up_s();
        // without a clock the list shows ages: by the second for the first minute
        let newest = st.data().acars().and_then(|a| a.get(0, &mut [])).map(|(m, _)| now_s.wrapping_sub(m.at_s));
        let tick = if cx.dev.clock_min.is_some() && !self.detail {
            0
        } else if newest.is_some_and(|a| a < 60) {
            now_s
        } else {
            now_s / 60
        };
        // ACARS-4.2: a selection on a message the filter hides (the list moved under it) goes to the next shown;
        // with none shown it stays (the empty page): stepping again drew again for ever, and the stack overflowed
        if !self.detail && app.set.acars_text {
            let (n, k) = (count(st), kept(st, true));
            if self.cur.sel < n && !k(self.cur.sel) {
                let cur = self.cur.step(1, n, self.rows(), &k);
                if k(cur.sel) {
                    let me = Acars { cur, ..self };
                    app.screen = Screen::Acars(me);
                    return me.render(app, lcd, cx);
                }
            }
        }
        // the header's radio state (ACARS-3) redraws as it changes
        let radio = radio_state(app, cx.live);
        if !app.gate((self, ver, (app.set.acars_freq, app.acars_freq(), app.radio.acars_scan.is_some(), app.set.acars_text, radio), cx.dev.clock_min, tick)) {
            return;
        }
        if self.detail {
            self.render_detail(app, lcd, cx)
        } else {
            self.render_list(app, lcd, cx)
        }
    }

    fn hints(self, app: &App) -> Hints {
        if self.detail {
            hints!(LR "Prev/next", "Hold MENU" "More")
        } else {
            // three at most (KEY-9): *'s hint (text only, ACARS-4.2) gives way to the scan's (ACARS-12); the header
            // still says which messages are shown
            if app.radio.acars_scan.is_some() {
                hints!("OK" "Open", LR "Freq", "SIDE2" "Stop")
            } else {
                hints!("OK" "Open", LR "Freq", "SIDE2" "Scan")
            }
        }
    }
}
