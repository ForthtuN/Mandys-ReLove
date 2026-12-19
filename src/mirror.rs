//! Mandy's own hairstyle among the ones of the salon and of the mirror (1.3.3, test e).
//!
//! The game's scripts ask for the options of such a menu with one routine (a list's address and how
//! many, 0x18 bytes each, the item first), and whether an option is to be had with another one. Read
//! 2026-12-18 in the running game: the mirror's hairstyles are such a list. A list of hairstyles is
//! answered with a copy of it that has one more, the first, in whose place Mandy wears her own hair
//! (`style::LUCIA_OWN`). Only a hairstyle the game has a picture's record for is shown (archive 80 of
//! data.rpf): test f added Lucia's everyday ponytail c3705dc9, which has none, and a6beb8f3, which
//! has, and only the second was seen. Of the 233 with one, the game's lists leave out six: one of
//! those stands for Mandy's own, so that no hairstyle is lost. Without the mod Lucia has that one.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::hook::{self, Patch, Regs};
use crate::style::{self, Part};
use crate::{mem, wears::{self, say}};

/// "The options of this menu": out, the menu, its part, a part of that. And its one call.
const OPTIONS: usize = 0x3e9_bf10;
const OPTIONS_SITE: usize = 0x3e8_da34;
/// "Is this option to be had": the option, the place's list, what the story has changed in it, the
/// kind of option. And its one call.
const TO_BE_HAD: usize = 0x3e9_b220;
const TO_BE_HAD_SITE: usize = 0x3e8_e0c7;

const EACH: usize = 0x18;
/// A hairstyle with a record that none of the game's lists has (read 2026-12-18), "Long Wavy Ponytail
/// & Framing": Mandy's own hair on her. It has to be a long one: the mirror offers only what can be
/// made of the hairstyle chosen last ("Current hair is too short"), and goes by the one picked here,
/// not by the hair she is seen with.
pub const OURS: u32 = 0x8f90_32d6;
/// Its name in the game's texts: shown as Mandy's (`called`).
pub const LABEL: u32 = 0xd7f1_550b;
/// Those of test g, a short one ("Straight Lob & Wide Headband") and "High Twin Buns": in no list any
/// more, and still Mandy's own hair where they were saved.
pub const TRIED: [u32; 2] = [0x140a_2f46, 0x0ed3_b80b];
/// Lucia's hairstyles, as a menu and its part: the mirror's, and the salon's.
const PLACES: [(u32, u32); 2] = [(0xf524_4559, 0x30eb_82c6), (0x1546_fb62, 0x5df1_7709)];

static BASE: AtomicUsize = AtomicUsize::new(0);

/// The lists answered: the game's address and count, and ours, never freed (a menu may be open).
static LISTS: Mutex<Vec<(usize, usize, &'static [u8])>> = Mutex::new(Vec::new());
static SAID: Mutex<Option<HashSet<(u64, u64)>>> = Mutex::new(None);

/// The list with ours at its start, or `None` where it is none of hairstyles, or has ours already.
fn with_ours(list: &[u8], add: &[u32]) -> Option<Vec<u8>> {
    let items: Vec<u32> = list.chunks_exact(EACH).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if items.len() < 2 || items.contains(&add[0]) || items.iter().any(|i| style::part(*i) != Some(Part::Hair)) {
        return None;
    }
    let mut out = list.to_vec();
    for new in add.iter().rev().filter(|a| !items.contains(a)) {
        // All else as the game's last one has it.
        let mut one = list[list.len() - EACH..].to_vec();
        one[..4].copy_from_slice(&new.to_le_bytes());
        out.splice(..0, one);
    }
    Some(out)
}

fn once(a: u64, b: u64) -> bool {
    SAID.lock().is_ok_and(|mut s| {
        let s = s.get_or_insert_with(HashSet::new);
        s.len() < 600 && s.insert((a, b))
    })
}

type Options = unsafe extern "C" fn(*mut u8, u32, u32, u32) -> u64;
type ToBeHad = unsafe extern "C" fn(u32, u32, u32, u32) -> u8;

/// In place of the one call of `OPTIONS`: the game's answer, with ours in it.
unsafe extern "C" fn options(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    let (out, menu, part, sub) = (regs.rcx as usize, regs.rdx as u32, regs.r8 as u32, regs.r9 as u32);
    // SAFETY: the routine the call was to, with the call's own values.
    unsafe {
        let game: Options = std::mem::transmute(BASE.load(Relaxed) + OPTIONS);
        game(out as *mut u8, menu, part, sub);
    }
    // The call is left out: the caller does not look at what it gives back.
    regs.rax = 1;
    let (Some(at), Some(n)) = (mem::u64(out), mem::u32(out + 8)) else { return };
    let (at, n) = (at as usize, n as usize);
    if at < 0x1_0000 || n == 0 || n > 512 || !PLACES.contains(&(menu, part)) || mem::u32(out + 12) != Some(EACH as u32) || !wears::mandy_played() {
        return;
    }
    crate::remembered::tell(BASE.load(Relaxed));
    crate::tile::opened();
    let known = LISTS.lock().ok().and_then(|l| l.iter().find(|l| (l.0, l.1) == (at, n)).map(|l| l.2));
    let mut list = vec![0u8; n * EACH];
    if !mem::bytes(at, &mut list) {
        return;
    }
    if once(u64::from(menu) << 32 | u64::from(part), u64::from(sub) << 32 | n as u64) {
        let items: Vec<String> = list.chunks_exact(EACH).take(16).map(|c| format!("{:08x}", u32::from_le_bytes([c[0], c[1], c[2], c[3]]))).collect();
        say(format_args!("mirror: the options of {menu:08x} {part:08x} {sub:08x}: {n}: {}", items.join(" ")));
    }
    let ours = match known {
        // The game may have put another list at the same address since.
        Some(o) if o.ends_with(&list) => o,
        _ => {
            let Some(new) = with_ours(&list, &[OURS]) else { return };
            let new: &'static [u8] = Box::leak(new.into_boxed_slice());
            if let Ok(mut l) = LISTS.lock() {
                l.retain(|l| (l.0, l.1) != (at, n));
                l.push((at, n, new));
            }
            say(format_args!("mirror: Mandy's own hairstyle is the first in {menu:08x} {part:08x} {sub:08x}: {} now", new.len() / EACH));
            new
        }
    };
    mem::write_u64(out, ours.as_ptr() as u64);
    mem::write_u32(out + 8, (ours.len() / EACH) as u32);
}

/// Before the one call of `TO_BE_HAD`: ours is always to be had.
unsafe extern "C" fn to_be_had(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    let (item, place, story, kind) = (regs.rcx as u32, regs.rdx as u32, regs.r8 as u32, regs.r9 as u32);
    regs.rax = 0;
    if item != OURS || !wears::mandy_played() {
        return;
    }
    // SAFETY: the routine the call was to, with the call's own values.
    let game = unsafe {
        let ask: ToBeHad = std::mem::transmute(BASE.load(Relaxed) + TO_BE_HAD);
        ask(item, place, story, kind)
    };
    if once(u64::from(item) << 32 | u64::from(place), u64::from(story) << 32 | u64::from(kind)) {
        say(format_args!("mirror: is {item:08x} to be had in {place:08x} ({story:08x}, kind {kind:08x}): {}, ours: yes", if game != 0 { "yes" } else { "no" }));
    }
    // Only the low byte is looked at.
    regs.rax = 1;
}

/// Apart from the mod's other hooks: when these cannot be placed, all else works.
pub fn install(base: usize) {
    BASE.store(base, Relaxed);
    let patches = || -> Result<Vec<Patch>, String> {
        Ok(vec![
            hook::redirect_call(base + OPTIONS_SITE, base + OPTIONS, options, true, "a menu's options")?,
            hook::redirect_call(base + TO_BE_HAD_SITE, base + TO_BE_HAD, to_be_had, true, "an option to be had")?,
        ])
    };
    match patches().and_then(|p| hook::write_live(&p)) {
        Ok(()) => {
            crate::tile::install(base);
            say(format_args!("mirror: 2 hooks placed"));
        }
        Err(e) => say(format_args!("mirror: NOT placed, the salon and the mirror have the game's options only: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[u32]) -> Vec<u8> {
        let mut out = Vec::new();
        for i in items {
            out.extend(i.to_le_bytes());
            out.extend(0xd3b3_60c4u32.to_le_bytes());
            out.extend([0; 16]);
        }
        out
    }

    /// The mirror's list as read in the running game on 2026-12-18.
    #[test]
    fn one_more_hairstyle() {
        let game = list(&[0x1d01_3211, 0xf37f_3a4b, 0x96aa_2f0d, 0x9121_fb18]);
        let ours = with_ours(&game, &[OURS]).unwrap();
        assert_eq!(ours, list(&[OURS, 0x1d01_3211, 0xf37f_3a4b, 0x96aa_2f0d, 0x9121_fb18]));
        assert!(ours.ends_with(&game));
        // Not twice, and not in a list of make-up.
        assert!(with_ours(&ours, &[OURS]).is_none());
        assert!(with_ours(&list(&[0xee50_91b3, 0x0b87_cc21, 0x515a_57c5]), &[OURS]).is_none());
        assert!(with_ours(&[], &[OURS]).is_none());
        // Mandy has her own hair in its place.
        assert!(style::chosen(&[(OURS, 0x44e2_1c90), (TRIED[0], 0x44e2_1c90)], &[], false).is_empty());
    }

    /// The calls against the game's file: `GAME_EXE=... cargo test`.
    #[test]
    fn the_game_is_as_read() {
        let Ok(path) = std::env::var("GAME_EXE") else { return };
        let exe = std::fs::read(path).unwrap();
        for (site, target) in [(OPTIONS_SITE, OPTIONS), (TO_BE_HAD_SITE, TO_BE_HAD)] {
            let o = site - 0x1000 + 0x400;
            assert!(hook::is_call_to(&exe[o..o + 5], site, target), "{site:#x}");
        }
    }
}
