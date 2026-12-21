//! The map's letter for the partner (2026-12-16): Lucia's missions and Lucia herself are
//! shown on the map with an `L` (`blip_mission_lucia`, `blip_ambient_lucia`), Jason with a `J`. The game
//! has a letter of their own for many of the partners already (Mattia's `M` for Mandy, Vicki's `VW`, Kat's
//! `Ka`...): a picture is found in its dictionary by the hash of its name, and where the name asked for is
//! one of those, the partner's is looked for instead. Tried by hand first in the dictionary itself (the `L`
//! turned to an `M` on the map, 2026-12-16 23:2x). Nothing else is touched.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::hook::{self, Patch, Regs};
use crate::{settings, wears::say};

/// Which register holds the name asked for.
#[derive(Clone, Copy)]
enum Name {
    Rdx,
    R9,
}

/// The game's searches for a picture by its name's hash: in a dictionary (`rcx`) and its parents; in the
/// dictionaries' store by a slot and a name (two); and the map's own, by the dictionary's 64-bit hash
/// (`r8`) and the name (`r9`), which searches the dictionary itself (found 2026-12-16 23:53 by `watch` on
/// the `L`'s place in the markers' dictionary: the map read it there, and nowhere else).
const SEARCHES: [(usize, &[u8], Name, &str); 4] = [
    (0x0052_3d20, &[0x56, 0x0F, 0xB7, 0x41, 0x28], Name::Rdx, "picture by name"),
    (0x02ba_c9c0, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28], Name::Rdx, "picture by store and name"),
    (0x02ba_ce60, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28], Name::Rdx, "picture by store and name, the other"),
    (0x01a2_fed0, &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53], Name::R9, "picture by dictionary and name (the map's)"),
];

/// Each lead's two markers: a mission's, and the lead's own where they are.
const MARKERS: [[u32; 2]; settings::LEADS] = [[0xfe3d_c9b5, 0xd5c8_a0cc], [0x3fa6_ded3, 0x7fb9_3cf1]];

/// The letter of each partner that the game has (`blip_mission_<who>`; Mandy's is Mattia's `M`).
const LETTERS: [(&str, u32); 13] = [
    ("mandy", 0x5608_2e2d),
    ("vicki", 0x3314_5697),
    ("valentina", 0xefa7_0b10),
    ("andrea", 0x78b3_dd65),
    ("nicole", 0x9527_eb45),
    ("kat", 0x27b9_5ce8),
    ("roxy", 0x732a_f5a4),
    ("cal", 0xab2c_9799),
    ("raul", 0x8110_c5dc),
    ("boobie", 0x50a0_5d20),
    ("drequan", 0x0344_03b4),
    ("jason", 0x3fa6_ded3),
    ("lucia", 0xfe3d_c9b5),
];

/// The letter put in place of each lead's markers now (0: none).
static NOW: [AtomicU32; settings::LEADS] = [AtomicU32::new(0), AtomicU32::new(0)];

fn letter_of(id: &str) -> u32 {
    LETTERS.iter().find(|l| l.0 == id).map_or(0, |l| l.1)
}

/// What is shown for each lead from now on: called every frame, cheap.
pub fn frame() {
    for lead in 0..settings::LEADS {
        let who = settings::character(lead);
        let on = !settings::restore() && settings::swap_places() && settings::map_letter() && who.key != 0;
        let letter = if on { letter_of(who.id) } else { 0 };
        if NOW[lead].swap(letter, Relaxed) != letter {
            let (name, whose) = (["Lucia", "Jason"][lead], if letter == 0 { "their own" } else { who.name });
            say(format_args!("letters: {name}'s markers show {whose}{} letter", if letter == 0 { "" } else { "'s" }));
        }
    }
}

/// The name asked for, or the partner's letter in its place.
fn instead(name: u32) -> u32 {
    for (lead, markers) in MARKERS.iter().enumerate() {
        if markers.contains(&name) {
            let letter = NOW[lead].load(Relaxed);
            if letter != 0 {
                return letter;
            }
        }
    }
    name
}

fn change(register: &mut u64) {
    let name = *register as u32;
    let new = instead(name);
    if new != name {
        *register = (*register & !0xffff_ffff) | u64::from(new);
    }
}

unsafe extern "C" fn asked(regs: *mut Regs) {
    // SAFETY: the thunk hands the saved registers.
    change(unsafe { &mut (*regs).rdx });
}

unsafe extern "C" fn asked_r9(regs: *mut Regs) {
    // SAFETY: as above.
    change(unsafe { &mut (*regs).r9 });
}

/// Apart from the mod's other hooks: when these cannot be placed, all else works.
pub fn install(base: usize) {
    let mut patches: Vec<Patch> = Vec::new();
    for (at, prologue, name, what) in SEARCHES {
        let before: hook::Before = match name {
            Name::Rdx => asked,
            Name::R9 => asked_r9,
        };
        match hook::hook_entry(base + at, prologue, before, what) {
            Ok(p) => patches.push(p),
            Err(e) => say(format_args!("letters: {e}")),
        }
    }
    let n = patches.len();
    match hook::write_live(&patches) {
        Ok(()) => say(format_args!("letters: {n} of {} hooks placed", SEARCHES.len())),
        Err(e) => say(format_args!("letters: NOT placed, the map keeps Lucia's L: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_markers_change() {
        NOW[0].store(letter_of("mandy"), Relaxed);
        NOW[1].store(0, Relaxed);
        assert_eq!(instead(0xfe3d_c9b5), 0x5608_2e2d);
        assert_eq!(instead(0xd5c8_a0cc), 0x5608_2e2d);
        assert_eq!(instead(0x3fa6_ded3), 0x3fa6_ded3);
        assert_eq!(instead(0x1234_5678), 0x1234_5678);
        NOW[0].store(0, Relaxed);
        assert_eq!(instead(0xfe3d_c9b5), 0xfe3d_c9b5);
    }

    /// The names' hashes, as the game's (joaat, small letters).
    #[test]
    fn the_names() {
        fn joaat(s: &str) -> u32 {
            let mut h: u32 = 0;
            for c in s.to_lowercase().bytes() {
                h = h.wrapping_add(c as u32);
                h = h.wrapping_add(h << 10);
                h ^= h >> 6;
            }
            h = h.wrapping_add(h << 3);
            h ^= h >> 11;
            h.wrapping_add(h << 15)
        }
        assert_eq!(MARKERS, [[joaat("blip_mission_lucia"), joaat("blip_ambient_lucia")], [joaat("blip_mission_jason"), joaat("blip_ambient_jason")]]);
        for (id, hash) in LETTERS {
            let name = if id == "mandy" { "blip_mission_mattia".to_string() } else { format!("blip_mission_{id}") };
            assert_eq!(joaat(&name), hash, "{id}");
        }
        for who in crate::roster::ALL.iter().chain(crate::roster::MEN) {
            assert!(LETTERS.iter().any(|l| l.0 == who.0) || ["petra", "baeluxe", "selina"].contains(&who.0), "{}", who.0);
        }
    }

    /// The three entries against the game's file: `GAME_EXE=... cargo test`.
    #[test]
    fn the_game_is_as_read() {
        let Ok(path) = std::env::var("GAME_EXE") else { return };
        let exe = std::fs::read(path).unwrap();
        for (at, prologue, _, what) in SEARCHES {
            // .text starts at rva 0x1000, file offset 0x400 in this build.
            let o = at - 0x1000 + 0x400;
            assert_eq!(&exe[o..o + prologue.len()], prologue, "{what}");
        }
    }
}
