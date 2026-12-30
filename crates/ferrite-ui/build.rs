//! Tells the crates that draw with ferrite-ui which UI this build is (`ui-*` features; ui/UI-LAYERS.md in
//! ferrite-app): `cargo:ui=<name>`, which their build scripts read as `DEP_FERRITE_UI_UI`. The feature here is the
//! only switch: ferrite-app's screens follow it, whoever turned it on.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let on = |f: &str| std::env::var_os(format!("CARGO_FEATURE_UI_{}", f.to_uppercase())).is_some();
    let ui = if on("rm08") || on("radio_rm08") { "rm08" } else if on("rt950xl") { "rt950xl" } else { "rt950" };
    println!("cargo:ui={ui}");
    if on_feature("RU") {
        russian();
    }
}

fn on_feature(f: &str) -> bool {
    std::env::var_os(format!("CARGO_FEATURE_{f}")).is_some()
}

/// `$OUT_DIR/ru.rs` from ru.tsv: the English labels' hashes in order, where each one's Russian starts, the Russian.
/// A label with `{}` in it is a phrase (tr.rs), kept whole in RU_PHRASES, the longest first.
/// `[OK] Start` is a hint's word with its key (`tr::hint`), `◂▸` the left and right keys, `▴▾` the up and down ones.
fn russian() {
    println!("cargo:rerun-if-changed=ru.tsv");
    let mut t: Vec<(u32, &str)> = Vec::new();
    let src = std::fs::read_to_string("ru.tsv").unwrap();
    let mut max = 0;
    let mut phrases: Vec<(&str, &str)> = Vec::new();
    for (n, l) in src.lines().enumerate() {
        let (en, ru) = l.split_once('\t').unwrap_or_else(|| panic!("ru.tsv:{}: no tab", n + 1));
        assert!(!en.is_empty() && !ru.is_empty(), "ru.tsv:{}: {l}", n + 1);
        if en.contains("{}") {
            assert!(en.matches("{}").count() == ru.matches("{}").count() && en.matches('#').count() == ru.matches('#').count(), "ru.tsv:{}: {l}", n + 1);
            phrases.push((en, ru));
            continue;
        }
        max = max.max(en.len());
        t.push((en.replace("◂▸", "\x1b\x1a").replace("▴▾", "\x18\x19").bytes().fold(0x811C_9DC5, |h: u32, b| (h ^ b as u32).wrapping_mul(0x0100_0193)), ru));
    }
    t.sort();
    assert!(t.windows(2).all(|w| w[0].0 != w[1].0), "ru.tsv: a label twice (or two with one hash)");
    let text: String = t.iter().map(|x| x.1).collect();
    assert!(text.len() < 0x1_0000, "ru.tsv: over 64 KB");
    let (mut at, mut ats) = (0, vec![0]);
    for x in &t {
        at += x.1.len();
        ats.push(at);
    }
    phrases.sort_by_key(|(en, _)| std::cmp::Reverse(en.len()));
    let sec = "#[cfg_attr(target_os = \"none\", link_section = \".slow_rodata\")]";
    let hashes: Vec<u32> = t.iter().map(|x| x.0).collect();
    let rs = format!(
        "const RU_MAX: usize = {max};\n{sec}\nstatic RU_HASH: [u32; {}] = {hashes:?};\n{sec}\nstatic RU_AT: [u16; {}] = {ats:?};\nstatic RU_TEXT: &str = {text:?};\n{sec}\nstatic RU_PHRASES: [(&str, &str); {}] = {phrases:?};\n",
        t.len(),
        ats.len(),
        phrases.len()
    );
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("ru.rs"), rs).unwrap();
}
