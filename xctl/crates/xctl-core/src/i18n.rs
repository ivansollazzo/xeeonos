//! Translations of the texts people read in the dialog windows (installer,
//! first-boot setup, Recovery): `tr("English text")` gives it in the
//! language of the moment, from `/usr/share/locale/<language>/LC_MESSAGES/
//! xctl.mo` (compiled from `xctl/po/<language>.po`; docs/translations.md).
//!
//! The language is read again at every call (LANGUAGE, LC_ALL, LC_MESSAGES,
//! LANG), as the setup changes LANG as soon as one is chosen. The .mo file
//! is read with std only: a magic number, the count, and two tables of
//! (length, offset) pairs, one for the English texts and one for theirs.

use std::collections::HashMap;
use std::sync::Mutex;

pub const DOMAIN: &str = "xctl";
const LOCALE_DIR: &str = "/usr/share/locale";

/// The catalog loaded last: its language and its texts.
static CATALOG: Mutex<Option<(String, HashMap<String, String>)>> = Mutex::new(None);

/// The text in the language of the moment (or `text` itself).
pub fn tr(text: &str) -> String {
    let Some(lang) = language() else {
        return text.to_string();
    };
    let mut catalog = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    if catalog.as_ref().is_none_or(|(l, _)| *l != lang) {
        *catalog = Some((lang.clone(), load(&lang)));
    }
    catalog
        .as_ref()
        .and_then(|(_, texts)| texts.get(text))
        .cloned()
        .unwrap_or_else(|| text.to_string())
}

/// The language asked for, as gettext reads it: "pt_BR" from
/// "pt_BR.UTF-8". `None` for English and for C/POSIX.
fn language() -> Option<String> {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    // LANGUAGE (a list, "it:en") counts only with a locale that is not C.
    let locale = var("LC_ALL")
        .or_else(|| var("LC_MESSAGES"))
        .or_else(|| var("LANG"))?;
    let first = var("LANGUAGE")
        .and_then(|l| l.split(':').next().map(str::to_string))
        .filter(|l| !l.is_empty())
        .unwrap_or(locale);
    let lang = first
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .to_string();
    if lang.is_empty() || lang == "C" || lang == "POSIX" || lang.starts_with("en") {
        None
    } else {
        Some(lang)
    }
}

/// The texts for `lang`: its own .mo, else that of the language without
/// the country ("pt_BR" -> "pt", "it_CH" -> "it"), else none.
fn load(lang: &str) -> HashMap<String, String> {
    let mut names = vec![lang.to_string()];
    if let Some((short, _)) = lang.split_once('_') {
        names.push(short.to_string());
    }
    for name in names {
        let path = format!("{LOCALE_DIR}/{name}/LC_MESSAGES/{DOMAIN}.mo");
        if let Ok(data) = std::fs::read(path) {
            return parse_mo(&data).unwrap_or_default();
        }
    }
    HashMap::new()
}

/// The texts of a .mo file (GNU gettext format), or `None` if it is not one.
pub fn parse_mo(data: &[u8]) -> Option<HashMap<String, String>> {
    let word = |at: usize, big: bool| -> Option<usize> {
        let b: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
        Some(if big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        } as usize)
    };
    let big = match word(0, false)? {
        0x9504_12de => false,
        0xde12_0495 => true,
        _ => return None,
    };
    let count = word(8, big)?;
    let originals = word(12, big)?;
    let translations = word(16, big)?;
    let string = |table: usize, i: usize| -> Option<String> {
        let len = word(table + i * 8, big)?;
        let at = word(table + i * 8 + 4, big)?;
        String::from_utf8(data.get(at..at + len)?.to_vec()).ok()
    };
    let mut texts = HashMap::new();
    for i in 0..count {
        let (Some(from), Some(to)) = (string(originals, i), string(translations, i)) else {
            return None;
        };
        // The header (empty msgid) and texts left untranslated are skipped.
        if !from.is_empty() && !to.is_empty() {
            texts.insert(from, to);
        }
    }
    Some(texts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A .mo file with `pairs` (as msgfmt writes it, without a hash table).
    fn mo(pairs: &[(&str, &str)]) -> Vec<u8> {
        let n = pairs.len();
        let start = 28 + n * 16;
        let mut head = Vec::new();
        for v in [0x9504_12de_u32, 0, n as u32, 28, 28 + n as u32 * 8, 0, 0] {
            head.extend(v.to_le_bytes());
        }
        let mut body = Vec::new();
        let mut tables = (Vec::new(), Vec::new());
        for (i, side) in [0, 1].iter().enumerate() {
            for p in pairs {
                let s = if *side == 0 { p.0 } else { p.1 };
                let at = start + body.len();
                let table = if i == 0 { &mut tables.0 } else { &mut tables.1 };
                table.extend((s.len() as u32).to_le_bytes());
                table.extend((at as u32).to_le_bytes());
                body.extend(s.as_bytes());
                body.push(0);
            }
        }
        [head, tables.0, tables.1, body].concat()
    }

    #[test]
    fn reads_mo() {
        let data = mo(&[
            ("", "Content-Type: text/plain\n"),
            ("Back", "Indietro"),
            ("Empty", ""),
        ]);
        let texts = parse_mo(&data).unwrap();
        assert_eq!(texts.get("Back").map(String::as_str), Some("Indietro"));
        assert!(!texts.contains_key(""));
        assert!(!texts.contains_key("Empty"));
        assert_eq!(parse_mo(b"not a mo file at all"), None);
    }
}
