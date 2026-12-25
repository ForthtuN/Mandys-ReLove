//! Known as Lucia (version 5). The game asks "is this one of the two leads?" in two ways: by the
//! ped's persona, which follows the words lent to the character's record (`wears::RECORD_LENT`),
//! and by the 64-bit key of the ped's model (record `+0x60`), written into the code as a number.
//! Built from another character's model, Lucia failed every one of the second kind, the choice
//! of a conversation's variant (`+0x2a97770`) among them: asked to speak, the game found no
//! line for her. The key cannot be lent (the game finds a model's files by it), so here the
//! question is changed instead of the answer: while Lucia is built from a character's model the
//! numbers in the code are that model's key. It holds for any character.
//!
//! Every place is one `mov reg, key` followed by one comparison (read one by one in build
//! 1.0.2.1). Four short routines are handed a record or a key by their caller, and take both.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use crate::hook::{self, Patch, Regs};
use crate::{mem, settings};

#[cfg(test)]
const LUCIA: u64 = settings::LEAD_KEYS[0];
#[cfg(test)]
const JASON: u64 = settings::LEAD_KEYS[1];
/// No model has this key.
const NOBODY: u64 = u64::MAX;

/// Where the key stands in the code, compared with that of a ped the game has.
const PLACES: [usize; 23] = [
    0x0077_d495, 0x009f_1f8c, 0x00e8_d661, 0x0141_b2f0, 0x0150_a631, 0x0178_638b, 0x019b_a5ef, 0x01ab_5312, 0x01b7_1182, 0x01fe_c2e8,
    0x0238_c7f7, 0x028b_f9c3, 0x02a9_7837, 0x02aa_84e1, 0x02aa_8547, 0x036c_9cf7, 0x0385_68ec, 0x040f_ba98, 0x040f_bb28, 0x0423_ffb2,
    0x043e_24cb, 0x046b_fbda, 0x04b3_1b2f,
];

/// The same for Jason's key. One more place, +0x24c6cf5, asks for the size of Jason's model by it: the
/// words lent hold that size too, so it is left.
const JASONS_PLACES: [usize; 16] = [
    0x0077_d482, 0x009f_1f9b, 0x00e8_d657, 0x0141_b2e1, 0x0150_a627, 0x0178_6395, 0x01b7_116f, 0x01fe_c2d9, 0x0238_c806, 0x028b_f99c,
    0x02a9_7846, 0x02aa_84ce, 0x02aa_8534, 0x036c_9ceb, 0x043e_24b8, 0x04b3_1acf,
];

fn places(lead: usize) -> &'static [usize] {
    if lead == 0 { &PLACES } else { &JASONS_PLACES }
}

/// What a routine is handed, and what it answers for Lucia.
#[derive(Clone, Copy)]
enum Takes {
    /// A record in `rcx`; answers 1.
    Record,
    /// A key in `rcx`; answers 0 (Jason 1, anyone else -1).
    Key,
    /// A record in `rdx`; answers 0 (Jason 1, anyone else `cl`).
    RecordSecond,
}

/// The four routines whole: short, and with no jump or address leading out of them.
#[rustfmt::skip]
const ROUTINES: [(usize, Takes, &[u8]); 4] = [
    (0x0005_1b90, Takes::Record, &[
        0x48, 0x85, 0xc9, 0x74, 0x06, 0x48, 0x8b, 0x41, 0x60, 0xeb, 0x02, 0x31, 0xc0, 0x48, 0xb9, 0x56, 0x98, 0x95, 0x3f, 0xb4, 0xb6, 0x13, 0x6b,
        0x48, 0xba, 0x5d, 0xb7, 0x45, 0x15, 0xe4, 0xda, 0xf1, 0xfb, 0x48, 0x39, 0xc8, 0x0f, 0x94, 0xc1, 0x48, 0x39, 0xd0, 0x0f, 0x94, 0xc0, 0x08,
        0xc8, 0xc3,
    ]),
    (0x0038_8500, Takes::Key, &[
        0x48, 0xb8, 0x5d, 0xb7, 0x45, 0x15, 0xe4, 0xda, 0xf1, 0xfb, 0x31, 0xd2, 0x48, 0x39, 0xc1, 0x48, 0xb8, 0x56, 0x98, 0x95, 0x3f, 0xb4, 0xb6,
        0x13, 0x6b, 0x0f, 0x94, 0xc2, 0x45, 0x31, 0xc0, 0x48, 0x39, 0xc1, 0x8d, 0x44, 0x12, 0xff, 0x41, 0x0f, 0x44, 0xc0, 0xc3,
    ]),
    (0x003c_f960, Takes::Record, &[
        0x48, 0x85, 0xc9, 0x74, 0x12, 0x48, 0xb8, 0x56, 0x98, 0x95, 0x3f, 0xb4, 0xb6, 0x13, 0x6b, 0x48, 0x39, 0x41, 0x60, 0x0f, 0x94, 0xc0, 0xc3,
        0x31, 0xc0, 0xc3,
    ]),
    (0x0286_cd80, Takes::RecordSecond, &[
        0x89, 0xc8, 0x48, 0x85, 0xd2, 0x74, 0x28, 0x48, 0x8b, 0x4a, 0x60, 0x48, 0xba, 0x5d, 0xb7, 0x45, 0x15, 0xe4, 0xda, 0xf1, 0xfb, 0x48, 0x39,
        0xd1, 0x74, 0x13, 0x48, 0xba, 0x56, 0x98, 0x95, 0x3f, 0xb4, 0xb6, 0x13, 0x6b, 0x48, 0x39, 0xd1, 0x75, 0x06, 0x31, 0xc0, 0xeb, 0x02, 0xb0,
        0x01, 0x24, 0x01, 0xc3,
    ]),
];

/// The keys the four routines take for Lucia's and for Jason's besides their own.
static ALSO: [AtomicU64; settings::LEADS] = [AtomicU64::new(NOBODY), AtomicU64::new(NOBODY)];
/// The one of the four that asks for Lucia alone.
const HERS_ALONE: usize = 0x003c_f960;

struct State {
    /// The four routines lead to ours (done once, kept).
    routines: bool,
    /// The keys now written in the code, Lucia's and Jason's.
    written: [u64; settings::LEADS],
}
static STATE: Mutex<State> = Mutex::new(State { routines: false, written: settings::LEAD_KEYS });

/// The routine with the questions about [`ALSO`] before it. Only `rax` is used, which each of
/// the four changes anyway.
fn also(entry: usize, takes: Takes, whole: &[u8]) -> Vec<u8> {
    let (null, compare): (&[u8], &[u8]) = match takes {
        Takes::Record => (&[0x48, 0x85, 0xC9], &[0x48, 0x39, 0x41, 0x60]),
        Takes::Key => (&[0x48, 0x85, 0xC9], &[0x48, 0x39, 0xC1]),
        Takes::RecordSecond => (&[0x48, 0x85, 0xD2], &[0x48, 0x39, 0x42, 0x60]),
    };
    let mut asked = Vec::new();
    for lead in 0..if entry == HERS_ALONE { 1 } else { settings::LEADS } {
        // 1 for either lead, but where the two are told apart: Lucia 0, Jason 1.
        let answer: &[u8] = if lead == 0 && !matches!(takes, Takes::Record) { &[0x31, 0xC0, 0xC3] } else { &[0xB8, 1, 0, 0, 0, 0xC3] };
        asked.extend([0x48, 0xB8]);
        asked.extend((ALSO[lead].as_ptr() as u64).to_le_bytes()); // mov rax, &ALSO[lead]
        asked.extend([0x48, 0x8B, 0x00]); // mov rax, [rax]
        asked.extend(compare);
        asked.extend([0x75, answer.len() as u8]); // jne past the answer
        asked.extend(answer);
    }
    let mut c = null.to_vec();
    c.extend([0x74, asked.len() as u8]); // jz whole
    c.extend(asked);
    c.extend(whole);
    c
}

fn holds(at: usize, bytes: &[u8]) -> bool {
    let mut b = vec![0u8; bytes.len()];
    mem::bytes(at, &mut b) && b == bytes
}

/// From here on the game takes a ped whose model has `key` for this lead. Answers how many places
/// were changed (0: they were so already).
pub fn lend(base: usize, lead: usize, key: u64) -> Result<usize, String> {
    let mut state = STATE.lock().map_err(|_| "the state is lost".to_string())?;
    let own = settings::LEAD_KEYS[lead];
    ALSO[lead].store(if key == own { NOBODY } else { key }, Relaxed);
    let written = state.written[lead];
    let mut patches = Vec::new();
    if written != key {
        // All or none: one place that is not as expected means another game build.
        for place in places(lead) {
            if !holds(base + place, &written.to_le_bytes()) {
                return Err(format!("game+{place:#x} does not hold the key expected there"));
            }
            patches.push(Patch { at: base + place, expected: written.to_le_bytes().to_vec(), new: key.to_le_bytes().to_vec(), what: "a lead's model key" });
        }
    }
    if !state.routines && key != own {
        for (entry, takes, whole) in ROUTINES {
            if !holds(base + entry, whole) {
                return Err(format!("the routine at game+{entry:#x} is not the one expected"));
            }
            patches.push(hook::replace_entry(base + entry, whole, &also(entry, takes, whole), "is this model a lead's")?);
        }
    }
    if patches.is_empty() {
        return Ok(0);
    }
    hook::write_live(&patches)?;
    state.written[lead] = key;
    state.routines |= key != own;
    Ok(patches.len())
}

/// The game's own key again.
pub fn give_back(base: usize, lead: usize) -> Result<usize, String> {
    lend(base, lead, settings::LEAD_KEYS[lead])
}

/// The third way the game asks (version 1.4.1, issue #15). Each time the player's ped changes, the
/// routine at `+0x10d5b60` looks for the key of its model in the game's own table of characters. Not
/// found there, every goal of the game is blocked for as long as she is on: none was
/// reported any more. The table is data and the key is read from the record, so no place above
/// covers it. At this call `r8` holds the search: the address of the key looked for (a copy in the
/// caller's own frame) and the routine that compares it.
const GOALS_ASK: (usize, usize) = (0x10d_5bef, 0x54f_4ff0);
const GOALS_COMPARE: usize = 0x333_6130;

static BASE: AtomicUsize = AtomicUsize::new(0);

/// The key looked for becomes the lead's when it is that of the character's model the lead is
/// built from. Only the copy in the caller's frame is written. `true`: it was.
fn ask_for_the_lead(search: usize, compare: usize, lead_of: impl Fn(u64) -> Option<u64>) -> bool {
    if mem::u64(search + 8) != Some(compare as u64) {
        return false;
    }
    let Some(at) = mem::u64(search).map(|a| a as usize).filter(|a| *a > 0x1_0000) else { return false };
    let Some(lead) = mem::u64(at).and_then(lead_of) else { return false };
    mem::write_u64(at, lead)
}

unsafe extern "C" fn goals_asked(regs: *mut Regs) {
    let search = unsafe { (*regs).r8 } as usize;
    if ask_for_the_lead(search, BASE.load(Relaxed) + GOALS_COMPARE, crate::wears::lead_built_as) {
        crate::wears::say(format_args!("goals: the player's model was looked for as the lead's own"));
    }
}

/// Apart from the mod's other hooks: when this cannot be placed, the rest works as before.
pub fn install(base: usize) {
    BASE.store(base, Relaxed);
    let placed = hook::redirect_call(base + GOALS_ASK.0, base + GOALS_ASK.1, goals_asked, false, "goals of the player's character").and_then(|p| hook::write_live(&[p]));
    match placed {
        Ok(()) => crate::wears::say(format_args!("goals: hook placed")),
        Err(e) => crate::wears::say(format_args!("goals: NOT placed: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_goals_are_asked_for_the_lead() {
        let lead_of = |key: u64| (key == MANDY).then_some(LUCIA);
        for (key, compare, expected) in [(MANDY, 7, LUCIA), (MANDY, 8, MANDY), (LUCIA, 7, LUCIA), (CAL, 7, CAL), (0, 7, 0)] {
            let looked_for = [key, 0];
            let search = [std::hint::black_box(&looked_for).as_ptr() as u64, compare];
            let done = ask_for_the_lead(std::hint::black_box(&search).as_ptr() as usize, 7, lead_of);
            assert_eq!(done, expected != key);
            // SAFETY: a local of this test, read again after the write.
            assert_eq!(unsafe { std::ptr::read_volatile(looked_for.as_ptr()) }, expected);
        }
        assert!(!ask_for_the_lead([0u64, 7].as_ptr() as usize, 7, lead_of));
    }

    const MANDY: u64 = 0x1234_5678_9abc_def0;
    const CAL: u64 = 0x0fed_cba9_8765_4321;

    fn record(key: u64) -> Vec<u64> {
        let mut r = vec![0u64; 16];
        r[0x60 / 8] = key;
        r
    }

    /// Runs the game's own bytes of the routine, then the same with ours before them.
    #[test]
    fn the_routines_take_both() {
        let near = the_routines_take_both as *const () as usize;
        for (entry, takes, whole) in ROUTINES {
            let as_made = hook::place(near, &also(entry, takes, whole)).unwrap();
            let as_was = hook::place(near, whole).unwrap();
            let ask = |code: usize, key: u64, flag: u64| -> u32 {
                let r = record(key);
                let p = if key == 0 { 0 } else { r.as_ptr() as u64 };
                // SAFETY: the routine's bytes, with the arguments it takes.
                let f: unsafe extern "system" fn(u64, u64) -> u32 = unsafe { std::mem::transmute(code) };
                let a = unsafe {
                    match takes {
                        Takes::Record => f(p, 0),
                        Takes::Key => f(key, 0),
                        Takes::RecordSecond => f(flag, p),
                    }
                };
                // The answer is a byte but for the key's.
                if matches!(takes, Takes::Key) { a } else { a & 0xff }
            };
            for (hers, his) in [(NOBODY, NOBODY), (MANDY, NOBODY), (NOBODY, CAL), (MANDY, CAL)] {
                ALSO[0].store(hers, Relaxed);
                ALSO[1].store(his, Relaxed);
                for flag in [0, 1] {
                    for key in [LUCIA, JASON, 0, 77] {
                        assert_eq!(ask(as_made, key, flag), ask(as_was, key, flag), "{entry:#x} key {key:#x} flag {flag}");
                    }
                    for (key, lent, lead) in [(MANDY, hers, LUCIA), (CAL, his, JASON)] {
                        let expected = if lent == key { lead } else { 77 };
                        assert_eq!(ask(as_made, key, flag), ask(as_was, expected, flag), "{entry:#x} the character's {key:#x}, flag {flag}");
                    }
                }
            }
            ALSO[0].store(NOBODY, Relaxed);
            ALSO[1].store(NOBODY, Relaxed);
        }
    }

    /// The places and the routines against the game's file, when it is given:
    /// `GAME_EXE=... cargo test`.
    #[test]
    fn the_game_is_as_read() {
        let Ok(path) = std::env::var("GAME_EXE") else { return };
        let exe = std::fs::read(path).unwrap();
        let u32_at = |o: usize| u32::from_le_bytes(exe[o..o + 4].try_into().unwrap()) as usize;
        let pe = u32_at(0x3c);
        let sections = pe + 24 + (u32_at(pe + 20) & 0xffff);
        let offset = |rva: usize| {
            (0..u32_at(pe + 6) & 0xffff)
                .map(|i| sections + 40 * i)
                .find(|s| (u32_at(s + 12)..u32_at(s + 12) + u32_at(s + 16)).contains(&rva))
                .map(|s| rva - u32_at(s + 12) + u32_at(s + 20))
                .unwrap()
        };
        for lead in 0..settings::LEADS {
            for place in places(lead) {
                let o = offset(*place);
                assert_eq!(exe[o..o + 8], settings::LEAD_KEYS[lead].to_le_bytes(), "{place:#x}");
                assert!(matches!(exe[o - 2], 0x48 | 0x49) && (0xB8..=0xBF).contains(&exe[o - 1]), "{place:#x}: not a mov of 8 bytes");
            }
        }
        for (entry, _, whole) in ROUTINES {
            let o = offset(entry);
            assert_eq!(&exe[o..o + whole.len()], whole, "{entry:#x}");
        }
        let o = offset(GOALS_ASK.0);
        assert!(hook::is_call_to(&exe[o..o + 5], GOALS_ASK.0, GOALS_ASK.1));
        // mov rdi, [rax + 0x60]: the key of the ped's model, and the routine that compares it.
        let o = offset(0x10d_5ba4);
        assert_eq!(exe[o..o + 4], [0x48, 0x8b, 0x78, 0x60]);
        let o = offset(GOALS_COMPARE);
        assert_eq!(exe[o..o + 12], [0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x01, 0x48, 0x3b, 0x42, 0x18]);
        // The lookup of a piece's slot (`slots`).
        let o = offset(crate::slots::ITEM_DEF) + 3;
        assert_eq!(exe[o..o + 10], crate::slots::ITEM_DEF_TAIL);
        // Her name and her picture (`called`).
        for (entry, bytes) in crate::called::AS_READ {
            let o = offset(entry);
            assert_eq!(&exe[o..o + bytes.len()], bytes, "{entry:#x}");
        }
        for (site, target) in crate::called::CALLS {
            let o = offset(site);
            assert!(hook::is_call_to(&exe[o..o + 5], site, target), "{site:#x}");
        }
        // No place of the game is left out.
        let all = exe.windows(8).filter(|w| *w == LUCIA.to_le_bytes()).count();
        assert_eq!(all, PLACES.len() + ROUTINES.len());
        // Of Jason's, three of the four routines and the place that asks for his size.
        let his = exe.windows(8).filter(|w| *w == JASON.to_le_bytes()).count();
        assert_eq!(his, JASONS_PLACES.len() + ROUTINES.len() - 1 + 1);
    }
}
