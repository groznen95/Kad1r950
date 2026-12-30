//! The Russian page's ACARS traffic: while the ACARS screen listens, made-up flights around Moscow send a few messages at
//! first and then one every few seconds, so that following one, its place and its distance can be tried without a radio.

use ferrite_core::acars::{encode, Fields, NAK};
use ferrite_core::msg::ModeLive;
use ferrite_sim::simcore::SimCore;

/// Home as a demonstration starts: A on LPD 1, as a channel (0) or a VFO (1).
#[no_mangle]
pub extern "C" fn ready(vfo: u32) {
    crate::with(|w| w.sim.home_on((vfo != 0).then_some(43_307_500)));
}

const EVERY_MS: u32 = 5_000;

/// Flight, aircraft, route, kilometres north and east of here at the start, and its speed that way in km/h.
type Flight = (&'static str, &'static str, &'static str, [f32; 2], [f32; 2]);
const FLIGHTS: [Flight; 6] = [
    ("SU0123", "RA73001", "UUEE/URSS", [32.0, -14.0], [-700.0, 260.0]),
    ("S71042", "RA73402", "UUDD/UNNT", [-40.0, 55.0], [90.0, 830.0]),
    ("DP0405", "RA73238", "UUWW/URMM", [-60.0, 10.0], [-760.0, 120.0]),
    ("U60267", "RA73816", "USSS/UUDD", [20.0, 140.0], [-60.0, -640.0]),
    ("FV6012", "RA89021", "ULLI/UUEE", [170.0, -120.0], [-540.0, 390.0]),
    ("TK0416", "TCJVB", "LTFM/UUWW", [-150.0, -60.0], [610.0, 180.0]),
];

/// What a message says: a report of the aircraft's place written one of two ways, or a text (`#` the time, `@` the route).
enum Say {
    Pos,
    Pos80,
    Text(&'static [u8; 2], &'static str),
    Up(&'static str),
}

/// The messages in turn: the flight and what it says.
const TURNS: [(usize, Say); 14] = [
    (1, Say::Text(b"QB", "OFF # @")),
    (0, Say::Pos),
    (4, Say::Pos80),
    (2, Say::Text(b"10", "REQ GATE AND CONNECTING FLT INFO")),
    (0, Say::Up("METAR UUEE 301300Z 24005MPS 9999 BKN014 M02/M04 Q1019 NOSIG")),
    (5, Say::Pos),
    (0, Say::Text(b"Q0", "")),
    (3, Say::Text(b"QC", "ON # @")),
    (0, Say::Pos),
    (1, Say::Pos80),
    (2, Say::Pos),
    (4, Say::Text(b"H1", "REQ WX UPDATE UUEE AND ALTN UUWW")),
    (0, Say::Pos80),
    (3, Say::Text(b"QD", "IN # @ FUEL 042")),
];

/// Before a step to `now_ms`: the next message, when its time has come and the ACARS screen listens.
pub fn flights(sim: &mut SimCore, now_ms: u32) {
    if !matches!(sim.radio().live.mode, ModeLive::Acars { .. }) {
        return;
    }
    let k = now_ms / EVERY_MS;
    if sim.acars_len() == 0 {
        (0..6).for_each(|i| message(sim, now_ms, k + 8 + i));
    } else if k != sim.clock().0 / EVERY_MS {
        message(sim, now_ms, k);
    }
}

/// Message `k`.
fn message(sim: &mut SimCore, now_ms: u32, k: u32) {
    let s = sim.clock().1;
    let (who, say) = &TURNS[k as usize % TURNS.len()];
    let (flight, reg, route, from, kmh) = &FLIGHTS[*who];
    let t = (now_ms / 1000 % 900) as f32 / 3600.0;
    let here = ferrite_sim::HERE;
    let lat = here.lat as f64 / 1e7 + (from[0] + kmh[0] * t) as f64 / 111.2;
    let lon = here.lon as f64 / 1e7 + (from[1] + kmh[1] * t) as f64 / (111.2 * lat.to_radians().cos());
    let dm = |v: f64| (v as u32, (v.fract() * 600.0) as u32); // degrees, tenths of a minute
    let ((a, b), (c, d)) = (dm(lat), dm(lon));
    let hhmm = format!("{:02}{:02}", s / 3600 % 24, s / 60 % 60);
    let (label, text) = match say {
        Say::Pos => (b"H1", format!("POSN{a:02}{b:03}E{c:03}{d:03},,{hhmm}{:02},{},,", s % 60, 180 + who * 30)),
        Say::Pos80 => (b"80", format!("POS N{a:02}{:02}.{} E{c:03}{:02}.{},FL{},{route}", b / 10, b % 10, d / 10, d % 10, 180 + who * 30)),
        Say::Text(label, t) => (*label, t.replace('#', &hhmm).replace('@', route)),
        Say::Up(t) => (b"RA", t.to_string()),
    };
    let up = matches!(say, Say::Up(_));
    let msgno = format!("M{:02}A", k % 100);
    let f = Fields {
        mode: b'2',
        reg: reg.as_bytes(),
        ack: NAK,
        label: *label,
        block: if up { b'A' } else { b'1' },
        msgno: if up || text.is_empty() { b"" } else { msgno.as_bytes() },
        flight: if up || text.is_empty() { b"" } else { flight.as_bytes() },
        text: text.as_bytes(),
        more: false,
    };
    let mut out = [0u8; 256];
    let n = encode(&f, &mut out);
    sim.acars_frame(&out[..n]);
}
