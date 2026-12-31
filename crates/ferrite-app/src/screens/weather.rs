//! The airports' weather, as a PC sends it (the link's `WEATHER`): a page an airport, in the PC's own words.
//!
//! From ACARS (hold MENU there), or put up by the PC. Keys: ◀▶, ▲▼ and the knob the next airport, BACK leaves.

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Weather {
    pub at: u8,
}

/// The heading's height, over the lines.
const HEAD: i32 = 26;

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
        if !app.dirty(R_TOP, Mix::new().b(text.as_bytes()).get()) {
            return;
        }
        let mut lines = text.as_bytes().split(|&c| c == b'\n');
        let _own = ferrite_ui::tr::as_is();
        let mut y = w::SBAR_H + 4;
        w::field(lcd, 8, W - 16, y, y + HEAD - 6, y + 15, lines.next().unwrap_or_default(), const { &w::st(&BODY_B, TEXT, BG, Align::Left) });
        y += HEAD;
        for l in lines {
            y += super::log::wrap(lcd, 8, y, W - 16, w::HINT_Y - 2, l, TEXT) * super::log::LS.0;
        }
    }

    fn hints(self, _: &App) -> Hints {
        hints!(LR "Airport", "BACK" "Back")
    }
}
