//! Mandy's own animations: a private copy of the game's movement group for Lucia, put on the
//! bodies that are to move as Mandy. The shared record is never changed.
//!
//! The hook runs on the game's worker threads, several at once: it takes no lock, allocates
//! nothing and writes no log. What it reads from the mod is mirrored in atomics.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use crate::hook::{self, Regs};
use crate::{mem, settings};

/// The call where the hook goes.
pub const SITE: usize = 0x0087_b145;
pub const TARGET: usize = 0x0087_b1a0;
pub const SITE_BYTES: [u8; 5] = [0xE8, 0x56, 0, 0, 0];

/// The groups' manager.
const GROUPS: usize = 0x09dc_5d28;
/// The slots' count and their map by name.
const SLOT_COUNT: usize = 0x0800_a26c;
const SLOT_BUCKETS: usize = 0x0800_a268;
const SLOT_MAP: usize = 0x0800_a270;
/// The sets of motions: count and table.
const SET_COUNT: usize = 0x0800_a25c;
const SETS: usize = 0x0800_a260;

/// A group's record and the fields read from it.
pub const GROUP_SIZE: usize = 0x220;
const NAME: usize = 0x8;
const TABLE_CAPACITY: usize = 0x48;
const TABLE_COUNT: usize = 0x4c;
const TABLE: usize = 0x50;
const DEFAULT_SET: usize = 0x58;
const DEFAULT_MOTION: usize = 0x68;
const RESOLVED: usize = 0x218;

/// The fields of the walking object that are read and written.
const OBJ_NAME: usize = 0x150;
const OBJ_GROUP: usize = 0x158;

pub const LUCIA: u32 = 0x2fe5_af54;

/// The slots, by the hash of their names.
pub const NORMAL: u32 = 0x4f48_5502;
pub const STAIRS: u32 = 0x12d8_587e;
pub const HEELS: u32 = 0xe4e4_3922;
pub const MOODS: [u32; 4] = [0xf4e1_cc96, 0xfca8_b763, 0x2be8_2a5d, 0x691f_7b59];
/// The slots for wading.
pub const WATER: [u32; 9] = [0x2006_b873, 0x545d_703e, 0x41bc_6015, 0xc05c_5dbc, 0xd430_5617, 0x3e0c_1907, 0xbe0a_92b3, 0xccb2_1c4e, 0xfaa5_5ba1];
/// The slots for stealth, injured, vault and cautious.
pub const EXTRA: [u32; 4] = [0x74a0_bcb7, 0x04d1_0dcc, 0x483b_a5c8, 0x391d_e9e0];

/// The indoor walk.
pub const IFM: u32 = 0xb99b_1878;

/// What a special slot gets in place of Lucia's own set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    /// Her walk.
    Walk,
    /// Her walk on heels.
    Heels,
    /// The indoor walk.
    Indoors,
}

/// "Her Special Walks": the slots filled and what each gets.
pub const SPECIAL: [(u32, Fill); 14] = [
    (0x4ac0_e569, Fill::Walk),    // conversation
    (0x79e7_c4cd, Fill::Walk),    // conversation_02
    (0x6f1d_af39, Fill::Walk),    // conversation_03
    (0xafd5_3e15, Fill::Walk),    // relaxed
    (0x8920_21a0, Fill::Walk),    // unenthused
    (0x7393_ae3e, Fill::Heels),   // sexy
    (0xa068_751f, Fill::Walk),    // legacy_ready
    (0x77aa_4d48, Fill::Walk),    // normal_buddy
    (0x7e91_fd57, Fill::Heels),   // normal_heels_buddy
    (0xb47b_0bcb, Fill::Walk),    // interaction_strafe
    (0x826d_2f42, Fill::Indoors), // ifm_high_heels
    (0xd589_b6d0, Fill::Indoors), // ifm_relaxed
    (0x416a_0d94, Fill::Indoors), // ifm_sexy
    (0xc75d_0cc1, Fill::Walk),    // unnamed
];

/// The walks Mandy can use, with their weights in the draw.
pub const STYLES: [(u32, u32); 14] = [
    (0x3c5c_31c6, 2), (0x513b_5bac, 2), (0x62f5_ff21, 2), (0x2ca0_9277, 2), (0x4062_b9fb, 2), (0x0861_c9fa, 2), (0x1a20_6d77, 2),
    (0xe3b5_00a1, 2), (0x7d00_4694, 1), (0xcf99_ebc6, 1), (0x99df_8052, 1), (0x43a5_45a3, 1), (0x8f29_dccb, 1), (0x9a67_f347, 1),
];

/// The game's hash of a name (one-at-a-time, lower case).
pub const fn joaat(s: &str) -> u32 {
    let b = s.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < b.len() {
        h = h.wrapping_add(b[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// How the game's memory is read: the real one, or a made-up one in the tests.
pub trait Peek {
    fn bytes(&self, at: usize, out: &mut [u8]) -> bool;
    fn u8(&self, at: usize) -> Option<u8> {
        let mut b = [0; 1];
        self.bytes(at, &mut b).then_some(b[0])
    }
    fn u16(&self, at: usize) -> Option<u16> {
        let mut b = [0; 2];
        self.bytes(at, &mut b).then(|| u16::from_le_bytes(b))
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let mut b = [0; 4];
        self.bytes(at, &mut b).then(|| u32::from_le_bytes(b))
    }
    fn u64(&self, at: usize) -> Option<u64> {
        let mut b = [0; 8];
        self.bytes(at, &mut b).then(|| u64::from_le_bytes(b))
    }
}

/// The game itself, by reads that fail instead of faulting.
pub struct Game;
impl Peek for Game {
    fn bytes(&self, at: usize, out: &mut [u8]) -> bool {
        mem::bytes(at, out)
    }
}

/// Why no copy is made: not yet (try again), or never (nothing is installed).
#[derive(Debug, PartialEq)]
pub enum NoCopy {
    NotYet(String),
    Wrong(String),
}

/// Looks a key up in one of the game's hash maps.
fn find_in_map(m: &impl Peek, buckets: u32, table: u64, bucket: usize, entry: usize, key: u32) -> Result<Option<usize>, String> {
    if buckets == 0 || buckets > 4096 || table < 0x1_0000 {
        return Err(format!("a map of {buckets} buckets at {table:#x}"));
    }
    let mut all = vec![0u8; buckets as usize * bucket];
    if !m.bytes(table as usize, &mut all) {
        return Err(format!("a map at {table:#x} that cannot be read"));
    }
    for b in 0..buckets as usize {
        let k = &all[b * bucket..][..bucket];
        for i in 0..16 {
            let at = 16 + entry * i;
            if k[i] & 0x80 == 0 && u32::from_le_bytes([k[at], k[at + 1], k[at + 2], k[at + 3]]) == key {
                return Ok(Some(table as usize + b * bucket + at));
            }
        }
    }
    Ok(None)
}

/// A group's record by its name.
fn group(m: &impl Peek, base: usize, name: u32) -> Result<usize, NoCopy> {
    let manager = m.u64(base + GROUPS).unwrap_or(0);
    if manager < 0x1_0000 {
        return Err(NoCopy::NotYet("the game's groups are not there yet".into()));
    }
    let manager = manager as usize;
    let (Some(buckets), Some(table)) = (m.u32(manager + 0x640), m.u64(manager + 0x648)) else {
        return Err(NoCopy::NotYet("the groups' map cannot be read yet".into()));
    };
    if buckets == 0 {
        return Err(NoCopy::NotYet("the groups' map is empty yet".into()));
    }
    let at = find_in_map(m, buckets, table, 0x110, 16, name).map_err(|e| NoCopy::Wrong(format!("groups: {e}")))?;
    let Some(at) = at else { return Err(NoCopy::NotYet(format!("no group {name:08x} yet"))) };
    let record = m.u64(at + 8).unwrap_or(0) as usize;
    if record < 0x1_0000 || m.u32(record + NAME) != Some(name) {
        return Err(NoCopy::Wrong(format!("the group {name:08x} is at {record:#x} and does not hold its name")));
    }
    if m.u8(record + RESOLVED) != Some(1) {
        return Err(NoCopy::NotYet(format!("the group {name:08x} is not made yet")));
    }
    Ok(record)
}

/// A slot's index in the groups' tables.
fn slot_index(m: &impl Peek, base: usize, slots: usize, name: u32) -> Result<u16, NoCopy> {
    let (Some(buckets), Some(table)) = (m.u32(base + SLOT_BUCKETS), m.u64(base + SLOT_MAP)) else {
        return Err(NoCopy::Wrong("the slots' map cannot be read".into()));
    };
    let at = find_in_map(m, buckets, table, 0x90, 8, name).map_err(|e| NoCopy::Wrong(format!("slots: {e}")))?;
    let Some(at) = at else { return Err(NoCopy::Wrong(format!("no slot {name:08x}"))) };
    match m.u16(at + 4) {
        Some(i) if (i as usize) < slots => Ok(i),
        i => Err(NoCopy::Wrong(format!("the slot {name:08x} has the index {i:?} of {slots}"))),
    }
}

/// A group's table, checked against the number of slots.
fn table_of(m: &impl Peek, record: usize, slots: usize) -> Result<usize, NoCopy> {
    let (count, capacity, table) = (m.u32(record + TABLE_COUNT), m.u32(record + TABLE_CAPACITY), m.u64(record + TABLE).unwrap_or(0));
    if count != Some(slots as u32) || capacity.is_none_or(|c| (c as usize) < slots) || table < 0x1_0000 {
        return Err(NoCopy::Wrong(format!("the group at {record:#x} has a table of {count:?} of {capacity:?} at {table:#x}, not of {slots}")));
    }
    Ok(table as usize)
}

/// The set a group gives a slot, checked to belong to that slot.
fn set_of(m: &impl Peek, sets: (usize, u32), table: usize, slot: (u32, u16)) -> Result<(u16, usize), String> {
    let (name, index) = slot;
    let value = m.u16(table + 2 * index as usize).ok_or("a table that cannot be read")?;
    if value == 0xffff || value as u32 >= sets.1 {
        return Err(format!("the slot {name:08x} gives the set {value:#x} of {}", sets.1));
    }
    let set = m.u64(sets.0 + 8 * value as usize).unwrap_or(0) as usize;
    if set < 0x1_0000 || m.u32(set + NAME) != Some(name) {
        return Err(format!("the set {value:#x} of the slot {name:08x} is not of it"));
    }
    Ok((value, set))
}

/// A group's walking sets and its default set and motion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walk {
    pub normal: u16,
    pub heels: u16,
    pub stairs: u16,
    pub default_set: u64,
    pub default_motion: u64,
}

/// A slot: its index, Lucia's set and Mandy's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub name: u32,
    pub index: u16,
    pub lucia: u16,
    pub mandy: u16,
}

/// A special slot: its index, Lucia's set, and what Mandy gets there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Special {
    pub name: u32,
    pub index: u16,
    pub lucia: u16,
    pub fill: Fill,
}

/// The special slots, or why they are left alone; without them the copy is still made.
#[derive(Debug, Clone, PartialEq)]
pub struct Specials {
    pub slots: [Special; 14],
    pub indoors: u16,
}

/// Everything read from the game for the copy.
#[derive(Debug, PartialEq)]
pub struct Plan {
    pub lucia: usize,
    pub slots: usize,
    /// The indexes of the three walking slots.
    pub walk_at: [u16; 3],
    pub lucia_walk: Walk,
    /// Mandy's walks, one per style.
    pub styles: [Walk; 14],
    pub moods: [Slot; 4],
    pub water: [Slot; 9],
    pub extra: [Slot; 4],
    pub special: Result<Specials, String>,
}

/// Reads and checks all that the copy needs. Anything unexpected: no plan.
pub fn plan(m: &impl Peek, base: usize) -> Result<Plan, NoCopy> {
    let lucia = group(m, base, LUCIA)?;
    let slots = m.u32(base + SLOT_COUNT).unwrap_or(0) as usize;
    if slots == 0 || slots > 4096 {
        return Err(NoCopy::Wrong(format!("{slots} slots")));
    }
    let sets = (m.u64(base + SETS).unwrap_or(0) as usize, m.u32(base + SET_COUNT).unwrap_or(0));
    if sets.0 < 0x1_0000 || sets.1 == 0 || sets.1 > 0x10000 {
        return Err(NoCopy::Wrong(format!("{} sets at {:#x}", sets.1, sets.0)));
    }
    let index = |name| slot_index(m, base, slots, name);
    let walk_at = [index(NORMAL)?, index(HEELS)?, index(STAIRS)?];
    let walk = |record: usize, who: &str| -> Result<Walk, NoCopy> {
        let table = table_of(m, record, slots)?;
        let wrong = |e: String| NoCopy::Wrong(format!("{who}: {e}"));
        let (normal, set) = set_of(m, sets, table, (NORMAL, walk_at[0])).map_err(wrong)?;
        let (heels, _) = set_of(m, sets, table, (HEELS, walk_at[1])).map_err(wrong)?;
        let (stairs, _) = set_of(m, sets, table, (STAIRS, walk_at[2])).map_err(wrong)?;
        let default_set = m.u64(record + DEFAULT_SET).unwrap_or(0);
        if default_set != set as u64 {
            return Err(NoCopy::Wrong(format!("{who}: the default set {default_set:#x} is not Normal's {set:#x}")));
        }
        let default_motion = m.u64(record + DEFAULT_MOTION).ok_or_else(|| NoCopy::Wrong(format!("{who}: no default motion")))?;
        Ok(Walk { normal, heels, stairs, default_set, default_motion })
    };
    let lucia_walk = walk(lucia, "lucia")?;
    let mut styles = [lucia_walk; 14];
    let mut donor = 0;
    for (i, (name, _)) in STYLES.iter().enumerate() {
        let record = group(m, base, *name)?;
        styles[i] = walk(record, &format!("walk {:02}", i + 1))?;
        if i == 0 {
            donor = record;
        }
    }
    // The moods, the water and the extra slots.
    let (lucia_table, donor_table) = (table_of(m, lucia, slots)?, table_of(m, donor, slots)?);
    let slot = |name: u32| -> Result<Slot, NoCopy> {
        let at = index(name)?;
        let (lucia, _) = set_of(m, sets, lucia_table, (name, at)).map_err(|e| NoCopy::Wrong(format!("lucia: {e}")))?;
        let (mandy, _) = set_of(m, sets, donor_table, (name, at)).map_err(|e| NoCopy::Wrong(format!("walk 01: {e}")))?;
        Ok(Slot { name, index: at, lucia, mandy })
    };
    let mut moods = [Slot { name: 0, index: 0, lucia: 0, mandy: 0 }; 4];
    let mut water = [moods[0]; 9];
    let mut extra = [moods[0]; 4];
    for (out, names) in [(&mut moods[..], &MOODS[..]), (&mut water[..], &WATER[..]), (&mut extra[..], &EXTRA[..])] {
        for (o, n) in out.iter_mut().zip(names) {
            *o = slot(*n)?;
        }
    }
    // The special slots, read apart so that a failure here does not stop the rest.
    let special = (|| -> Result<Specials, String> {
        let at = |name| slot_index(m, base, slots, name).map_err(|(NoCopy::NotYet(e) | NoCopy::Wrong(e))| e);
        let (indoors, _) = set_of(m, sets, donor_table, (IFM, at(IFM)?)).map_err(|e| format!("walk 01: {e}"))?;
        let mut out = [Special { name: 0, index: 0, lucia: 0, fill: Fill::Walk }; 14];
        for (o, (name, fill)) in out.iter_mut().zip(SPECIAL) {
            let index = at(name)?;
            let (lucia, _) = set_of(m, sets, lucia_table, (name, index)).map_err(|e| format!("lucia: {e}"))?;
            *o = Special { name, index, lucia, fill };
        }
        Ok(Specials { slots: out, indoors })
    })();
    Ok(Plan { lucia, slots, walk_at, lucia_walk, styles, moods, water, extra, special })
}

/// Which groups of slots are Mandy's.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Switches {
    pub walk: bool,
    pub moods: bool,
    pub water: bool,
    pub extra: bool,
    /// Her Special Walks: only together with her walk.
    pub special: bool,
}

/// What the copy is to hold: (index, set) for every slot looked after, and the default set and
/// motion. `style` is 1 to 14.
pub fn wanted(plan: &Plan, sw: Switches, style: usize) -> (Vec<(u16, u16)>, u64, u64) {
    let walk = if sw.walk { plan.styles[style.clamp(1, 14) - 1] } else { plan.lucia_walk };
    let mut all = vec![(plan.walk_at[0], walk.normal), (plan.walk_at[1], walk.heels), (plan.walk_at[2], walk.stairs)];
    for (on, slots) in [(sw.moods, &plan.moods[..]), (sw.water, &plan.water[..]), (sw.extra, &plan.extra[..])] {
        all.extend(slots.iter().map(|s| (s.index, if on { s.mandy } else { s.lucia })));
    }
    if let Ok(sp) = &plan.special {
        let on = sw.special && sw.walk;
        all.extend(sp.slots.iter().map(|s| {
            let mandy = match s.fill {
                Fill::Walk => walk.normal,
                Fill::Heels => walk.heels,
                Fill::Indoors => sp.indoors,
            };
            (s.index, if on { mandy } else { s.lucia })
        }));
    }
    (all, walk.default_set, walk.default_motion)
}

/// A copy of Lucia's record and table in memory of ours, never freed. Returns the copy's
/// address and its table's.
pub fn make_copy(record: &[u8; GROUP_SIZE], table: &[u8]) -> Option<(usize, usize)> {
    let size = (GROUP_SIZE + table.len() + 0xfff) & !0xfff;
    // SAFETY: a fresh allocation, never freed: bodies may hold the copy as long as the game runs.
    let at = unsafe { VirtualAlloc(std::ptr::null::<c_void>(), size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    if at == 0 {
        return None;
    }
    let table_at = at + GROUP_SIZE;
    // SAFETY: our allocation, big enough for both.
    unsafe {
        std::ptr::copy_nonoverlapping(record.as_ptr(), at as *mut u8, GROUP_SIZE);
        std::ptr::copy_nonoverlapping(table.as_ptr(), table_at as *mut u8, table.len());
        ((at + TABLE) as *mut u64).write(table_at as u64);
        ((at + TABLE_CAPACITY) as *mut u32).write((table.len() / 2) as u32);
        ((at + TABLE_COUNT) as *mut u32).write((table.len() / 2) as u32);
    }
    Some((at, table_at))
}

/// Writes `wanted` into the copy, one atomic write per value (bodies read it meanwhile).
/// Returns whether anything changed.
///
/// # Safety
/// `copy` and `table` must be a copy made by [`make_copy`], with every index below its count.
pub unsafe fn apply(copy: usize, table: usize, slots: usize, writes: &[(u16, u16)], default_set: u64, default_motion: u64) -> bool {
    let mut changed = false;
    for &(i, v) in writes {
        if (i as usize) >= slots {
            continue;
        }
        let at = unsafe { &*((table + 2 * i as usize) as *const AtomicU16) };
        if at.load(Relaxed) != v {
            at.store(v, Release);
            changed = true;
        }
    }
    // The default set first: order matters.
    for (off, v) in [(DEFAULT_SET, default_set), (DEFAULT_MOTION, default_motion)] {
        let at = unsafe { &*((copy + off) as *const AtomicU64) };
        if at.load(Relaxed) != v {
            at.store(v, Release);
            changed = true;
        }
    }
    changed
}

// What the hook reads. Written by the mod's thread only.
static COPY: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static MANDY_RECORD: AtomicU64 = AtomicU64::new(0);
/// Lucia's stand-ins (`wears::STAND_INS`), mirrored for the hook.
static STAND_INS: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
/// How often the hook put the copy on a body, and took it off.
static PUT: AtomicU64 = AtomicU64::new(0);
static TAKEN: AtomicU64 = AtomicU64::new(0);

/// Mirrors Lucia's stand-ins for the hook when they change.
pub fn stand_ins(lead: usize, all: &[u64]) {
    if lead != 0 {
        return;
    }
    let last = &all[all.len().saturating_sub(STAND_INS.len())..];
    for (i, m) in STAND_INS.iter().enumerate() {
        m.store(last.get(i).copied().unwrap_or(0), Relaxed);
    }
}

fn stood_in(ped: u64) -> bool {
    STAND_INS.iter().any(|m| m.load(Relaxed) == ped)
}

fn plausible(p: u64) -> bool {
    (0x1_0000..0x8000_0000_0000).contains(&p) && p & 7 == 0
}

/// The hook's choice for a walking object: the record to put, if any. `copy` must not be 0.
pub fn decide(name: u32, current: u64, copy: u64, as_mandy: impl FnOnce() -> bool) -> Option<u64> {
    if name != LUCIA {
        return (current == copy).then_some(0);
    }
    match (as_mandy(), current == copy) {
        (true, false) => Some(copy),
        (false, true) => Some(0),
        _ => None,
    }
}

/// Runs on the game's worker threads: no lock, no allocation, no log, no system call.
unsafe extern "C" fn walk_group(regs: *mut Regs) {
    let copy = COPY.load(Acquire) as u64;
    let obj = unsafe { (*regs).rcx };
    if copy == 0 || !plausible(obj) {
        return;
    }
    let obj = obj as usize;
    // SAFETY: the game's own walking object, which it passes to read these fields.
    let (name, current) = unsafe { (std::ptr::read_volatile((obj + OBJ_NAME) as *const u32), std::ptr::read_volatile((obj + OBJ_GROUP) as *const u64)) };
    let as_mandy = || {
        if !ACTIVE.load(Relaxed) {
            return false;
        }
        // SAFETY: the object's ped and model record, both alive while the game updates it.
        let ped = unsafe { std::ptr::read_volatile(obj as *const u64) };
        plausible(ped) && unsafe { std::ptr::read_volatile((ped as usize + 0x20) as *const u64) } == MANDY_RECORD.load(Relaxed) && !stood_in(ped)
    };
    if let Some(new) = decide(name, current, copy, as_mandy) {
        // SAFETY: as above; the game writes this field itself.
        unsafe { std::ptr::write_volatile((obj + OBJ_GROUP) as *mut u64, new) };
        let count = if new == 0 { &TAKEN } else { &PUT };
        count.fetch_add(1, Relaxed);
    }
}

/// The walk drawn for a ped from its seed: 1 to 14.
pub fn drawn(seed: u16) -> usize {
    let total: u32 = STYLES.iter().map(|s| s.1).sum();
    let roll = u32::from(seed) % total;
    let mut sum = 0;
    for (i, (_, w)) in STYLES.iter().enumerate() {
        sum += w;
        if sum > roll {
            return i + 1;
        }
    }
    1
}

/// The animations' state, on the mod's thread.
struct State {
    base: usize,
    plan: Option<Plan>,
    copy: (usize, usize),
    /// Why there is no copy.
    no_copy: Option<NoCopy>,
    tried: Option<Instant>,
    hooked: Option<Result<(), String>>,
    said: Option<Instant>,
    lines: [String; 5],
    /// The player's slots, logged only on change (`SlotLog`).
    slots: SlotLog,
}

/// The slots the player's walking object asked for and had in use.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Seen {
    pub asked: std::collections::BTreeSet<u32>,
    pub used: std::collections::BTreeSet<u32>,
}

impl Seen {
    pub fn is_empty(&self) -> bool {
        self.asked.is_empty() && self.used.is_empty()
    }

    /// The log line for the slots seen, if they differ from `last`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn line(&self, last: &Seen) -> Option<String> {
        if self.is_empty() || self == last {
            return None;
        }
        let names = |all: &std::collections::BTreeSet<u32>| {
            let mut v: Vec<String> = all.iter().map(|h| slot_name(*h)).collect();
            v.sort_by_key(|n| n.to_ascii_lowercase());
            if v.is_empty() { "none".to_string() } else { v.join(", ") }
        };
        Some(format!("anim: slots this second: asked {}; in use {}", names(&self.asked), names(&self.used)))
    }
}

/// Log of the player's slots, written only when a set has held for `SlotLog::HOLD` steps, so
/// that flicker does not fill the log.
#[derive(Debug, Default)]
pub struct SlotLog {
    said: Seen,
    pending: Seen,
    held: u8,
    brief: std::collections::BTreeSet<u32>,
}

impl SlotLog {
    /// Steps (of 100 ms) a set must hold to be written.
    pub const HOLD: u8 = 5;

    /// One step: the line to write, if any.
    pub fn step(&mut self, now: Seen) -> Option<String> {
        if now.is_empty() {
            return None;
        }
        if now == self.pending {
            self.held = self.held.saturating_add(1);
        } else {
            if self.held < Self::HOLD && self.pending != self.said {
                // What came and went since the last line.
                let known = |h: &u32| now.asked.contains(h) || now.used.contains(h) || self.said.asked.contains(h) || self.said.used.contains(h);
                self.brief.extend(self.pending.asked.iter().chain(&self.pending.used).filter(|h| !known(h)));
            }
            self.pending = now;
            self.held = 1;
        }
        if self.held != Self::HOLD {
            return None;
        }
        if self.pending == self.said {
            // Back to what was written: nothing to report.
            self.brief.clear();
            return None;
        }
        self.said = self.pending.clone();
        let names = |all: &std::collections::BTreeSet<u32>| {
            let mut v: Vec<String> = all.iter().map(|h| slot_name(*h)).collect();
            v.sort_by_key(|n| n.to_ascii_lowercase());
            if v.is_empty() { "none".to_string() } else { v.join(", ") }
        };
        let brief = std::mem::take(&mut self.brief);
        Some(format!(
            "anim: slots now: asked {}; in use {}{}",
            names(&self.said.asked),
            names(&self.said.used),
            if brief.is_empty() { String::new() } else { format!(" (briefly before: {})", names(&brief)) }
        ))
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The walk in use (1 to 14; 0: none yet), for the menu.
static IN_USE: AtomicU32 = AtomicU32::new(0);

/// Called once the mod's hooks are placed.
pub fn start(base: usize) {
    if let Ok(mut s) = STATE.lock() {
        *s = Some(State { base, plan: None, copy: (0, 0), no_copy: None, tried: None, hooked: None, said: None, lines: Default::default(), slots: SlotLog::default() });
    }
}

/// Whether Mandy's own gestures are wanted. Currently never (`settings::anim_gestures`).
pub fn gestures_own() -> bool {
    settings::anim_own() && settings::anim_gestures() && !settings::restore()
}

/// Called ten times a second from the mod's thread.
pub fn step() {
    let Ok(mut guard) = STATE.lock() else { return };
    let Some(s) = guard.as_mut() else { return };
    let record = crate::wears::mandy_record() as u64;
    MANDY_RECORD.store(record, Relaxed);
    let own = settings::anim_own() && !settings::restore() && record != 0;
    // The copy is made once; until the game is ready it is tried again every second.
    if s.plan.is_none() && !matches!(s.no_copy, Some(NoCopy::Wrong(_))) && s.tried.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
        s.tried = Some(Instant::now());
        match plan(&Game, s.base).and_then(|p| copy_of(&p).map(|c| (p, c))) {
            Ok((p, c)) => {
                s.copy = c;
                s.plan = Some(p);
                s.no_copy = None;
            }
            Err(e) => s.no_copy = Some(e),
        }
    }
    let style = match settings::anim_walk_style() {
        0 => auto_style(),
        n => n,
    };
    let sw = Switches { walk: settings::anim_walk(), moods: settings::anim_moods(), water: settings::anim_water(), extra: settings::anim_extra(), special: settings::anim_special() };
    if let Some(p) = &s.plan {
        let (writes, set, motion) = wanted(p, sw, style);
        // SAFETY: the copy made above, and indexes read below its count.
        unsafe { apply(s.copy.0, s.copy.1, p.slots, &writes, set, motion) };
        if COPY.load(Relaxed) == 0 {
            COPY.store(s.copy.0, Release);
        }
        IN_USE.store(style as u32, Relaxed);
    }
    ACTIVE.store(own, Relaxed);
    // The hook is placed only once it is wanted.
    if own && s.plan.is_some() && s.hooked.is_none() {
        let done = hook::redirect_call(s.base + SITE, s.base + TARGET, walk_group, false, "Mandy's own walk group").and_then(|p| {
            if p.expected != SITE_BYTES {
                return Err(format!("the call at game+{SITE:#x} is {:02x?}", p.expected));
            }
            hook::write_live(&[p])
        });
        crate::log(&match &done {
            Ok(()) => format!("anim: the hook at game+{SITE:#x} is placed"),
            Err(e) => format!("anim: the hook at game+{SITE:#x} was NOT placed, Mandy moves as Lucia: {e}"),
        });
        s.hooked = Some(done);
    }
    if let Some((before, after)) = crate::wears::gestures_own(gestures_own()) {
        crate::log(&format!("anim: gestures: the word +0x110 of Mandy's record is {after:08x} now ({before:08x} before): {}", if after == 0xc6dc_e8b5 { "Mandy's own" } else { "Lucia's" }));
    }
    // The switches as told to the menu.
    let bits = 64 | [settings::anim_own(), sw.walk, sw.moods, sw.water, sw.extra, settings::anim_gestures()].iter().enumerate().fold(0, |b, (i, on)| b | u32::from(*on) << i) | u32::from(sw.special) << 7;
    crate::tile::anim_board(bits, settings::anim_walk_style() as u32, if s.plan.is_some() { style as u32 } else { 0 });
    // The player's slots, logged on change.
    let mut seen = Seen::default();
    if let Some(obj) = player_walk(s.base) {
        let set_name = |off: usize| mem::u64(obj + off).filter(|a| plausible(*a)).and_then(|a| mem::u32(a as usize + NAME));
        if let Some(n) = set_name(0x168) {
            seen.asked.insert(n);
        }
        if let Some(n) = set_name(0x180) {
            seen.used.insert(n);
        }
    }
    if let Some(line) = s.slots.step(seen) {
        crate::log(&line);
    }
    if s.said.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
        s.said = Some(Instant::now());
        let lines = lines_now(s, own, sw, style);
        for (i, line) in lines.into_iter().enumerate() {
            if line != s.lines[i] {
                crate::log(&line);
                s.lines[i] = line;
            }
        }
    }
}

/// Reads Lucia's record and table and makes the copy.
fn copy_of(p: &Plan) -> Result<(usize, usize), NoCopy> {
    let mut record = [0u8; GROUP_SIZE];
    let table = Game.u64(p.lucia + TABLE).unwrap_or(0) as usize;
    let mut slots = vec![0u8; p.slots * 2];
    if !mem::bytes(p.lucia, &mut record) || !mem::bytes(table, &mut slots) {
        return Err(NoCopy::Wrong("lucia's record cannot be read whole".into()));
    }
    make_copy(&record, &slots).ok_or_else(|| NoCopy::Wrong("no memory for the copy".into()))
}

/// The walk drawn for the player on Mandy's model; the last one while the player is someone else.
fn auto_style() -> usize {
    static LAST: AtomicUsize = AtomicUsize::new(1);
    let player = crate::wears::player();
    let record = MANDY_RECORD.load(Relaxed);
    if player >= 0x1_0000 && record != 0 && mem::u64(player as usize + 0x20) == Some(record) {
        if let Some(seed) = Game.u16(player as usize + 0xf8) {
            LAST.store(drawn(seed), Relaxed);
        }
    }
    LAST.load(Relaxed)
}

/// A slot's name if known, else its hash.
fn slot_name(h: u32) -> String {
    crate::slotnames::name(h).map_or(format!("{h:08x}"), str::to_string)
}

/// The log's lines of the current state.
fn lines_now(s: &State, own: bool, sw: Switches, style: usize) -> [String; 5] {
    let onoff = |b: bool| if b { "ON" } else { "OFF" };
    let copy = match (&s.plan, &s.no_copy) {
        (Some(p), _) => format!("anim: the copy of the group lucia is made at {:#x} (lucia's at {:#x}, {} slots); {}", s.copy.0, p.lucia, p.slots, match &s.hooked {
            None => "the hook is not placed (not wanted yet)".to_string(),
            Some(Ok(())) => "the hook is placed".to_string(),
            Some(Err(e)) => format!("the hook is NOT placed: {e}"),
        }),
        (None, Some(NoCopy::Wrong(e))) => format!("anim: NO copy of the group lucia, nothing installed: {e}"),
        (None, Some(NoCopy::NotYet(e))) => format!("anim: no copy of the group lucia yet: {e}"),
        (None, None) => "anim: no copy of the group lucia yet".to_string(),
    };
    let chosen = match settings::anim_walk_style() {
        0 => format!("auto ({style:02})"),
        n => format!("{n:02}"),
    };
    let switches = format!(
        "anim: switches: own animations {} (in use: {}), walk {} style {chosen}, moods {}, water {}, stealth/injured/vault/cautious {}, special walks {}{}",
        onoff(settings::anim_own()),
        onoff(own),
        onoff(sw.walk),
        onoff(sw.moods),
        onoff(sw.water),
        onoff(sw.extra),
        onoff(sw.special),
        if sw.special && !sw.walk { " (but they need the walk)" } else { "" },
    );
    let slots = match &s.plan {
        Some(p) => {
            let table = s.copy.1;
            let now = |i: u16| Game.u16(table + 2 * i as usize).unwrap_or(0xffff);
            let who = |v: u16, lucia: u16| if v == lucia { "Lucia".to_string() } else { format!("Mandy {v:#x}") };
            let mut all = vec![
                format!("Normal {}", who(now(p.walk_at[0]), p.lucia_walk.normal)),
                format!("normal_heels {}", who(now(p.walk_at[1]), p.lucia_walk.heels)),
                format!("stairs {}", who(now(p.walk_at[2]), p.lucia_walk.stairs)),
            ];
            for sl in p.moods.iter().chain(&p.water).chain(&p.extra) {
                all.push(format!("{} {}", slot_name(sl.name), who(now(sl.index), sl.lucia)));
            }
            match &p.special {
                Ok(sp) => all.extend(sp.slots.iter().map(|sl| format!("{} {}", slot_name(sl.name), who(now(sl.index), sl.lucia)))),
                Err(e) => all.push(format!("the special walks NOT available, Lucia's stay: {e}")),
            }
            let default = Game.u64(s.copy.0 + DEFAULT_SET).unwrap_or(0);
            format!("anim: the copy's slots: {}; default set {}", all.join(", "), if default == p.lucia_walk.default_set { "Lucia's" } else { "Mandy's" })
        }
        None => "anim: the copy's slots: none".to_string(),
    };
    let hook = format!("anim: the hook put the copy on a body {} times and took it off {} times", PUT.load(Relaxed), TAKEN.load(Relaxed));
    let player = match player_walk(s.base) {
        Some(obj) => {
            let name = mem::u32(obj + OBJ_NAME).unwrap_or(0);
            let group = mem::u64(obj + OBJ_GROUP).unwrap_or(0);
            format!(
                "anim: player: group {name:08x}{}, record {}",
                if name == LUCIA { " (lucia)" } else { "" },
                if group == 0 { "none".to_string() } else if group == s.copy.0 as u64 && group != 0 { "THE COPY".to_string() } else { format!("the game's own ({group:#x})") },
            )
        }
        None => "anim: player: no walking object found".to_string(),
    };
    [copy, switches, slots, hook, player]
}

/// The player's walking object, checked to be the player's.
fn player_walk(base: usize) -> Option<usize> {
    let ped = crate::wears::player();
    if ped < 0x1_0000 {
        return None;
    }
    let id = mem::u32(ped as usize + 0x9c)?;
    if id & 0x3e_0000 != 0x6_0000 {
        return None;
    }
    let stride = mem::u32(base + 0x0abb_eecc)? as usize;
    let list = mem::u64(base + 0x0abb_eed8)? as usize;
    let slot = Game.u16(list + 2 * ((id as usize & 0x1_ffff) * stride + 0x2c))?;
    if slot == 0xffff {
        return None;
    }
    let pool = mem::u64(base + 0x0abb_eee8)? as usize;
    let obj = slot as usize * mem::u64(pool + 0x2c8)? as usize + mem::u64(pool + 0x2c0)? as usize + 0x1fd0;
    (mem::u64(obj) == Some(ped)).then_some(obj)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made-up memory.
    #[derive(Default)]
    struct Fake(Vec<(usize, Vec<u8>)>);
    impl Peek for Fake {
        fn bytes(&self, at: usize, out: &mut [u8]) -> bool {
            self.0.iter().find(|(a, b)| at >= *a && at + out.len() <= a + b.len()).is_some_and(|(a, b)| {
                out.copy_from_slice(&b[at - a..][..out.len()]);
                true
            })
        }
    }
    impl Fake {
        fn put(&mut self, at: usize, bytes: Vec<u8>) {
            self.0.push((at, bytes));
        }
        fn poke(&mut self, at: usize, bytes: &[u8]) {
            let (a, b) = self.0.iter_mut().find(|(a, b)| at >= *a && at + bytes.len() <= *a + b.len()).unwrap();
            b[at - *a..][..bytes.len()].copy_from_slice(bytes);
        }
    }

    const BASE: usize = 0x1_4000_0000;
    const SLOTS: usize = 64;

    /// The slots in the fake game, each at its own index.
    fn all_slots() -> Vec<u32> {
        let mut all = vec![NORMAL, HEELS, STAIRS];
        all.extend(MOODS);
        all.extend(WATER);
        all.extend(EXTRA);
        all.push(IFM);
        all.extend(SPECIAL.map(|s| s.0));
        all
    }

    /// Where the special slots are in `all_slots`.
    fn is_special(i: usize) -> bool {
        i >= 3 + 4 + 9 + 4 + 1
    }

    /// A fake game with the groups the plan needs.
    fn game() -> Fake {
        let mut f = Fake::default();
        let mut globals = vec![0u8; 0x0a00_0000 - 0x0800_0000];
        let mut g = |at: usize, v: &[u8]| globals[at - 0x0800_0000..][..v.len()].copy_from_slice(v);
        let slots = all_slots();
        g(SLOT_COUNT, &(SLOTS as u32).to_le_bytes());
        g(SLOT_BUCKETS, &1u32.to_le_bytes());
        g(SLOT_MAP, &0x5000_0000u64.to_le_bytes());
        g(SET_COUNT, &1000u32.to_le_bytes());
        g(SETS, &0x5100_0000u64.to_le_bytes());
        g(GROUPS, &0x5200_0000u64.to_le_bytes());
        f.put(BASE + 0x0800_0000, globals);
        // The slots' map.
        let mut map = vec![0x80u8; 4 * 0x90];
        let buckets = slots.len().div_ceil(16);
        for (i, s) in slots.iter().enumerate() {
            let (b, k) = (i / 16, i % 16);
            map[b * 0x90 + k] = (s & 0x7f) as u8;
            map[b * 0x90 + 16 + 8 * k..][..4].copy_from_slice(&s.to_le_bytes());
            map[b * 0x90 + 20 + 8 * k..][..2].copy_from_slice(&(5 + i as u16).to_le_bytes());
        }
        f.put(0x5000_0000, map);
        f.poke(BASE + SLOT_BUCKETS, &(buckets as u32).to_le_bytes());
        // The sets, each holding the name of its slot.
        let mut sets = vec![0u8; 8 * 1000];
        let mut set_bodies = vec![0u8; 0x10 * 1000];
        let name_of = |v: usize| -> u32 {
            match v {
                100..=199 => slots.get(v - 100).copied().unwrap_or(0),
                200..=214 => NORMAL,
                300..=399 => slots.get(v - 300).copied().unwrap_or(0),
                _ => 0,
            }
        };
        for v in 0..1000 {
            sets[8 * v..][..8].copy_from_slice(&(0x5300_0000u64 + 0x10 * v as u64).to_le_bytes());
            set_bodies[0x10 * v + 8..][..4].copy_from_slice(&name_of(v).to_le_bytes());
        }
        f.put(0x5100_0000, sets);
        f.put(0x5300_0000, set_bodies);
        // The groups, by name.
        let mut names = vec![LUCIA];
        names.extend(STYLES.iter().map(|s| s.0));
        let mut gmap = vec![0x80u8; 2 * 0x110];
        let mut manager = vec![0u8; 0x650];
        manager[0x640..0x644].copy_from_slice(&2u32.to_le_bytes());
        manager[0x648..0x650].copy_from_slice(&0x5400_0000u64.to_le_bytes());
        f.put(0x5200_0000, manager);
        for (n, name) in names.iter().enumerate() {
            let (b, k) = ((n + 3) / 16, (n + 3) % 16);
            let record = 0x5500_0000 + 0x1000 * n;
            gmap[b * 0x110 + k] = 1;
            gmap[b * 0x110 + 16 + 16 * k..][..4].copy_from_slice(&name.to_le_bytes());
            gmap[b * 0x110 + 24 + 16 * k..][..8].copy_from_slice(&(record as u64).to_le_bytes());
            let mut r = vec![0u8; GROUP_SIZE];
            let table = record + 0x800;
            let set = |v: usize| 0x5300_0000u64 + 0x10 * v as u64;
            r[NAME..][..4].copy_from_slice(&name.to_le_bytes());
            r[TABLE_CAPACITY..][..4].copy_from_slice(&(SLOTS as u32).to_le_bytes());
            r[TABLE_COUNT..][..4].copy_from_slice(&(SLOTS as u32).to_le_bytes());
            r[TABLE..][..8].copy_from_slice(&(table as u64).to_le_bytes());
            r[RESOLVED] = 1;
            let mut t = vec![0xffu8; SLOTS * 2];
            for (i, _) in slots.iter().enumerate() {
                let v = match (n, i) {
                    (0, _) => 100 + i,
                    (_, 0) => 200 + n,
                    _ if is_special(i) => 0xffff,
                    _ => 300 + i,
                };
                t[2 * (5 + i)..][..2].copy_from_slice(&(v as u16).to_le_bytes());
            }
            let normal = if n == 0 { 100 } else { 200 + n };
            r[DEFAULT_SET..][..8].copy_from_slice(&set(normal).to_le_bytes());
            r[DEFAULT_MOTION..][..8].copy_from_slice(&(0x7700_0000u64 + n as u64).to_le_bytes());
            f.put(record, r);
            f.put(table, t);
        }
        f.put(0x5400_0000, gmap);
        f
    }

    #[test]
    fn the_names_are_the_games() {
        assert_eq!(joaat("Normal"), NORMAL);
        assert_eq!(joaat("stairs"), STAIRS);
        assert_eq!(joaat("normal_heels"), HEELS);
        assert_eq!(MOODS, ["casual", "excited", "brave", "on_edge"].map(joaat));
        assert_eq!(EXTRA, ["stealth", "injured_generic", "vault_exit_stop", "cautious"].map(joaat));
        assert_eq!(IFM, joaat("ifm"));
        let named = ["conversation", "conversation_02", "conversation_03", "relaxed", "unenthused", "sexy", "legacy_ready", "normal_buddy", "normal_heels_buddy", "interaction_strafe", "ifm_high_heels", "ifm_relaxed", "ifm_sexy"];
        assert_eq!(SPECIAL[..13].iter().map(|s| s.0).collect::<Vec<_>>(), named.map(joaat));
        assert_eq!(SPECIAL[13].0, 0xc75d_0cc1);
        assert!(SPECIAL.iter().all(|s| s.0 != 0x78f4_beef && s.0 != joaat("ready")));
        let fills = |f: Fill| SPECIAL.iter().filter(|s| s.1 == f).count();
        assert_eq!((fills(Fill::Walk), fills(Fill::Heels), fills(Fill::Indoors)), (9, 2, 3));
        assert_eq!(joaat("lucia"), LUCIA);
        for (i, s) in STYLES[..8].iter().enumerate() {
            assert_eq!(joaat(&format!("ambient_female_{:02}", i + 1)), s.0);
        }
        assert_eq!(STYLES.iter().map(|s| s.1).sum::<u32>(), 22);
    }

    #[test]
    fn the_plan_of_a_game_as_read() {
        let f = game();
        let p = plan(&f, BASE).unwrap();
        assert_eq!(p.lucia, 0x5500_0000);
        assert_eq!(p.walk_at, [5, 6, 7]);
        assert_eq!(p.lucia_walk, Walk { normal: 100, heels: 101, stairs: 102, default_set: 0x5300_0000 + 0x10 * 100, default_motion: 0x7700_0000 });
        assert_eq!(p.styles[2].normal, 203);
        assert_eq!(p.styles[2].heels, 301);
        assert_eq!(p.styles[2].default_motion, 0x7700_0003);
        assert_eq!(p.moods[0], Slot { name: MOODS[0], index: 8, lucia: 103, mandy: 303 });
        assert_eq!(p.extra[2].index as usize, 5 + 18);
        assert_eq!(p.extra[3], Slot { name: EXTRA[3], index: 5 + 19, lucia: 119, mandy: 319 });
    }

    #[test]
    fn nothing_when_a_thing_is_not_as_expected() {
        // Not there yet: tried again later.
        let mut f = game();
        f.poke(BASE + GROUPS, &0u64.to_le_bytes());
        assert!(matches!(plan(&f, BASE), Err(NoCopy::NotYet(_))));
        let mut f = game();
        f.poke(0x5500_0000 + RESOLVED, &[0]);
        assert!(matches!(plan(&f, BASE), Err(NoCopy::NotYet(_))));
        // A wrong table: never.
        let mut f = game();
        f.poke(0x5500_0000 + TABLE_COUNT, &7u32.to_le_bytes());
        assert!(matches!(plan(&f, BASE), Err(NoCopy::Wrong(_))));
        // A missing slot, a set out of range or of another slot, a wrong default set.
        for (at, v) in [(0x5500_0800 + 2 * 9, 0xffffu16), (0x5500_0800 + 2 * 9, 5000), (0x5500_0800 + 2 * 9, 100)] {
            let mut f = game();
            f.poke(at, &v.to_le_bytes());
            assert!(matches!(plan(&f, BASE), Err(NoCopy::Wrong(_))), "{at:#x} {v}");
        }
        let mut f = game();
        f.poke(0x5500_3000 + DEFAULT_SET, &1u64.to_le_bytes());
        assert!(matches!(plan(&f, BASE), Err(NoCopy::Wrong(_))));
        // A slot index beyond the tables.
        let mut f = game();
        f.poke(0x5000_0000 + 20, &(SLOTS as u16).to_le_bytes());
        assert!(matches!(plan(&f, BASE), Err(NoCopy::Wrong(_))));
        // A record without its own name.
        let mut f = game();
        f.poke(0x5500_2000 + NAME, &0u32.to_le_bytes());
        assert!(matches!(plan(&f, BASE), Err(NoCopy::Wrong(_))));
    }

    #[test]
    fn the_copy_and_its_slots() {
        let f = game();
        let p = plan(&f, BASE).unwrap();
        let mut record = [0u8; GROUP_SIZE];
        assert!(f.bytes(p.lucia, &mut record));
        let mut table = vec![0u8; SLOTS * 2];
        assert!(f.bytes(0x5500_0800, &mut table));
        let (copy, at) = make_copy(&record, &table).unwrap();
        let u16_at = |i: usize| unsafe { ((at + 2 * i) as *const u16).read() };
        let u64_at = |o: usize| unsafe { ((copy + o) as *const u64).read() };
        // Lucia's to start with, with its own table.
        assert_eq!(u64_at(TABLE), at as u64);
        assert_eq!(unsafe { ((copy + NAME) as *const u32).read() }, LUCIA);
        assert_eq!((0..SLOTS).map(u16_at).collect::<Vec<_>>(), table.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
        // All Mandy's.
        let all = Switches { walk: true, moods: true, water: true, extra: true, special: false };
        let (w, set, motion) = wanted(&p, all, 3);
        assert!(unsafe { apply(copy, at, p.slots, &w, set, motion) });
        assert_eq!((u16_at(5), u16_at(6), u16_at(7)), (203, 301, 302));
        assert_eq!((u16_at(8), u16_at(5 + 12), u16_at(5 + 18)), (303, 312, 318));
        assert_eq!((u64_at(DEFAULT_SET), u64_at(DEFAULT_MOTION)), (0x5300_0000 + 0x10 * 203, 0x7700_0003));
        // Nothing changes twice.
        assert!(!unsafe { apply(copy, at, p.slots, &w, set, motion) });
        // The walk alone back to Lucia's.
        let (w, set, motion) = wanted(&p, Switches { walk: false, ..all }, 3);
        unsafe { apply(copy, at, p.slots, &w, set, motion) };
        assert_eq!((u16_at(5), u16_at(6), u16_at(7), u16_at(8)), (100, 101, 102, 303));
        assert_eq!((u64_at(DEFAULT_SET), u64_at(DEFAULT_MOTION)), (p.lucia_walk.default_set, 0x7700_0000));
        // Another walk.
        let (w, set, motion) = wanted(&p, all, 14);
        unsafe { apply(copy, at, p.slots, &w, set, motion) };
        assert_eq!((u16_at(5), u64_at(DEFAULT_MOTION)), (214, 0x7700_000e));
        // Everything off: Lucia's whole table again.
        let (w, set, motion) = wanted(&p, Switches::default(), 14);
        unsafe { apply(copy, at, p.slots, &w, set, motion) };
        assert_eq!((0..SLOTS).map(u16_at).collect::<Vec<_>>(), table.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
        // Each switch only its own slots.
        let (w, ..) = wanted(&p, Switches { water: true, ..Switches::default() }, 1);
        let mandy: Vec<u16> = w.iter().filter(|(i, v)| *v != table[2 * *i as usize] as u16 | (table[2 * *i as usize + 1] as u16) << 8).map(|x| x.0).collect();
        assert_eq!(mandy, p.water.iter().map(|s| s.index).collect::<Vec<_>>());
    }

    #[test]
    fn the_hooks_choice() {
        let copy = 0x7000;
        let other = 0x8000;
        // The copy on Mandy once; off whoever is not to have it.
        assert_eq!(decide(LUCIA, other, copy, || true), Some(copy));
        assert_eq!(decide(LUCIA, 0, copy, || true), Some(copy));
        assert_eq!(decide(LUCIA, copy, copy, || true), None);
        assert_eq!(decide(LUCIA, copy, copy, || false), Some(0));
        assert_eq!(decide(LUCIA, other, copy, || false), None);
        // Another group: the copy goes.
        assert_eq!(decide(0x257e_5bac, copy, copy, || panic!()), Some(0));
        assert_eq!(decide(0x257e_5bac, other, copy, || panic!()), None);
    }

    #[test]
    fn the_story_mandy_is_told_apart() {
        stand_ins(1, &[0x1234]);
        assert!(!stood_in(0x1234));
        let many: Vec<u64> = (1..=20).map(|i| i * 0x100).collect();
        stand_ins(0, &many);
        assert!(stood_in(20 * 0x100) && stood_in(5 * 0x100) && !stood_in(4 * 0x100));
        stand_ins(0, &[0x1234]);
        assert!(stood_in(0x1234) && !stood_in(20 * 0x100) && !stood_in(0x200));
        stand_ins(0, &[]);
        assert!(!stood_in(0x1234));
        assert!(plausible(0x2_6268_86c0) && !plausible(0) && !plausible(0x2_6268_86c1) && !plausible(0xffff_8000_0000_0000));
    }

    #[test]
    fn the_draw() {
        assert_eq!(drawn(0), 1);
        assert_eq!(drawn(1), 1);
        assert_eq!(drawn(2), 2);
        assert_eq!(drawn(15), 8);
        assert_eq!(drawn(16), 9);
        assert_eq!(drawn(21), 14);
        assert_eq!(drawn(22), 1);
    }

    /// The special slots are read with Lucia's sets and the donor's indoor one.
    #[test]
    fn the_special_slots_as_read() {
        let p = plan(&game(), BASE).unwrap();
        let sp = p.special.as_ref().unwrap();
        assert_eq!(sp.indoors, 320);
        for (i, s) in sp.slots.iter().enumerate() {
            assert_eq!((s.name, s.index, s.lucia, s.fill), (SPECIAL[i].0, (5 + 21 + i) as u16, (121 + i) as u16, SPECIAL[i].1));
        }
    }

    /// Without the special slots the copy is still made, and they are never written.
    #[test]
    fn without_the_special_slots_the_rest_stays() {
        let lucia_table = 0x5500_0800;
        let donor_table = 0x5500_1800;
        for (at, v) in [(lucia_table + 2 * (5 + 21 + 3), 0xffffu16), (lucia_table + 2 * (5 + 21 + 3), 100), (donor_table + 2 * (5 + 20), 0xffff), (donor_table + 2 * (5 + 20), 321)] {
            let mut f = game();
            f.poke(at, &v.to_le_bytes());
            let p = plan(&f, BASE).unwrap();
            assert!(p.special.is_err(), "{at:#x} {v}");
            assert_eq!(p.styles[0].normal, 201);
            let all = Switches { walk: true, moods: true, water: true, extra: true, special: true };
            let (w, ..) = wanted(&p, all, 1);
            assert_eq!(w.len(), 3 + 4 + 9 + 4);
            assert!(w.iter().all(|(i, _)| (*i as usize) < 5 + 21));
        }
    }

    /// What each special slot holds, only with the walk on.
    #[test]
    fn the_special_walks() {
        let p = plan(&game(), BASE).unwrap();
        let sp = p.special.clone().unwrap();
        let at = |w: &[(u16, u16)], i: u16| w.iter().find(|x| x.0 == i).map(|x| x.1);
        let on = Switches { walk: true, moods: false, water: false, extra: false, special: true };
        let (w, set, motion) = wanted(&p, on, 3);
        assert_eq!((set, motion), (p.styles[2].default_set, p.styles[2].default_motion));
        for s in &sp.slots {
            let want = match s.fill {
                Fill::Walk => p.styles[2].normal,
                Fill::Heels => p.styles[2].heels,
                Fill::Indoors => sp.indoors,
            };
            assert_eq!(at(&w, s.index), Some(want), "{:08x}", s.name);
        }
        assert_eq!((at(&w, sp.slots[0].index), at(&w, sp.slots[5].index), at(&w, sp.slots[11].index)), (Some(203), Some(301), Some(320)));
        // Another walk: they follow it.
        let (w, ..) = wanted(&p, on, 14);
        assert_eq!(at(&w, sp.slots[0].index), Some(214));
        // Off: Lucia's own.
        for sw in [Switches { special: false, ..on }, Switches { walk: false, ..on }] {
            let (w, ..) = wanted(&p, sw, 3);
            for s in &sp.slots {
                assert_eq!(at(&w, s.index), Some(s.lucia));
            }
        }
        // Written and taken back; the other slots are not touched.
        let f = game();
        let mut record = [0u8; GROUP_SIZE];
        assert!(f.bytes(p.lucia, &mut record));
        let mut table = vec![0u8; SLOTS * 2];
        assert!(f.bytes(0x5500_0800, &mut table));
        let (copy, tat) = make_copy(&record, &table).unwrap();
        let u16_at = |i: u16| unsafe { ((tat + 2 * i as usize) as *const u16).read() };
        let (w, set, motion) = wanted(&p, on, 3);
        assert!(unsafe { apply(copy, tat, p.slots, &w, set, motion) });
        assert_eq!(u16_at(sp.slots[3].index), 203);
        let (w, set, motion) = wanted(&p, Switches { special: false, ..on }, 3);
        assert!(unsafe { apply(copy, tat, p.slots, &w, set, motion) });
        assert_eq!(u16_at(sp.slots[3].index), sp.slots[3].lucia);
    }

    /// A line only when the slots differ from the last one.
    #[test]
    fn the_slots_of_each_second() {
        let mut last = Seen::default();
        let mut now = Seen::default();
        assert_eq!(now.line(&last), None);
        now.asked.extend([NORMAL, 0x483b_a5c8, 0x1234_5678]);
        now.used.insert(NORMAL);
        let line = now.line(&last).unwrap();
        assert_eq!(line, "anim: slots this second: asked 12345678, Normal, vault_exit_stop; in use Normal");
        last = now.clone();
        assert_eq!(now.line(&last), None);
        now.used.insert(0x391d_e9e0);
        assert!(now.line(&last).unwrap().ends_with("in use cautious, Normal"));
        let only_asked = Seen { asked: [STAIRS].into(), used: Default::default() };
        assert!(only_asked.line(&last).unwrap().ends_with("asked stairs; in use none"));
    }

    /// Written only when a set changes and has held; flicker is named once.
    #[test]
    fn the_slots_only_when_they_change() {
        let mut log = SlotLog::default();
        let set = |a: &[u32], u: &[u32]| Seen { asked: a.iter().copied().collect(), used: u.iter().copied().collect() };
        let a = set(&[NORMAL], &[NORMAL]);
        let mut lines = Vec::new();
        for _ in 0..30 {
            lines.extend(log.step(a.clone()));
            lines.extend(log.step(Seen::default()));
        }
        assert_eq!(lines, ["anim: slots now: asked Normal; in use Normal"]);
        // A short flicker: nothing.
        assert_eq!(log.step(set(&[STAIRS], &[NORMAL])), None);
        for _ in 0..10 {
            assert_eq!(log.step(a.clone()), None);
        }
        // A set that holds: one line.
        assert_eq!(log.step(set(&[0x391d_e9e0], &[NORMAL])), None);
        let stairs = set(&[STAIRS], &[STAIRS]);
        let mut lines = Vec::new();
        for _ in 0..20 {
            lines.extend(log.step(stairs.clone()));
        }
        assert_eq!(lines, ["anim: slots now: asked stairs; in use stairs (briefly before: cautious)"]);
        // Constant flicker: at most one line per change that holds.
        let ab = set(&[NORMAL, STAIRS], &[NORMAL]);
        let mut lines = Vec::new();
        for i in 0..10 {
            lines.extend(log.step(if i % 2 == 0 { a.clone() } else { ab.clone() }));
        }
        assert!(lines.is_empty(), "{lines:?}");
    }
}
