//! 1.3.3: "Reset Hair" and "Reset Outfit" (GitHub issue #5), the two actions of the mod's page
//! "Mandy's RL" in VISE's own menu (vise-menu, Extensions & Custom Menus), put there by
//! `menu/mandys-relove-reset.luau`. What is pressed is read here, from the file vise-menu writes at
//! every press, `%LOCALAPPDATA%\VISE\custom_menu_cmd.json` (the last press only, of any script's page).
//!
//! Until test f the script took the presses through VISE's `menu_bridge`, which drops a press whose
//! number is not above the last one's. vise-menu numbers them from 1 in every run of the game, and
//! the file of the run before is still there: its last press was done again at every start, and
//! after it as many presses did nothing as there had been in that run (44 of them on 2026-12-18).
//! So a press is told here by when the file was written. What the two do is in `wears::Lead::reset`.

use std::time::SystemTime;

/// What is to be done now.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Asked {
    pub hair: bool,
    pub outfit: bool,
}

impl Asked {
    pub fn any(self) -> bool {
        self.hair || self.outfit
    }

    /// What of it is done: nothing while the mod is off or Lucia is not Mandy (the press is
    /// still taken, and not done later).
    pub fn able(self, mod_on: bool, mandy: bool) -> Asked {
        if mod_on && mandy { self } else { Asked::default() }
    }
}

/// The file now: not there, or when it was written and what it says (`None`: not a whole one).
pub type Read = Option<(SystemTime, Option<Asked>)>;

/// When the press seen last was written. The first read only says where things stand: what was
/// pressed in an earlier run of the game is not done again.
pub struct Orders {
    seen: Option<Option<SystemTime>>,
}

impl Orders {
    pub const fn new() -> Orders {
        Orders { seen: None }
    }

    /// When the file was last taken, for `read`.
    pub fn taken(&self) -> Option<SystemTime> {
        self.seen.flatten()
    }

    pub fn take(&mut self, read: Read) -> Asked {
        let Some(before) = self.seen else {
            self.seen = Some(read.map(|r| r.0));
            return Asked::default();
        };
        match read {
            // One not whole is left for the next read.
            Some((when, Some(asked))) if Some(when) != before => {
                self.seen = Some(Some(when));
                asked
            }
            _ => Asked::default(),
        }
    }
}

/// The file now. Its words are only read when it was not written at `taken`.
pub fn read(taken: Option<SystemTime>) -> Read {
    static FILE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    let file = FILE.get_or_init(|| Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("VISE").join("custom_menu_cmd.json"))).as_ref()?;
    let when = std::fs::metadata(file).and_then(|m| m.modified()).ok()?;
    if Some(when) == taken {
        return Some((when, None));
    }
    Some((when, std::fs::read_to_string(file).ok().and_then(|text| parse(&text))))
}

/// `None`: not a whole object. Another script's page, or another of its actions: nothing asked.
fn parse(text: &str) -> Option<Asked> {
    let text = text.trim();
    if !text.starts_with('{') || !text.ends_with('}') {
        return None;
    }
    if crate::menu::value(text, "menu_id") != Some("mandys_relove") {
        return Some(Asked::default());
    }
    let item = crate::menu::value(text, "item_id");
    Some(Asked { hair: item == Some("reset_hair"), outfit: item == Some("reset_outfit") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const HAIR: Asked = Asked { hair: true, outfit: false };
    const OUTFIT: Asked = Asked { hair: false, outfit: true };
    const NONE: Asked = Asked { hair: false, outfit: false };

    fn at(s: u64, asked: Asked) -> Read {
        Some((SystemTime::UNIX_EPOCH + Duration::from_secs(s), Some(asked)))
    }

    /// The file as vise-menu left it on 2026-12-18.
    #[test]
    fn what_vise_writes() {
        let file = "{\n  \"seq\": 44,\n  \"menu_id\": \"mandys_relove\",\n  \"item_id\": \"reset_outfit\",\n  \"type\": \"action\",\n  \"value\": false\n}\n";
        assert_eq!(parse(file), Some(OUTFIT));
        assert_eq!(parse(&file.replace("reset_outfit", "reset_hair")), Some(HAIR));
        assert_eq!(parse(&file.replace("mandys_relove", "another")), Some(NONE));
        assert_eq!(parse(&file[..40]), None);
        assert_eq!(parse(""), None);
    }

    /// What an earlier run of the game left is not done again, and the first press after it is done,
    /// also when it says the very same.
    #[test]
    fn the_first_press_of_a_run_is_done() {
        let mut o = Orders::new();
        assert_eq!(o.take(at(1, HAIR)), NONE);
        assert_eq!(o.take(at(1, HAIR)), NONE);
        assert_eq!(o.take(at(2, HAIR)), HAIR);
        assert_eq!(o.take(at(2, HAIR)), NONE);
        assert_eq!(o.take(at(3, OUTFIT)), OUTFIT);
        // No file at the start.
        let mut o = Orders::new();
        assert_eq!(o.take(None), NONE);
        assert_eq!(o.take(at(1, HAIR)), HAIR);
    }

    /// A file being written (not whole) is left for the next read, and nothing is lost.
    #[test]
    fn a_broken_read_waits() {
        let mut o = Orders::new();
        o.take(at(1, HAIR));
        let broken = Some((SystemTime::UNIX_EPOCH + Duration::from_secs(2), None));
        assert_eq!(o.take(broken), NONE);
        assert_eq!(o.take(at(2, HAIR)), HAIR);
        assert_eq!(o.take(None), NONE);
        assert_eq!(o.take(at(2, HAIR)), NONE);
    }

    /// With the mod off or Lucia not Mandy the press is taken and nothing is done, then or later.
    #[test]
    fn nothing_while_off_or_not_mandy() {
        let mut o = Orders::new();
        o.take(None);
        let asked = o.take(at(1, HAIR));
        assert!(asked.any());
        assert_eq!(asked.able(false, true), NONE);
        assert_eq!(asked.able(true, false), NONE);
        assert_eq!(asked.able(true, true), asked);
        assert_eq!(o.take(at(1, HAIR)), NONE);
    }
}
