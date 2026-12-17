//! What is chosen in the mod's own menu (`menu/mandys-relove.luau`, drawn by VISE's UI kit). VISE
//! keeps it in `scripts/.data/mandys-relove.json`, one flat object, written to a new file that is
//! then put in place. Only what was chosen at least once is in it.

use std::path::PathBuf;

#[derive(Debug, Default, PartialEq)]
pub struct Chosen {
    /// One more each time a partner is picked, written last: what came before it is whole.
    pub seq: u64,
    /// "lucia", or the id of a character of `roster`.
    pub partner: Option<&'static str>,
    /// "jason", or the id of one of `roster::MEN`.
    pub jason: Option<&'static str>,
    /// One more each time their clothes are asked for again.
    pub redress: u64,
}

fn file() -> Option<PathBuf> {
    // <VODKA>\plugins\mandy-love.asi: the scripts' folder is beside `plugins`.
    Some(crate::SELF_PATH.get()?.parent()?.parent()?.join("scripts").join(".data").join("mandys-relove.json"))
}

pub fn read() -> Option<Chosen> {
    parse(&std::fs::read_to_string(file()?).ok()?)
}

/// `None`: not a whole object.
fn parse(text: &str) -> Option<Chosen> {
    let text = text.trim();
    if !text.starts_with('{') || !text.ends_with('}') {
        return None;
    }
    let number = |key| value(text, key).and_then(|v| v.parse::<f64>().ok()).filter(|n| *n >= 0.0 && *n < 1e15).map_or(0, |n| n as u64);
    Some(Chosen {
        seq: number("seq"),
        partner: value(text, "partner").and_then(|v| crate::roster::ALL.iter().map(|c| c.0).chain(["lucia"]).find(|id| *id == v)),
        jason: value(text, "jason").and_then(|v| crate::roster::MEN.iter().map(|c| c.0).chain(["jason"]).find(|id| *id == v)),
        redress: number("redress"),
    })
}

/// The value of a key, without a text's quotes. The menu's own texts hold no quotes or commas.
fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let named = format!("\"{key}\"");
    let after = text.match_indices(&named).find_map(|(at, _)| text[at + named.len()..].trim_start().strip_prefix(':'))?;
    Some(after.split([',', '}']).next()?.trim().trim_matches('"'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_vise_writes() {
        assert_eq!(parse(r#"{"partner":"lucia","redress":2,"seq":17}"#), Some(Chosen { seq: 17, partner: Some("lucia"), redress: 2, ..Chosen::default() }));
        assert_eq!(parse(r#"{"partner":"vicki","seq":1}"#), Some(Chosen { seq: 1, partner: Some("vicki"), ..Chosen::default() }));
        assert_eq!(parse("{\n  \"redress\": 3.0,\n  \"seq\" : 1e1\n}\n"), Some(Chosen { seq: 10, redress: 3, ..Chosen::default() }));
    }

    #[test]
    fn what_is_not_known_is_left() {
        assert_eq!(parse("{}"), Some(Chosen::default()));
        assert_eq!(parse(r#"{"jason":"cal","partner":"kat","seq":3}"#), Some(Chosen { seq: 3, partner: Some("kat"), jason: Some("cal"), redress: 0 }));
        assert_eq!(parse(r#"{"jason":"mandy"}"#), Some(Chosen::default()));
        assert_eq!(parse(r#"{"partner":"jason","seq":-1,"redress":"x"}"#), Some(Chosen::default()));
        assert_eq!(parse(r#"{"partner":"mandy","#), None);
        assert_eq!(parse(""), None);
    }
}
