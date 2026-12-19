//! Text the game's two fonts can draw. Player names come from Steam as typed, and many use
//! decorative "math" letters (𝕷𝖔𝕷, 𝐁𝐨𝐛), fullwidth letters (Ｂｏｂ) or scripts the title font
//! lacks (Cyrillic, Greek). The UI only has Bricolage Grotesque (titles) and Manrope (labels),
//! so such a name would draw as blank boxes. `display_name` folds the decorative letters back
//! to plain ones, picks the font that covers the result, and drops what neither can draw.

use std::collections::HashSet;
use std::sync::OnceLock;

const TITLE_TTF: &[u8] = include_bytes!("../assets/fonts/BricolageGrotesque.ttf");
const BODY_TTF: &[u8] = include_bytes!("../assets/fonts/Manrope.ttf");

/// Which of the UI's two fonts a piece of text should be drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Title,
    Body,
}

fn title_set() -> &'static HashSet<u32> {
    static S: OnceLock<HashSet<u32>> = OnceLock::new();
    S.get_or_init(|| cmap(TITLE_TTF))
}

fn body_set() -> &'static HashSet<u32> {
    static S: OnceLock<HashSet<u32>> = OnceLock::new();
    S.get_or_init(|| cmap(BODY_TTF))
}

/// True when the title font (Bricolage Grotesque) has a glyph for `c`.
pub fn title_has(c: char) -> bool {
    title_set().contains(&(c as u32))
}

/// True when the label font (Manrope) has a glyph for `c`.
pub fn body_has(c: char) -> bool {
    body_set().contains(&(c as u32))
}

/// A player name ready to draw, and the font to draw it in; `None` when nothing drawable is
/// left (the caller falls back to the local name or "Player").
pub fn display_name(raw: &str) -> Option<(String, Face)> {
    let folded: String = raw.chars().filter(|c| !c.is_control()).map(fold).collect();
    let s = folded.trim();
    if s.is_empty() {
        return None;
    }
    if s.chars().all(title_has) {
        return Some((s.to_string(), Face::Title));
    }
    if s.chars().all(body_has) {
        return Some((s.to_string(), Face::Body));
    }
    let kept: String = s.chars().filter(|&c| title_has(c)).collect();
    let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    kept.chars().any(char::is_alphanumeric).then_some((kept, Face::Title))
}

/// The font `display_name` would pick for text that is already folded.
pub fn face(s: &str) -> Face {
    if s.chars().all(title_has) || !s.chars().all(body_has) { Face::Title } else { Face::Body }
}

/// Decorative Latin letters and digits back to plain ASCII: Mathematical Alphanumeric Symbols
/// (bold, italic, script, fraktur, double-struck, sans, monospace), the Letterlike Symbols that
/// fill that block's holes, and fullwidth forms. Anything else is returned as is.
pub fn fold(c: char) -> char {
    let cp = c as u32;
    let ascii = |v: u32| char::from_u32(v).unwrap_or(c);
    match cp {
        // 13 Latin alphabets of 52 letters each (A-Z then a-z).
        0x1D400..=0x1D6A3 => {
            let i = (cp - 0x1D400) % 52;
            ascii(if i < 26 { 'A' as u32 + i } else { 'a' as u32 + i - 26 })
        }
        // Dotless i and j.
        0x1D6A4 => 'i',
        0x1D6A5 => 'j',
        // 5 digit styles of 10.
        0x1D7CE..=0x1D7FF => ascii('0' as u32 + (cp - 0x1D7CE) % 10),
        // Fullwidth ASCII.
        0xFF01..=0xFF5E => ascii(cp - 0xFEE0),
        0x3000 => ' ',
        _ => match c {
            'ℎ' | 'ℏ' => 'h',
            'ℂ' => 'C',
            'ℊ' => 'g',
            'ℋ' | 'ℌ' | 'ℍ' => 'H',
            'ℐ' | 'ℑ' => 'I',
            'ℒ' => 'L',
            'ℓ' => 'l',
            'ℕ' => 'N',
            'ℙ' => 'P',
            'ℚ' => 'Q',
            'ℛ' | 'ℜ' | 'ℝ' => 'R',
            'ℤ' | 'ℨ' => 'Z',
            'ℬ' => 'B',
            'ℭ' => 'C',
            'ℯ' | 'ℰ' => 'e',
            'ℱ' => 'F',
            'ℳ' => 'M',
            'ℴ' => 'o',
            _ => c,
        },
    }
}

/// The code points a TrueType/OpenType font maps to a real glyph (its `cmap`, Unicode
/// subtables of format 4 and 12). Empty on a font this cannot read.
pub fn cmap(ttf: &[u8]) -> HashSet<u32> {
    let mut out = HashSet::new();
    let u16_at = |o: usize| ttf.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize);
    let u32_at = |o: usize| ttf.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let Some(n) = u16_at(4) else { return out };
    let Some(table) = (0..n).find_map(|i| {
        let rec = 12 + i * 16;
        (ttf.get(rec..rec + 4)? == b"cmap").then(|| u32_at(rec + 8)).flatten()
    }) else {
        return out;
    };
    let subtables = u16_at(table + 2).unwrap_or(0);
    for i in 0..subtables {
        let rec = table + 4 + i * 8;
        let (Some(platform), Some(encoding), Some(off)) = (u16_at(rec), u16_at(rec + 2), u32_at(rec + 4)) else { continue };
        if !(platform == 0 || (platform == 3 && (encoding == 1 || encoding == 10))) {
            continue;
        }
        let st = table + off;
        match u16_at(st) {
            Some(4) => read_format4(ttf, st, &mut out),
            Some(12) => read_format12(ttf, st, &mut out),
            _ => {}
        }
    }
    out
}

fn read_format4(ttf: &[u8], st: usize, out: &mut HashSet<u32>) {
    let u16_at = |o: usize| ttf.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let Some(seg2) = u16_at(st + 6).map(usize::from) else { return };
    let ends = st + 14;
    let starts = ends + seg2 + 2;
    let deltas = starts + seg2;
    let ranges = deltas + seg2;
    for s in (0..seg2).step_by(2) {
        let (Some(end), Some(start), Some(delta), Some(range)) = (u16_at(ends + s), u16_at(starts + s), u16_at(deltas + s), u16_at(ranges + s)) else { return };
        if start == 0xFFFF {
            continue;
        }
        for c in start..=end {
            let glyph = if range == 0 {
                c.wrapping_add(delta)
            } else {
                let at = ranges + s + range as usize + 2 * (c - start) as usize;
                match u16_at(at) {
                    Some(0) | None => 0,
                    Some(g) => g.wrapping_add(delta),
                }
            };
            if glyph != 0 {
                out.insert(c as u32);
            }
        }
    }
}

fn read_format12(ttf: &[u8], st: usize, out: &mut HashSet<u32>) {
    let u32_at = |o: usize| ttf.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let Some(groups) = u32_at(st + 12) else { return };
    for g in 0..groups as usize {
        let rec = st + 16 + g * 12;
        let (Some(start), Some(end), Some(first)) = (u32_at(rec), u32_at(rec + 4), u32_at(rec + 8)) else { return };
        for c in start..=end.min(0x10FFFF) {
            if first + (c - start) != 0 {
                out.insert(c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_read() {
        // Counts from fontTools' best cmap of the shipped files.
        assert_eq!(title_set().len(), 527);
        assert_eq!(body_set().len(), 678);
        assert!(title_has('A') && body_has('Ж') && !title_has('Ж') && !title_has('♛'));
    }

    #[test]
    fn decorative_names_fold_to_plain_letters() {
        assert_eq!(display_name("𝕷𝖔𝕷"), Some(("LoL".into(), Face::Title)));
        assert_eq!(display_name("𝐁𝐨𝐛 𝟕"), Some(("Bob 7".into(), Face::Title)));
        assert_eq!(display_name("Ｂｏｂ"), Some(("Bob".into(), Face::Title)));
        assert_eq!(display_name("ℋ𝑒𝓁𝓁ℴ"), Some(("Hello".into(), Face::Title)));
    }

    #[test]
    fn scripts_the_title_font_lacks_use_the_label_font() {
        assert_eq!(display_name("Борис"), Some(("Борис".into(), Face::Body)));
        assert_eq!(face("Борис"), Face::Body);
        assert_eq!(face("Boris"), Face::Title);
    }

    #[test]
    fn undrawable_characters_drop_and_empty_names_fall_back() {
        assert_eq!(display_name("★ Vee ★"), Some(("Vee".into(), Face::Title)));
        assert_eq!(display_name("李小龙"), None);
        assert_eq!(display_name("   "), None);
        assert_eq!(display_name("José"), Some(("José".into(), Face::Title)));
    }
}
