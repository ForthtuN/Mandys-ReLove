//! The game's own states of the leads (dirt and make-up that has run) stay the game's.
//!
//! Every list of pieces the mod makes leaves out the state pieces of what it is made of, and gets
//! at its end those the game has on the lead at that moment. Saves that already have such pieces
//! out of place are mended once per load, on the game's script thread. Dirt is never taken away
//! without being given back to the game.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::{mem, wears::say};

type Pieces = Vec<(u32, u32)>;

/// The game's records of the persistent characters.
const PEOPLE: usize = 0x78a_ba10;
const PERSON_EACH: usize = 0x948;
/// Lucia's record, the only one whose saves are mended.
pub const LUCIA: u32 = 0xd058_819f;
/// Offsets in a character's record: outfits, dirt zones and make-up.
const OUTFITS: usize = 0x10;
const OUTFITS_N: usize = 0x18;
const ZONES: usize = 0x50;
const ZONES_N: usize = 0x58;
const ZONE_EACH: usize = 20;
const MAKEUP: usize = 0x34;
/// The game's lists of pieces in use.
const LISTS: usize = 0x78a_34d0;
/// The person outfit.
pub const PERSON: u32 = 0x3db5_f65a;

/// The slots of the game's states.
pub const STATE_SLOTS: [u32; 5] = [0x4ba9_9566, 0x372b_a880, 0x0f93_a781, 0x1c7c_d7f5, 0xa9b1_6c2e];

/// The natives called and what they call.
const EVOLVE: usize = 0x3e8_3fa0;
const ZONE_LEVEL: usize = 0x3e9_0ee0;
/// The zones' clock.
const NOW: usize = 0x27c_2f60;
/// Takes a piece out of a list, under the lists' own lock.
const REMOVE: usize = 0x277_7040;

/// Code of the natives, checked whole before any is called.
#[rustfmt::skip]
const EVOLVE_CODE: [u8; 89] = [
    0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x38, 0x48, 0x8d, 0x3d, 0x2a, 0x05,
    0xc5, 0x06, 0x48, 0x89, 0xf9, 0xe8, 0x82, 0x0b, 0x18, 0xfc, 0x48, 0x8b, 0x06, 0x44, 0x8b, 0x40, 0x10, 0x8b, 0x08, 0x8b,
    0x50, 0x08, 0xe8, 0xe1, 0x20, 0x03, 0x00, 0x48, 0x8b, 0x4e, 0x08, 0x0f, 0xb6, 0xc0, 0x48, 0x89, 0x01, 0x48, 0x89, 0xf9,
    0x48, 0x83, 0xc4, 0x28, 0x5f, 0x5e, 0xe9, 0xc9, 0x9a, 0xf1, 0x00, 0x48, 0x8b, 0x06, 0x48, 0xb9, 0x65, 0x16, 0xaa, 0x0a,
    0x03, 0x58, 0x1c, 0x1c, 0x48, 0x89, 0x08, 0xeb, 0xb6,
];
#[rustfmt::skip]
const ZONE_LEVEL_CODE: [u8; 80] = [
    0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x2f, 0x48, 0x8d, 0x3d, 0xea, 0x35,
    0xc4, 0x06, 0x48, 0x89, 0xf9, 0xe8, 0x42, 0x3c, 0x17, 0xfc, 0x48, 0x8b, 0x06, 0xc5, 0xfa, 0x10, 0x50, 0x10, 0x8b, 0x08,
    0x8b, 0x50, 0x08, 0xe8, 0xa0, 0x4e, 0x00, 0x00, 0x48, 0x89, 0xf9, 0x48, 0x83, 0xc4, 0x28, 0x5f, 0x5e, 0xe9, 0x92, 0xcb,
    0xf0, 0x00, 0x48, 0x8b, 0x06, 0x48, 0xb9, 0xc7, 0xf0, 0x37, 0x25, 0xaa, 0xf0, 0x99, 0x55, 0x48, 0x89, 0x08, 0xeb, 0xbf,
];
/// What each native calls.
const STEPS: [(usize, [u8; 7]); 2] = [(0x3eb_60b0, [0xe9, 0xbb, 0x3a, 0x91, 0xfe, 0xcc, 0xcc]), (0x3e9_5db0, [0xe9, 0x8b, 0xc1, 0x8d, 0xfe, 0xcc, 0xcc])];
/// The clock's code.
#[rustfmt::skip]
const NOW_CODE: [u8; 80] = [
    0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0x89, 0xcf, 0x31, 0xf6, 0xe8, 0xd1, 0xe5, 0x1e, 0xfe, 0x84, 0xc0, 0x74, 0x34, 0x48,
    0x8d, 0x74, 0x24, 0x2c, 0x81, 0xff, 0x9f, 0x81, 0x58, 0xd0, 0xb8, 0x85, 0x4b, 0x63, 0xb3, 0x41, 0xb9, 0x5c, 0x0e, 0x35,
    0x25, 0xba, 0x40, 0x99, 0x73, 0x90, 0x44, 0x0f, 0x44, 0xc8, 0x48, 0x89, 0xf1, 0x45, 0x31, 0xc0, 0xe8, 0x33, 0xd8, 0x9b,
    0xfd, 0x48, 0x89, 0xf1, 0xe8, 0x6b, 0x1f, 0x2e, 0xfe, 0x89, 0xc6, 0x89, 0xf0, 0x48, 0x83, 0xc4, 0x38, 0x5f, 0x5e, 0xc3,
];
/// The start of the removal routine.
#[rustfmt::skip]
const REMOVE_CODE: [u8; 30] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x89, 0xce, 0x48, 0x8d, 0x0d, 0x68, 0xea, 0x11, 0x05, 0x89, 0xd7, 0xe8, 0xe9,
    0xda, 0x88, 0xfd, 0x89, 0xf9, 0xe8, 0x32, 0xb4, 0xff, 0xff,
];

/// The dirt zones: hash, name for the log, slot, and Lucia's piece for each level.
#[rustfmt::skip]
pub const ZONE_TABLE: [(u32, &str, u32, [u32; 6]); 4] = [
    (0x186c_51d3, "legs", 0x4ba9_9566, [0x9920_ad2a, 0xa2f2_c0ce, 0xb4b6_6455, 0x7743_cd8b, 0x61d9_3e9c, 0x6ba7_5238]),
    (0x6b15_10e2, "body", 0x372b_a880, [0xf83f_dfcf, 0x0159_f203, 0x1398_9680, 0x9cd0_a8ee, 0xaf26_4d99, 0xc043_efd4]),
    (0xa40c_2ad1, "head", 0x0f93_a781, [0xef7b_c63e, 0xdf3a_25bb, 0xccec_8120, 0xd6e0_14eb, 0xf418_4f5b, 0x0255_ebd6]),
    (0xba9d_bd81, "fourth", 0x1c7c_d7f5, [0xdd88_de40, 0xebe7_7afd, 0xb6c8_10bf, 0xc7f9_b322, 0xa361_69f2, 0x706b_0406]),
];

/// Every dirt piece of the game, sorted.
#[rustfmt::skip]
const DIRT_PIECES: [u32; 89] = [
    0x0159f203, 0x01a3201b, 0x0255ebd6, 0x0a120615, 0x0a713a0e, 0x0a8b072a, 0x0ea48fb6, 0x12ca5d27, 0x13989680, 0x18424d55,
    0x1854a29a, 0x18b9a387, 0x1b1f1d90, 0x215bfa4a, 0x23d5541a, 0x2773ebbc, 0x28aeee2e, 0x28d9a201, 0x2a6ca905, 0x2a7eb219,
    0x2d0ccc2d, 0x2d54d00f, 0x303e4104, 0x3223f0b7, 0x357f7e0e, 0x3b4e68b0, 0x40910d8d, 0x4117ed34, 0x41620f33, 0x435cf886,
    0x4e82a970, 0x4fb7abde, 0x505892c4, 0x51181400, 0x5cd31a2d, 0x5fd331b9, 0x61d93e9c, 0x627433b4, 0x69e0602b, 0x6ba75238,
    0x706b0406, 0x7743cd8b, 0x7906e772, 0x7fa375b7, 0x821a7647, 0x92b19dac, 0x93db083c, 0x9707e264, 0x9920ad2a, 0x9cd0a8ee,
    0xa2f2c0ce, 0xa36169f2, 0xa63cacff, 0xa821a77e, 0xaf264d99, 0xb0b0c1e7, 0xb4b66455, 0xb6c810bf, 0xbd11cb9c, 0xc043efd4,
    0xc2096498, 0xc2777b62, 0xc41a7a03, 0xc70e5cfc, 0xc7f9b322, 0xccec8120, 0xd4e6f92f, 0xd6e014eb, 0xd834a8b1, 0xda362adf,
    0xdd88de40, 0xdf3a25bb, 0xdfe3dc9d, 0xe127c61f, 0xe972c958, 0xebe77afd, 0xec2db18e, 0xee964f1e, 0xef7bc63e, 0xf3b18438,
    0xf4184f5b, 0xf688e384, 0xf6ed0aab, 0xf83fdfcf, 0xfb62b7e3, 0xfc13d54c, 0xfcb5eb5d, 0xfcc071c8, 0xffb7f626,
];
#[rustfmt::skip]
const DIRT_ZONE: [u8; 89] = [
    1, 2, 2, 3, 2, 0, 1, 1, 1, 2, 3, 0, 1, 1, 1, 2, 2, 1, 2, 1, 0, 0, 1, 1, 1, 0, 1, 3, 1, 3,
    1, 1, 0, 3, 1, 0, 0, 1, 1, 0, 3, 0, 0, 0, 0, 2, 1, 1, 0, 1, 0, 3, 1, 2, 1, 1, 0, 3, 2, 1,
    1, 0, 3, 1, 3, 2, 2, 2, 2, 0, 3, 2, 2, 2, 0, 3, 0, 3, 2, 2, 2, 0, 2, 1, 1, 1, 3, 2, 1,
];
/// The make-up's degradation pieces.
const MAKEUP_PIECES: [u32; 3] = [0x21bb_b052, 0x2b13_d4be, 0x1740_1627];
const MAKEUP_CLEAN: u32 = 0x44e2_1c90;
const MAKEUP_RUN: [u32; 4] = [0xa84f_7441, 0xfc10_4078, 0x7af3_da26, 0x509a_bb46];
/// The level given back for a dirt piece that has none.
const NO_LEVEL: i32 = 3;

static BASE: AtomicUsize = AtomicUsize::new(0);
/// The natives and routines called are as expected.
static CALLS: AtomicBool = AtomicBool::new(false);
/// The records and lists read are as expected.
static READS: AtomicBool = AtomicBool::new(false);
/// The mend of this load, until it is done.
static MEND: Mutex<Option<Mend>> = Mutex::new(None);
/// Dirt of no level just taken out of her save: what she wears is to be made again without it.
static TAKEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// What the `state:` line said last.
static SAID: Mutex<Option<String>> = Mutex::new(None);

/// Called once the hooks are in.
pub fn install(base: usize) {
    let same = |at: usize, code: &[u8]| {
        let mut b = vec![0u8; code.len()];
        mem::bytes(base + at, &mut b) && b == code
    };
    let reads = crate::remembered::readers_ok(base);
    let calls = reads
        && same(EVOLVE, &EVOLVE_CODE)
        && same(ZONE_LEVEL, &ZONE_LEVEL_CODE)
        && STEPS.iter().all(|(at, code)| same(*at, code))
        && same(NOW, &NOW_CODE)
        && same(REMOVE, &REMOVE_CODE);
    BASE.store(base, Relaxed);
    READS.store(reads, Relaxed);
    CALLS.store(calls, Relaxed);
    say(format_args!(
        "states: the game's dirt and make-up {}; saves mended at each load {}",
        if reads { "kept the game's in every outfit made" } else { "NOT read (the game's reads are not as this build has them): outfits as in 1.3.5" },
        if calls { "yes" } else { "NO (the game's dirt routines are not as this build has them)" }
    ));
}

/// A new load: its save is mended once, a little after.
pub fn session_starts() {
    if let Ok(mut m) = MEND.lock() {
        *m = Some(Mend::default());
    }
    if let Ok(mut t) = TAKEN.lock() {
        t.clear();
    }
}

/// The dirt taken out of her save since the last call (`wears` then dresses her without it).
pub fn taken() -> Vec<u32> {
    TAKEN.try_lock().map(|mut t| std::mem::take(&mut *t)).unwrap_or_default()
}

/// Dirt that is no level of hers: a scene's.
pub fn stray(piece: u32, is: impl Fn(u32) -> bool) -> bool {
    is(piece) && !the_games_own(piece)
}

/// Whether a piece is a known state piece. Any thread.
pub fn known_state(piece: u32) -> bool {
    DIRT_PIECES.binary_search(&piece).is_ok() || MAKEUP_PIECES.contains(&piece)
}

/// Whether a piece is of a state slot (game's threads only when not known).
pub fn is_state(piece: u32) -> bool {
    known_state(piece) || crate::slots::slot_of(piece).is_some_and(|s| STATE_SLOTS.contains(&s))
}

/// Whether a piece is one the game itself puts on her and takes off.
pub fn the_games_own(piece: u32) -> bool {
    level_of(piece).is_some() || MAKEUP_PIECES.contains(&piece)
}

/// Zone and level of one of Lucia's dirt pieces.
fn level_of(piece: u32) -> Option<(usize, i32)> {
    ZONE_TABLE.iter().enumerate().find_map(|(z, t)| t.3.iter().position(|p| *p == piece).map(|l| (z, l as i32)))
}

/// The zone of a dirt piece, if known.
fn zone_known(piece: u32) -> Option<usize> {
    DIRT_PIECES.binary_search(&piece).ok().map(|i| DIRT_ZONE[i] as usize)
}

/// As `zone_known`, else asks the game (game's threads only).
fn zone_of(piece: u32) -> Option<usize> {
    zone_known(piece).or_else(|| {
        let slot = crate::slots::slot_of(piece)?;
        ZONE_TABLE.iter().position(|z| z.2 == slot)
    })
}

/// A list without its state pieces.
pub fn without_state(pieces: &[(u32, u32)], is: impl Fn(u32) -> bool) -> Pieces {
    pieces.iter().filter(|p| !is(p.0)).copied().collect()
}

/// The list to make: its pieces without states, then the game's current ones (`live`), then a
/// scene's own (`scene`). Order matters: the last of a slot is the one shown.
pub fn with_live_state(pieces: &[(u32, u32)], live: &[(u32, u32)], scene: &[(u32, u32)], is: impl Fn(u32) -> bool) -> Pieces {
    let mut out = without_state(pieces, &is);
    out.extend(live.iter().filter(|p| is(p.0)));
    out.extend(scene.iter().filter(|p| is(p.0) && !the_games_own(p.0) && !live.iter().any(|l| l.0 == p.0)));
    out
}

/// A scene's own state pieces, which stay on its outfit only.
pub fn scene_pieces(pieces: &[(u32, u32)], is: impl Fn(u32) -> bool) -> Pieces {
    pieces.iter().filter(|p| is(p.0) && !the_games_own(p.0)).copied().collect()
}

/// Whether a look holds the game's current states.
pub fn holds_live(made: &[(u32, u32)], live: &[(u32, u32)], is: impl Fn(u32) -> bool) -> bool {
    live.iter().filter(|p| is(p.0)).all(|p| made.contains(p)) && made.iter().filter(|p| the_games_own(p.0)).all(|p| live.contains(p))
}

/// A short signature of a list of states, for the looks' keys (0: none).
pub fn signature(live: &[(u32, u32)]) -> u64 {
    let mut v = live.to_vec();
    v.sort_unstable();
    v.iter().fold(if v.is_empty() { 0 } else { 0xcbf2_9ce4_8422_2325 }, |h, (p, w)| (h ^ (u64::from(*p) << 32 | u64::from(*w))).wrapping_mul(0x0100_0000_01b3))
}

/// A lead's current state pieces. Reads only, any thread. `None`: not readable now.
pub fn live(identity: u32, is: impl Fn(u32) -> bool) -> Option<Pieces> {
    let base = BASE.load(Relaxed);
    if base == 0 || !READS.load(Relaxed) {
        return None;
    }
    let sheet = sheet_of(base + PEOPLE, identity)?;
    let person = person_of(sheet, base + LISTS)?;
    // A scene's dirt left in Lucia's person is no state of hers: the mend gives it back as a level.
    let mended = identity == LUCIA && CALLS.load(Relaxed);
    Some(person.into_iter().filter(|p| is(p.0) && !(mended && stray(p.0, &is))).collect())
}

/// The pieces of a character's person outfit.
fn person_of(sheet: usize, lists: usize) -> Option<Pieces> {
    let (outfits, n) = (mem::u64(sheet + OUTFITS)? as usize, u16_at(sheet + OUTFITS_N)?);
    let entry = (0..n.min(128)).map(|i| outfits + i * 16).find(|e| mem::u32(*e) == Some(PERSON))?;
    list_of(lists, mem::u32(lists + 4)?, mem::u32(entry + 4)?)
}

fn u16_at(at: usize) -> Option<usize> {
    let mut b = [0; 2];
    mem::bytes(at, &mut b).then(|| u16::from_le_bytes(b) as usize)
}

/// A lead's record among the characters.
fn sheet_of(people: usize, identity: u32) -> Option<usize> {
    let (first, n) = (mem::u64(people)? as usize, u16_at(people + 8)?);
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if mem::u32(first + mid * PERSON_EACH)? < identity {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    (lo < n && mem::u32(first + lo * PERSON_EACH) == Some(identity)).then_some(first + lo * PERSON_EACH)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Zone {
    hash: u32,
    level: i32,
    when: u32,
}

/// The dirt zones of a record.
fn zones_of(sheet: usize) -> Vec<(usize, Zone)> {
    let (Some(first), Some(n)) = (mem::u64(sheet + ZONES), u16_at(sheet + ZONES_N)) else { return Vec::new() };
    let mut b = vec![0u8; n.min(16) * ZONE_EACH];
    if !mem::bytes(first as usize, &mut b) {
        return Vec::new();
    }
    b.chunks_exact(ZONE_EACH)
        .enumerate()
        .map(|(i, z)| {
            let word = |at: usize| u32::from_le_bytes(z[at..at + 4].try_into().unwrap());
            (first as usize + i * ZONE_EACH, Zone { hash: word(0), level: word(4) as i32, when: word(8) })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
struct Outfit {
    key: u32,
    handle: u32,
    pieces: Pieces,
}

/// The outfits of a record; those whose list was reused are left out.
fn outfits_of(sheet: usize, lists: usize) -> Vec<Outfit> {
    let mut out = Vec::new();
    let (Some(outfits), Some(n)) = (mem::u64(sheet + OUTFITS), u16_at(sheet + OUTFITS_N)) else { return out };
    let all = mem::u32(lists + 4).unwrap_or(0);
    for i in 0..n.min(128) {
        let entry = outfits as usize + i * 16;
        let (Some(key), Some(handle)) = (mem::u32(entry), mem::u32(entry + 4)) else { continue };
        let Some(pieces) = list_of(lists, all, handle) else { continue };
        out.push(Outfit { key, handle, pieces });
    }
    out
}

/// The pieces of a list, if the handle is still valid.
fn list_of(lists: usize, all: u32, handle: u32) -> Option<Pieces> {
    let index = handle & 0xffff;
    if index >= all {
        return None;
    }
    let list = lists + 8 + index as usize * 0x80;
    if u16_at(list + 0x78)? != (handle >> 16) as usize {
        return None;
    }
    let (count, pieces) = (mem::u32(list + 0x4c)?, mem::u64(list + 0x50)?);
    let mut b = vec![0u8; count.min(256) as usize * 8];
    if !mem::bytes(pieces as usize, &mut b) {
        return None;
    }
    Some(b.chunks_exact(8).map(|p| (u32::from_le_bytes(p[0..4].try_into().unwrap()), u32::from_le_bytes(p[4..8].try_into().unwrap()))).collect())
}

/// One step of a mend.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Raise { zone: usize, to: i32 },
    Remove { key: u32, handle: u32, piece: u32, variant: u32 },
}

#[derive(Debug, Default, PartialEq)]
struct Plan {
    steps: Vec<Step>,
    /// What is out of place and left alone, and why.
    left: Vec<String>,
    /// Log lines, one per piece.
    said: Vec<String>,
}

/// What is out of place on Lucia's record and the steps to mend it: each zone is raised first and
/// only then is the piece taken out. Make-up is only taken out.
fn plan(zones: &[Zone], outfits: &[Outfit], is: impl Fn(u32) -> bool, zone_of: impl Fn(u32) -> Option<usize>) -> Plan {
    let mut out = Plan::default();
    let mut to: [Option<i32>; 4] = [None; 4];
    for o in outfits {
        for &(piece, variant) in &o.pieces {
            if !is(piece) {
                continue;
            }
            let ours = level_of(piece);
            if o.key == PERSON && (ours.is_some() || MAKEUP_PIECES.contains(&piece)) {
                continue;
            }
            let where_ = format!("{piece:08x}:{variant:08x} in {:08x}", o.key);
            if MAKEUP_PIECES.contains(&piece) {
                out.said.push(format!("{where_}: make-up out of her person, taken out"));
            } else {
                let Some((zone, level)) = ours.or_else(|| zone_of(piece).map(|z| (z, NO_LEVEL))) else {
                    out.left.push(format!("{where_}: no zone known for it, left"));
                    continue;
                };
                let name = ZONE_TABLE[zone].1;
                out.said.push(format!(
                    "{where_}: {} {name} level {level}{}",
                    if ours.is_some() { "Lucia's" } else { "dirt of no level, as" },
                    if o.key == PERSON { ", not hers, in her person" } else { "" }
                ));
                to[zone] = Some(to[zone].map_or(level, |t| t.max(level)));
            }
            out.steps.push(Step::Remove { key: o.key, handle: o.handle, piece, variant });
        }
    }
    let raises: Vec<Step> = to
        .iter()
        .enumerate()
        .filter_map(|(zone, t)| {
            let t = (*t)?;
            let now = zones.iter().find(|z| z.hash == ZONE_TABLE[zone].0)?.level;
            (t > now).then_some(Step::Raise { zone, to: t })
        })
        .collect();
    out.steps.splice(..0, raises);
    out
}

/// The steps of a later look at the same load: what was given back once is only taken out.
fn not_given_twice(steps: Vec<Step>, given: &[u32], zone_of: impl Fn(u32) -> Option<usize>) -> Vec<Step> {
    let new: Vec<usize> = steps
        .iter()
        .filter_map(|s| if let Step::Remove { piece, .. } = s { (!given.contains(piece)).then(|| zone_of(*piece)).flatten() } else { None })
        .collect();
    steps.into_iter().filter(|s| !matches!(s, Step::Raise { zone, .. } if !new.contains(zone))).collect()
}

/// The mend of a load, one step per frame.
#[derive(Debug, Default)]
struct Mend {
    since: Option<Instant>,
    /// The save was mended already in this load: looked at again now and then.
    again: bool,
    /// The dirt given back in this load.
    given: Vec<u32>,
    planned: bool,
    /// The scene's dirt taken out by this mend.
    out: Vec<u32>,
    steps: VecDeque<Step>,
    tries: u8,
}

/// Wait before the save is read, once the player is there.
const MEND_AFTER: Duration = Duration::from_secs(10);
/// Wait between the later looks.
const MEND_AGAIN: Duration = Duration::from_secs(20);
/// Longest wait.
const MEND_MOST: Duration = Duration::from_secs(180);

/// The layout of a native's call.
#[repr(C)]
struct Call {
    args: *mut u64,
    answer: *mut u64,
    count: i32,
    rest: [u32; 13],
}

/// Calls a native. Game's script thread only, once `CALLS` is true.
pub(crate) unsafe fn native(base: usize, at: usize, args: &[u64]) -> u64 {
    let mut given = [0u64; 4];
    given[..args.len()].copy_from_slice(args);
    let mut answer = [0u64; 2];
    let mut call = Call { args: given.as_mut_ptr(), answer: answer.as_mut_ptr(), count: args.len() as i32, rest: [0; 13] };
    // SAFETY: the native's code was checked in `install`; the call has the shape it reads.
    let f: unsafe extern "C" fn(*mut Call) = unsafe { std::mem::transmute(base + at) };
    unsafe { f(&mut call) };
    answer[0]
}


/// Every frame on the game's script thread: the mend, one step a frame.
pub fn frame() {
    let base = BASE.load(Relaxed);
    if base == 0 || !CALLS.load(Relaxed) || crate::wears::player() < 0x1_0000 || crate::wears::busy() {
        return;
    }
    let Ok(mut guard) = MEND.try_lock() else { return };
    let Some(m) = guard.as_mut() else { return };
    let since = *m.since.get_or_insert_with(Instant::now);
    if !m.planned {
        if since.elapsed() < if m.again { MEND_AGAIN } else { MEND_AFTER } {
            return;
        }
        // A scene's own dirt is on her now: it is the scene's.
        if m.again && crate::wears::scene_dirt() {
            m.since = None;
            return;
        }
        let sheet = sheet_of(base + PEOPLE, LUCIA);
        let zones: Vec<Zone> = sheet.map(zones_of).unwrap_or_default().into_iter().map(|z| z.1).collect();
        let outfits = sheet.map(|s| outfits_of(s, base + LISTS)).unwrap_or_default();
        if zones.len() < 4 || !outfits.iter().any(|o| o.key == PERSON) {
            if m.again {
                m.since = None;
            } else if since.elapsed() >= MEND_MOST {
                say(format_args!("state: mend: Lucia's sheet was not there to be read ({} zones, {} outfits): nothing mended this load", zones.len(), outfits.len()));
                *guard = None;
            }
            return;
        }
        let mut p = plan(&zones, &outfits, is_state, zone_of);
        if m.again {
            if p.steps.is_empty() {
                m.since = None;
                return;
            }
            p.steps = not_given_twice(p.steps, &m.given, zone_of);
            say(format_args!("state: mend: the game put dirt out of place again"));
        }
        for line in p.said.iter().chain(&p.left) {
            say(format_args!("state: mend: {line}"));
        }
        if p.steps.is_empty() {
            say(format_args!("state: mend: nothing out of place in Lucia's {} outfits", outfits.len()));
            *m = Mend { again: true, ..Mend::default() };
            return;
        }
        say(format_args!("state: mend: {} steps, given back to the game's own dirt before anything is taken out", p.steps.len()));
        m.planned = true;
        m.steps = p.steps.into();
        return;
    }
    let Some(step) = m.steps.front().cloned() else {
        say(format_args!("state: mend: done"));
        if let Ok(mut t) = TAKEN.lock() {
            t.extend(m.out.iter().copied());
        }
        let given = std::mem::take(&mut m.given);
        *m = Mend { again: true, given, ..Mend::default() };
        return;
    };
    let done = match step {
        Step::Raise { zone, to } => raise(base, zone, to),
        Step::Remove { key, handle, piece, variant } => remove(base, key, handle, piece, variant),
    };
    match done {
        Ok(true) => {
            if let Some(Step::Remove { piece, .. }) = m.steps.pop_front() {
                if stray(piece, is_state) {
                    m.out.push(piece);
                    m.given.push(piece);
                }
            }
            m.tries = 0;
        }
        Ok(false) => {}
        Err(e) => {
            m.tries += 1;
            if m.tries >= 3 {
                say(format_args!("state: mend: {e}"));
                // A zone that could not be raised keeps its pieces, so no dirt is lost.
                if let Step::Raise { zone, .. } = step {
                    m.steps.retain(|s| !matches!(s, Step::Remove { piece, .. } if zone_of(*piece) == Some(zone)));
                    say(format_args!("state: mend: what is out of place in {} is left where it is", ZONE_TABLE[zone].1));
                }
                m.steps.pop_front();
                m.tries = 0;
            }
        }
    }
}

/// Raises one of Lucia's zones by one level with the game's own native, leaving the others as
/// they are. `Ok(true)`: at the level asked for.
fn raise(base: usize, zone: usize, to: i32) -> Result<bool, String> {
    let name = ZONE_TABLE[zone].1;
    let sheet = sheet_of(base + PEOPLE, LUCIA).ok_or("Lucia's sheet is not there")?;
    let zones = zones_of(sheet);
    let (at, z) = *zones.iter().find(|z| z.1.hash == ZONE_TABLE[zone].0).ok_or(format!("the zone {name} is not on her sheet"))?;
    if z.level >= to || z.level >= 5 {
        return Ok(true);
    }
    // SAFETY: the clock's code was checked; on the game's script thread.
    let now = unsafe {
        let of: unsafe extern "C" fn(u32) -> u32 = std::mem::transmute(base + NOW);
        of(LUCIA)
    };
    let longest = zones.iter().filter(|o| o.1.hash != z.hash && o.1.level < 5).map(|o| now.wrapping_sub(o.1.when)).max().unwrap_or(0);
    if longest >= 0xfff0_0000 {
        return Err(format!("{name} not raised: another zone's time is ahead of the clock ({now:#x})"));
    }
    let wait = longest + 0x8000;
    let back = now.wrapping_sub(longest + 0x1_0000);
    if !mem::write_u32(at + 8, back) {
        return Err(format!("{name} not raised: its time could not be written"));
    }
    // SAFETY: on the game's script thread, with the native checked.
    let raised = unsafe { native(base, EVOLVE, &[u64::from(LUCIA), u64::from(wait), 0]) } as u8 != 0;
    let after = zones_of(sheet);
    let level = |hash: u32| after.iter().find(|a| a.1.hash == hash).map(|a| a.1.level);
    let up = level(z.hash).unwrap_or(z.level);
    if up <= z.level {
        mem::write_u32(at + 8, z.when);
        return Err(format!("{name} not raised by the game (it said {raised}): left at {}", z.level));
    }
    let others: Vec<String> = zones
        .iter()
        .filter(|o| o.1.hash != z.hash && level(o.1.hash).is_some_and(|l| l != o.1.level))
        .map(|o| format!("{:08x} {} to {}", o.1.hash, o.1.level, level(o.1.hash).unwrap_or(0)))
        .collect();
    // Show it on the skin at once.
    if let Some(float) = mem::u32(at + 0xc).map(f32::from_bits).filter(|f| (0.0..=1.0).contains(f)) {
        // SAFETY: as above.
        unsafe { native(base, ZONE_LEVEL, &[u64::from(LUCIA), u64::from(z.hash), u64::from(float.to_bits())]) };
    }
    say(format_args!(
        "state: mend: {name} up from {} to {up} by the game's _EVOLVE_PERSCHAR_DIRT_LEVELS, its pieces put by the game{}",
        z.level,
        if others.is_empty() { String::new() } else { format!(" (ALSO changed: {})", others.join(", ")) }
    ));
    Ok(up >= to)
}

/// Takes a piece out of one of Lucia's outfits with the game's routine, if it is still there.
fn remove(base: usize, key: u32, handle: u32, piece: u32, variant: u32) -> Result<bool, String> {
    let lists = base + LISTS;
    let all = mem::u32(lists + 4).unwrap_or(0);
    let Some(before) = list_of(lists, all, handle) else {
        say(format_args!("state: mend: {key:08x} is no longer there: {piece:08x} left to it"));
        return Ok(true);
    };
    if !before.iter().any(|p| p.0 == piece) {
        return Ok(true);
    }
    // SAFETY: the routine's start was checked; called on the game's script thread.
    let gone = unsafe {
        let of: unsafe extern "C" fn(u32, u32) -> u8 = std::mem::transmute(base + REMOVE);
        of(piece, handle)
    };
    let after = list_of(lists, all, handle).unwrap_or_default();
    if after.iter().any(|p| p.0 == piece) {
        return Err(format!("{piece:08x} could not be taken out of {key:08x} (the game said {gone})"));
    }
    say(format_args!("state: mend: {piece:08x}:{variant:08x} taken out of {key:08x} ({} pieces now, {} before)", after.len(), before.len()));
    Ok(true)
}

/// The `state:` log line.
fn line(zones: &[Zone], makeup: u32, outfits: &[Outfit]) -> String {
    let levels: Vec<String> = ZONE_TABLE.iter().map(|t| format!("{} {}", t.1, zones.iter().find(|z| z.hash == t.0).map_or("?".to_string(), |z| z.level.to_string()))).collect();
    let how = if makeup == 0 || makeup == MAKEUP_CLEAN {
        "clean"
    } else if MAKEUP_RUN.contains(&makeup) {
        "run"
    } else {
        "?"
    };
    let p = plan(zones, outfits, known_state, zone_known);
    let out: Vec<String> = p.steps.iter().filter_map(|s| if let Step::Remove { key, piece, .. } = s { Some(format!("{piece:08x} in {key:08x}")) } else { None }).collect();
    format!(
        "state: Lucia's dirt {}; make-up {how}; out of place: {}",
        levels.join(", "),
        if out.is_empty() { "none".to_string() } else { format!("{} ({})", out.len(), out.iter().take(8).cloned().collect::<Vec<_>>().join(", ")) }
    )
}

/// Once a second on the mod's thread: logs the states when they change. Reads only.
pub fn poll() {
    let base = BASE.load(Relaxed);
    if base == 0 || !READS.load(Relaxed) {
        return;
    }
    let Some(sheet) = sheet_of(base + PEOPLE, LUCIA) else { return };
    let zones: Vec<Zone> = zones_of(sheet).into_iter().map(|z| z.1).collect();
    if zones.is_empty() {
        return;
    }
    let now = line(&zones, mem::u32(sheet + MAKEUP).unwrap_or(0), &outfits_of(sheet, base + LISTS));
    let Ok(mut said) = SAID.lock() else { return };
    if said.as_deref() != Some(now.as_str()) {
        crate::log(&now);
        *said = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_pieces() {
        let mut sorted = DIRT_PIECES;
        sorted.sort_unstable();
        assert_eq!(sorted, DIRT_PIECES);
        for (z, (_, _, _, pieces)) in ZONE_TABLE.iter().enumerate() {
            for (l, p) in pieces.iter().enumerate() {
                assert!(known_state(*p) && the_games_own(*p), "{p:08x}");
                assert_eq!(level_of(*p), Some((z, l as i32)));
                assert_eq!(zone_known(*p), Some(z), "{p:08x}");
            }
        }
        assert_eq!(zone_known(0xb0b0_c1e7), Some(1));
        assert_eq!(zone_known(0xfcc0_71c8), Some(2));
        assert!(!the_games_own(0xb0b0_c1e7) && known_state(0xb0b0_c1e7));
        assert!(known_state(0x21bb_b052) && the_games_own(0x21bb_b052) && zone_known(0x21bb_b052).is_none());
        assert!(!known_state(0x44e2_1c90));
        assert_eq!(DIRT_PIECES.iter().filter(|p| level_of(**p).is_some()).count(), 24);
    }

    const RUN: u32 = 0xa84f_7441;

    /// The game's current states go last; old ones are left out; a scene's own stays.
    #[test]
    fn the_live_state_goes_last() {
        let live = vec![(0xb4b6_6455, MAKEUP_CLEAN), (0x21bb_b052, RUN)];
        let old = vec![(0x1111_0001, 1), (0xc043_efd4, MAKEUP_CLEAN), (0x2222_0002, 2), (0x21bb_b052, MAKEUP_CLEAN)];
        let all = with_live_state(&old, &live, &[], known_state);
        assert_eq!(all, [(0x1111_0001, 1), (0x2222_0002, 2), (0xb4b6_6455, MAKEUP_CLEAN), (0x21bb_b052, RUN)]);
        // A scene's own dirt stays on its outfit.
        let scene_outfit = vec![(0x3333_0003, 3), (0xb0b0_c1e7, MAKEUP_CLEAN), (0xfcc0_71c8, MAKEUP_CLEAN), (0x6ba7_5238, MAKEUP_CLEAN)];
        let scene = scene_pieces(&scene_outfit, known_state);
        assert_eq!(scene, [(0xb0b0_c1e7, MAKEUP_CLEAN), (0xfcc0_71c8, MAKEUP_CLEAN)]);
        let all = with_live_state(&scene_outfit, &live, &scene, known_state);
        assert_eq!(all, [(0x3333_0003, 3), (0xb4b6_6455, MAKEUP_CLEAN), (0x21bb_b052, RUN), (0xb0b0_c1e7, MAKEUP_CLEAN), (0xfcc0_71c8, MAKEUP_CLEAN)]);
        // No live states: no dirt at all.
        assert_eq!(with_live_state(&scene_outfit, &[], &[], known_state), [(0x3333_0003, 3)]);
        // A look holds the live state, or not.
        assert!(holds_live(&all, &live, known_state));
        assert!(!holds_live(&all, &[(0xb4b6_6455, MAKEUP_CLEAN)], known_state));
        assert!(!holds_live(&[(0x3333_0003, 3)], &live, known_state));
        assert!(holds_live(&[(0x3333_0003, 3), (0xb0b0_c1e7, 0)], &[], known_state));
        // The signature depends on content, not order.
        assert_eq!(signature(&[]), 0);
        assert_eq!(signature(&live), signature(&[live[1], live[0]]));
        assert_ne!(signature(&live), signature(&[(0xb4b6_6455, MAKEUP_CLEAN), (0x21bb_b052, MAKEUP_CLEAN)]));
    }

    fn zones(levels: [i32; 4]) -> Vec<Zone> {
        ZONE_TABLE.iter().zip(levels).map(|(z, l)| Zone { hash: z.0, level: l, when: 100 }).collect()
    }

    /// The mend: zones are raised only where below, then the pieces are taken out.
    #[test]
    fn a_mend_with_the_generic_level() {
        let outfits = vec![
            Outfit { key: 0xa9b3_5519, handle: 0x0001_0005, pieces: vec![(0x1234_5678, 1), (0xb0b0_c1e7, MAKEUP_CLEAN)] },
            Outfit { key: PERSON, handle: 0x0002_0007, pieces: vec![(0xb4b6_6455, MAKEUP_CLEAN), (0x21bb_b052, RUN), (0xfcc0_71c8, MAKEUP_CLEAN)] },
            Outfit { key: 0xa714_bf1a, handle: 0x0003_0009, pieces: vec![(0x0255_ebd6, MAKEUP_CLEAN), (0x2b13_d4be, RUN), (0x9920_ad2a, MAKEUP_CLEAN)] },
            Outfit { key: 0x5555_5555, handle: 0x0004_000b, pieces: vec![(0x7777_7777, 7)] },
        ];
        let p = plan(&zones([2, 4, 2, -1]), &outfits, known_state, zone_known);
        assert_eq!(
            p.steps,
            [
                Step::Raise { zone: 2, to: 5 },
                Step::Remove { key: 0xa9b3_5519, handle: 0x0001_0005, piece: 0xb0b0_c1e7, variant: MAKEUP_CLEAN },
                Step::Remove { key: PERSON, handle: 0x0002_0007, piece: 0xfcc0_71c8, variant: MAKEUP_CLEAN },
                Step::Remove { key: 0xa714_bf1a, handle: 0x0003_0009, piece: 0x0255_ebd6, variant: MAKEUP_CLEAN },
                Step::Remove { key: 0xa714_bf1a, handle: 0x0003_0009, piece: 0x2b13_d4be, variant: RUN },
                Step::Remove { key: 0xa714_bf1a, handle: 0x0003_0009, piece: 0x9920_ad2a, variant: MAKEUP_CLEAN },
            ]
        );
        assert!(p.said.contains(&"b0b0c1e7:44e21c90 in a9b35519: dirt of no level, as body level 3".to_string()));
        assert!(p.said.contains(&"fcc071c8:44e21c90 in 3db5f65a: dirt of no level, as head level 3, not hers, in her person".to_string()));
        assert!(p.said.contains(&"2b13d4be:a84f7441 in a714bf1a: make-up out of her person, taken out".to_string()));
        // Washed zones count as below.
        let one = vec![Outfit { key: 0xa9b3_5519, handle: 1, pieces: vec![(0xb0b0_c1e7, MAKEUP_CLEAN)] }];
        assert_eq!(plan(&zones([0, -1, 0, 0]), &one, known_state, zone_known).steps[0], Step::Raise { zone: 1, to: NO_LEVEL });
        // A piece of unknown zone is never taken out.
        let odd = vec![Outfit { key: 0xa9b3_5519, handle: 1, pieces: vec![(0x0bad_0001, 0)] }];
        let p = plan(&zones([0; 4]), &odd, |p| p == 0x0bad_0001, |_| None);
        assert!(p.steps.is_empty() && p.left.len() == 1);
        // A clean save: nothing.
        let clean = vec![Outfit { key: PERSON, handle: 1, pieces: vec![(0xb4b6_6455, MAKEUP_CLEAN), (0x21bb_b052, MAKEUP_CLEAN)] }];
        assert_eq!(plan(&zones([2, 0, 0, 0]), &clean, known_state, zone_known), Plan::default());
    }

    /// A later look at the same load takes out what came back without raising its zone again.
    #[test]
    fn dirt_is_given_back_once() {
        let out = |piece| Step::Remove { key: PERSON, handle: 1, piece, variant: MAKEUP_CLEAN };
        let steps = vec![Step::Raise { zone: 1, to: 3 }, Step::Raise { zone: 2, to: 3 }, out(0xb0b0_c1e7), out(0xfcc0_71c8)];
        assert_eq!(not_given_twice(steps.clone(), &[], zone_known), steps);
        assert_eq!(not_given_twice(steps.clone(), &[0xb0b0_c1e7], zone_known), [steps[1].clone(), steps[2].clone(), steps[3].clone()]);
        assert_eq!(not_given_twice(steps.clone(), &[0xb0b0_c1e7, 0xfcc0_71c8], zone_known), steps[2..]);
        assert!(stray(0xb0b0_c1e7, known_state) && !stray(0xb4b6_6455, known_state) && !stray(0x21bb_b052, known_state) && !stray(0x1234_5678, known_state));
    }

    /// The `state:` line.
    #[test]
    fn the_state_line() {
        let outfits = vec![Outfit { key: 0xa9b3_5519, handle: 1, pieces: vec![(0xb0b0_c1e7, MAKEUP_CLEAN)] }, Outfit { key: PERSON, handle: 2, pieces: vec![(0xb4b6_6455, 0)] }];
        assert_eq!(line(&zones([2, 2, 2, -1]), RUN, &outfits), "state: Lucia's dirt legs 2, body 2, head 2, fourth -1; make-up run; out of place: 1 (b0b0c1e7 in a9b35519)");
        assert_eq!(line(&zones([0; 4]), 0, &outfits[1..]), "state: Lucia's dirt legs 0, body 0, head 0, fourth 0; make-up clean; out of place: none");
    }

    /// Records and lists are read correctly (from the test's own memory).
    #[test]
    fn the_sheets_are_read() {
        let ids = [0x0100_0000u32, 0x072b_3ff4, 0x5000_0000, LUCIA, 0xf000_0000];
        let mut sheets = vec![0u8; ids.len() * PERSON_EACH];
        for (i, id) in ids.iter().enumerate() {
            sheets[i * PERSON_EACH..][..4].copy_from_slice(&id.to_le_bytes());
        }
        let lucia = 3 * PERSON_EACH;
        let pairs: Vec<u8> = [(0x1111_1111u32, 1u32), (0xb4b6_6455, MAKEUP_CLEAN), (0x21bb_b052, RUN)].iter().flat_map(|(p, v)| [p.to_le_bytes(), v.to_le_bytes()].concat()).collect();
        let mut lists = vec![0u8; 8 + 4 * 0x80];
        lists[4..8].copy_from_slice(&4u32.to_le_bytes());
        let list = 8 + 2 * 0x80;
        lists[list + 0x4c..][..4].copy_from_slice(&3u32.to_le_bytes());
        lists[list + 0x50..][..8].copy_from_slice(&(pairs.as_ptr() as u64).to_le_bytes());
        lists[list + 0x78..][..2].copy_from_slice(&7u16.to_le_bytes());
        let outfits: Vec<u8> = [[0xa9b3_5519u32, 0x0001_0001, 0, 0], [PERSON, 0x0007_0002, 0, 0]].iter().flatten().flat_map(|w| w.to_le_bytes()).collect();
        let sheets_at = sheets.as_ptr() as usize;
        sheets[lucia + OUTFITS..][..8].copy_from_slice(&(outfits.as_ptr() as u64).to_le_bytes());
        sheets[lucia + OUTFITS_N..][..2].copy_from_slice(&2u16.to_le_bytes());
        let mut people = [0u8; 16];
        people[..8].copy_from_slice(&(sheets_at as u64).to_le_bytes());
        people[8..10].copy_from_slice(&(ids.len() as u16).to_le_bytes());
        let people_at = people.as_ptr() as usize;
        for (i, id) in ids.iter().enumerate() {
            assert_eq!(sheet_of(people_at, *id), Some(sheets_at + i * PERSON_EACH), "{id:08x}");
        }
        assert_eq!(sheet_of(people_at, 0x0200_0000), None);
        assert_eq!(sheet_of(people_at, 0xffff_ffff), None);
        let lists_at = lists.as_ptr() as usize;
        let person = person_of(sheets_at + lucia, lists_at).unwrap();
        assert_eq!(person, [(0x1111_1111, 1), (0xb4b6_6455, MAKEUP_CLEAN), (0x21bb_b052, RUN)]);
        assert_eq!(person.into_iter().filter(|p| known_state(p.0)).collect::<Vec<_>>(), [(0xb4b6_6455, MAKEUP_CLEAN), (0x21bb_b052, RUN)]);
        // A reused list is left out.
        let all = outfits_of(sheets_at + lucia, lists_at);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].key, PERSON);
        lists[list + 0x78..][..2].copy_from_slice(&8u16.to_le_bytes());
        assert_eq!(person_of(sheets_at + lucia, lists_at), None);
        drop((sheets, lists, outfits, pairs, people));
    }

    /// The call's layout.
    #[test]
    fn the_calls_shape() {
        assert_eq!(std::mem::offset_of!(Call, args), 0);
        assert_eq!(std::mem::offset_of!(Call, answer), 8);
        assert_eq!(std::mem::offset_of!(Call, count), 0x10);
    }
}
