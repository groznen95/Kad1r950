//! The Russian UI (feature `ru`): the screens' short English labels, looked up as they are measured and drawn. The
//! source keeps its English strings; `ru.tsv` (English, a tab, Russian) holds the words, build.rs makes the table.
//! Long texts are in the text pack instead (ferrite-app's `ru.tsv`). A label not in the table stays English.
//!
//! What the screens put together is looked up as a phrase: `#` in ru.tsv is any number, `{}` any text (itself looked
//! up), and a line's parts between " \u{b7} " are phrases of their own. "12 min \u{b7} 3 new" needs `# min` and `# new`.

#[cfg(feature = "ru")]
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

#[cfg(feature = "ru")]
include!(concat!(env!("OUT_DIR"), "/ru.rs"));

// 0 7 3 6: English instead. The radio: one global of the UI task's; on the PC one per thread, as `theme`.
#[cfg(all(feature = "ru", not(any(test, feature = "std"))))]
static ENGLISH: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(all(feature = "ru", any(test, feature = "std")))]
std::thread_local! {
    static ENGLISH: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

#[cfg(feature = "ru")]
pub fn set_english(on: bool) {
    #[cfg(not(any(test, feature = "std")))]
    ENGLISH.store(on, core::sync::atomic::Ordering::Relaxed);
    #[cfg(any(test, feature = "std"))]
    ENGLISH.set(on);
}

#[cfg(feature = "ru")]
pub fn english() -> bool {
    #[cfg(not(any(test, feature = "std")))]
    return ENGLISH.load(core::sync::atomic::Ordering::Relaxed);
    #[cfg(any(test, feature = "std"))]
    ENGLISH.get()
}

#[cfg(not(feature = "ru"))]
pub fn english() -> bool {
    true
}

/// While it lives, texts are drawn as they are: a person's own words (messages, a text being typed), which may read
/// as a label.
pub struct AsIs {
    #[cfg(feature = "ru")]
    english: bool,
}

pub fn as_is() -> AsIs {
    #[cfg(feature = "ru")]
    {
        let was = AsIs { english: english() };
        set_english(true);
        was
    }
    #[cfg(not(feature = "ru"))]
    AsIs {}
}

#[cfg(feature = "ru")]
impl Drop for AsIs {
    fn drop(&mut self) {
        set_english(self.english);
    }
}

/// A dial's letter, `N`, `E`, `S` or `W`: not in the table, where a letter alone may be anything (the S meter's).
pub fn compass(c: &'static [u8; 1]) -> &'static [u8] {
    #[cfg(feature = "ru")]
    if !english() {
        return match c {
            b"N" => "С",
            b"E" => "В",
            b"S" => "Ю",
            _ => "З",
        }
        .as_bytes();
    }
    c
}

/// A hint's `label` beside its `key`: the table's word for the two together (`[OK] Start`) where the label means
/// something else elsewhere, else the label as it is ([`tr`] is still to come).
pub fn hint<'a>(key: &str, label: &'a str) -> &'a str {
    #[cfg(feature = "ru")]
    if !english() && !label.is_empty() {
        return find(["[", key, "] ", label].iter().fold(START, |h, s| more(h, s.as_bytes()))).unwrap_or(label);
    }
    let _ = key;
    label
}

/// FNV-1a, as build.rs hashes the English.
#[cfg(feature = "ru")]
fn hash(s: &[u8]) -> u32 {
    more(START, s)
}
#[cfg(feature = "ru")]
const START: u32 = 0x811C_9DC5;
#[cfg(feature = "ru")]
fn more(h: u32, s: &[u8]) -> u32 {
    s.iter().fold(h, |h, &b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

#[cfg(feature = "ru")]
fn find(h: u32) -> Option<&'static str> {
    let i = RU_HASH.binary_search(&h).ok()?;
    Some(&RU_TEXT[RU_AT[i] as usize..RU_AT[i + 1] as usize])
}

/// `s` in Russian where the table has it and `f` has the letters (the digit fonts don't), else `s`. The channel-name
/// fonts draw a person's own words, as they are.
#[cfg(feature = "ru")]
#[inline(never)]
pub fn tr<'a>(s: &'a [u8], f: &crate::font4::Font4) -> &'a [u8] {
    // (0xD0, 0xD1: a Cyrillic letter's first byte, so Russian already; not a name's one-byte Р, С)
    if (s.len() < 2 && s != b"m") || s.len() > RU_MAX.max(LINE) || s.windows(2).any(|w| matches!(w, [0xD0 | 0xD1, 0x80..=0xBF])) || !f.has('я') || english() || crate::names::FONTS.iter().any(|n| core::ptr::eq(*n, f)) {
        return s;
    }
    let h = hash(s);
    let none = &NONE[h as usize % NONE.len()];
    if none.load(Relaxed) == h {
        return s;
    }
    if let Some(t) = find(h).filter(|_| s.len() <= RU_MAX) {
        return t.as_bytes();
    }
    if s.len() > LINE || !s.iter().any(u8::is_ascii_alphabetic) {
        return s;
    }
    phrase::line(s, h).unwrap_or_else(|| {
        none.store(h, Relaxed);
        s
    })
}

/// The hashes of texts last found to have no Russian (a channel's name, a callsign, NFM), each in its place: a text is
/// measured and drawn several times a redraw, and trying every phrase on it each time held the menus up.
#[cfg(feature = "ru")]
static NONE: [AtomicU32; 128] = [const { AtomicU32::new(0) }; 128];

/// The longest line looked up as phrases, and its Russian's room.
#[cfg(feature = "ru")]
const LINE: usize = 96;
#[cfg(feature = "ru")]
const ROOM: usize = 192;

#[cfg(feature = "ru")]
mod phrase {
    use super::{find, hash, LINE, ROOM, RU_PHRASES};
    use core::cell::UnsafeCell;

    /// The last lines put together. A line stays in its place until [`KEEP`] others came after it: a screen measures,
    /// cuts and draws a text before it gets that far.
    struct Kept {
        next: usize,
        /// The hash of the English each was last put together from, and of the line.
        from: [u32; KEEP],
        of: [u32; KEEP],
        len: [u8; KEEP],
        text: [[u8; ROOM]; KEEP],
    }
    const KEEP: usize = 8;
    struct Ui(UnsafeCell<Kept>);
    // SAFETY: only the UI task draws and measures text (as `theme`'s globals); on the PC each thread has its own.
    unsafe impl Sync for Ui {}
    impl Ui {
        const fn new() -> Ui {
            Ui(UnsafeCell::new(Kept { next: 0, from: [0; KEEP], of: [0; KEEP], len: [0; KEEP], text: [[0; ROOM]; KEEP] }))
        }
    }
    #[cfg(not(any(test, feature = "std")))]
    static KEPT: Ui = Ui::new();
    #[cfg(any(test, feature = "std"))]
    std::thread_local! {
        static KEPT: &'static Ui = std::boxed::Box::leak(std::boxed::Box::new(Ui::new()));
    }

    struct Out {
        n: usize,
        b: [u8; ROOM],
        full: bool,
    }

    impl Out {
        fn put(&mut self, s: &[u8]) {
            match self.b.get_mut(self.n..self.n + s.len()) {
                Some(d) => {
                    d.copy_from_slice(s);
                    self.n += s.len();
                }
                None => self.full = true,
            }
        }
    }

    #[inline(never)]
    /// `s`, whose hash is `h`, in Russian; None: nothing in it is known.
    pub fn line(s: &[u8], h: u32) -> Option<&'static [u8]> {
        if let Some(t) = kept(h) {
            return Some(t);
        }
        let mut o = Out { n: 0, b: [0; ROOM], full: false };
        let (mut rest, mut any) = (s, false);
        loop {
            let dot = rest.windows(4).position(|w| w == b" \xC2\xB7 ");
            let part = &rest[..dot.unwrap_or(rest.len())];
            any |= spaced(part, &mut o, true);
            let Some(i) = dot else { break };
            o.put(b" \xC2\xB7 ");
            rest = &rest[i + 4..];
        }
        (any && !o.full).then(|| keep(&o.b[..o.n], h))
    }

    fn state() -> *mut Kept {
        #[cfg(not(any(test, feature = "std")))]
        return KEPT.0.get();
        #[cfg(any(test, feature = "std"))]
        KEPT.with(|k| k.0.get())
    }

    /// The line put together from the English whose hash is `from`, while it is kept.
    fn kept(from: u32) -> Option<&'static [u8]> {
        let k = state();
        // SAFETY: as in `keep`.
        unsafe {
            let i = (0..KEEP).find(|&i| (*k).from[i] == from && (*k).len[i] > 0)?;
            let at: *const u8 = (&raw const (*k).text[i]).cast();
            Some(core::slice::from_raw_parts(at, (*k).len[i] as usize))
        }
    }

    fn keep(t: &[u8], from: u32) -> &'static [u8] {
        let k = state();
        let h = hash(t);
        // SAFETY: one task, and nothing here runs while another reference to the state is used for writing. A returned
        // line's bytes change only after KEEP - 1 newer ones (its caller has drawn it), and are always initialized.
        unsafe {
            let same = |i: usize| (*k).of[i] == h && (&(*k).text)[i][..(*k).len[i] as usize] == *t;
            let i = (0..KEEP).find(|&i| same(i)).unwrap_or_else(|| {
                let i = (*k).next;
                (*k).next = (i + 1) % KEEP;
                ((*k).of[i], (*k).len[i]) = (h, t.len() as u8);
                (&mut (*k).text)[i][..t.len()].copy_from_slice(t);
                i
            });
            (*k).from[i] = from;
            let at: *const u8 = (&raw const (*k).text[i]).cast();
            core::slice::from_raw_parts(at, t.len())
        }
    }

    /// `s` into `o`, in Russian (true) or as it is; the spaces round it kept.
    fn spaced(s: &[u8], o: &mut Out, deep: bool) -> bool {
        let t = s.trim_ascii();
        let at = s.len() - s.trim_ascii_start().len();
        o.put(&s[..at]);
        let done = t.len() > 1 && one(t, o, deep);
        if !done {
            o.put(t);
        }
        if !t.is_empty() {
            o.put(&s[at + t.len()..]);
        }
        done
    }

    /// A number at the start of `s` (12, 146.520, 3:05): its length.
    fn number(s: &[u8]) -> usize {
        let mut n = 0;
        while n < s.len() && (s[n].is_ascii_digit() || n > 0 && matches!(s[n], b'.' | b':') && s.get(n + 1).is_some_and(u8::is_ascii_digit)) {
            n += 1;
        }
        n
    }

    fn one(s: &[u8], o: &mut Out, deep: bool) -> bool {
        if let Some(t) = find(hash(s)) {
            o.put(t.as_bytes());
            return true;
        }
        // its numbers as #
        let (mut key, mut n, mut i) = ([0u8; LINE], 0, 0);
        let mut nums: [&[u8]; 4] = [b""; 4];
        let mut k = 0;
        while i < s.len() {
            let d = number(&s[i..]);
            if d > 0 && k < nums.len() {
                nums[k] = &s[i..i + d];
                k += 1;
            }
            key[n] = if d > 0 { b'#' } else { s[i] };
            n += 1;
            i += d.max(1);
        }
        if let Some(t) = find(hash(&key[..n])).filter(|_| k > 0) {
            fill(t, &nums, &[], o);
            return true;
        }
        // "-5/-60 dBm": no letters before the unit
        let bare = |n: &[u8]| n.iter().any(u8::is_ascii_digit) && !n.iter().any(u8::is_ascii_alphabetic);
        if let Some(sp) = s.iter().rposition(|&c| c == b' ').filter(|&sp| bare(&s[..sp])) {
            key[..2].copy_from_slice(b"# ");
            let unit = &s[sp + 1..];
            key[2..2 + unit.len()].copy_from_slice(unit);
            if let Some(t) = find(hash(&key[..2 + unit.len()])) {
                fill(t, &[&s[..sp]], &[], o);
                return true;
            }
        }
        if !deep {
            return false;
        }
        for &(en, ru) in &RU_PHRASES {
            let (mut nums, mut texts): ([&[u8]; 4], [&[u8]; 4]) = ([b""; 4], [b""; 4]);
            if fits(en.as_bytes(), s, &mut nums, &mut texts) {
                fill(ru, &nums, &texts, o);
                return true;
            }
        }
        false
    }

    /// Whether `s` is the phrase `p`; what its #s and {}s stand for, in order.
    fn fits<'a>(p: &[u8], s: &'a [u8], nums: &mut [&'a [u8]], texts: &mut [&'a [u8]]) -> bool {
        match p {
            [] => s.is_empty(),
            [b'#', p @ ..] => {
                // (or the # key itself: "Mode: Robot 36 (# next)")
                let n = if s.first() == Some(&b'#') { 1 } else { number(s) };
                let [first, nums @ ..] = nums else { return false };
                *first = &s[..n];
                n > 0 && fits(p, &s[n..], nums, texts)
            }
            [b'{', b'}', p @ ..] => {
                let [first, texts @ ..] = texts else { return false };
                (1..=s.len()).any(|n| {
                    *first = &s[..n];
                    fits(p, &s[n..], nums, texts)
                })
            }
            [c, p @ ..] => s.first() == Some(c) && fits(p, &s[1..], nums, texts),
        }
    }

    /// The Russian `t` with its #s and {}s filled in.
    fn fill(t: &str, nums: &[&[u8]], texts: &[&[u8]], o: &mut Out) {
        let (mut nums, mut texts) = (nums.iter(), texts.iter());
        let mut b = t.as_bytes();
        while let [c, rest @ ..] = b {
            b = rest;
            if *c == b'#' {
                o.put(nums.next().unwrap_or(&b"#".as_slice()));
            } else if *c == b'{' && b.first() == Some(&b'}') {
                b = &b[1..];
                spaced(texts.next().unwrap_or(&b"".as_slice()), o, false);
            } else {
                o.put(&[*c]);
            }
        }
    }
}

#[cfg(not(feature = "ru"))]
#[inline(always)]
pub fn tr<'a>(s: &'a [u8], _: &crate::font4::Font4) -> &'a [u8] {
    s
}

#[cfg(all(test, feature = "ru"))]
mod tests {
    use super::tr;
    use crate::fonts::BODY;

    /// What is remembered of a look-up changes nothing: asked again, after more texts than are kept, in English and back.
    #[test]
    fn remembered() {
        let t = |s: &str| std::string::String::from_utf8(tr(s.as_bytes(), &BODY).to_vec()).unwrap();
        for _ in 0..3 {
            for i in 0..300 {
                assert_eq!(t(&std::format!("LPD {i}")), std::format!("LPD {i}"));
                assert_eq!(t(&std::format!("{i} min")), std::format!("{i} мин"));
                assert_eq!(t(&std::format!("{i} min")), std::format!("{i} мин"));
            }
            super::set_english(true);
            assert_eq!(t("299 min"), "299 min");
            super::set_english(false);
            assert_eq!((t("299 min").as_str(), t("Squelch").as_str()), ("299 мин", "Шумодав"));
        }
    }

    /// Whole labels only, in fonts that have the letters; every Russian letter is in the fonts.
    #[test]
    fn labels_in_russian() {
        let t = |s: &str, f| std::string::String::from_utf8(tr(s.as_bytes(), f).to_vec()).unwrap();
        assert_eq!((t("Squelch", &BODY).as_str(), t("Squelch 5", &BODY).as_str()), ("Шумодав", "Squelch 5"));
        assert_eq!(t("Squelch", &crate::assets::NAME_26), "Squelch", "channel names' font");
        for (en, ru) in [
            ("12 min", "12 мин"),
            ("146.520 MHz \u{b7} 3 new", "146.520 МГц \u{b7} 3 нов."),
            (" 1 h 40 ago", " 1 ч 40 назад"),
            ("-5/-60 dBm", "-5/-60 дБм"),
            ("From VE3KPW-9", "От VE3KPW-9"),
            ("Mode: Robot 36 (# next)", "Режим: Robot 36 (# далее)"),
            ("Last beacon 5 min ago", "Маяк был 5 мин назад"),
            ("Net at 5 pm", "Net at 5 pm"),
        ] {
            assert_eq!(t(en, &BODY), ru);
        }
        {
            let _own = super::as_is();
            assert_eq!(t("12 min", &BODY), "12 min");
        }
        assert_eq!(t("12 min", &BODY), "12 мин");
        assert_eq!((super::hint("OK", "Start"), super::hint("\x1b\x1a", "Manual"), super::hint("SIDE1", "Start")), ("Начать", "Инструкция", "Start"));
        assert_eq!(super::hint("\x18\x19", "Direction"), "Куда");
        super::set_english(true);
        assert_eq!((t("Squelch", &BODY).as_str(), super::hint("OK", "Start")), ("Squelch", "Start"), "0 7 3 6 English");
        super::set_english(false);
        assert_eq!(super::RU_AT.len(), super::RU_HASH.len() + 1);
        for f in [&crate::fonts::BODY, &crate::fonts::BODY_B, &crate::fonts::MENU, &crate::fonts::TITLE] {
            assert!(super::RU_TEXT.chars().all(|c| f.has(c)));
        }
    }
}
