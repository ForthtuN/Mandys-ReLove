//! The hairstyle the game's scripts remember Lucia chose (1.3.3, test m).
//!
//! Reset Hair gave Mandy her own hair, and the salon and the mirror still went by the hairstyle picked
//! before: they do not know the hair she is seen with, and take the last one chosen. Read 2026-12-18
//! in the running game, with a watch on the scripts' memory through a pick, a reset and a new visit:
//! between the last two the pick was left only in the list of what was bought. After a load that list
//! is empty, and two more places have the hairstyle of the save: the record of her hair, and the pieces
//! of her person (body, hair, make-up), as many as she has: 32 in one save, 30 in another, which test i
//! passed over, and the salon went by it. While the player has not left the salon yet, what was picked in
//! this visit is in a list of four as well (test j: reset 24 s after the pick, and the salon went by
//! that). A reset puts Mandy's own (`mirror::OURS`) in place of Lucia's hairstyles in all of them.
//! A reset does the same for those that stand for Mandy's other hairstyles (`mirror::STANDS`).
//!
//! They are found by their shape, in the scripts' own memory only: an array of the scripts' starts with
//! its kind, how many it has (twice), and how long each is; what it holds comes 0x28 bytes on.
//!
//! Those are copies. The game itself keeps the outfits of the two leads (test k: all the above put right,
//! and the salon still marked the hairstyle before): 31 for each, one of them her person, and that one
//! had the hairstyle picked last while the scripts' copy had not followed the pick. So it is put right
//! there too (`kept`).
//!
//! And the mirror asks none of them (a watch on its questions, 2026-12-19): it looks up the hairstyle in
//! the leads' INVENTORY and allows only those as short or shorter, which is the game's rule and stays.
//! There Lucia still had the one picked last after a reset. Now she has Mandy's own (`owned`), the same
//! as when it is picked at the salon: it is of the longest class, so the mirror starts from long hair.

use std::ffi::c_void;

use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};

use crate::mirror::{OURS, TRIED};
use crate::{mem, wears::say};

/// Where the game keeps the start of the scripts' memory.
const MEMORY: usize = 0xabc_e178;
/// The kind at the start of an array.
const ARRAY: usize = 0xabc_4750;
/// 0x97c000 bytes when read.
const MOST: usize = 0x400_0000;

/// Lucia's hairstyles, of the mirror and of the salon.
const HERS: [u32; 11] = [
    0x1d01_3211, 0xf37f_3a4b, 0x96aa_2f0d, 0x9121_fb18, 0xdeea_2f5c, 0xa6be_b8f3, 0x4c94_0760, 0x0497_8c49, 0xbf6f_f707, 0xe8cb_50f5,
    0xe5b0_81a3,
];
const LUCIA: u32 = 0x505c_423a;
const JASON: u32 = 0x9dbb_d941;
/// The colour nearly every piece of an outfit has.
const PLAIN: u32 = 0x44e2_1c90;

/// The leads' outfits: where the two records are, and how many (u16) 8 bytes on.
const PEOPLE: usize = 0x78a_ba10;
const PERSON_EACH: usize = 0x948;
/// Lucia among them.
const LUCIA_PERSON: u32 = 0xd058_819f;
/// Every list of pieces the game has in use: how many at +4, the first at +8.
const LISTS: usize = 0x78a_34d0;
/// The routines that read both (`+0x1aaa7a0` and `+0x2772490`), as they start.
const READERS: [(usize, [u8; 8]); 2] =
    [(0x1aa_a7a0, [0x41, 0x56, 0x56, 0x57, 0x53, 0x44, 0x0f, 0xb7]), (0x277_2490, [0x0f, 0xb7, 0xc1, 0x3b, 0x05, 0x3b, 0x10, 0x13])];

/// The inventories: the record of all of them.
const INVENTORIES: usize = 0xa92_2bd8;
/// In that record, how many groups of 16 the table has, and where it is.
const BY_ID: usize = 0x77c8;
/// In the pieces of one inventory, the same.
const BY_PIECE: usize = 0x60;
/// The place of the hairstyle in an inventory.
const HAIR_PLACE: u32 = 0x6814_6fbf;
/// Every item of the game, in the order of their names: the first at +0x58, how many (u16) at +0x60.
const ITEMS: usize = 0xabb_75a0;
const ITEM_EACH: usize = 0x68;
/// The routines that look a piece up there (`+0x3ea8280`, `+0xb44d50`, `+0x5416470`), as they start.
const LOOKERS: [(usize, [u8; 8]); 3] = [
    (0x3ea_8280, [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53]),
    (0x0b4_4d50, [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48]),
    (0x541_6470, [0x48, 0x83, 0x3a, 0x00, 0x74, 0x18, 0x48, 0x83]),
];

/// Whether the reads of the leads' outfits are as expected (`states`).
pub(crate) fn readers_ok(base: usize) -> bool {
    as_read(base, &READERS)
}

/// Whether the game's routines start as they did when read.
fn as_read(base: usize, of: &[(usize, [u8; 8])]) -> bool {
    of.iter().all(|(at, start)| {
        let mut b = [0; 8];
        mem::bytes(base + at, &mut b) && b == *start
    })
}

/// What a table of the game's holds: groups of 16, each with 16 marks (the high bit: nothing there)
/// and then the 16, `each` bytes long.
fn held(table: usize, each: usize, most: usize) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let (Some(groups), Some(first)) = (mem::u32(table), mem::u64(table + 8)) else { return out };
    let mut group = vec![0; 16 + 16 * each];
    for g in 0..(groups as usize).min(most) {
        if !mem::bytes(first as usize + g * group.len(), &mut group) {
            break;
        }
        out.extend((0..16).filter(|i| group[*i] & 0x80 == 0).map(|i| group[16 + i * each..16 + (i + 1) * each].to_vec()));
    }
    out
}

fn u64_of(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()))
}

/// Lucia's hairstyle in the leads' inventories: where its item is written, and which it is.
pub(crate) fn owned(base: usize) -> Vec<(usize, u32)> {
    match mem::u64(base + INVENTORIES) {
        Some(all) if as_read(base, &LOOKERS) => owned_in(all as usize),
        _ => Vec::new(),
    }
}

fn owned_in(all: usize) -> Vec<(usize, u32)> {
    let mut out: Vec<(usize, u32)> = Vec::new();
    for e in held(all + BY_ID, 16, 64) {
        // The leads': 0xc0000002 and the like. The others are of people and vehicles about.
        if u64_of(&e, 0) as u32 >> 28 != 0xc {
            continue;
        }
        let Some(pieces) = mem::u64(u64_of(&e, 8) as usize + 0x10) else { continue };
        for p in held(pieces as usize + BY_PIECE, 24, 4096) {
            let at = u64_of(&p, 16) as usize;
            let mut piece = [0; 0x48];
            // It says its own name (+0x20), and its place (+0x40).
            if !mem::bytes(at, &mut piece) || piece[0x20..0x30] != p[..16] || u64_of(&piece, 0x40) as u32 != HAIR_PLACE {
                continue;
            }
            // Two inventories share their pieces.
            if out.iter().any(|o| o.0 == at + 0x38) {
                continue;
            }
            if let Some(item) = mem::u32(u64_of(&piece, 0x38) as usize + 8).filter(|i| hers(*i) || *i == OURS) {
                out.push((at + 0x38, item));
            }
        }
    }
    out
}

/// The game's record of an item, as an inventory points at it: its name is 8 bytes on.
fn item(base: usize, name: u32) -> Option<u64> {
    item_in(mem::u64(base + ITEMS)? as usize, name)
}

fn item_in(all: usize, name: u32) -> Option<u64> {
    let (first, n) = (mem::u64(all + 0x58)? as usize, u16_at(all + 0x60)?);
    let (mut from, mut to) = (0, n);
    while from < to {
        let i = (from + to) / 2;
        let at = first + i * ITEM_EACH + 8;
        match mem::u32(at + 8)? {
            x if x == name => return Some(at as u64),
            x if x < name => from = i + 1,
            _ => to = i,
        }
    }
    None
}

/// The hairstyle in the leads' inventory is made Mandy's own, the kind of item it was.
fn own(base: usize) {
    let mut told = Vec::new();
    let ours = item(base, OURS);
    for (at, was) in owned(base).into_iter().filter(|o| o.1 != OURS) {
        let done = match (mem::u64(at), ours) {
            (Some(old), Some(new)) => {
                mem::u32(old as usize + 8) == Some(was) && mem::u32(old as usize + 0x10) == mem::u32(new as usize + 0x10) && mem::write_u64(at, new)
            }
            _ => false,
        };
        told.push(format!("{was:08x} at {at:#x}{}", if done { "" } else { " (NOT changed)" }));
    }
    say(format_args!(
        "reset hair: in the inventory, which the mirror goes by, the hairstyle is now Mandy's own in {} places: {}; it has now: {:08x?}",
        told.len(),
        if told.is_empty() { "none had one of Lucia's".to_string() } else { told.join("; ") },
        owned(base).iter().map(|k| k.1).collect::<Vec<_>>()
    ));
}

fn u16_at(at: usize) -> Option<usize> {
    let mut b = [0; 2];
    mem::bytes(at, &mut b).then(|| u16::from_le_bytes(b) as usize)
}

/// The hair among the pieces of Lucia's outfits as the game keeps them: where each is, and which.
fn kept(base: usize) -> Vec<(usize, u32)> {
    if as_read(base, &READERS) { kept_in(base + PEOPLE, base + LISTS) } else { Vec::new() }
}

/// The outfit that is Lucia's person (body, skin, hair), among those the game keeps for her.
const PERSON: u32 = 0x3db5_f65a;

/// 1.3.5: the pieces of Lucia's person as the game has it on record now. Only reads.
pub fn person(base: usize) -> Option<Vec<u32>> {
    if as_read(base, &READERS) { outfit_in(base + PEOPLE, base + LISTS, PERSON) } else { None }
}

/// What Lucia wears in bed, among the same outfits. The game gives it anew at each stage of the
/// story (its own data has six), and only the first stage's has the ankle monitor in it.
const IN_BED: u32 = 0x1116_fccb;
/// The outfit the story gave her last. Read 2026-12-19 before and after the mission that takes the ankle
/// monitor off: before, it is in it; after, not, while `IN_BED` still had it seven minutes later.
const LAST_GIVEN: u32 = 0xebb9_51c3;

/// 1.3.5: whether the story has Lucia in her ankle monitor (`monitor`) now. `None`: not known, or taken off
/// with the stage not over yet. Only reads.
pub fn in_monitor(base: usize, monitor: u32) -> Option<bool> {
    if !as_read(base, &READERS) {
        return None;
    }
    let has = |outfit| outfit_in(base + PEOPLE, base + LISTS, outfit).filter(|o| !o.is_empty()).map(|o| o.contains(&monitor));
    worn_now(has(IN_BED), has(LAST_GIVEN))
}

fn worn_now(stage: Option<bool>, last: Option<bool>) -> Option<bool> {
    match (stage, last) {
        (Some(false), _) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

fn outfit_in(people: usize, lists: usize, outfit: u32) -> Option<Vec<u32>> {
    let (first, n) = (mem::u64(people)?, u16_at(people + 8)?);
    let her = (0..n.min(64)).map(|i| first as usize + i * PERSON_EACH).find(|p| mem::u32(*p) == Some(LUCIA_PERSON))?;
    let (outfits, n) = (mem::u64(her + 0x10)?, u16_at(her + 0x18)?);
    let entry = (0..n.min(128)).map(|i| outfits as usize + i * 16).find(|e| mem::u32(*e) == Some(outfit))?;
    let handle = mem::u32(entry + 4)?;
    let index = handle & 0xffff;
    if index >= mem::u32(lists + 4)? {
        return None;
    }
    let list = lists + 8 + index as usize * 0x80;
    if u16_at(list + 0x78)? != (handle >> 16) as usize {
        return None;
    }
    let (n, pieces) = (mem::u32(list + 0x4c)?, mem::u64(list + 0x50)?);
    (0..n.min(128) as usize).map(|j| mem::u32(pieces as usize + j * 8)).collect()
}

fn kept_in(people: usize, lists: usize) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    let (Some(first), Some(n)) = (mem::u64(people), u16_at(people + 8)) else { return out };
    let Some(her) = (0..n.min(64)).map(|i| first as usize + i * PERSON_EACH).find(|p| mem::u32(*p) == Some(LUCIA_PERSON)) else { return out };
    let (Some(outfits), Some(n)) = (mem::u64(her + 0x10), u16_at(her + 0x18)) else { return out };
    for i in 0..n.min(128) {
        let Some(handle) = mem::u32(outfits as usize + i * 16 + 4) else { continue };
        let index = handle & 0xffff;
        if mem::u32(lists + 4).is_none_or(|all| index >= all) {
            continue;
        }
        let list = lists + 8 + index as usize * 0x80;
        // Given to something else since.
        if u16_at(list + 0x78) != Some((handle >> 16) as usize) {
            continue;
        }
        let (Some(n), Some(pieces)) = (mem::u32(list + 0x4c), mem::u64(list + 0x50)) else { continue };
        for j in 0..n.min(128) as usize {
            let at = pieces as usize + j * 8;
            if let Some(item) = mem::u32(at).filter(|i| hers(*i) || *i == OURS) {
                out.push((at, item));
            }
        }
    }
    out
}

/// Tells which hairstyle the game keeps for Lucia, in her outfits and in the inventory, when it is
/// another than last told.
pub fn tell(base: usize) {
    static TOLD: std::sync::Mutex<Option<[u32; 2]>> = std::sync::Mutex::new(None);
    let now = [kept(base), owned(base)].map(|k| k.first().map_or(1, |k| k.1));
    let Ok(mut told) = TOLD.lock() else { return };
    if *told != Some(now) {
        *told = Some(now);
        let [outfits, inventory] = now.map(|n| match n {
            1 => "none we know".to_string(),
            OURS => format!("{n:08x} (Mandy's own)"),
            _ if crate::mirror::is_ours(n) => format!("{n:08x} (Mandy's own, another)"),
            _ => format!("{n:08x}"),
        });
        say(format_args!("hairstyle: in this menu the game keeps {outfits} for Lucia, and {inventory} in the inventory"));
    }
}

/// The salon or the mirror opens with none of Lucia's hairstyles in the outfits the game keeps for her, while
/// the inventory still has one of them: the menus mark it as applied and picking it buys nothing. The inventory
/// gets Mandy's own (`own`), as at a Reset Hair. A hairstyle bought is in her outfits as well, and is left as it
/// is. By nickolasdeluca (pull request #11).
pub fn own_when_unworn(base: usize) {
    if !as_read(base, &READERS) || person(base).is_none() {
        return;
    }
    let owned = owned(base);
    if !marked_unworn(&kept(base), &owned) {
        return;
    }
    say(format_args!(
        "hairstyle: Mandy wears her own hair and the inventory had {:08x?}, marked as applied in the menu: Mandy's own in its place",
        owned.iter().map(|o| o.1).collect::<Vec<_>>()
    ));
    own(base);
}

/// Whether the inventory marks one of Lucia's hairstyles that none of her outfits has. Not one that stands for
/// Mandy's own (`mirror::STANDS`): with those her outfits have Mandy's hair, which `kept` does not know.
fn marked_unworn(kept: &[(usize, u32)], owned: &[(usize, u32)]) -> bool {
    kept.is_empty() && owned.iter().any(|o| !crate::mirror::is_ours(o.1))
}

fn hers(item: u32) -> bool {
    HERS.contains(&item) || TRIED.contains(&item) || crate::mirror::STANDS.iter().any(|s| s.0 == item)
}

/// Where in `words` Lucia's hairstyle is remembered, and by what. `kind`: what an array starts with.
fn places(words: &[u32], kind: u64) -> Vec<(usize, &'static str)> {
    let mut out = Vec::new();
    let (low, high) = (kind as u32, (kind >> 32) as u32);
    for at in (0..words.len().saturating_sub(10)).step_by(2) {
        if words[at] != low || words[at + 1] != high || words[at + 2] != words[at + 3] {
            continue;
        }
        let (n, each) = (words[at + 2] as usize, words[at + 4]);
        let from = at + 10;
        let Some(held) = words.get(from..from + n.min(64) * each as usize / 4) else { continue };
        match (n, each) {
            // What was bought: the item, the price, the shop twice, how many, when.
            (20, 0x18) => {
                for (i, e) in held.chunks_exact(6).enumerate() {
                    if hers(e[0]) && e[2] != 0 && e[2] == e[3] && e[4] == 1 {
                        out.push((from + i * 6, "bought"));
                    }
                }
            }
            // What was picked in this visit.
            (4, 4) => {
                for (i, e) in held.iter().enumerate() {
                    if hers(*e) {
                        out.push((from + i, "this visit"));
                    }
                }
            }
            // The leads' hair: whose, when, the beard, the hairstyle.
            (6, 0x40) if held.chunks_exact(16).any(|e| e[0] == JASON) => {
                for (i, e) in held.chunks_exact(16).enumerate() {
                    if e[0] == LUCIA && hers(e[6]) {
                        out.push((from + i * 16 + 6, "her hair"));
                    }
                }
            }
            // Her person: pieces with their colours.
            (13..=64, 8) if held.chunks_exact(2).filter(|e| e[1] == PLAIN).count() >= 12 => {
                for (i, e) in held.chunks_exact(2).enumerate() {
                    if hers(e[0]) && e[1] == PLAIN {
                        out.push((from + i * 2, "her person"));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The scripts' memory as it is now: its start, and its words (0 where there is nothing).
fn memory(base: usize) -> Option<(usize, Vec<u32>)> {
    let start = mem::u64(base + MEMORY)? as usize;
    if start < 0x1_0000 || start % 8 != 0 {
        return None;
    }
    let mut words: Vec<u32> = Vec::new();
    let mut at = start;
    let mut whole = 0;
    while at - start < MOST {
        // SAFETY: all zeroes is a value of this plain struct.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a query of our own address space.
        if unsafe { VirtualQuery(at as *const c_void, &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            break;
        }
        // Not past what was set aside for the scripts.
        if whole == 0 {
            whole = info.AllocationBase as usize;
        }
        if whole == 0 || info.AllocationBase as usize != whole {
            break;
        }
        let size = (info.BaseAddress as usize + info.RegionSize - at).min(MOST - (at - start));
        let mut part = vec![0u8; size];
        // What cannot be read stays 0.
        if !mem::bytes(at, &mut part) {
            part.fill(0);
        }
        words.extend(part.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])));
        at += size;
    }
    Some((start, words))
}

/// After a Reset Hair: the salon and the mirror are to take Mandy's own hair for the one chosen last.
pub fn forget(base: usize) {
    let mut told = Vec::new();
    for (at, item) in kept(base).into_iter().filter(|k| k.1 != OURS) {
        let done = mem::u32(at) == Some(item) && mem::write_u32(at, OURS);
        told.push(format!("{item:08x} at {at:#x}{}", if done { "" } else { " (NOT changed)" }));
    }
    say(format_args!(
        "reset hair: in the outfits the game keeps for Lucia the hairstyle is now Mandy's own in {} places: {}; it keeps now: {:08x?}",
        told.len(),
        if told.is_empty() { "none had one of Lucia's".to_string() } else { told.join("; ") },
        kept(base).iter().map(|k| k.1).collect::<Vec<_>>()
    ));
    own(base);
    let since = std::time::Instant::now();
    let Some((start, words)) = memory(base) else {
        say(format_args!("reset hair: the scripts' memory was not found: the salon and the mirror go by the hairstyle before"));
        return;
    };
    let mut told = Vec::new();
    for (i, what) in places(&words, (base + ARRAY) as u64) {
        let at = start + i * 4;
        // Still as just read, and then only that one word.
        let done = mem::u32(at) == Some(words[i]) && mem::write_u32(at, OURS);
        told.push(format!("{what} {:08x} at {at:#x}{}", words[i], if done { "" } else { " (NOT changed)" }));
    }
    say(format_args!(
        "reset hair: the hairstyle the salon and the mirror remember is now Mandy's own in {} places, {} ms, {} MB: {}",
        told.len(),
        since.elapsed().as_millis(),
        words.len() >> 18,
        if told.is_empty() { "none had one of Lucia's".to_string() } else { told.join("; ") }
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A save whose outfits have Mandy's own hair, and the same after a purchase.
    #[test]
    fn the_menu_marks_what_she_wears() {
        assert!(marked_unworn(&[], &[(0x10, 0xa6be_b8f3)]));
        assert!(!marked_unworn(&[(0x20, 0x4c94_0760)], &[(0x10, 0x4c94_0760)]));
        assert!(!marked_unworn(&[], &[(0x10, OURS)]));
        assert!(!marked_unworn(&[], &[]));
        // One that stands for Mandy's own chosen: worn, though none of Lucia's is in her outfits.
        for s in crate::mirror::STANDS {
            assert!(!marked_unworn(&[], &[(0x10, s.0)]));
        }
    }

    const KIND: u64 = 0x7fff_8795_4750;

    fn array(n: u32, each: u32, held: &[u32]) -> Vec<u32> {
        let mut out = vec![KIND as u32, (KIND >> 32) as u32, n, n, each, 0, 0xc1, 0, 0x114a_6bc8, 0x25];
        out.extend(held);
        out.resize(10 + (n * each / 4) as usize, 0);
        out
    }

    /// The three as read in the running game on 2026-12-18.
    #[test]
    fn where_it_is_remembered() {
        let shop = 0xd058_819f;
        let bought = array(20, 0x18, &[
            OURS, 0, shop, shop, 1, 0x45279, 0x9121_fb18, 0x41, shop, shop, 1, 0x601bc, 0xcd31_8bac, 0x20, shop, shop, 1, 0x601bd,
            0xe5b0_81a3, 0x45, shop, shop, 1, 0x10_2852,
        ]);
        let mut hair = vec![0; 32];
        (hair[0], hair[1], hair[5]) = (JASON, 0x8cd90, 0xe2e1_e38b);
        (hair[16], hair[18], hair[22], hair[24], hair[26]) = (LUCIA, 0xf_8ea2, 0xa6be_b8f3, 0x40_0117, 0x210_0c1f);
        let mut outfit: Vec<u32> = (0..31u32).flat_map(|i| [0x1000 + i, PLAIN]).collect();
        outfit.extend([0xa6be_b8f3, PLAIN]);
        let mut words = vec![0; 4];
        let at_bought = words.len() + 10;
        words.extend(bought);
        let at_hair = words.len() + 10;
        words.extend(array(6, 0x40, &hair));
        let at_outfit = words.len() + 10;
        words.extend(array(32, 8, &outfit));
        // Of another save, with fewer pieces.
        let at_fewer = words.len() + 10;
        let mut fewer = outfit[4..].to_vec();
        fewer[58] = 0xe5b0_81a3;
        words.extend(array(30, 8, &fewer));
        let at_visit = words.len() + 10;
        words.extend(array(4, 4, &[OURS, 0xe5b0_81a3]));
        words.extend(array(4, 4, &[0x2645_7c8e, 0x3389_4998, 0x00fc_0216, 0xdb44_180c]));
        // The menu's own list of hairstyles is left alone.
        words.extend(array(20, 0x18, &[0xe5b0_81a3, 0xd3b3_60c4, 0, 0, 0, 0]));
        words.extend([0; 12]);
        assert_eq!(
            places(&words, KIND),
            [(at_bought + 6, "bought"), (at_bought + 18, "bought"), (at_hair + 22, "her hair"), (at_outfit + 62, "her person"), (at_fewer + 58, "her person"), (at_visit + 1, "this visit")]
        );
        for (i, _) in places(&words, KIND) {
            words[i] = OURS;
        }
        assert!(places(&words, KIND).is_empty());
        // Cut short at any place, nothing is read past the end.
        for n in 0..words.len() {
            places(&words[..n], KIND);
        }
    }

    /// The leads' outfits laid out as read in the running game on 2026-12-19.
    #[test]
    fn what_the_game_keeps() {
        let put = |b: &mut Vec<u8>, at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        let mut person: Vec<u32> = (0..29u32).flat_map(|i| [0x1000 + i, PLAIN]).collect();
        person.extend([0xdeea_2f5c, PLAIN]);
        let clothes = [0x2000u32, PLAIN];
        let jasons = [0xdeea_2f5cu32, PLAIN];
        let mut lists = vec![0u8; 8 + 4 * 0x80];
        put(&mut lists, 4, &4u32.to_le_bytes());
        for (i, (n, at, turn)) in [(1u32, jasons.as_ptr(), 1u16), (1, clothes.as_ptr(), 1), (30, person.as_ptr(), 1), (1, jasons.as_ptr(), 9)].into_iter().enumerate() {
            let l = 8 + i * 0x80;
            put(&mut lists, l + 0x4c, &n.to_le_bytes());
            put(&mut lists, l + 0x50, &(at as u64).to_le_bytes());
            put(&mut lists, l + 0x78, &turn.to_le_bytes());
        }
        // The last two: a list given to something else since, and one past the end.
        let his = [0x1116_fccbu32, 0x1_0000, 0, 0];
        let hers = [0x9d26_590du32, 0x1_0001, 0, 0, 0x3db5_f65a, 0x1_0002, 0, 0, 1, 0x1_0003, 0, 0, 2, 0x1_0004, 0, 0];
        let mut people = vec![0u8; 2 * PERSON_EACH];
        for (i, (who, at, n)) in [(0x072b_3ff4u32, his.as_ptr(), 1u16), (LUCIA_PERSON, hers.as_ptr(), 4)].into_iter().enumerate() {
            let p = i * PERSON_EACH;
            put(&mut people, p, &who.to_le_bytes());
            put(&mut people, p + 0x10, &(at as u64).to_le_bytes());
            put(&mut people, p + 0x18, &n.to_le_bytes());
        }
        let mut head = vec![0u8; 16];
        put(&mut head, 0, &(people.as_ptr() as u64).to_le_bytes());
        put(&mut head, 8, &2u16.to_le_bytes());
        let found = kept_in(head.as_ptr() as usize, lists.as_ptr() as usize);
        assert_eq!(found, [(person.as_ptr() as usize + 58 * 4, 0xdeea_2f5c)]);
        // Her person alone: all of its pieces, without the colours.
        let hers = outfit_in(head.as_ptr() as usize, lists.as_ptr() as usize, PERSON).unwrap();
        assert_eq!((hers.len(), hers[0], hers[29]), (30, 0x1000, 0xdeea_2f5c));
        // Nobody there.
        put(&mut head, 8, &0u16.to_le_bytes());
        assert!(kept_in(head.as_ptr() as usize, lists.as_ptr() as usize).is_empty());
        assert!(outfit_in(head.as_ptr() as usize, lists.as_ptr() as usize, PERSON).is_none());
    }

    /// The inventories laid out as read in the running game on 2026-12-19.
    /// 1.3.5: before the mission, after it, in a later stage, and with nothing read.
    #[test]
    fn the_monitor_by_the_story() {
        assert_eq!(worn_now(Some(true), Some(true)), Some(true));
        assert_eq!(worn_now(Some(true), Some(false)), None);
        assert_eq!(worn_now(Some(false), Some(true)), Some(false));
        assert_eq!((worn_now(Some(true), None), worn_now(None, Some(true))), (None, None));
    }

    #[test]
    fn what_she_owns() {
        let at = |v: &[u8]| v.as_ptr() as u64;
        // The items, in order of their names.
        let names = [0x1d01_3211u32, 0x8f90_32d6, 0xc81a_2fcb, 0xdeea_2f5c, 0xf37f_3a4b];
        let mut items = vec![0u8; names.len() * ITEM_EACH + 8];
        for (i, n) in names.iter().enumerate() {
            items[i * ITEM_EACH + 0x10..][..4].copy_from_slice(&n.to_le_bytes());
        }
        let mut record = vec![0u8; 0x68];
        record[0x58..0x60].copy_from_slice(&at(&items).to_le_bytes());
        record[0x60..0x62].copy_from_slice(&(names.len() as u16).to_le_bytes());
        let of = |n| item_in(at(&record) as usize, n);
        for (i, n) in names.iter().enumerate() {
            assert_eq!(of(*n), Some(at(&items) + (i * ITEM_EACH) as u64 + 8));
        }
        assert!(of(0).is_none() && of(0x9000_0000).is_none() && of(u32::MAX).is_none());

        // The pieces: Lucia's hairstyle, Jason's, one in another place, and one whose name is another.
        let piece = |name: u64, item: u32, place: u32| {
            let mut p = vec![0u8; 0x58];
            p[0x20..0x28].copy_from_slice(&(1u64 << 63).to_le_bytes());
            p[0x28..0x30].copy_from_slice(&name.to_le_bytes());
            p[0x38..0x40].copy_from_slice(&of(item).unwrap().to_le_bytes());
            p[0x40..0x44].copy_from_slice(&place.to_le_bytes());
            p
        };
        let pieces = [piece(1, 0xf37f_3a4b, HAIR_PLACE), piece(2, 0xc81a_2fcb, HAIR_PLACE), piece(3, 0xdeea_2f5c, 0x2d09_b655), piece(9, 0xdeea_2f5c, HAIR_PLACE)];
        let table = |each: usize, of: &[Vec<u8>]| {
            let mut t = vec![0u8; 16 + 16 * each];
            t[..16].fill(0x80);
            for (i, e) in of.iter().enumerate() {
                t[i * 3] = 0x11;
                t[16 + i * 3 * each..][..each].copy_from_slice(e);
            }
            t
        };
        let words = |w: &[u64]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        let by_piece = table(24, &pieces.iter().enumerate().map(|(i, p)| words(&[1 << 63, i as u64 + 1, at(p)])).collect::<Vec<_>>());
        let mut map = vec![0u8; 0x70];
        map[0x60..].copy_from_slice(&words(&[1, at(&by_piece)]));
        let inventory = words(&[0, 0, at(&map)]);
        // The two of the leads share their pieces; a third is of somebody about.
        let by_id = table(16, &[words(&[0xc000_0002, at(&inventory)]), words(&[0xa100_00f8, 8]), words(&[0xc000_0003, at(&inventory)])]);
        let mut all = vec![0u8; BY_ID + 16];
        all[BY_ID..].copy_from_slice(&words(&[1, at(&by_id)]));
        let hair = at(&pieces[0]) as usize + 0x38;
        assert_eq!(owned_in(at(&all) as usize), [(hair, 0xf37f_3a4b)]);
        assert!(mem::write_u64(hair, of(OURS).unwrap()));
        assert_eq!(owned_in(at(&all) as usize), [(hair, OURS)]);
        // Nothing there.
        assert!(owned_in(at(&vec![0u8; BY_ID + 16]) as usize).is_empty());
    }

    /// The mirror's and the salon's hairstyles are all among them, and Mandy's own is not.
    #[test]
    fn only_hers() {
        assert!(HERS.iter().all(|h| crate::style::part(*h) == Some(crate::style::Part::Hair)));
        assert!(!hers(OURS) && !hers(0xe2e1_e38b));
        // A reset covers those that stand for her other hairstyles too.
        assert!(crate::mirror::STANDS.iter().all(|s| hers(s.0) && !hers(s.1)));
    }
}
