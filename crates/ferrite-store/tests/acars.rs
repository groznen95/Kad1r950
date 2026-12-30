//! The ACARS messages kept over a restart: those with words, whole and in order, whatever a power cut stops, the
//! oldest making room.

use ferrite_app::acars::AcarsLive;
use ferrite_app::data::{Data, Op, AGO_UNKNOWN};
use ferrite_app::screens::alert::AlertInfo;
use ferrite_app::settings::Settings;
use ferrite_app::App;
use ferrite_core::acars::{encode, Fields, CUT, JOIN_MAX, NAK, TEXT_MAX};
use ferrite_store::sim::SimFlash;
use ferrite_store::FlashStore;

struct Extra(AcarsLive);
impl Data for Extra {
    fn acars(&self) -> Option<&AcarsLive> {
        Some(&self.0)
    }
}
type Store = FlashStore<SimFlash, Extra>;

fn mount(mut f: SimFlash) -> Store {
    f.power_on();
    FlashStore::mount(f, Extra(AcarsLive::new()))
}

fn app() -> App {
    App::new(Box::leak(Box::new(Settings::DEFAULT)), Box::leak(Box::new(AlertInfo::NONE)))
}

/// A message heard at `now_s`, in blocks as an aircraft sends it, its last block's CRC spoiled if `bad`.
fn hear(s: &Store, now_s: u32, label: &[u8; 2], text: &str, bad: bool) {
    let blocks: Vec<&[u8]> = if text.is_empty() { vec![b""] } else { text.as_bytes().chunks(TEXT_MAX).collect() };
    for (k, t) in blocks.iter().enumerate() {
        let no = [b'M', b'0', b'1', b'A' + k as u8];
        let f = Fields { mode: b'2', reg: b"RA73001", ack: NAK, label: *label, block: b'1', msgno: &no, flight: b"SU0123", text: t, more: k + 1 < blocks.len() };
        let mut b = [0u8; 400];
        let n = encode(&f, &mut b);
        assert!(n > 0);
        if bad {
            (b[n - 1], b[n - 20]) = (b[n - 1] ^ 0x15, b[n - 20] ^ 0x2A);
        }
        s.acars().unwrap().frame(&b[..n], 13_172_500, now_s).unwrap();
    }
}

/// The list as the screen has it, newest first: those in RAM, then the older ones in flash.
fn list(s: &Store) -> Vec<(String, bool)> {
    let a = s.acars().unwrap();
    let mut t = [0u8; JOIN_MAX];
    let text = |t: &[u8]| String::from_utf8(t.to_vec()).unwrap();
    let mut l: Vec<_> = (0..a.len()).map(|i| a.get(i, &mut t).map(|(m, n)| (text(&t[..n]), m.flags & CUT != 0)).unwrap()).collect();
    for j in a.stored()..s.acars_stored() {
        let (m, n, ..) = s.acars_old(j, &mut t).unwrap_or_else(|| panic!("message {j} of {}", s.acars_stored()));
        assert_eq!((m.flight(), m.reg(), m.freq, m.label), (&b"SU0123"[..], &b"RA73001"[..], 13_172_500, *b"5Z"));
        l.push((text(&t[..n]), m.flags & CUT != 0));
    }
    l
}

fn words(s: &Store) -> Vec<String> {
    list(s).into_iter().map(|x| x.0).collect()
}

fn long(k: usize, len: usize) -> String {
    (0..).flat_map(|i| format!("{k}.{i} ").into_bytes()).map(char::from).take(len).collect()
}

#[test]
fn kept_over_a_restart() {
    let (s, app) = (mount(SimFlash::new()), app());
    let utc = 1_798_640_100;
    s.autosave(1000, &app);
    hear(&s, 1, b"5Z", "FIRST", false);
    s.autosave(1100, &app);
    s.set_time(utc);
    hear(&s, 2, b"Q0", "", false); // a link test: no words
    hear(&s, 3, b"5Z", "BROKEN ONE", true);
    hear(&s, 4, b"BA", "4A1B2C3D4E5F", false); // data
    hear(&s, 4, b"SQ", "02XSDMEUUDD05524N03754EV136975/", false); // a ground station saying it's there
    let whole = (0..JOIN_MAX).map(|i| (b'A' + (i % 23) as u8) as char).collect::<String>();
    hear(&s, 5, b"5Z", &whole, false);
    hear(&s, 6, b"5Z", "LAST", false);
    let before = words(&s);
    (0..10).for_each(|k| _ = s.autosave(1200 + k, &app));
    assert_eq!(words(&s), before, "one list, none twice");
    assert_eq!((s.acars().unwrap().stored(), s.acars_stored()), (3, 3));

    let s = mount(s.into_parts().0);
    assert_eq!(words(&s), ["LAST", &whole, "FIRST"]);
    let when = |s: &Store, j| s.acars_old(j, &mut []).map(|(_, _, ago, utc)| (ago, utc)).unwrap();
    assert_eq!((when(&s, 0), when(&s, 2)), ((AGO_UNKNOWN, utc), (AGO_UNKNOWN, 0)), "the time it was, if there was a clock");
    s.set_time(utc + 90);
    assert_eq!((when(&s, 0), when(&s, 2)), ((90, utc), (AGO_UNKNOWN, 0)));

    hear(&s, 7, b"5Z", "NEW", false);
    assert_eq!(words(&s), ["NEW", "LAST", &whole, "FIRST"]);
    assert!(s.request(Op::ClearAcars));
    assert!(words(&s).is_empty());
    assert!(words(&mount(s.into_parts().0)).is_empty());
}

#[test]
fn a_power_cut_leaves_whole_messages() {
    let (s, a) = (mount(SimFlash::new()), app());
    for k in 0..3 {
        hear(&s, k, b"5Z", &long(k as usize, 300), false);
        s.autosave(1000 + k, &a);
    }
    let base = s.into_parts().0;
    let new = long(9, 700);
    let before = words(&mount(base.clone()));
    let after: Vec<String> = [new.clone()].into_iter().chain(before.clone()).collect();
    let mut seen = (0, 0);
    for cut in 1.. {
        let s = mount(base.clone());
        let ops = s.nor().ops;
        s.nor().cut_at = Some(ops + cut);
        hear(&s, 1, b"5Z", &new, false);
        s.autosave(10, &a);
        let cut_off = s.nor().ops >= ops + cut;
        let l = words(&mount(s.into_parts().0));
        assert!(l == before || l == after, "cut at {cut}: {l:?}");
        *if l == before { &mut seen.0 } else { &mut seen.1 } += 1;
        if !cut_off {
            break;
        }
    }
    assert!(seen.0 > 5 && seen.1 > 0, "{seen:?}");
}

#[test]
fn the_oldest_make_room() {
    let (mut s, a) = (mount(SimFlash::new()), app());
    let mut all: Vec<String> = vec![];
    let mut most = 0;
    for k in 0..1500usize {
        // most are short; one in 16 comes in blocks
        let len = if k % 16 == 5 { 221 + k * 37 % 1500 } else { 5 + k * 53 % 200 };
        let text = long(k, len);
        hear(&s, k as u32 * 20, b"5Z", &text, false);
        all.insert(0, text);
        s.autosave(1000 + k as u32 * 20_000, &a);
        if k % 97 == 0 {
            s = mount(s.into_parts().0);
        }
        if k % 13 == 0 || k > 1480 {
            let l = list(&s);
            let (last, whole) = l.split_last().unwrap();
            assert!(whole.iter().map(|x| &x.0).eq(&all[..whole.len()]), "after {k}");
            assert!(whole.iter().all(|x| !x.1));
            let of = &all[whole.len()];
            assert!(&last.0 == of || last.1 && of.starts_with(&last.0), "after {k}: the oldest may have lost its end");
            most = most.max(l.len());
            // as the screen looks for the one picked: from any place, either way
            let n = s.acars_stored();
            for j in [n - 1, 0, n / 2, (n / 2 + 1).min(n - 1), n / 2, n / 3] {
                let mut t = [0u8; 8];
                let (_, got, ..) = s.acars_old(j, &mut t).unwrap();
                let i = (s.acars().unwrap().len() - s.acars().unwrap().stored() + j) as usize;
                assert!(l[i].0.as_bytes().starts_with(&t[..got]));
            }
        }
    }
    assert!(most > 200, "{most}");
}
