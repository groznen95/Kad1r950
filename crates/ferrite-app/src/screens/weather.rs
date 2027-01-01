//! The airports' weather and forecasts, as a PC sends it (the link's `WEATHER`): a page each, in the PC's own words.
//!
//! From ACARS (hold MENU there), or put up by the PC. Keys: ◀▶, ▲▼ and the knob the next page, BACK leaves.

use super::shared::*;
use super::{Cx, Hints, View};
use crate::chan::ChannelStore;
use crate::hints;
use crate::keys::{KeyEvent, Press};
use crate::{App, Screen, MENU_TIMEOUT_MS};
use ferrite_core::keys::Key;
use ferrite_ui::fonts::*;
use ferrite_ui::gfx::*;
use ferrite_ui::panel::{Panel, W};
use ferrite_ui::text::Buf;
use ferrite_ui::widgets as w;
use ufmt::uwrite;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Weather {
    pub at: u8,
}

/// The heading's height, over the lines.
const HEAD: i32 = 26;
/// The column of the lines' names, and the room over and under a line.
const NAMES: i32 = 88;
const GAP: i32 = 4;

impl Weather {
    fn step(self, app: &mut App, d: i32, st: &impl ChannelStore) {
        let n = st.data().acars().map_or(0, |a| a.airports()) as i32;
        if n > 0 {
            app.screen = Screen::Weather(Weather { at: (self.at as i32 + d).rem_euclid(n) as u8 });
        }
    }
}

impl View for Weather {
    fn name(self) -> &'static str {
        "Weather"
    }

    fn title(self, _: &App, b: &mut Buf<10>) {
        b.set(b"Weather");
    }

    fn own_arrows(self) -> bool {
        true
    }

    fn timeout(self) -> Option<u32> {
        Some(MENU_TIMEOUT_MS)
    }

    fn key(self, app: &mut App, e: KeyEvent, st: &impl ChannelStore) {
        match (e.key, e.press) {
            (Key::Right | Key::Down, Press::Short | Press::Repeat) => self.step(app, 1, st),
            (Key::Left | Key::Up, Press::Short | Press::Repeat) => self.step(app, -1, st),
            (Key::Exit, Press::Short) => app.back(),
            _ => {}
        }
    }

    fn knob(self, app: &mut App, d: i32, st: &impl ChannelStore) {
        self.step(app, d, st);
    }

    fn render(self, app: &mut App, lcd: &mut impl Panel, cx: &Cx<impl ChannelStore>) {
        let text = cx.store.data().acars().map_or(Buf::new(), |a| a.weather(self.at));
        app.new_page(lcd, Mix::new().b(text.as_bytes()).get());
        if text.is_empty() {
            return app.empty(lcd, b"No weather yet", b"A computer sends it");
        }
        let airports = cx.store.data().acars().map_or(1, |a| a.airports());
        if !app.dirty(R_TOP, Mix::new().n(self.at as u32).n(airports as u32).b(text.as_bytes()).get()) {
            return;
        }
        let mut lines = text.as_bytes().split(|&c| c == b'\n');
        let _own = ferrite_ui::tr::as_is();
        let mut page = Buf::<8>::new();
        let _ = uwrite!(page, "{}/{}", self.at + 1, airports as u8);
        let right = text4_width(page.as_bytes(), &BODY);
        let mut y = w::SBAR_H;
        w::field(lcd, W - 8 - right, right, y + 2, y + HEAD - 2, y + 17, page.as_bytes(), const { &w::st(&BODY, SUB, BG, Align::Left) });
        w::field(lcd, 8, W - 24 - right, y + 2, y + HEAD - 2, y + 17, lines.next().unwrap_or_default(), const { &w::st(&BODY_B, TEXT, BG, Align::Left) });
        y += HEAD;
        // a line's first word names it: in a column of its own, the rest beside it
        for l in lines {
            lcd.fill(0, y, W, 1, LINE);
            y += GAP;
            let (name, rest) = l.iter().position(|&c| c == b' ').map_or((&b""[..], l), |i| (&l[..i], &l[i + 1..]));
            let name = name.strip_suffix(b":").unwrap_or(name);
            let (x, rest) = if name.is_empty() || text4_width(name, &BODY) > NAMES - 8 {
                (8, l)
            } else {
                super::log::wrap(lcd, 8, y, NAMES - 8, w::HINT_Y - 2, name, SUB);
                (8 + NAMES, rest)
            };
            y += super::log::wrap(lcd, x, y, W - 8 - x, w::HINT_Y - 2, rest, TEXT) * super::log::LS.0 + GAP;
            if y + super::log::LS.0 > w::HINT_Y - 2 {
                break;
            }
        }
    }

    fn hints(self, _: &App) -> Hints {
        hints!(LR "Next", "BACK" "Back")
    }
}
