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
//!
//! Mandy's other hairstyles work the same way, each through a game hairstyle that looks like it
//! (`STANDS`), and so does her make-up (`MAKEUP`). While the player is Mandy they are free and
//! never locked as too long; otherwise the game's prices are restored.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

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
/// Mandy's own hairstyles. The game cannot list them, so `STANDS` stands for them.
#[cfg_attr(not(test), allow(dead_code))]
pub const MANDY_HAIR: [u32; 5] = [0x4f8b_73eb, 0xa039_49f3, 0x87d0_59e0, 0xf7d5_f3de, 0x8833_040c];

/// Game hairstyles that stand for Mandy's own: the hairstyle and hers. They keep the game's names.
pub const STANDS: [(u32, u32); 4] = [
    (0xf95f_2035, 0x87d0_59e0), // Curly Bun & Framing
    (0x1a13_788b, 0xa039_49f3), // Straight Side Ponytail
    (0x0c51_7518, 0xf7d5_f3de), // Wavy High Ponytail
    (0xf2dd_4d8d, 0x8833_040c), // Messy Ponytail & Bangs
];
/// The variants of Mandy's hairstyles.
const PLAIN: u32 = 0x44e2_1c90;
const PONYTAIL_VARIANTS: [u32; 3] = [PLAIN, 0xc9da_2588, 0x5981_c47e];

/// What is put in the lists, in order.
const OFFERED: [u32; 5] = [OURS, STANDS[0].0, STANDS[1].0, STANDS[2].0, STANDS[3].0];

/// The game's make-up that stands for Mandy's own.
pub const MAKEUP: u32 = 0x1b3f_cbdd;
/// The item whose texts are shown for `MAKEUP`, renamed "Mandy Default".
const MAKEUP_NAMED: u32 = 0x184f_a700;
/// The key of a free price.
const FREE: u32 = 0x3b79_583b;
/// The key of a salon price.
const SALON: u32 = 0xc96f_ec6b;

/// Whether an option stands for one of Mandy's own.
pub fn is_ours(item: u32) -> bool {
    OFFERED.contains(&item) || item == MAKEUP
}

/// What is said after Mandy's name in a text of `labels`: her own look's hair and make-up.
pub fn named(label: u32) -> Option<&'static str> {
    (label == LABEL || label == MAKEUP_NAMED).then_some("Default")
}

/// The texts of `named`.
pub fn labels() -> impl Iterator<Item = u32> {
    [LABEL, MAKEUP_NAMED].into_iter()
}

/// The piece Mandy wears for one chosen: her own hairstyle for one of `STANDS`, else the same.
pub fn hers_for(piece: (u32, u32)) -> (u32, u32) {
    let Some(s) = STANDS.iter().find(|s| s.0 == piece.0) else { return piece };
    let variant = if matches!(s.1, 0xf7d5_f3de | 0x8833_040c) && PONYTAIL_VARIANTS.contains(&piece.1) { piece.1 } else { PLAIN };
    (s.1, variant)
}

/// Lucia's hairstyles, as a menu and its part: the mirror's, and the salon's.
const PLACES: [(u32, u32); 2] = [(0xf524_4559, 0x30eb_82c6), (0x1546_fb62, 0x5df1_7709)];

/// The make-ups' menus.
const MAKEUPS: u32 = 0x114c_7bd5;
const SIGNATURE: u32 = 0x7710_1e3f;

/// What is put in a menu's list, and what kind the list must be.
fn offered(menu: u32, part: u32, sub: u32) -> Option<(&'static [u32], Part)> {
    if PLACES.contains(&(menu, part)) {
        return Some((&OFFERED, Part::Hair));
    }
    let makeup = PLACES.iter().any(|p| p.0 == menu) && (part == SIGNATURE || part == MAKEUPS && matches!(sub, 0 | MAKEUPS | SIGNATURE));
    makeup.then_some((&[MAKEUP], Part::Makeup))
}

/// The length of a hairstyle as the mirror asks for it: hers are never too long as Mandy, and the
/// game's own are answered as they are.
const PROPERTY: usize = 0x3eb_0f40;
const PROPERTY_SITE: usize = 0x3e8_63ba;
const LENGTH: u32 = 0xd35f_809f;
/// A hairstyle of the shortest length.
const SHORTEST: u32 = 0xcce8_414e;
/// The routine that gives an item's texts, and its call.
const TEXTS: usize = 0x1a8_7a70;
const TEXTS_SITE: usize = 0x3e8_cf9b;
/// The routine that gives an item's price record, or 0.
const PRICE: usize = 0x333_9860;

static BASE: AtomicUsize = AtomicUsize::new(0);

/// The lists answered: the game's address and count, and ours, never freed (a menu may be open).
static LISTS: Mutex<Vec<(usize, usize, &'static [u8])>> = Mutex::new(Vec::new());
static SAID: Mutex<Option<HashSet<(u64, u64)>>> = Mutex::new(None);

/// The list with ours at its start, or `None` if it is not of `kind` or has them all already.
fn with_ours(list: &[u8], add: &[u32], kind: Part) -> Option<Vec<u8>> {
    let items: Vec<u32> = list.chunks_exact(EACH).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    if items.len() < 2 || add.iter().all(|a| items.contains(a)) || items.iter().any(|i| style::part(*i) != Some(kind)) {
        return None;
    }
    let mut out = list.to_vec();
    let mut new: Vec<u32> = Vec::new();
    for a in add {
        if !items.contains(a) && !new.contains(a) {
            new.push(*a);
        }
    }
    for new in new.iter().rev() {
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

/// The prices changed by `free`, so that they can be restored.
static PAID: [(AtomicUsize, AtomicU32); 6] = [const { (AtomicUsize::new(0), AtomicU32::new(0)) }; 6];

/// All of Mandy's options.
fn ours() -> impl Iterator<Item = u32> {
    OFFERED.into_iter().chain([MAKEUP])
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
    // Restore the game's prices whenever the player is not Mandy.
    if PAID.iter().any(|p| p.0.load(Relaxed) != 0) && !wears::mandy_played() {
        // SAFETY: on the game's thread, within its own routine for the items.
        unsafe { paid_again() };
    }
    let (Some(at), Some(n)) = (mem::u64(out), mem::u32(out + 8)) else { return };
    let (at, n) = (at as usize, n as usize);
    if at < 0x1_0000 || n == 0 || n > 512 || !PLACES.iter().any(|p| p.0 == menu) || mem::u32(out + 12) != Some(EACH as u32) || !wears::mandy_played() {
        return;
    }
    let add = offered(menu, part, sub);
    let hair = matches!(add, Some((_, Part::Hair)));
    if hair {
        crate::remembered::own_when_unworn(BASE.load(Relaxed));
        crate::remembered::tell(BASE.load(Relaxed));
    }
    let known = LISTS.lock().ok().and_then(|l| l.iter().find(|l| (l.0, l.1) == (at, n)).map(|l| l.2));
    let mut list = vec![0u8; n * EACH];
    if !mem::bytes(at, &mut list) {
        return;
    }
    let makeup = |c: &[u8]| style::part(u32::from_le_bytes([c[0], c[1], c[2], c[3]])) == Some(Part::Makeup);
    if (hair || makeup(&list)) && once(u64::from(menu) << 32 | u64::from(part), u64::from(sub) << 32 | n as u64) {
        let items: Vec<String> = list.chunks_exact(EACH).take(16).map(|c| format!("{:08x}", u32::from_le_bytes([c[0], c[1], c[2], c[3]]))).collect();
        say(format_args!("mirror: the options of {menu:08x} {part:08x} {sub:08x}: {n}: {}", items.join(" ")));
    }
    let Some((add, kind)) = add else { return };
    // SAFETY: on the game's thread, within its own routine for the items.
    let (add, not): (Vec<u32>, Vec<u32>) = add.iter().partition(|a| unsafe { free(**a) });
    for item in not {
        if once(u64::from(item), 0) {
            say(format_args!("mirror: Mandy's own {item:08x} is NOT offered: it has no free price nor the one to be changed, and would be refused when chosen"));
        }
    }
    let Some(new) = with_ours(&list, &add, kind) else { return };
    let ours = match known {
        // The game may have put another list at the same address since.
        Some(o) if o == new => o,
        _ => {
            let new: &'static [u8] = Box::leak(new.into_boxed_slice());
            if let Ok(mut l) = LISTS.lock() {
                l.retain(|l| (l.0, l.1) != (at, n));
                l.push((at, n, new));
            }
            let what = if hair { "hairstyles are" } else { "make-up is" };
            say(format_args!("mirror: Mandy's own {what} the first in {menu:08x} {part:08x} {sub:08x}: {} now", new.len() / EACH));
            new
        }
    };
    mem::write_u64(out, ours.as_ptr() as u64);
    mem::write_u32(out + 8, (ours.len() / EACH) as u32);
}

/// The record of an item's price, or 0.
unsafe fn price(item: u32, key: u32) -> usize {
    // SAFETY: the game's own routine, which only reads.
    unsafe {
        let ask: unsafe extern "C" fn(u32, u32) -> usize = std::mem::transmute(BASE.load(Relaxed) + PRICE);
        ask(item, key)
    }
}

/// Whether one of ours is free, making it so if needed; `paid_again` restores it.
unsafe fn free(item: u32) -> bool {
    // SAFETY: the caller's.
    if unsafe { price(item, FREE) } != 0 {
        return true;
    }
    // SAFETY: the caller's.
    let record = unsafe { price(item, SALON) };
    let asked = mem::u32(record + 0x18);
    let (Some(asked), Some(i)) = (asked, ours().position(|o| o == item)) else { return false };
    if !made_free(record) {
        return false;
    }
    PAID[i].1.store(asked, Relaxed);
    PAID[i].0.store(record, Relaxed);
    if once(u64::from(item), 1) {
        say(format_args!("mirror: Mandy's own {item:08x} had a price of a salon's only: free while Lucia is Mandy"));
    }
    true
}

/// Restores the prices `free` changed.
unsafe fn paid_again() {
    for (item, paid) in ours().zip(&PAID) {
        let record = paid.0.swap(0, Relaxed);
        if record == 0 {
            continue;
        }
        // Only if it is still that item's record.
        // SAFETY: the caller's.
        let done = unsafe { price(item, FREE) } == record && made_paid(record, paid.1.load(Relaxed));
        if once(u64::from(item), 2 + u64::from(done)) {
            say(format_args!("mirror: Lucia is not Mandy now: {item:08x} {}", if done { "costs what it did" } else { "has another price record: left as it is" }));
        }
    }
}

/// Makes a price record free.
fn made_free(record: usize) -> bool {
    let Some(asked) = mem::u32(record + 0x18) else { return false };
    mem::u32(record) == Some(SALON) && asked & 0xffff <= 4 && mem::write_u32(record + 0x18, asked & 0xffff_0000) && mem::write_u32(record, FREE)
}

/// Restores a price record.
fn made_paid(record: usize, asked: u32) -> bool {
    mem::u32(record) == Some(FREE) && mem::u32(record + 0x18) == Some(asked & 0xffff_0000) && mem::write_u32(record, SALON) && mem::write_u32(record + 0x18, asked)
}

/// The hairstyle whose length is to be told. `hers`: the one owned is Mandy's.
fn measured(item: u32, property: u32, mandy: impl FnOnce() -> bool, hers: impl FnOnce() -> bool) -> u32 {
    if property != LENGTH || !OFFERED.contains(&item) || !mandy() {
        item
    } else if hers() {
        OURS
    } else {
        SHORTEST
    }
}

/// Whether the hairstyle the leads own is one of Mandy's; unknown or mixed counts as the game's.
fn all_hers(owned: &[(usize, u32)]) -> bool {
    !owned.is_empty() && owned.iter().all(|o| OFFERED.contains(&o.1))
}

/// `all_hers` now, cached for a few ms.
fn hers_in_inventory() -> bool {
    const KEPT: u64 = 8;
    static SINCE: OnceLock<Instant> = OnceLock::new();
    /// When (ms, from 1) and the answer, in the low bit.
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = SINCE.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1;
    let last = LAST.load(Relaxed);
    if last != 0 && now - (last >> 1).min(now) < KEPT {
        return last & 1 != 0;
    }
    let hers = all_hers(&crate::remembered::owned(BASE.load(Relaxed)));
    LAST.store(now << 1 | u64::from(hers), Relaxed);
    hers
}

/// The item whose texts are to be given.
fn texts_of(item: u32, mandy: impl FnOnce() -> bool) -> u32 {
    if item == MAKEUP && mandy() { MAKEUP_NAMED } else { item }
}

/// Before the call that asks for a property.
unsafe extern "C" fn property(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    let item = regs.rcx as u32;
    let told = measured(item, regs.rdx as u32, wears::mandy_played, hers_in_inventory);
    if told != item {
        regs.rcx = u64::from(told);
    }
}

/// Before the call that asks for texts.
unsafe extern "C" fn texts(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    let item = regs.rcx as u32;
    let told = texts_of(item, wears::mandy_played);
    if told != item {
        regs.rcx = u64::from(told);
    }
}

/// Before the availability call: ours are always to be had.
unsafe extern "C" fn to_be_had(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    let (item, place, story, kind) = (regs.rcx as u32, regs.rdx as u32, regs.r8 as u32, regs.r9 as u32);
    regs.rax = 0;
    if !is_ours(item) || !wears::mandy_played() {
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
    crate::tile::install(base);
    match patches().and_then(|p| hook::write_live(&p)) {
        Ok(()) => {
            say(format_args!("mirror: 2 hooks placed"));
        }
        Err(e) => say(format_args!("mirror: NOT placed, the salon and the mirror have the game's options only: {e}")),
    }
    // Each hook is independent of the others.
    let length = hook::redirect_call(base + PROPERTY_SITE, base + PROPERTY, property, false, "a hairstyle's length");
    match length.and_then(|p| hook::write_live(&[p])) {
        Ok(()) => say(format_args!("mirror: Mandy's hairstyles are all long hair, and never too long")),
        Err(e) => say(format_args!("mirror: the length NOT placed, one of Mandy's is short hair at the mirror, and Mandy's are too long after one of the game's: {e}")),
    }
    let texts = hook::redirect_call(base + TEXTS_SITE, base + TEXTS, texts, false, "an item's texts");
    match texts.and_then(|p| hook::write_live(&[p])) {
        Ok(()) => say(format_args!("mirror: Mandy's own make-up has its name")),
        Err(e) => say(format_args!("mirror: the texts NOT placed, Mandy's own make-up has no name: {e}")),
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
        let ours = with_ours(&game, &[OURS], Part::Hair).unwrap();
        assert_eq!(ours, list(&[OURS, 0x1d01_3211, 0xf37f_3a4b, 0x96aa_2f0d, 0x9121_fb18]));
        assert!(ours.ends_with(&game));
        // Not twice, and not in a list of make-up.
        assert!(with_ours(&ours, &[OURS], Part::Hair).is_none());
        assert!(with_ours(&list(&[0xee50_91b3, 0x0b87_cc21, 0x515a_57c5]), &[OURS], Part::Hair).is_none());
        assert!(with_ours(&[], &[OURS], Part::Hair).is_none());
        // Mandy has her own hair in its place.
        assert!(style::chosen(&[(OURS, 0x44e2_1c90), (TRIED[0], 0x44e2_1c90)], &[], false).is_empty());
    }

    /// Several are added at once, each only once.
    #[test]
    fn each_of_ours_once() {
        let game = list(&[0x1d01_3211, 0xf37f_3a4b, 0x96aa_2f0d]);
        let more = [OURS, 0xa6be_b8f3];
        let ours = with_ours(&game, &more, Part::Hair).unwrap();
        assert_eq!(ours, list(&[OURS, 0xa6be_b8f3, 0x1d01_3211, 0xf37f_3a4b, 0x96aa_2f0d]));
        assert!(with_ours(&ours, &more, Part::Hair).is_none());
        // One already there: only the other.
        let half = list(&[0x1d01_3211, 0xa6be_b8f3, 0xf37f_3a4b]);
        assert_eq!(with_ours(&half, &more, Part::Hair).unwrap(), list(&[OURS, 0x1d01_3211, 0xa6be_b8f3, 0xf37f_3a4b]));
        // The first already there: the second still goes in.
        let first = list(&[OURS, 0x1d01_3211, 0xf37f_3a4b]);
        assert_eq!(with_ours(&first, &more, Part::Hair).unwrap(), list(&[0xa6be_b8f3, OURS, 0x1d01_3211, 0xf37f_3a4b]));
        // The same asked twice: once.
        assert_eq!(with_ours(&game, &[OURS, OURS], Part::Hair).unwrap(), list(&[OURS, 0x1d01_3211, 0xf37f_3a4b, 0x96aa_2f0d]));
        // Only the stand-ins are offered.
        assert_eq!(OFFERED[0], OURS);
        assert!(MANDY_HAIR.iter().all(|h| !OFFERED.contains(h) && !TRIED.contains(h)));
        let all = with_ours(&game, &OFFERED, Part::Hair).unwrap();
        assert_eq!(all, list(&[OURS, 0xf95f_2035, 0x1a13_788b, 0x0c51_7518, 0xf2dd_4d8d, 0x1d01_3211, 0xf37f_3a4b, 0x96aa_2f0d]));
    }

    /// The hairstyles that stand for Mandy's own are distinct and are not Lucia's.
    #[test]
    fn the_ones_that_stand_for_hers() {
        let seen = [
            0x1d01_3211, 0xf37f_3a4b, 0x96aa_2f0d, 0x9121_fb18, 0xdeea_2f5c, 0xa6be_b8f3, 0x4c94_0760, 0x0497_8c49, 0xbf6f_f707, 0xe8cb_50f5,
            0xe5b0_81a3,
        ];
        for (item, hers) in STANDS {
            assert_eq!(style::part(item), Some(Part::Hair), "{item:08x}");
            assert_eq!(style::part(hers), Some(Part::Hair), "{hers:08x}");
            assert!(MANDY_HAIR.contains(&hers) && hers != MANDY_HAIR[0], "{hers:08x}");
            assert!(!seen.contains(&item) && !TRIED.contains(&item) && item != OURS && item != tile_mannequin());
            assert!(STANDS.iter().filter(|s| s.0 == item || s.1 == hers).count() == 1);
            assert!(is_ours(item));
            assert_eq!(style::chosen(&[(item, PLAIN)], &[], false), [(item, PLAIN)]);
        }
        assert!(is_ours(OURS) && !is_ours(MANDY_HAIR[1]) && !is_ours(TRIED[0]));
        assert_eq!(named(LABEL), Some("Default"));
        // The others keep the game's names.
        assert_eq!(named(0xdd71_e0f4), None);
        assert_eq!(named(0x1234_5678), None);
        assert_eq!(labels().collect::<Vec<_>>(), [LABEL, MAKEUP_NAMED]);
    }

    /// Chosen, one of them gives Mandy's own hairstyle.
    #[test]
    fn what_they_give() {
        assert_eq!(hers_for((0xf95f_2035, PLAIN)), (0x87d0_59e0, PLAIN));
        assert_eq!(hers_for((0x1a13_788b, 0xc9da_2588)), (0xa039_49f3, PLAIN));
        assert_eq!(hers_for((0x0c51_7518, 0xc9da_2588)), (0xf7d5_f3de, 0xc9da_2588));
        assert_eq!(hers_for((0xf2dd_4d8d, 0x5981_c47e)), (0x8833_040c, 0x5981_c47e));
        assert_eq!(hers_for((0xf2dd_4d8d, 0x1111_2222)), (0x8833_040c, PLAIN));
        // All else as it is.
        for p in [(OURS, PLAIN), (0x1d01_3211, 0xc9da_2588), (MANDY_HAIR[2], PLAIN), (0xee50_91b3, 7)] {
            assert_eq!(hers_for(p), p);
        }
        // Hers takes the place of her look's hair.
        let chosen: Vec<(u32, u32)> = style::chosen(&[(0x0c51_7518, PLAIN)], &[(MANDY_HAIR[0], PLAIN)], false).into_iter().map(hers_for).collect();
        assert_eq!(chosen, [(0xf7d5_f3de, PLAIN)]);
        assert!(style::gives_way(MANDY_HAIR[0], &chosen));
    }

    /// Only hers, and only as Mandy, are measured as `OURS`.
    #[test]
    fn all_of_hers_are_long() {
        for item in OFFERED {
            assert_eq!(measured(item, LENGTH, || true, || true), OURS);
            assert_eq!(measured(item, LENGTH, || false, || true), item);
            assert_eq!(measured(item, 0xa752_f342, || true, || true), item);
        }
        for other in [0, TRIED[0], MAKEUP, SHORTEST, 0x1d01_3211, 0x9121_fb18] {
            for hers in [true, false] {
                assert_eq!(measured(other, LENGTH, || true, || hers), other);
            }
        }
    }

    /// None of Mandy's is ever locked; the game's keep their locks.
    #[test]
    fn hers_are_never_too_long() {
        let class = |item: u32| match item {
            SHORTEST => 1,
            0x1d01_3211 => 2,
            0xf95f_2035 => 5,
            0xf37f_3a4b => 6,
            0x96aa_2f0d => 7,
            0x8f90_32d6 | 0x1a13_788b | 0x0c51_7518 | 0xf2dd_4d8d | 0x9121_fb18 | 0x140a_2f46 => 8,
            _ => panic!("{item:08x}"),
        };
        let locked = |option: u32, inventory: u32, mandy: bool| {
            let told = |item| class(measured(item, LENGTH, || mandy, || all_hers(&[(1, inventory)])));
            told(option) > told(inventory)
        };
        let games = [0x1d01_3211, 0xf37f_3a4b, 0x96aa_2f0d, 0x9121_fb18];
        for inventory in OFFERED.into_iter().chain(games).chain([SHORTEST, TRIED[0]]) {
            for option in OFFERED {
                assert!(!locked(option, inventory, true), "{option:08x} with {inventory:08x}");
            }
            for option in games {
                let hers = OFFERED.contains(&inventory);
                assert_eq!(locked(option, inventory, true), !hers && class(option) > class(inventory), "{option:08x} with {inventory:08x}");
                assert_eq!(locked(option, inventory, false), class(option) > class(inventory));
            }
        }
        assert!(locked(0x1a13_788b, 0x96aa_2f0d, false) && !locked(0xf95f_2035, 0x96aa_2f0d, false));
        // Unknown or mixed: hers are still to be had.
        assert!(!all_hers(&[]) && !all_hers(&[(1, OURS), (2, 0x96aa_2f0d)]) && all_hers(&[(1, OURS), (2, 0x1a13_788b)]));
    }

    /// Her make-up is offered first in the make-up lists, and only there.
    #[test]
    fn her_own_make_up() {
        let (mirror, salon) = (0xf524_4559, 0x1546_fb62);
        for at in [(mirror, MAKEUPS, 0), (mirror, MAKEUPS, MAKEUPS), (salon, SIGNATURE, 0), (salon, MAKEUPS, SIGNATURE)] {
            assert!(offered(at.0, at.1, at.2) == Some((&[MAKEUP], Part::Makeup)), "{at:x?}");
        }
        for at in [(salon, 0x6ea3_86e6, 0), (salon, MAKEUPS, 0x6ea3_86e6), (salon, 0x847f_5feb, 0), (0x1234_5678, MAKEUPS, 0)] {
            assert!(offered(at.0, at.1, at.2).is_none(), "{at:x?}");
        }
        assert!(PLACES.iter().all(|p| offered(p.0, p.1, 0) == Some((&OFFERED, Part::Hair))));
        let game = list(&[0xee50_91b3, 0x0b87_cc21, 0x515a_57c5]);
        let ours = with_ours(&game, &[MAKEUP], Part::Makeup).unwrap();
        assert_eq!(ours, list(&[MAKEUP, 0xee50_91b3, 0x0b87_cc21, 0x515a_57c5]));
        assert!(with_ours(&ours, &[MAKEUP], Part::Makeup).is_none());
        assert!(with_ours(&list(&[0x1d01_3211, 0xf37f_3a4b]), &[MAKEUP], Part::Makeup).is_none());
        assert!(is_ours(MAKEUP) && !OFFERED.contains(&MAKEUP));
        assert_eq!(texts_of(MAKEUP, || true), MAKEUP_NAMED);
        assert_eq!(texts_of(MAKEUP, || false), MAKEUP);
        assert_eq!(texts_of(0xee50_91b3, || true), 0xee50_91b3);
        assert_eq!(named(MAKEUP_NAMED), Some("Default"));
    }

    /// Only a price of the expected kind is changed.
    #[test]
    fn a_price_made_free() {
        let mut record = [0u32; 12];
        record[..3].copy_from_slice(&[SALON, 1, 0x537e_e473]);
        record[6] = 0x0001_0001;
        assert!(made_free(record.as_ptr() as usize));
        assert_eq!(record[..7], [FREE, 1, 0x537e_e473, 0, 0, 0, 0x0001_0000]);
        // Not the expected one, or none.
        let before = record;
        assert!(!made_free(record.as_ptr() as usize) && !made_free(0));
        assert_eq!(record, before);
        // And back, only once.
        assert!(!made_paid(record.as_ptr() as usize, 0x0002_0001));
        assert_eq!(record, before);
        assert!(made_paid(record.as_ptr() as usize, 0x0001_0001));
        assert_eq!(record[..7], [SALON, 1, 0x537e_e473, 0, 0, 0, 0x0001_0001]);
        assert!(!made_paid(record.as_ptr() as usize, 0x0001_0001) && !made_paid(0, 1));
    }

    /// Prices are made free and restored; others are not offered.
    #[test]
    fn free_as_mandy_only() {
        static TABLE: OnceLock<usize> = OnceLock::new();
        const ONE: usize = 12;
        const HAS: [(u32, u32); 6] = [(FREE, 0), (FREE, 0), (SALON, 1), (SALON, 1), (0x0c43_02ce, 1), (SALON, 1)];
        unsafe extern "C" fn ask(item: u32, key: u32) -> usize {
            let Some(i) = ours().position(|o| o == item) else { return 0 };
            let at = TABLE.get().unwrap() + i * ONE * 4;
            if mem::u32(at) == Some(key) { at } else { 0 }
        }
        let mut table: Vec<u32> = HAS.iter().flat_map(|h| [h.0, 1, 0, 0, 0, 0, 0x0001_0000 | h.1, 0, 0, 0, 0, 0]).collect();
        let game = table.clone();
        TABLE.set(table.as_mut_ptr() as usize).unwrap();
        BASE.store((ask as *const () as usize).wrapping_sub(PRICE), Relaxed);
        let now = || (0..game.len()).map(|i| mem::u32(TABLE.get().unwrap() + i * 4).unwrap()).collect::<Vec<_>>();
        // SAFETY: `ask` only reads the table above.
        unsafe {
            for _ in 0..2 {
                let free: Vec<bool> = ours().map(|o| free(o)).collect();
                assert_eq!(free, [true, true, true, true, false, true]);
                assert!((0..6).all(|i| i == 4 || now()[i * ONE] == FREE && now()[i * ONE + 6] == 0x0001_0000));
                paid_again();
                assert_eq!(now(), game);
                paid_again();
                assert_eq!(now(), game);
            }
            assert!(!free(0x9121_fb18));
        }
        BASE.store(0, Relaxed);
        // Said once each.
        assert!(!once(u64::from(MAKEUP), 1) && !once(u64::from(MAKEUP), 3) && once(u64::from(MAKEUP), 2));
        drop(table);
    }

    /// "Mandy Default" make-up removes only the make-up chosen before.
    #[test]
    fn her_make_up_alone_is_given_back() {
        let hers = [(MANDY_HAIR[0], PLAIN), (0x8ee4_1e40, PLAIN), (0x4ede_6da6, PLAIN), (0x5821_a41a, PLAIN), (0xb88e_9961, PLAIN)];
        let kept = [(0x1d01_3211, PLAIN), (0x0018_6f21, PLAIN), (0x025f_155a, PLAIN)];
        let with = |makeup: u32| style::chosen(&[&kept[..], &[(makeup, PLAIN)]].concat(), &hers, false);
        assert_eq!(with(0xf40e_f51f), [&kept[..], &[(0xf40e_f51f, PLAIN)]].concat());
        assert_eq!(with(MAKEUP), kept);
        assert_eq!(with(0xcd31_8bac), [&kept[..], &[(0xcd31_8bac, PLAIN)]].concat());
        // Hers stays with other salon pieces.
        assert!(!style::gives_way(0x5821_a41a, &kept));
        assert!(style::lips_give_way(0xb88e_9961, &with(0xf40e_f51f)) && !style::lips_give_way(0xb88e_9961, &with(MAKEUP)));
    }

    fn tile_mannequin() -> u32 {
        0xc803_c0b1
    }

    /// The calls against the game's file: `GAME_EXE=... cargo test`.
    #[test]
    fn the_game_is_as_read() {
        let Ok(path) = std::env::var("GAME_EXE") else { return };
        let exe = std::fs::read(path).unwrap();
        let code = |at: usize, n: usize| &exe[at - 0x1000 + 0x400..][..n];
        for (site, target) in [(OPTIONS_SITE, OPTIONS), (TO_BE_HAD_SITE, TO_BE_HAD), (PROPERTY_SITE, PROPERTY), (TEXTS_SITE, TEXTS)] {
            assert!(hook::is_call_to(code(site, 5), site, target), "{site:#x}");
        }
    }
}
