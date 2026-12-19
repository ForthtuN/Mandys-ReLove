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
    data_file("mandys-relove.json")
}

/// A file VISE keeps for a script in `scripts/.data`.
pub fn data_file(name: &str) -> Option<PathBuf> {
    static FOUND: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let data = FOUND.get_or_init(|| {
        let beside = crate::SELF_PATH.get()?.parent()?.parent()?.to_path_buf();
        let vise = vise_root();
        let chosen = pick_root(&beside, vise.as_deref(), |p| p.is_dir()).to_path_buf();
        if chosen != beside {
            crate::log(&format!("menu: the scripts' folder is not beside `plugins`: the menu's choices are read from {}", chosen.join("scripts").display()));
        }
        Some(chosen.join("scripts").join(".data"))
    });
    Some(data.as_ref()?.join(name))
}

/// 1.3.3: the folder VISE keeps `scripts` in. <VODKA>\plugins\mandy-love.asi: beside `plugins`, as
/// before, when there is a `scripts` folder there; else the folder of VISE's own core (a runner
/// may keep VISE elsewhere, Larp in its `bin`, or name its plugins' folder otherwise).
fn pick_root<'a>(beside: &'a std::path::Path, vise: Option<&'a std::path::Path>, is_dir: impl Fn(&std::path::Path) -> bool) -> &'a std::path::Path {
    match vise {
        Some(v) if !is_dir(&beside.join("scripts")) && is_dir(&v.join("scripts")) => v,
        _ => beside,
    }
}

/// The folder of VISE's core, if VISE is in this process.
fn vise_root() -> Option<PathBuf> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
    let name: Vec<u16> = "vise_core.dll".encode_utf16().chain([0]).collect();
    // SAFETY: a lookup of a loaded module by name, and its path into a buffer of ours.
    unsafe {
        let module = GetModuleHandleW(name.as_ptr());
        if module.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let n = GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) as usize;
        (n != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n.min(buf.len())])))?.parent().map(|p| p.to_path_buf())
    }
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
pub(crate) fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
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

    /// 1.3.3: beside `plugins` as before; VISE's folder only when there is no `scripts` beside it.
    #[test]
    fn the_scripts_folder() {
        let (vodka, bin) = (std::path::Path::new("C:/vodka"), std::path::Path::new("C:/Larp/bin"));
        let has = |dirs: &'static [&'static str]| move |p: &std::path::Path| dirs.iter().any(|d| std::path::Path::new(d) == p);
        assert_eq!(pick_root(vodka, Some(vodka), has(&["C:/vodka/scripts"])), vodka);
        assert_eq!(pick_root(vodka, None, has(&[])), vodka);
        assert_eq!(pick_root(vodka, Some(bin), has(&["C:/vodka/scripts", "C:/Larp/bin/scripts"])), vodka);
        assert_eq!(pick_root(vodka, Some(bin), has(&["C:/Larp/bin/scripts"])), bin);
        assert_eq!(pick_root(vodka, Some(bin), has(&[])), vodka);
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
