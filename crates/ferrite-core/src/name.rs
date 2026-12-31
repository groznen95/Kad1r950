//! The characters a channel name may hold (CHAN-31, decision 221): letters, digits, space and a few symbols. The
//! two name fonts (`NAME_26`, `NAME_22`) are cut to this set, so every way a name gets in maps to it.
//!
//! A Russian letter is one byte in a name, as in Windows-1251 (0xC0 А to 0xFF я): 16 of them fit. UTF-8 never has such a
//! byte without a continuation byte (0x80 to 0xBF) after it, so a text with such a name in it can be told apart.

/// The symbols a channel name may hold, besides letters, digits and space (CHAN-31).
pub const NAME_SYMBOLS: &[u8] = b"-./_#+&()'!";

/// What a character outside the set becomes (CHAN-31).
pub const NAME_STAND_IN: u8 = b'-';

/// A byte a channel name may hold (CHAN-31): A-Z, a-z, 0-9, space, [`NAME_SYMBOLS`] and the Russian letters.
pub fn name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b' ' || NAME_SYMBOLS.contains(&c) || c >= 0xC0
}

/// One byte of a name into the set: itself, or [`NAME_STAND_IN`] (CHAN-31; a 2-byte UTF-8 letter gives two).
pub fn map_name(c: u8) -> u8 {
    if name_char(c) { c } else { NAME_STAND_IN }
}

/// The code point of the one-byte Russian letter `s` starts with; None for ASCII and UTF-8.
#[inline]
pub fn russian(s: &[u8]) -> Option<u32> {
    match *s {
        [c @ 0xC0..=0xFF, ref r @ ..] if !matches!(r, [0x80..=0xBF, ..]) => Some(0x0410 + (c - 0xC0) as u32),
        _ => None,
    }
}

/// `s` as a name keeps it: UTF-8's Russian letters in one byte each (another letter's bytes stay outside the name set).
pub fn one_byte(mut s: &[u8]) -> impl Iterator<Item = u8> + '_ {
    core::iter::from_fn(move || {
        let (c, rest) = match *s {
            [0xD0, c @ 0x90..=0xBF, ref r @ ..] => (c + 0x30, r),
            [0xD1, c @ 0x80..=0x8F, ref r @ ..] => (c + 0x70, r),
            [0xC0..=0xFF, 0x80..=0xBF, ..] => (b'?', &s[1..]), // UTF-8, another letter's
            [c, ref r @ ..] => (c, r),
            [] => return None,
        };
        s = rest;
        Some(c)
    })
}

/// A text off the air with its Russian letters in one byte each, as a name has them: from UTF-8, or from Windows-1251
/// (known by not being UTF-8). ё becomes е: its byte is one a UTF-8 letter may go on with.
pub fn heard(s: &[u8]) -> impl Iterator<Item = u8> + '_ {
    // (cut off inside a letter is still UTF-8)
    let utf8 = core::str::from_utf8(s).map_or_else(|e| e.error_len().is_none(), |_| true);
    let mut s = s;
    core::iter::from_fn(move || {
        let (c, rest) = match *s {
            [0xD0, 0x81, ref r @ ..] if utf8 => (0xC5, r),
            [0xD1, 0x91, ref r @ ..] if utf8 => (0xE5, r),
            [0xD0, c @ 0x90..=0xBF, ref r @ ..] if utf8 => (c + 0x30, r),
            [0xD1, c @ 0x80..=0x8F, ref r @ ..] if utf8 => (c + 0x70, r),
            [0xC0..=0xFF] if utf8 => return None, // (the letter cut off)
            [c @ 0x80..=0xBF, ref r @ ..] if !utf8 => {
                let c = match c {
                    0xA8 => 0xC5,
                    0xB8 => 0xE5,
                    0xB9 => b'N',
                    0x91 | 0x92 => b'\'',
                    0x84 | 0x93 | 0x94 | 0xAB | 0xBB => b'"',
                    0x96 | 0x97 => b'-',
                    0x85 => b'.',
                    0xA0 => b' ',
                    _ => b'?',
                };
                (c, r)
            }
            [c, ref r @ ..] => (c, r),
            [] => return None,
        };
        s = rest;
        Some(c)
    })
}

/// А to Я in Latin, three letters each.
const LATIN: &[u8; 96] = b"A  B  V  G  D  E  Zh Z  I  Y  K  L  M  N  O  P  R  S  T  U  F  Kh Ts Ch Sh Sch   Y     E  Yu Ya ";

/// A name in Latin letters ("Дача": "Dacha"), for what takes no others: Ferrite Console.
pub fn latin(s: &[u8], put: &mut dyn FnMut(&[u8])) {
    for (i, &c) in s.iter().enumerate() {
        if russian(&s[i..]).is_none() {
            put(&[c]);
            continue;
        }
        let i = (c & 31) as usize * 3;
        let small = (c >= 0xE0) as u8 * 0x20;
        put([LATIN[i] | small, LATIN[i + 1], LATIN[i + 2]].trim_ascii_end());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Russian letter: from UTF-8 to a byte the name set has, back to its code point, and in Latin.
    #[test]
    fn russian_letters() {
        let all: std::string::String = ('А'..='я').collect();
        let b: std::vec::Vec<u8> = one_byte(all.as_bytes()).collect();
        assert_eq!(b, (0xC0..=0xFF).collect::<std::vec::Vec<u8>>());
        assert!(b.iter().all(|&c| name_char(c)));
        assert!(b.windows(2).zip(all.chars()).all(|(w, c)| russian(w) == Some(c as u32)));
        assert_eq!((russian("Я".as_bytes()), russian("·".as_bytes()), russian(b"A"), russian(b"")), (None, None, None, None));
        let l = |s: &str| {
            let (b, mut o) = (one_byte(s.as_bytes()).collect::<std::vec::Vec<u8>>(), std::vec::Vec::new());
            latin(&b, &mut |x| o.extend_from_slice(x));
            std::string::String::from_utf8(o).unwrap()
        };
        assert_eq!(l("Дача 2, Щукино"), "Dacha 2, Schukino");
        assert!(one_byte("éё·".as_bytes()).all(|c| !name_char(c)));
        assert_eq!(l("абвгдежзийклмнопрстуфхцчшщъыьэюя"), "abvgdezhziyklmnoprstufkhtschshschyeyuya");
    }

    /// The same words from UTF-8 and Windows-1251; what is neither letter stays, and a cut-off letter goes.
    #[test]
    fn heard_texts() {
        let h = |s: &[u8]| heard(s).collect::<std::vec::Vec<u8>>();
        let one = |s: &str| one_byte(s.as_bytes()).collect::<std::vec::Vec<u8>>();
        assert_eq!(h("Ещё моё, Ёлка 73!".as_bytes()), one("Еще мое, Елка 73!"));
        assert_eq!(h(b"\xc5\xf9\xb8 \xec\xee\xb8, \xa8\xeb\xea\xe0 73!"), one("Еще мое, Елка 73!"));
        assert_eq!(h(b"\xab\xc4\xe0\xbb \x97 \xb95"), one("\"Да\" - N5"));
        assert_eq!(h("21 °C, Да".as_bytes()), ["21 °C, ".as_bytes(), &one("Да")].concat());
        assert_eq!(h(&"Да".as_bytes()[..3]), one("Д"));
        assert_eq!(h(b"Hello ~"), b"Hello ~");
    }

    /// CHAN-31: the set is A-Z, a-z, 0-9, space, - . / _ # + & ( ) ' ! and А-я; anything else maps to '-'.
    #[test]
    fn chan_31_name_set() {
        let set: std::vec::Vec<u8> = (0..=255u8).filter(|&c| name_char(c)).collect();
        assert_eq!(set.len(), 26 * 2 + 10 + 1 + 11 + 64);
        for c in b"AZaz09 -./_#+&()'!" {
            assert!(name_char(*c) && map_name(*c) == *c);
        }
        for c in b"?*@=:;%\"<>[]$^~|{}\\`,\x00\x7f\xa9" {
            assert_eq!(map_name(*c), b'-', "{:?}", *c as char);
        }
    }
}
