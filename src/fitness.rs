//! 1.4.0, GitHub issue #6: the game's exercise shows on Mandy's body as it does on Lucia's.
//! No data of the game's is written: only what the game reads is answered otherwise, for Mandy's own lists.
//!
//! The hooks run on whatever thread makes an outfit ready or shapes a ped: no lock, no allocation, no log in
//! them. Each knows its list by a mark of its own thread, kept in a fixed table (`Marks`) and not in thread
//! locals, which may allocate here. `step` writes to the log on the mod's thread.

use std::ptr::{read_volatile, write_volatile};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use crate::hook::{self, Patch, Regs};
use crate::{hipwear, mem, settings, waist};

/// The muscle pieces of the game's exercise, by level.
const MUSCLE: [u32; 7] = [0xe321_3548, 0xd3dd_051d, 0x595d_fcfc, 0x7a9c_f563, 0x4f23_a9d1, 0x4eec_8703, 0x60b2_aa8f];
/// Their skin relief names, in the same order.
const MUSCLE_RELIEF: [u32; 7] = [0x16e8_4506, 0x5b2c_9644, 0xad22_b2c5, 0x68fc_27fb, 0xb81f_a1e0, 0x0b4d_677a, 0x88b3_7d85];
/// The weight pieces of the exercise, and the plain one (`LUCIA_PLAIN`).
const WEIGHT: [u32; 3] = [0x0493_f95d, 0x22a1_5897, 0x29a6_278b];
const LUCIA_PLAIN: u32 = 0x9d40_f390;

const MANDY_TORSO: u32 = 0x806b_7d17;
const MANDY_LEGS: u32 = 0x2d33_8191;
const LUCIA_TORSO: u32 = 0x492e_ee75;
const LUCIA_LEGS: u32 = 0x07d2_7af3;
/// Mandy's shape pieces that give way to the exercise.
const MANDY_SHAPE: [u32; 4] = [0x75d9_6b01, 0xca9a_0cef, 0xba26_c63b, 0xe180_d739];
/// Her weight pieces that `GROWN` takes the place of.
const MANDY_WEIGHT: [u32; 3] = [0xe50b_1137, 0x78db_dd55, 0x1959_e557];

/// The piece of her hip width, and her head, which tells her body from others.
const MANDY_HIPS: u32 = 0xe989_04df;
const MANDY_HEAD: u32 = 0x9342_c964;

/// Her hip width with a garment of `hipwear` on.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(dead_code)]
enum Width {
    /// 0.3: where the waistband does not follow her hips.
    Three,
    Two,
    /// Hers: where it does (`waist`).
    Hers,
}

impl Width {
    /// The preset and its value in tenths. `None`: her piece's own.
    fn preset(self) -> Option<(u32, u8)> {
        match self {
            Width::Three => Some((0xda96_af65, 3)),
            Width::Two => Some((0xc66c_8a4d, 2)),
            Width::Hers => None,
        }
    }
}
/// Pieces that would tell a width in the list itself: none.
const WIDTH_PIECES: [(u32, Width); 0] = [];

/// A zone of her body as she trains: its value untrained and at each of the five levels, in tenths, with the
/// preset that gives it.
struct Grown {
    #[cfg_attr(not(test), allow(dead_code))]
    zone: &'static str,
    list: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    hers: u8,
    to: [(u8, u32); 5],
}
/// The preset lists written: the whole body's and a zone's, which wins over it.
const WHOLE: usize = 0;
const ZONE: usize = 2;
/// Her own shape, trained: no zone goes under hers, nor down from a level to the next.
#[rustfmt::skip]
const GROWN: [Grown; 14] = [
    Grown { zone: "whole body", list: WHOLE, hers: 2, to: [(3, 0x6303_652c), (3, 0x6303_652c), (4, 0x1c44_51df), (4, 0x1c44_51df), (4, 0x1c44_51df)] },
    Grown { zone: "glutes, weight", list: ZONE, hers: 2, to: [(3, 0x9a72_b1d0), (3, 0x9a72_b1d0), (4, 0x92f8_9fb4), (4, 0x92f8_9fb4), (4, 0x92f8_9fb4)] },
    Grown { zone: "hips, weight", list: ZONE, hers: 2, to: [(2, 0xb73b_eee7), (2, 0xb73b_eee7), (2, 0xb73b_eee7), (2, 0xb73b_eee7), (2, 0xb73b_eee7)] },
    Grown { zone: "thighs, weight", list: ZONE, hers: 4, to: [(4, 0x3434_799d), (4, 0x3434_799d), (4, 0x3434_799d), (4, 0x3434_799d), (4, 0x3434_799d)] },
    Grown { zone: "glutes", list: ZONE, hers: 4, to: [(4, 0xe71b_9547), (6, 0xc277_ceac), (6, 0xc277_ceac), (6, 0xc277_ceac), (6, 0xc277_ceac)] },
    Grown { zone: "thighs", list: ZONE, hers: 0, to: [(0, 0xa693_fe91), (0, 0xa693_fe91), (2, 0x4cd0_9327), (2, 0x4cd0_9327), (2, 0x4cd0_9327)] },
    Grown { zone: "calves", list: ZONE, hers: 0, to: [(2, 0x3624_5ea4), (4, 0x8434_767a), (4, 0x8434_767a), (6, 0xf20e_4ff8), (6, 0xf20e_4ff8)] },
    Grown { zone: "hips", list: ZONE, hers: 2, to: [(2, 0x57bb_624b), (2, 0x57bb_624b), (2, 0x57bb_624b), (2, 0x57bb_624b), (2, 0x57bb_624b)] },
    Grown { zone: "chest", list: ZONE, hers: 2, to: [(2, 0xaec6_95ea), (2, 0xaec6_95ea), (2, 0xaec6_95ea), (2, 0xaec6_95ea), (2, 0xaec6_95ea)] },
    Grown { zone: "back", list: ZONE, hers: 2, to: [(4, 0x4689_3506), (4, 0x4689_3506), (6, 0xdbbf_7438), (6, 0xdbbf_7438), (8, 0x09bc_522d)] },
    Grown { zone: "shoulders", list: ZONE, hers: 2, to: [(2, 0x7a47_5b44), (4, 0xde76_25d0), (4, 0xde76_25d0), (6, 0xfaaf_f2bb), (6, 0xfaaf_f2bb)] },
    Grown { zone: "upper arms", list: ZONE, hers: 2, to: [(2, 0x8ee4_c26f), (4, 0xeb49_075f), (4, 0xeb49_075f), (4, 0xeb49_075f), (6, 0x7ae9_9fe2)] },
    Grown { zone: "forearms", list: ZONE, hers: 2, to: [(2, 0x57ce_caa5), (2, 0x57ce_caa5), (4, 0x015c_9bc2), (4, 0x015c_9bc2), (6, 0xdb3a_1eea)] },
    Grown { zone: "triceps", list: ZONE, hers: 0, to: [(0, 0xcd4a_be0e), (0, 0xcd4a_be0e), (4, 0x4f01_f94b), (6, 0xa8fd_2b0c), (6, 0xa8fd_2b0c)] },
];
/// The level (0 to 4) of a muscle piece.
fn level_of(piece: u32) -> Option<usize> {
    MUSCLE.iter().position(|m| *m == piece).map(|i| [0, 0, 1, 1, 2, 3, 4][i])
}

/// What a trained Mandy's shape is made of.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    /// Her own, grown (`GROWN`).
    Hers,
    /// Lucia's muscle as it is: the fallback without the game's lists as expected.
    Lucias,
    /// Untrained: only the skin's relief shows.
    Relief,
}
/// Pieces that would tell a shape in the list itself: none.
const SHAPE_PIECES: [(u32, Shape); 0] = [];

/// The bytes the three hooked entries start with.
const ENTRY: [u8; 7] = [0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
/// The routine that makes an outfit ready.
const READY: usize = 0x0279_1fa0;
/// The hooked calls for the relief's name and for its maps.
const NAME_SITE: usize = 0x0279_2cef;
const NAME_OF: usize = 0x0087_4560;
const NAME_SITE_BYTES: [u8; 5] = [0xe8, 0x6c, 0x18, 0x0e, 0xfe];
const MAPS_SITE: usize = 0x0279_0733;
const MAPS_OF: usize = 0x03e4_95e0;
const MAPS_SITE_BYTES: [u8; 5] = [0xe8, 0xa8, 0x8e, 0x6b, 0x01];
/// The routines that put a ped's shape on and take it off, and their calls for a piece's presets.
const SHAPE_ON: usize = 0x0118_3650;
const SHAPE_OFF: usize = 0x00fe_8930;
const PRESETS_OF: usize = 0x03e4_7f90;
/// The preset lists, one for each of these tags, in this order.
const PRESET_TAGS: usize = 0x0909_7298;
const TAGS: [u32; 5] = [0x3631_3cc7, 0x0248_4ea6, 0x6b3f_b5a6, 0x179c_8d5c, 0x63d3_733d];
const PRESET_LIST: usize = 0x10;
const ON_SITE: usize = 0x0118_3baa;
const ON_SITE_BYTES: [u8; 5] = [0xe8, 0xe1, 0x43, 0xcc, 0x02];
const OFF_SITE: usize = 0x00fe_8d3b;
const OFF_SITE_BYTES: [u8; 5] = [0xe8, 0x50, 0xf2, 0xe5, 0x02];

/// The list of an outfit made ready.
const LIST_COUNT: usize = 0x114;
const LIST_PIECES: usize = 0x118;
const LIST_EACH: usize = 24;
/// The pieces a ped's component wears.
const WORN_COUNT: usize = 0x160;
const WORN_BLOCKS: usize = 0x168;
const WORN_EACH: usize = 40;
const RECORD_PIECE: usize = 0x50;
/// The variant worn.
const WORN_VARIANT: usize = 8;
const VARIANT_HASH: usize = 8;
/// The most pieces a list has.
const MOST: usize = 128;

/// The marks of a thread, set at the entry of a routine for the calls inside it: G1 for G2 and G3, G4 and G5
/// for G6 and G7.
const READY_TRAINED: u8 = 1;
const SHAPE_TRAINED: u8 = 2;
/// With `SHAPE_TRAINED`: another shape than her own (`Shape`).
const SHAPE_LUCIAS: u8 = 4;
const SHAPE_RELIEF: u8 = 8;
/// Her own body is shaped, and with which hip width.
const HIPS_HERS: u8 = 16;
const HIPS_THREE: u8 = 32;
const HIPS_TWO: u8 = 64;
/// `HIPS_THREE` only because the waistband did not follow her hips by then (`HIPS_NOT_YET`).
const HIPS_EARLY: u8 = 128;

/// Written on the mod's thread only.
static ACTIVE: AtomicBool = AtomicBool::new(false);
static PLACED: AtomicBool = AtomicBool::new(false);
/// The mod is on and Lucia is Mandy: her hip width goes by what she wears, with the training switched off too.
static HIPS: AtomicBool = AtomicBool::new(false);
/// The game's lists are as `TAGS` says (`lists_as_read`): without that, `Shape::Lucias` and her own hip width.
static LISTS: AtomicBool = AtomicBool::new(false);
/// What the hooks did, said by `step`.
static READIED: AtomicU64 = AtomicU64::new(0);
static NAMES_SKIPPED: AtomicU64 = AtomicU64::new(0);
static MAPS_LENT: AtomicU64 = AtomicU64::new(0);
static SHAPES_LET_GO: AtomicU64 = AtomicU64::new(0);
static SHAPES_GROWN: AtomicU64 = AtomicU64::new(0);
/// The hip width last given to her body, for the log: the garment (0: none) and its tenths under it, with
/// `HIPS_FOLLOWED` or `HIPS_NOT_YET`.
static HIPS_NOW: AtomicU64 = AtomicU64::new(HIPS_OWN);
const HIPS_OWN: u64 = 6;
const HIPS_FOLLOWED: u64 = 0x10;
const HIPS_NOT_YET: u64 = 0x20;
/// The last muscle piece seen on Mandy's skin and on another body (0: none).
static MUSCLE_ON_MANDY: AtomicU32 = AtomicU32::new(0);
static MUSCLE_ELSEWHERE: AtomicU32 = AtomicU32::new(0);
/// Lucia's exercise stats (`frame`); `i64::MIN`: not read.
static STAT_MUSCLE: AtomicI64 = AtomicI64::new(i64::MIN);
static STAT_WEIGHT: AtomicI64 = AtomicI64::new(i64::MIN);

/// A piece of the game's exercise: never another skin of Lucia's to learn.
pub fn is_piece(c: u32) -> bool {
    MUSCLE.contains(&c) || WEIGHT.contains(&c) || c == LUCIA_PLAIN || SHAPE_PIECES.iter().any(|s| s.0 == c) || WIDTH_PIECES.iter().any(|w| w.0 == c)
}

/// A piece of the game's exercise that is to stay on Mandy (never the plain one).
pub fn kept(c: u32) -> bool {
    MUSCLE.contains(&c) || WEIGHT.contains(&c)
}

fn plausible(a: u64) -> bool {
    (0x1_0000..0x8000_0000_0000).contains(&a)
}

/// The marks of the threads that run the hooks, by their id: a fixed table, never freed, no lock. A thread
/// only writes its own slot; a slot once taken stays that id's. Past `THREADS` threads a new one gets no
/// slot and its lists are taken as untrained (`FULL` counts it).
const THREADS: usize = 256;
static TIDS: [AtomicU32; THREADS] = [const { AtomicU32::new(0) }; THREADS];
static MARKS: [AtomicU8; THREADS] = [const { AtomicU8::new(0) }; THREADS];
/// The garment the hip width of `HIPS_THREE` or `HIPS_TWO` is for, by the same slot.
static GARMENTS: [AtomicU32; THREADS] = [const { AtomicU32::new(0) }; THREADS];
static USED: AtomicUsize = AtomicUsize::new(0);
static FULL: AtomicU64 = AtomicU64::new(0);

struct Marks;

impl Marks {
    fn me() -> u32 {
        // SAFETY: reads the calling thread's id, nothing else.
        unsafe { GetCurrentThreadId() }
    }

    fn slot(me: u32, make: bool) -> Option<usize> {
        let n = USED.load(Relaxed).min(THREADS);
        if let Some(i) = (0..n).find(|i| TIDS[*i].load(Relaxed) == me) {
            return Some(i);
        }
        if !make {
            return None;
        }
        let i = USED.fetch_add(1, Relaxed);
        if i >= THREADS {
            FULL.fetch_add(1, Relaxed);
            return None;
        }
        TIDS[i].store(me, Relaxed);
        Some(i)
    }

    fn set(mark: u8, on: bool) {
        let me = Self::me();
        if let Some(i) = Self::slot(me, on) {
            if on {
                MARKS[i].fetch_or(mark, Relaxed);
            } else {
                MARKS[i].fetch_and(!mark, Relaxed);
            }
        }
    }

    fn get(mark: u8) -> bool {
        Self::all() & mark != 0
    }

    fn all() -> u8 {
        Self::slot(Self::me(), false).map_or(0, |i| MARKS[i].load(Relaxed))
    }

    fn set_garment(garment: u32) {
        if let Some(i) = Self::slot(Self::me(), true) {
            GARMENTS[i].store(garment, Relaxed);
        }
    }

    fn garment() -> u32 {
        Self::slot(Self::me(), false).map_or(0, |i| GARMENTS[i].load(Relaxed))
    }
}

#[derive(Default)]
struct Held {
    muscle: u32,
    skin: bool,
    shape: Option<Shape>,
    hips: bool,
    head: bool,
    width: Option<Width>,
    /// The garment of `hipwear` she wears (`worn_held` alone tells), 0: none.
    garment: u32,
    /// The rigs that garment's waistband takes to follow her hips, and that it does so by now.
    rigs: u8,
    following: bool,
}

/// Whether a garment is in `hipwear`; its variant is only asked for where that matters.
fn failing(piece: u32, variant: impl FnOnce() -> Option<u32>) -> bool {
    if hipwear::FAILING.binary_search(&piece).is_ok() {
        return true;
    }
    let at = hipwear::FAILING_BUT.partition_point(|b| b.0 < piece);
    let mut but = hipwear::FAILING_BUT[at..].iter().take_while(|b| b.0 == piece).peekable();
    but.peek().is_some() && variant().is_some_and(|v| but.all(|b| b.1 != v))
}

/// The rigs that make the waistband of such a garment follow her hips once corrected (`waist::following`), 0: none.
fn follows(piece: u32) -> u8 {
    hipwear::FOLLOWING.binary_search_by_key(&piece, |f| f.0).map_or(0, |i| hipwear::FOLLOWING[i].1)
}

impl Held {
    fn add(&mut self, piece: u32) {
        if MUSCLE.contains(&piece) {
            self.muscle = piece;
        }
        self.skin |= piece == MANDY_TORSO || piece == MANDY_LEGS;
        if let Some((_, shape)) = SHAPE_PIECES.iter().find(|s| s.0 == piece) {
            self.shape = Some(*shape);
        }
        self.hips |= piece == MANDY_HIPS;
        self.head |= piece == MANDY_HEAD;
        if let Some((_, width)) = WIDTH_PIECES.iter().find(|w| w.0 == piece) {
            self.width = Some(*width);
        }
    }
    /// Her own body, trained or not: her hip width, her skin and her head.
    fn her(&self) -> bool {
        self.hips && self.skin && self.head
    }
    /// Takes a garment of `hipwear`; of two, the one whose waistband does not follow her hips.
    fn wear(&mut self, garment: u32) {
        if self.garment == 0 || self.following {
            let rigs = follows(garment);
            (self.garment, self.rigs, self.following) = (garment, rigs, waist::following(rigs));
        }
    }
    /// Her own hip width stays with this garment on, for its waistband follows it.
    fn followed(&self) -> bool {
        self.following && self.width.is_none()
    }
    /// The hip width it is to have, and the garment it is for. `None`: her own.
    fn narrowed(&self) -> Option<(Width, u32)> {
        let width = self.width.unwrap_or(if self.following { Width::Hers } else { Width::Three });
        (self.her() && self.garment != 0 && width != Width::Hers).then_some((width, self.garment))
    }
    /// The rule of the mark: a muscle piece and Mandy's torso or legs, in the same list.
    fn trained(&self) -> bool {
        self.muscle != 0 && self.skin
    }
}

/// What the list of an outfit about to be made ready holds.
unsafe fn list_held(list: u64) -> Held {
    let mut held = Held::default();
    if !plausible(list) {
        return held;
    }
    let list = list as usize;
    // SAFETY: the list the routine reads next, under the outfit's own lock.
    let (n, pieces) = unsafe { (read_volatile((list + LIST_COUNT) as *const u32) as usize, read_volatile((list + LIST_PIECES) as *const u64)) };
    if n == 0 || n > MOST || !plausible(pieces) {
        return held;
    }
    for i in 0..n {
        // SAFETY: as above, below its count.
        held.add(unsafe { read_volatile((pieces as usize + i * LIST_EACH) as *const u32) });
    }
    held
}

/// The same for the pieces a ped's component wears.
unsafe fn worn_held(component: u64) -> Held {
    let mut held = Held::default();
    if !plausible(component) {
        return held;
    }
    let c = component as usize;
    // SAFETY: the component the routine reads next, the same words in the same order.
    let n = unsafe { read_volatile((c + WORN_COUNT) as *const u32) } as usize;
    if n == 0 || n > MOST {
        return held;
    }
    for i in 0..n {
        // SAFETY: as above.
        let block = unsafe { read_volatile((c + WORN_BLOCKS + i / 3 * 8) as *const u64) };
        if !plausible(block) {
            continue;
        }
        let entry = block as usize + i % 3 * WORN_EACH;
        // SAFETY: as above.
        let record = unsafe { read_volatile(entry as *const u64) };
        if !plausible(record) {
            continue;
        }
        // SAFETY: as above.
        let piece = unsafe { read_volatile((record as usize + RECORD_PIECE) as *const u32) };
        held.add(piece);
        // SAFETY: as above: the variant's own record, which both routines read right after the piece's.
        let variant = || unsafe {
            let of = read_volatile((entry + WORN_VARIANT) as *const u64);
            plausible(of).then(|| read_volatile((of as usize + VARIANT_HASH) as *const u32))
        };
        if failing(piece, variant) {
            held.wear(piece);
        }
    }
    held
}

/// G1, an outfit made ready: whether this outfit is Mandy's skin with a muscle piece.
unsafe extern "C" fn ready_entered(regs: *mut Regs) {
    // SAFETY: the registers the thunk saved; rcx is the outfit's list.
    let list = unsafe { (*regs).rcx };
    let trained = ACTIVE.load(Relaxed) && {
        // SAFETY: as above.
        let held = unsafe { list_held(list) };
        if held.muscle != 0 {
            if held.skin { &MUSCLE_ON_MANDY } else { &MUSCLE_ELSEWHERE }.store(held.muscle, Relaxed);
        }
        held.trained()
    };
    if trained {
        READIED.fetch_add(1, Relaxed);
    }
    Marks::set(READY_TRAINED, trained);
}

/// G2: on such an outfit Mandy's skins and Lucia's plain piece name no relief, so the muscle piece's is taken.
unsafe extern "C" fn name_asked(regs: *mut Regs) {
    // SAFETY: as above.
    let r = unsafe { &mut *regs };
    r.rax = 0;
    let piece = r.r8 as u32;
    if (piece == MANDY_TORSO || piece == MANDY_LEGS || piece == LUCIA_PLAIN) && Marks::get(READY_TRAINED) {
        // SAFETY: where the routine writes the name it finds: a u32 of its caller's.
        unsafe { write_volatile(r.rcx as *mut u32, 0) };
        r.rax = 1;
        NAMES_SKIPPED.fetch_add(1, Relaxed);
    }
}

/// G3: the maps of a muscle relief on Mandy's torso or legs are looked for from Lucia's.
unsafe extern "C" fn maps_asked(regs: *mut Regs) {
    // SAFETY: as above.
    let r = unsafe { &mut *regs };
    let lucias = match r.rdx as u32 {
        MANDY_TORSO => LUCIA_TORSO,
        MANDY_LEGS => LUCIA_LEGS,
        _ => return,
    };
    if MUSCLE_RELIEF.contains(&(r.r8 as u32)) && Marks::get(READY_TRAINED) {
        r.rdx = (r.rdx & !0xffff_ffff) | u64::from(lucias);
        MAPS_LENT.fetch_add(1, Relaxed);
    }
}

/// G5, a list's shape taken off: marked also with the switch off, for what was put on before.
unsafe extern "C" fn taken_off_entered(regs: *mut Regs) {
    // SAFETY: as above.
    let component = unsafe { (*regs).rcx };
    // SAFETY: as above.
    Marks::set(SHAPE_TRAINED, unsafe { worn_held(component) }.trained());
}

/// G4, a list's shape put on.
unsafe extern "C" fn shape_entered(regs: *mut Regs) {
    // SAFETY: as above.
    let component = unsafe { (*regs).rcx };
    let (training, hips) = (ACTIVE.load(Relaxed), HIPS.load(Relaxed));
    // SAFETY: as above.
    let held = if training || hips { unsafe { worn_held(component) } } else { Held::default() };
    let trained = training && held.trained();
    let shape = if LISTS.load(Relaxed) { held.shape.unwrap_or(Shape::Hers) } else { Shape::Lucias };
    Marks::set(SHAPE_LUCIAS, trained && shape == Shape::Lucias);
    Marks::set(SHAPE_RELIEF, trained && shape == Shape::Relief);
    Marks::set(SHAPE_TRAINED, trained);
    // The hip width of her own body, trained or not. Without the game's lists as expected: hers.
    let her = hips && held.her();
    let narrowed = held.narrowed().filter(|_| her && LISTS.load(Relaxed));
    Marks::set(HIPS_HERS, her);
    Marks::set(HIPS_THREE, narrowed.is_some_and(|n| n.0 == Width::Three));
    Marks::set(HIPS_TWO, narrowed.is_some_and(|n| n.0 == Width::Two));
    Marks::set(HIPS_EARLY, narrowed.is_some() && held.width.is_none() && held.rigs != 0);
    match narrowed {
        Some((_, garment)) => Marks::set_garment(garment),
        None if her => HIPS_NOW.store(u64::from(held.garment) << 8 | HIPS_OWN | if held.followed() { HIPS_FOLLOWED } else { 0 }, Relaxed),
        None => {}
    }
}

/// The hip width the body being shaped is to have, by the marks of G4. `None`: her piece's own, or not her body.
fn hips_marked() -> Option<(u32, u8)> {
    match Marks::all() {
        m if m & HIPS_THREE != 0 => Width::Three.preset(),
        m if m & HIPS_TWO != 0 => Width::Two.preset(),
        _ => None,
    }
}

/// The shape the list being read is to have; `None`: not a trained Mandy's.
fn shape_marked() -> Option<Shape> {
    let marks = Marks::all();
    (marks & SHAPE_TRAINED != 0).then_some(match marks {
        m if m & SHAPE_LUCIAS != 0 => Shape::Lucias,
        m if m & SHAPE_RELIEF != 0 => Shape::Relief,
        _ => Shape::Hers,
    })
}

/// Puts a level's presets (`GROWN`) in the preset lists (`given`).
unsafe fn grown(lists: u64, level: usize) -> bool {
    let all: [(usize, u32); GROWN.len()] = std::array::from_fn(|i| (GROWN[i].list, GROWN[i].to[level].1));
    // SAFETY: the caller's.
    unsafe { given(lists, &all) }
}

/// Puts presets in the preset lists, each after what is there. `false`: they are not as expected or there is no
/// room for all, and nothing is written.
unsafe fn given(lists: u64, all: &[(usize, u32)]) -> bool {
    if !plausible(lists) {
        return false;
    }
    // SAFETY: the lists the hooked routine's caller made, in its own frame.
    let (many, at) = unsafe { (read_volatile((lists as usize + 4) as *const u32), read_volatile((lists as usize + 8) as *const u64)) };
    if many as usize != TAGS.len() || !plausible(at) {
        return false;
    }
    for list in [WHOLE, ZONE] {
        let list_at = at as usize + list * PRESET_LIST;
        let wanted = all.iter().filter(|p| p.0 == list).count();
        // SAFETY: one of the five lists: how many fit, how many there are, where.
        let (fit, n, to) = unsafe { (read_volatile(list_at as *const u32), read_volatile((list_at + 4) as *const u32), read_volatile((list_at + 8) as *const u64)) };
        if !plausible(to) || fit > 0x1000 || (n as usize + wanted) > fit as usize {
            return false;
        }
    }
    for (list, preset) in all {
        let list_at = at as usize + list * PRESET_LIST;
        // SAFETY: checked just above, below how many fit.
        unsafe {
            let n = read_volatile((list_at + 4) as *const u32);
            let to = read_volatile((list_at + 8) as *const u64) as usize;
            write_volatile((to + n as usize * 4) as *mut u32, *preset);
            write_volatile((list_at + 4) as *mut u32, n + 1);
        }
    }
    true
}

/// G6, a piece's presets where a shape is put on: by the marks of G4, the piece gives its own, others or none.
/// The answer's low byte is what the caller sees: 0 goes on to the next piece, 1 reads the lists.
unsafe extern "C" fn put_on_asked(regs: *mut Regs) {
    // SAFETY: as above.
    let r = unsafe { &mut *regs };
    r.rax = 0;
    let piece = r.rdx as u32;
    if piece == MANDY_HIPS {
        if let Some((preset, tenths)) = hips_marked() {
            // SAFETY: r8 is the caller's lists.
            if unsafe { given(r.r8, &[(ZONE, preset)]) } {
                r.rax = 0x101;
                HIPS_NOW.store(u64::from(Marks::garment()) << 8 | u64::from(tenths) | if Marks::get(HIPS_EARLY) { HIPS_NOT_YET } else { 0 }, Relaxed);
            }
        }
        return;
    }
    if WIDTH_PIECES.iter().any(|w| w.0 == piece) {
        if Marks::get(HIPS_HERS) {
            r.rax = 0x100;
        }
        return;
    }
    let (level, hers, weight) = (level_of(piece), MANDY_SHAPE.contains(&piece), MANDY_WEIGHT.contains(&piece));
    let told = SHAPE_PIECES.iter().any(|s| s.0 == piece);
    if level.is_none() && !hers && !weight && !told {
        return;
    }
    let Some(shape) = shape_marked() else { return };
    if let (Some(level), Shape::Hers) = (level, shape) {
        // SAFETY: r8 is the caller's lists.
        if unsafe { grown(r.r8, level) } {
            r.rax = 0x101;
            SHAPES_GROWN.fetch_add(1, Relaxed);
        }
        return;
    }
    let gone = told
        || match shape {
            Shape::Hers => hers || weight,
            Shape::Lucias => hers,
            Shape::Relief => level.is_some(),
        };
    if gone {
        r.rax = 0x100;
        SHAPES_LET_GO.fetch_add(1, Relaxed);
    }
}

/// G7, the same where a shape is taken off: nothing is left out, and `GROWN` goes with the muscle piece's own,
/// so that all that was put on comes off.
unsafe extern "C" fn taken_off_asked(regs: *mut Regs) {
    // SAFETY: as above.
    let r = unsafe { &mut *regs };
    r.rax = 0;
    if let Some(level) = level_of(r.rdx as u32) {
        if LISTS.load(Relaxed) && Marks::get(SHAPE_TRAINED) {
            // SAFETY: as in G6; the call then goes on and puts the piece's own after them.
            unsafe { grown(r.r8, level) };
        }
    }
}

/// Whether the game's lists are in the order of `TAGS`.
fn lists_as_read(base: usize) -> bool {
    (0..TAGS.len()).all(|i| mem::u32(base + PRESET_TAGS + 4 * i) == Some(TAGS[i]))
}

/// The seven, each checked against its bytes; none at all if one is not as this build has it.
fn patches(base: usize) -> Result<Vec<Patch>, String> {
    let site = |p: Patch, bytes: [u8; 5]| if p.expected == bytes { Ok(p) } else { Err(format!("{}: the call is {:02x?}", p.what, p.expected)) };
    Ok(vec![
        hook::hook_entry(base + READY, &ENTRY, ready_entered, "fitness: an outfit made ready (G1)")?,
        site(hook::redirect_call(base + NAME_SITE, base + NAME_OF, name_asked, true, "fitness: the relief's name (G2)")?, NAME_SITE_BYTES)?,
        site(hook::redirect_call(base + MAPS_SITE, base + MAPS_OF, maps_asked, false, "fitness: the relief's maps (G3)")?, MAPS_SITE_BYTES)?,
        hook::hook_entry(base + SHAPE_ON, &ENTRY, shape_entered, "fitness: the shape, put on (G4)")?,
        hook::hook_entry(base + SHAPE_OFF, &ENTRY, taken_off_entered, "fitness: the shape, taken off (G5)")?,
        site(hook::redirect_call(base + ON_SITE, base + PRESETS_OF, put_on_asked, true, "fitness: shape pieces, put on (G6)")?, ON_SITE_BYTES)?,
        site(hook::redirect_call(base + OFF_SITE, base + PRESETS_OF, taken_off_asked, true, "fitness: shape pieces, taken off (G7)")?, OFF_SITE_BYTES)?,
    ])
}

/// Right after `wears::install`, before a save is loaded.
pub fn install(base: usize) {
    BASE.store(base, Relaxed);
    STATS.store(stats_as_read(base), Relaxed);
    match patches(base).and_then(|p| hook::write_live(&p).map(|()| p.len())) {
        Ok(n) => {
            PLACED.store(true, Relaxed);
            crate::log(&format!("fitness: hooks placed: {n} of 7 (G1 to G7): the game's exercise shows on Mandy's body"));
        }
        Err(e) => crate::log(&format!("fitness: the hooks were NOT placed (none of the 7), Mandy's body stays as in 1.3.5: {e}")),
    }
    LISTS.store(lists_as_read(base), Relaxed);
    crate::log(&format!(
        "fitness: Lucia's stats of exercise {}",
        if STATS.load(Relaxed) { "read every 2 s with the game's natives" } else { "NOT read (the game's natives are not as this build has them)" }
    ));
}

/// What `step` said last, and when.
struct Said {
    counts: (u64, u64, u64, u64, u64, u64),
    seen: (u32, u32, i64, i64),
    hips: u64,
    at: Option<Instant>,
}
static SAID: Mutex<Said> = Mutex::new(Said { counts: (0, 0, 0, 0, 0, 0), seen: (0, 0, i64::MIN, i64::MIN), hips: HIPS_OWN, at: None });

/// Her hip width as the log says it.
fn hips_said(now: u64) -> String {
    match (now >> 8, now & 0xf) {
        (0, _) => "fitness: her hip width is her own, 0.6".into(),
        (garment, HIPS_OWN) if now & HIPS_FOLLOWED != 0 => format!("fitness: her hip width is her own, 0.6, with the garment {garment:08x} on: its waistband follows her hips"),
        (garment, HIPS_OWN) => format!("fitness: her hip width is her own, 0.6, with the garment {garment:08x} on"),
        (garment, tenths) => {
            let rigs = follows(garment as u32);
            let why = match (now & HIPS_NOT_YET != 0, waist::following(rigs)) {
                (false, _) => String::new(),
                (true, false) => format!(" ({})", waist::why_not(rigs)),
                (true, true) => " (its waistband was corrected just after she was dressed: 0.6 when she is next dressed)".into(),
            };
            format!("fitness: her hip width is 0.{tenths} in place of 0.6, for the garment {garment:08x}{why}")
        }
    }
}

fn piece_said(p: u32) -> String {
    match MUSCLE.iter().position(|m| *m == p) {
        None => "none seen".into(),
        Some(i) => format!("{p:08x} ({})", ["level 1", "level 1 or 2 with weight", "level 2", "level 2 with weight", "level 3", "level 4", "level 4 with steroids"][i]),
    }
}

fn stat_said(v: i64) -> String {
    if v == i64::MIN { "not read".into() } else { v.to_string() }
}

/// Ten times a second, on the mod's thread.
pub fn step() {
    ACTIVE.store(PLACED.load(Relaxed) && !settings::restore() && settings::fitness(), Relaxed);
    HIPS.store(PLACED.load(Relaxed) && !settings::restore() && settings::character(0).key == crate::roster::MANDY, Relaxed);
    let Ok(mut said) = SAID.lock() else { return };
    if said.at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
        return;
    }
    said.at = Some(Instant::now());
    let base = BASE.load(Relaxed);
    if PLACED.load(Relaxed) && !LISTS.load(Relaxed) && lists_as_read(base) {
        LISTS.store(true, Relaxed);
        crate::log("fitness: the game's lists of shape presets are as this build has them: a trained Mandy has her own shape");
    }
    let counts = (READIED.load(Relaxed), NAMES_SKIPPED.load(Relaxed), MAPS_LENT.load(Relaxed), SHAPES_LET_GO.load(Relaxed), FULL.load(Relaxed), SHAPES_GROWN.load(Relaxed));
    let seen = (MUSCLE_ON_MANDY.load(Relaxed), MUSCLE_ELSEWHERE.load(Relaxed), STAT_MUSCLE.load(Relaxed), STAT_WEIGHT.load(Relaxed));
    if counts != said.counts {
        crate::log(&format!(
            "fitness: outfits with a muscle piece on Mandy's skin made ready {} (+{}); skin names skipped {}; maps from Lucia's skins {}; shape pieces let go {}; her own shape given {}{}",
            counts.0,
            counts.0 - said.counts.0,
            counts.1,
            counts.2,
            counts.3,
            counts.5,
            if counts.4 != 0 { format!("; threads without a mark: {}", counts.4) } else { String::new() }
        ));
        said.counts = counts;
    }
    if seen != said.seen {
        crate::log(&format!(
            "fitness: muscle piece on Mandy's skin {}; on another body {}; Lucia's stats: muscle (29) {}, weight (14) {}",
            piece_said(seen.0),
            piece_said(seen.1),
            stat_said(seen.2),
            stat_said(seen.3)
        ));
        said.seen = seen;
    }
    let hips = HIPS_NOW.load(Relaxed);
    if hips != said.hips {
        crate::log(&hips_said(hips));
        said.hips = hips;
    }
}

// Lucia's exercise stats: read only, with the game's own natives, on its script thread.

static BASE: AtomicUsize = AtomicUsize::new(0);
/// The natives and what they call are as this build has them.
static STATS: AtomicBool = AtomicBool::new(false);
static READ_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// The native that gives a character's id, and its bytes.
const PLAYER_ID: usize = 0x450_11f0;
#[rustfmt::skip]
const PLAYER_ID_CODE: [u8; 101] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x43, 0x48, 0x8d, 0x3d, 0xd9,
    0x32, 0x5d, 0x06, 0x48, 0x89, 0xf9, 0xe8, 0x31, 0x39, 0xb0, 0xfb, 0x48, 0x8b, 0x06, 0x48, 0x8d, 0x5c, 0x24, 0x2c, 0x48,
    0x89, 0xd9, 0x8b, 0x10, 0xe8, 0x4f, 0x5b, 0x01, 0x00, 0x48, 0x8b, 0x4e, 0x08, 0x8b, 0x03, 0x48, 0xc7, 0x01, 0x00, 0x00,
    0x00, 0x00, 0x48, 0x8b, 0x4e, 0x08, 0x89, 0x01, 0x48, 0x89, 0xf9, 0x48, 0x83, 0xc4, 0x30, 0x5b, 0x5f, 0x5e, 0xe9, 0x6d,
    0xc8, 0x89, 0x00, 0x48, 0x8b, 0x06, 0x48, 0xb9, 0x6d, 0x73, 0x22, 0x5d, 0xcb, 0x8a, 0xde, 0x0c, 0x48, 0x89, 0x08, 0xeb,
    0xab,
];
/// The native that reads a stat, and its bytes.
const STAT: usize = 0x4bf_3c60;
#[rustfmt::skip]
const STAT_CODE: [u8; 84] = [
    0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x83, 0x79, 0x10, 0x00, 0x48, 0x89, 0xce, 0x78, 0x33, 0x48, 0x8d, 0x3d, 0x6a, 0x08,
    0xee, 0x05, 0x48, 0x89, 0xf9, 0xe8, 0xc2, 0x0e, 0x41, 0xfb, 0x48, 0x8b, 0x06, 0x8b, 0x08, 0x8b, 0x50, 0x08, 0xe8, 0x35,
    0x53, 0x01, 0x00, 0x48, 0x8b, 0x4e, 0x08, 0x48, 0x98, 0x48, 0x89, 0x01, 0x48, 0x89, 0xf9, 0x48, 0x83, 0xc4, 0x28, 0x5f,
    0x5e, 0xe9, 0x0e, 0x9e, 0x1a, 0x00, 0x48, 0x8b, 0x06, 0x48, 0xb9, 0x5a, 0x1f, 0x57, 0x99, 0x0b, 0x2e, 0xea, 0x5b, 0x48,
    0x89, 0x08, 0xeb, 0xbb,
];
/// What they call, checked too before they are used.
#[rustfmt::skip]
const CALLED: [(usize, &[u8]); 5] = [
    (0x451_6d70, &[0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce, 0x89, 0xd1, 0xe8, 0xd1, 0x15, 0x70, 0xfc, 0x48, 0x85, 0xc0, 0x74, 0x0b,
        0x8b, 0x40, 0x04, 0x89, 0x06, 0x48, 0x83, 0xc4, 0x20, 0x5e, 0xc3, 0x31, 0xc0, 0xeb, 0xf4]),
    (0x4c0_8fc0, &[0x56, 0x48, 0x83, 0xec, 0x20, 0x89, 0xd6, 0xe8, 0x54, 0xdc, 0xf2, 0xfc, 0x48, 0x85, 0xc0, 0x74, 0x15, 0x48, 0x05, 0xa8,
        0x00, 0x00, 0x00, 0x89, 0xf2, 0x48, 0x89, 0xc1, 0x48, 0x83, 0xc4, 0x20, 0x5e, 0xe9, 0xda, 0x44, 0x2b, 0x01, 0x31, 0xc0, 0x48, 0x83,
        0xc4, 0x20, 0x5e, 0xc3]),
    (0x5eb_d4c0, &[0x83, 0xfa, 0x24, 0x7f, 0x07, 0x48, 0x63, 0xc2, 0x8b, 0x04, 0x81, 0xc3, 0x31, 0xc0, 0xc3]),
    (0x0c1_8350, &[0x56, 0x48, 0x8b, 0x15, 0x50, 0x34, 0xd3, 0x09, 0x8b, 0x82, 0x48, 0x01, 0x00, 0x00, 0x48, 0x8b, 0x92, 0x50, 0x01, 0x00, 0x00]),
    (0x1b3_6c20, &[0x56, 0x57, 0x48, 0x8b, 0x15, 0x7f, 0x4b, 0xe1, 0x08, 0x8b, 0x82, 0x48, 0x01, 0x00, 0x00, 0x48, 0x85, 0xc0, 0x0f, 0x84, 0xb5]),
];
/// The game's table of characters: must be there before the natives are called.
const CHARACTERS: usize = 0xa94_b7a8;
/// Lucia, and her two exercise stats.
const LUCIA: u32 = 0xd058_819f;
const MUSCLE_STAT: u64 = 29;
const WEIGHT_STAT: u64 = 14;
const EVERY: Duration = Duration::from_secs(2);

fn stats_as_read(base: usize) -> bool {
    let same = |at: usize, code: &[u8]| {
        let mut b = vec![0u8; code.len()];
        mem::bytes(base + at, &mut b) && b == code
    };
    same(PLAYER_ID, &PLAYER_ID_CODE) && same(STAT, &STAT_CODE) && CALLED.iter().all(|(at, code)| same(*at, code))
}

// The level of now, and what an outfit put together for her is to hold of it.

/// The game's exercise table: muscle, weight and the piece of each row.
#[rustfmt::skip]
const TABLE: [(u32, u32, u32); 17] = [
    (40, 40, LUCIA_PLAIN), (40, 60, 0x0493_f95d), (40, 80, 0x22a1_5897), (40, 100, 0x29a6_278b),
    (60, 40, 0xe321_3548), (60, 60, 0xd3dd_051d), (60, 80, 0xd3dd_051d), (60, 100, 0xd3dd_051d),
    (80, 40, 0x595d_fcfc), (80, 60, 0x7a9c_f563), (80, 80, 0xd3dd_051d), (80, 100, 0xd3dd_051d),
    (90, 40, 0x4f23_a9d1), (90, 60, 0x7a9c_f563), (90, 80, 0x7a9c_f563), (90, 100, 0x7a9c_f563),
    (100, 40, LEVEL_4),
];
/// Level 4's piece, and the one in its place with steroids: the same stats.
const LEVEL_4: u32 = 0x4eec_8703;
const LEVEL_4_STEROIDS: u32 = 0x60b2_aa8f;

/// The layout of the table of characters.
const GROUPS_N: usize = 0x148;
const GROUPS: usize = 0x150;
const GROUP_EACH: usize = 0x1710;
const PLACE_EACH: usize = 0x170;
const PLACE_STATS: usize = 0xb0;
/// Lucia's place in it and her id, once what is read there is what the natives say (0: not so).
static PLACE: AtomicUsize = AtomicUsize::new(0);
static PLACE_ID: AtomicU32 = AtomicU32::new(0);
/// The piece the game last put on her for her level, and the one before it, which an outfit the game kept from then
/// may still bring (0: none known since the load).
static LEVEL: AtomicU32 = AtomicU32::new(0);
static LEVEL_BEFORE: AtomicU32 = AtomicU32::new(0);

/// The place of the character `id`. Reads only.
fn place_of(table: usize, id: u32) -> Option<usize> {
    let (groups, n) = (mem::u64(table + GROUPS)? as usize, mem::u32(table + GROUPS_N)? as usize);
    (0..n.min(64)).map(|g| groups + g * GROUP_EACH).find_map(|group| {
        let mut marks = [0x80u8; 16];
        mem::bytes(group, &mut marks);
        (0..16).filter(|i| marks[*i] < 0x80).map(|i| group + 16 + i * PLACE_EACH).find(|p| mem::u32(*p) == Some(id))
    })
}

/// Her two stats as they are at this moment. Reads only, any thread.
fn stats_at(place: usize, id: u32) -> Option<(u32, u32)> {
    let stat = |which: u64| mem::u32(place + PLACE_STATS + 4 * which as usize);
    let now = (stat(MUSCLE_STAT)?, stat(WEIGHT_STAT)?);
    (place >= 0x1_0000 && mem::u32(place) == Some(id)).then_some(now)
}

/// Whether the game's two stats are those of `piece`, if they can be told.
fn stats_of(piece: u32) -> Option<bool> {
    let place = PLACE.load(Relaxed);
    if place == 0 {
        return None;
    }
    let now = stats_at(place, PLACE_ID.load(Relaxed))?;
    let row = TABLE.iter().find(|t| (t.0, t.1) == now)?.2;
    Some(row == piece || (row == LEVEL_4 && piece == LEVEL_4_STEROIDS))
}

/// A session starts: the game puts her level's piece on her again, so what was known is dropped.
pub fn session_starts() {
    LEVEL.store(0, Relaxed);
    LEVEL_BEFORE.store(0, Relaxed);
}

/// The level and the one before after an outfit that brings `brought` (its exercise pieces, in order) is asked
/// for her. An outfit with none tells nothing.
fn after((level, before): (u32, u32), brought: &[u32], stats_of: impl Fn(u32) -> Option<bool>) -> (u32, u32) {
    let Some((&last, others)) = brought.split_last() else { return (level, before) };
    let old = others.iter().rev().copied().find(|p| *p != last);
    if last == level {
        return (level, old.unwrap_or(before));
    }
    if level != 0 && last == before && stats_of(last) == Some(false) {
        return (level, before);
    }
    (last, old.unwrap_or(level))
}

/// An outfit the game put together is asked for her (`wears`). `hers`: on Mandy's body; one on Lucia's that
/// brings the plain piece tells nothing.
pub fn asked(pieces: &[(u32, u32)], hers: bool) {
    let brought: Vec<u32> = pieces.iter().map(|p| p.0).filter(|p| kept(*p) || *p == LUCIA_PLAIN).collect();
    if !hers && brought.contains(&LUCIA_PLAIN) {
        return;
    }
    let was = (LEVEL.load(Relaxed), LEVEL_BEFORE.load(Relaxed));
    let now = after(was, &brought, stats_of);
    if now != was {
        LEVEL.store(now.0, Relaxed);
        LEVEL_BEFORE.store(now.1, Relaxed);
    }
    if now.0 != was.0 {
        crate::log(&format!("fitness: the game puts her level's piece on her: {}", level_said(now.0)));
    }
}

/// Her level's piece (`LUCIA_PLAIN`: none for Mandy). `None`: not known, or her exercise is off: outfits keep
/// what they bring.
fn level_now() -> Option<u32> {
    Some(LEVEL.load(Relaxed)).filter(|p| *p != 0 && ACTIVE.load(Relaxed))
}

/// The exercise piece of a list that counts: the last (0: none, as Mandy is at the plain level).
fn exercise_of(pieces: &[(u32, u32)]) -> u32 {
    pieces.iter().rev().find(|p| kept(p.0)).map_or(0, |p| p.0)
}

/// Whether `held` is the piece of the level `now`.
fn of_level(now: u32, held: u32) -> bool {
    held == if now == LUCIA_PLAIN { 0 } else { now }
}

/// What a list is to hold in place of what it does (`LUCIA_PLAIN`: none). `None`: it stays as it is.
/// `ruled`: the outfit was put together by the game for her on Mandy's body (`wears`), not one of the story's.
fn due(held: u32, ruled: bool) -> Option<u32> {
    if !ruled {
        return None;
    }
    // A piece the stats bear out is never taken away, even if its coming was missed.
    level_now().filter(|now| !of_level(*now, held) && !(held != 0 && stats_of(held) == Some(true)))
}

/// A list with the exercise piece `now` where the game puts it, right after her torso, and no other.
fn with_level(all: Vec<(u32, u32)>, now: u32) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = all.into_iter().filter(|p| !kept(p.0)).collect();
    if now != LUCIA_PLAIN {
        let at = out.iter().position(|p| p.0 == MANDY_TORSO).map_or(out.len(), |i| i + 1);
        out.insert(at, (now, 0x44e2_1c90));
    }
    out
}

/// The pieces made of an outfit asked for, for Mandy, at her level of now.
pub fn levelled(all: Vec<(u32, u32)>, ruled: bool) -> Vec<(u32, u32)> {
    let held = exercise_of(&all);
    let Some(now) = due(held, ruled) else { return all };
    if let Ok(mut said) = LEVELLED.lock() {
        if *said != (held, now) {
            *said = (held, now);
            crate::log(&format!("fitness: an outfit asked for her has {}, her level is {}: made with it (said once for each)", level_said(held), level_said(now)));
        }
    }
    with_level(all, now)
}
static LEVELLED: Mutex<(u32, u32)> = Mutex::new((0, 0));

/// Whether a look made here, asked for again, is at the game's level of now.
pub fn holds_level(made: &[(u32, u32)], ruled: bool) -> bool {
    due(exercise_of(made), ruled).is_none()
}

/// The part of a look's key for the level (0: the plain one, or not told): as `states::signature`.
pub fn level_key() -> u64 {
    level_now().filter(|p| *p != LUCIA_PLAIN).map_or(0, |p| u64::from(p).wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

fn level_said(p: u32) -> String {
    if kept(p) { format!("the piece {p:08x}") } else { "no exercise piece".into() }
}

/// Whether what she has on is at her level: told when it is not for two reads in a row, and once it is again.
static LOST: AtomicU8 = AtomicU8::new(0);
fn watch() {
    let Some(worn) = crate::wears::worn_now() else { return };
    let held = exercise_of(&worn);
    match (due(held, true), LOST.load(Relaxed)) {
        (Some(now), n @ 0..=1) => {
            LOST.store(n + 1, Relaxed);
            if n == 1 {
                crate::log(&format!("fitness: NOT at her level: what she has on has {}, her level is {}", level_said(held), level_said(now)));
            }
        }
        (None, n) if n != 0 => {
            LOST.store(0, Relaxed);
            if n == 2 {
                crate::log(&format!("fitness: what she has on is at her level again: {}", level_said(held)));
            }
        }
        _ => {}
    }
}

/// Every frame, on the game's script thread (VISE): Lucia's stats of exercise, every 2 s. Reads only.
pub fn frame() {
    let base = BASE.load(Relaxed);
    if base == 0 || !STATS.load(Relaxed) || crate::wears::player() < 0x1_0000 || crate::wears::busy() {
        return;
    }
    let Ok(mut at) = READ_AT.try_lock() else { return };
    if at.is_some_and(|t| t.elapsed() < EVERY) {
        return;
    }
    *at = Some(Instant::now());
    let Some(table) = mem::u64(base + CHARACTERS).filter(|t| *t >= 0x1_0000) else { return };
    // SAFETY: the natives were checked whole with what they call (`install`); on the game's script
    // thread, with the arguments the scripts give them.
    unsafe {
        let id = crate::states::native(base, PLAYER_ID, &[u64::from(LUCIA)]) as u32;
        let stat = |which: u64| crate::states::native(base, STAT, &[u64::from(id), which]) as i64;
        let (muscle, weight) = (stat(MUSCLE_STAT), stat(WEIGHT_STAT));
        STAT_MUSCLE.store(muscle, Relaxed);
        STAT_WEIGHT.store(weight, Relaxed);
        // Her place, for `stats_of`: only while it says what the natives do.
        let place = place_of(table as usize, id).filter(|p| stats_at(*p, id).is_some_and(|s| (i64::from(s.0), i64::from(s.1)) == (muscle, weight)));
        PLACE_ID.store(id, Relaxed);
        if PLACE.swap(place.unwrap_or(0), Relaxed) == 0 && place.is_some() {
            crate::log(&format!("fitness: her stats are found in the game's own table too: muscle {muscle}, weight {weight}"));
        }
    }
    watch();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Held by each test that turns switches (they run at once).
    use crate::waist::SWITCHES;

    /// The bit of the first rig of `waistrigs`.
    const MID: u8 = 1;

    /// The exercise table gives each pair of stats one piece, all of them known here.
    #[test]
    fn the_levels_table() {
        for (i, a) in TABLE.iter().enumerate() {
            assert!(a.2 == LUCIA_PLAIN || kept(a.2), "{:08x}", a.2);
            assert!(!TABLE[..i].iter().any(|b| (b.0, b.1) == (a.0, a.1)));
        }
        assert!(MUSCLE.contains(&LEVEL_4) && MUSCLE.contains(&LEVEL_4_STEROIDS));
        assert!(MUSCLE.iter().chain(&WEIGHT).all(|p| *p == LEVEL_4_STEROIDS || TABLE.iter().any(|t| t.2 == *p)));
    }

    /// The level is that of the piece the game last put on her, whatever the outfits it kept bring.
    #[test]
    fn the_level_the_game_put() {
        let (one, two, thin) = (0xe321_3548, 0x595d_fcfc, LUCIA_PLAIN);
        let stats = |now: u32| move |p: u32| Some(p == now);
        // A load: the plain piece, or the level's; then nothing new in what she is asked to wear.
        assert_eq!(after((0, 0), &[thin], stats(thin)), (thin, 0));
        assert_eq!(after((0, 0), &[one, one], stats(one)), (one, 0));
        assert_eq!(after((thin, 0), &[], stats(thin)), (thin, 0));
        // A level reached: its stats come before its piece, and do not count alone.
        assert_eq!(after((thin, 0), &[], stats(one)), (thin, 0));
        assert_eq!(after((thin, 0), &[one], stats(one)), (one, thin));
        // The dress was refused and her outfit was kept without it: she still has it.
        assert_eq!(after((one, thin), &[], stats(one)), (one, thin));
        assert_eq!(after((one, thin), &[one, two], stats(two)), (two, one));
        // Refused with the old one kept: not hers any more; nor at the plain level.
        assert_eq!(after((two, one), &[one], stats(two)), (two, one));
        assert_eq!(after((two, one), &[two, thin], stats(thin)), (thin, two));
        assert_eq!(after((thin, two), &[two], stats(thin)), (thin, two));
        // Back at it for real, by its stats.
        assert_eq!(after((thin, two), &[two], stats(two)), (two, thin));
        // A save that kept one of a level gone: known by the plain piece put after it at the load.
        let kept_one = after((0, 0), &[LEVEL_4, thin], stats(thin));
        assert_eq!(after(kept_one, &[LEVEL_4], stats(thin)), (thin, LEVEL_4));
        // The stats not to be read: as the outfit says, as before.
        assert_eq!(after((thin, two), &[two], |_| None), (two, thin));
        assert!(of_level(thin, 0) && of_level(one, one) && !of_level(one, 0) && !of_level(thin, one));
    }

    /// The level's piece goes right after her torso, one alone; at the plain level none.
    #[test]
    fn the_levels_piece_in_its_place() {
        let of = |l: &[u32]| l.iter().map(|c| (*c, 0x44e2_1c90)).collect::<Vec<_>>();
        let worn = of(&[MANDY_HEAD, MANDY_TORSO, MANDY_LEGS, 0x5d85_91e7]);
        assert_eq!(with_level(worn.clone(), 0xe321_3548), of(&[MANDY_HEAD, MANDY_TORSO, 0xe321_3548, MANDY_LEGS, 0x5d85_91e7]));
        assert_eq!(with_level(with_level(worn.clone(), 0xe321_3548), 0x595d_fcfc), of(&[MANDY_HEAD, MANDY_TORSO, 0x595d_fcfc, MANDY_LEGS, 0x5d85_91e7]));
        assert_eq!(with_level(with_level(worn.clone(), 0xe321_3548), LUCIA_PLAIN), worn);
        assert_eq!(exercise_of(&of(&[0xe321_3548, MANDY_TORSO, 0x595d_fcfc])), 0x595d_fcfc);
        assert_eq!(exercise_of(&worn), 0);
    }

    /// Her place in the table of characters is found by her id.
    #[test]
    fn her_place_among_the_characters() {
        let mut groups = vec![0u8; 2 * GROUP_EACH];
        let mut put = |at: usize, v: u32| groups[at..at + 4].copy_from_slice(&v.to_le_bytes());
        for m in 0..4 {
            put(4 * m, 0x8080_8080);
            put(GROUP_EACH + 4 * m, 0x8080_8080);
        }
        let her = GROUP_EACH + 16 + 5 * PLACE_EACH;
        // The same id in an empty place.
        put(16 + 2 * PLACE_EACH, 77);
        put(her, 77);
        put(her + PLACE_STATS + 4 * MUSCLE_STAT as usize, 60);
        put(her + PLACE_STATS + 4 * WEIGHT_STAT as usize, 40);
        groups[GROUP_EACH + 5] = 0x11;
        let mut table = vec![0u8; GROUPS + 8];
        table[GROUPS_N..][..4].copy_from_slice(&2u32.to_le_bytes());
        table[GROUPS..][..8].copy_from_slice(&(groups.as_ptr() as u64).to_le_bytes());
        let place = place_of(table.as_ptr() as usize, 77).unwrap();
        assert_eq!(place, groups.as_ptr() as usize + her);
        assert_eq!(stats_at(place, 77), Some((60, 40)));
        assert_eq!(stats_at(place, 78), None);
        assert_eq!(place_of(table.as_ptr() as usize, 78), None);
    }

    fn list_of(pieces: &[u32]) -> (Vec<u8>, Vec<u8>) {
        let mut items = vec![0u8; pieces.len() * LIST_EACH];
        for (i, p) in pieces.iter().enumerate() {
            items[i * LIST_EACH..][..4].copy_from_slice(&p.to_le_bytes());
        }
        let mut list = vec![0u8; LIST_PIECES + 8];
        list[LIST_COUNT..][..4].copy_from_slice(&(pieces.len() as u32).to_le_bytes());
        list[LIST_PIECES..][..8].copy_from_slice(&(items.as_ptr() as u64).to_le_bytes());
        (list, items)
    }

    struct Worn {
        component: Vec<u8>,
        _blocks: Vec<Vec<u8>>,
        _records: Vec<Vec<u8>>,
    }

    fn worn_of(pieces: &[u32]) -> Worn {
        worn_as(&pieces.iter().map(|p| (*p, 0x44e2_1c90)).collect::<Vec<_>>())
    }

    fn worn_as(pieces: &[(u32, u32)]) -> Worn {
        let records: Vec<Vec<u8>> = pieces
            .iter()
            .map(|p| {
                // One buffer stands for both the piece's record and the variant's.
                let mut r = vec![0u8; RECORD_PIECE + 8];
                r[RECORD_PIECE..][..4].copy_from_slice(&p.0.to_le_bytes());
                r[VARIANT_HASH..][..4].copy_from_slice(&p.1.to_le_bytes());
                r
            })
            .collect();
        let blocks: Vec<Vec<u8>> = records
            .chunks(3)
            .map(|three| {
                let mut b = vec![0u8; 3 * WORN_EACH];
                for (i, r) in three.iter().enumerate() {
                    b[i * WORN_EACH..][..8].copy_from_slice(&(r.as_ptr() as u64).to_le_bytes());
                    b[i * WORN_EACH + WORN_VARIANT..][..8].copy_from_slice(&(r.as_ptr() as u64).to_le_bytes());
                }
                b
            })
            .collect();
        let mut component = vec![0u8; WORN_BLOCKS + 8 * blocks.len().max(1)];
        component[WORN_COUNT..][..4].copy_from_slice(&(pieces.len() as u32).to_le_bytes());
        for (i, b) in blocks.iter().enumerate() {
            component[WORN_BLOCKS + i * 8..][..8].copy_from_slice(&(b.as_ptr() as u64).to_le_bytes());
        }
        Worn { component, _blocks: blocks, _records: records }
    }

    fn regs() -> Regs {
        Regs { r11: 0, r10: 0, r9: 0, r8: 0, rdx: 0, rcx: 0, rax: 0x77, flags: 0, ret: 0 }
    }

    /// The hooks answer otherwise only for a marked list, and with the switch off only take off.
    #[test]
    fn the_rule_of_the_mark() {
        let _held = SWITCHES.lock().unwrap_or_else(|e| e.into_inner());
        let held = |pieces: &[u32]| {
            let mut h = Held::default();
            pieces.iter().for_each(|p| h.add(*p));
            h.trained()
        };
        assert!(held(&[0x1111_1111, MANDY_TORSO, 0x4f23_a9d1]));
        assert!(held(&[MANDY_LEGS, 0x60b2_aa8f]));
        assert!(!held(&[MANDY_TORSO, MANDY_LEGS, LUCIA_PLAIN]));
        assert!(!held(&[LUCIA_TORSO, LUCIA_LEGS, 0x4f23_a9d1]));
        assert!(!held(&[0x0493_f95d, MANDY_TORSO]));
        for m in MUSCLE {
            assert!(held(&[MANDY_TORSO, m]));
        }

        // The lists as the hooks read them.
        let (list, _items) = list_of(&[0x9342_c964, MANDY_TORSO, 0x4eec_8703, MANDY_LEGS]);
        let h = unsafe { list_held(list.as_ptr() as u64) };
        assert!(h.trained() && h.muscle == 0x4eec_8703);
        let (plain, _p) = list_of(&[MANDY_TORSO, MANDY_LEGS]);
        assert!(!unsafe { list_held(plain.as_ptr() as u64) }.trained());
        assert!(!unsafe { list_held(0) }.trained());
        let worn = worn_of(&[0x1, MANDY_LEGS, 0x2, 0x3, 0x595d_fcfc]);
        assert!(unsafe { worn_held(worn.component.as_ptr() as u64) }.trained());
        let lucia = worn_of(&[LUCIA_TORSO, 0x595d_fcfc]);
        assert!(!unsafe { worn_held(lucia.component.as_ptr() as u64) }.trained());

        // G1 and G4 with the switch on: marks of this thread only.
        ACTIVE.store(true, Relaxed);
        let mut r = Regs { rcx: list.as_ptr() as u64, ..regs() };
        unsafe { ready_entered(&mut r) };
        assert!(Marks::get(READY_TRAINED) && !Marks::get(SHAPE_TRAINED));
        assert_eq!(MUSCLE_ON_MANDY.load(Relaxed), 0x4eec_8703);
        let mut r = Regs { rcx: worn.component.as_ptr() as u64, ..regs() };
        unsafe { shape_entered(&mut r) };
        assert!(Marks::get(SHAPE_TRAINED));
        let other = std::thread::spawn(|| (Marks::get(READY_TRAINED), Marks::get(SHAPE_TRAINED))).join().unwrap();
        assert_eq!(other, (false, false));

        // G2: her skins and the plain piece name nothing, and the call is left out; others go on.
        for piece in [MANDY_TORSO, MANDY_LEGS, LUCIA_PLAIN] {
            let mut name = 0xfa71_3808u32;
            let mut r = Regs { rcx: &mut name as *mut u32 as u64, r8: u64::from(piece), ..regs() };
            unsafe { name_asked(&mut r) };
            assert_eq!((name, r.rax), (0, 1), "{piece:08x}");
        }
        for piece in [0x4eec_8703, LUCIA_TORSO, 0x9342_c964] {
            let mut name = 7u32;
            let mut r = Regs { rcx: &mut name as *mut u32 as u64, r8: u64::from(piece), ..regs() };
            unsafe { name_asked(&mut r) };
            assert_eq!((name, r.rax), (7, 0), "{piece:08x}");
        }
        // G3: her torso and legs to Lucia's for a muscle relief; the plain relief stays hers.
        for (mine, lucias) in [(MANDY_TORSO, LUCIA_TORSO), (MANDY_LEGS, LUCIA_LEGS)] {
            for relief in MUSCLE_RELIEF {
                let mut r = Regs { rdx: u64::from(mine), r8: u64::from(relief), ..regs() };
                unsafe { maps_asked(&mut r) };
                assert_eq!(r.rdx, u64::from(lucias));
            }
            let mut r = Regs { rdx: u64::from(mine), r8: 0xfa71_3808, ..regs() };
            unsafe { maps_asked(&mut r) };
            assert_eq!(r.rdx, u64::from(mine));
        }
        let mut r = Regs { rdx: 0x9342_c964, r8: u64::from(MUSCLE_RELIEF[0]), ..regs() };
        unsafe { maps_asked(&mut r) };
        assert_eq!(r.rdx, 0x9342_c964);

        // An untrained list after it: nothing more.
        let mut r = Regs { rcx: plain.as_ptr() as u64, ..regs() };
        unsafe { ready_entered(&mut r) };
        assert!(!Marks::get(READY_TRAINED));
        let mut name = 5u32;
        let mut r = Regs { rcx: &mut name as *mut u32 as u64, r8: u64::from(MANDY_TORSO), ..regs() };
        unsafe { name_asked(&mut r) };
        assert_eq!((name, r.rax), (5, 0));
        let mut r = Regs { rdx: u64::from(MANDY_TORSO), r8: u64::from(MUSCLE_RELIEF[3]), ..regs() };
        unsafe { maps_asked(&mut r) };
        assert_eq!(r.rdx, u64::from(MANDY_TORSO));

        // G5 marks a trained list with the switch off too: what it put on before is to come off.
        ACTIVE.store(false, Relaxed);
        let mut r = Regs { rcx: worn.component.as_ptr() as u64, ..regs() };
        unsafe { taken_off_entered(&mut r) };
        assert!(Marks::get(SHAPE_TRAINED));
        let mut r = Regs { rcx: lucia.component.as_ptr() as u64, ..regs() };
        unsafe { taken_off_entered(&mut r) };
        assert!(!Marks::get(SHAPE_TRAINED));

        // The switch off: no mark even for a trained list.
        let mut r = Regs { rcx: list.as_ptr() as u64, ..regs() };
        unsafe { ready_entered(&mut r) };
        let mut r = Regs { rcx: worn.component.as_ptr() as u64, ..regs() };
        unsafe { shape_entered(&mut r) };
        assert!(!Marks::get(READY_TRAINED) && !Marks::get(SHAPE_TRAINED));
    }

    /// The five preset lists, each with room for `fit`.
    struct Lists {
        head: Box<[u64; 2]>,
        _each: Box<[[u64; 2]; 5]>,
        room: Vec<Vec<u32>>,
    }

    fn lists_of(fit: u32) -> Lists {
        let mut room: Vec<Vec<u32>> = (0..5).map(|_| vec![0u32; fit as usize]).collect();
        let each: Box<[[u64; 2]; 5]> = Box::new(std::array::from_fn(|i| [u64::from(fit), room[i].as_mut_ptr() as u64]));
        Lists { head: Box::new([5 << 32, each.as_ptr() as u64]), _each: each, room }
    }

    impl Lists {
        fn at(&self) -> u64 {
            self.head.as_ptr() as u64
        }
        /// What the caller reads of list `i`.
        fn of(&self, i: usize) -> Vec<u32> {
            // SAFETY: the test's own list: how many there are, at +4.
            let n = unsafe { read_volatile((self.head[1] as usize + i * PRESET_LIST + 4) as *const u32) } as usize;
            (0..n).map(|k| unsafe { read_volatile(self.room[i].as_ptr().add(k)) }).collect()
        }
    }

    fn put_on(piece: u32, lists: &Lists) -> u64 {
        let mut r = Regs { rdx: u64::from(piece), r8: lists.at(), ..regs() };
        unsafe { put_on_asked(&mut r) };
        r.rax
    }

    /// What `GROWN` gives at a level, by zone of the game's: the whole body's value where no zone has its own.
    fn shape_at(level: Option<usize>) -> Vec<(&'static str, u8)> {
        let value = |g: &Grown| level.map_or(g.hers, |l| g.to[l].0);
        let whole = value(&GROWN[0]);
        let mut out: Vec<(&'static str, u8)> = GROWN[1..].iter().map(|g| (g.zone, value(g))).collect();
        out.extend(["belly", "muffin", "neck"].map(|z| (z, whole)));
        out
    }

    /// Her own shape only grows from her values, within its limits.
    #[test]
    fn her_shape_only_grows() {
        let hers = shape_at(None);
        let mut before = hers.clone();
        for level in 0..5 {
            let now = shape_at(Some(level));
            for ((zone, was), (z, is)) in before.iter().zip(&now) {
                assert!(zone == z && is >= was && *is <= 10, "{zone} at level {}: {was} to {is}", level + 1);
            }
            let of = |all: &[(&str, u8)], z: &str| all.iter().find(|a| a.0 == z).unwrap().1;
            assert!(of(&now, "glutes, weight") > of(&hers, "glutes, weight"));
            assert!(level == 0 || of(&now, "glutes") > of(&hers, "glutes"));
            assert!(of(&now, "glutes") <= 6 && of(&now, "glutes, weight") <= 4);
            assert!(of(&now, "thighs") <= 2 && of(&now, "thighs, weight") == 4);
            assert!(of(&now, "belly") <= 4 && of(&now, "muffin") <= 4);
            assert_eq!((of(&now, "hips"), of(&now, "chest"), of(&now, "hips, weight")), (2, 2, 2));
            before = now;
        }
        assert!((1..5).all(|l| shape_at(Some(l)) != shape_at(Some(l - 1))));
        let all: Vec<(&str, u8, u32)> = GROWN.iter().flat_map(|g| g.to.iter().map(|t| (g.zone, t.0, t.1))).collect();
        for a in &all {
            for b in &all {
                assert_eq!((a.0, a.1) == (b.0, b.1), a.2 == b.2, "{a:x?} {b:x?}");
            }
        }
        assert!(GROWN.iter().filter(|g| g.list == ZONE).count() <= 0x20);
        assert_eq!((TAGS[WHOLE], TAGS[ZONE]), (0x3631_3cc7, 0x6b3f_b5a6));
        assert_eq!(MUSCLE.map(|m| level_of(m).unwrap()), [0, 0, 1, 1, 2, 3, 4]);
        assert_eq!(level_of(LUCIA_PLAIN), None);
    }

    /// What each piece gives where a shape is put on (G6) and taken off (G7).
    #[test]
    fn the_pieces_that_give_way() {
        let _held = SWITCHES.lock().unwrap_or_else(|e| e.into_inner());
        assert!(MANDY_SHAPE.contains(&0x75d9_6b01));
        std::thread::spawn(|| {
            let (calves, others) = (0xe2cf_81e3, [MANDY_HEAD, LUCIA_PLAIN, 0xa58d_2940, MANDY_HIPS]);
            let mark = |lucias: bool, relief: bool| {
                Marks::set(SHAPE_TRAINED, true);
                Marks::set(SHAPE_LUCIAS, lucias);
                Marks::set(SHAPE_RELIEF, relief);
            };
            // Her own shape.
            mark(false, false);
            for p in MANDY_SHAPE.into_iter().chain(MANDY_WEIGHT) {
                let l = lists_of(0x20);
                assert_eq!(put_on(p, &l), 0x100, "{p:08x}");
                assert!((0..5).all(|i| l.of(i).is_empty()));
            }
            for p in others.into_iter().chain([calves]) {
                assert_eq!(put_on(p, &lists_of(0x20)), 0, "{p:08x}");
            }
            for m in MUSCLE {
                let (l, level) = (lists_of(0x20), level_of(m).unwrap());
                assert_eq!(put_on(m, &l), 0x101, "{m:08x}");
                assert_eq!(l.of(WHOLE), [GROWN[0].to[level].1]);
                assert_eq!(l.of(ZONE), GROWN[1..].iter().map(|g| g.to[level].1).collect::<Vec<_>>());
                assert!([1, 3, 4].iter().all(|i| l.of(*i).is_empty()));
            }
            // No room for all, or not the game's lists: nothing written, and the piece's own as before.
            let l = lists_of(12);
            assert_eq!(put_on(MUSCLE[4], &l), 0);
            assert!((0..5).all(|i| l.of(i).is_empty()));
            let mut l = lists_of(0x20);
            l.head[0] = 4 << 32;
            assert_eq!(put_on(MUSCLE[4], &l), 0);
            let mut r = Regs { rdx: u64::from(MUSCLE[4]), r8: 0, ..regs() };
            unsafe { put_on_asked(&mut r) };
            assert_eq!(r.rax, 0);

            // Lucia's muscle: her shape pieces alone give way.
            mark(true, false);
            for p in MANDY_SHAPE {
                assert_eq!(put_on(p, &lists_of(0x20)), 0x100, "{p:08x}");
            }
            for p in MANDY_WEIGHT.into_iter().chain(MUSCLE).chain(others).chain([calves]) {
                let l = lists_of(0x20);
                assert_eq!(put_on(p, &l), 0, "{p:08x}");
                assert!((0..5).all(|i| l.of(i).is_empty()));
            }
            // The relief alone: the muscle piece alone.
            mark(false, true);
            for p in MUSCLE {
                assert_eq!(put_on(p, &lists_of(0x20)), 0x100, "{p:08x}");
            }
            for p in MANDY_SHAPE.into_iter().chain(MANDY_WEIGHT).chain(others) {
                assert_eq!(put_on(p, &lists_of(0x20)), 0, "{p:08x}");
            }

            // Taken off: all goes on to the game's own, with hers before the muscle piece's own.
            LISTS.store(true, Relaxed);
            let off = |piece: u32| {
                let l = lists_of(0x20);
                let mut r = Regs { rdx: u64::from(piece), r8: l.at(), ..regs() };
                unsafe { taken_off_asked(&mut r) };
                assert_eq!(r.rax, 0, "{piece:08x}");
                l
            };
            for (lucias, relief) in [(false, false), (true, false), (false, true)] {
                mark(lucias, relief);
                for p in MANDY_SHAPE.into_iter().chain(MANDY_WEIGHT).chain(others) {
                    assert!((0..5).all(|i| off(p).of(i).is_empty()));
                }
                assert_eq!(off(MUSCLE[6]).of(ZONE).len(), GROWN.len() - 1);
            }

            // Not a trained Mandy: nothing anywhere.
            mark(false, false);
            Marks::set(SHAPE_TRAINED, false);
            for p in MANDY_SHAPE.into_iter().chain(MANDY_WEIGHT).chain(MUSCLE).chain(others) {
                assert_eq!(put_on(p, &lists_of(0x20)), 0, "{p:08x}");
                assert!((0..5).all(|i| off(p).of(i).is_empty()));
            }
        })
        .join()
        .unwrap();
        // Of the exercise pieces, all are hers to keep but Lucia's plain one; none is a skin to learn.
        assert!(MUSCLE.iter().chain(&WEIGHT).all(|p| kept(*p) && is_piece(*p)));
        assert!(!kept(LUCIA_PLAIN) && is_piece(LUCIA_PLAIN));
        assert!(MANDY_WEIGHT.iter().chain(&MANDY_SHAPE).all(|p| !is_piece(*p)));
        // None of the exercise slot's pieces is a state of the game's (dirt, make-up).
        assert!(MUSCLE.iter().chain(&WEIGHT).all(|p| !crate::states::known_state(*p)));
    }

    /// The tables of `hipwear` are sorted and consistent, and `failing` and `follows` read them.
    #[test]
    fn the_garments_of_a_middle_waist() {
        assert!(hipwear::FAILING.is_sorted_by(|a, b| a < b) && hipwear::FAILING_BUT.is_sorted_by(|a, b| a < b));
        assert!(hipwear::FAILING_BUT.iter().all(|b| hipwear::FAILING.binary_search(&b.0).is_err()));
        let never = || -> Option<u32> { panic!("asked for") };
        assert!(failing(0x5d85_91e7, never) && failing(0xd41c_cd1c, never));
        let another = || Some(1);
        for (piece, but) in hipwear::FAILING_BUT {
            assert!(failing(piece, another) && !failing(piece, || Some(but)) && !failing(piece, || None));
        }
        // None is a piece the hooks look for.
        assert!(!hipwear::FAILING.iter().any(|p| is_piece(*p) || MANDY_SHAPE.contains(p) || MANDY_WEIGHT.contains(p)));
        assert!(hipwear::FOLLOWING.is_sorted_by_key(|f| f.0) && follows(0x5d85_91e7) == MID && follows(0) == 0);
        assert!(hipwear::FOLLOWING.iter().all(|f| failing(f.0, another) && f.1 != 0 && usize::from(f.1) < 1 << crate::waistrigs::RIGS.len()));
        // With all of them corrected none is left with 0.3.
        assert!(hipwear::FAILING.iter().chain(hipwear::FAILING_BUT.iter().map(|b| &b.0)).all(|p| follows(*p) != 0));
    }

    /// Her hip width stays with a garment whose waistband follows her hips; 0.3 with any other of `hipwear`.
    #[test]
    fn her_hips_where_the_waistband_follows() {
        let _held = SWITCHES.lock().unwrap_or_else(|e| e.into_inner());
        let cargo = 0x5d85_91e7;
        // One of another rig.
        let &(loose, other) = hipwear::FOLLOWING.iter().find(|f| f.1 & MID == 0 && failing(f.0, || None)).unwrap();
        let held = |pieces: &[u32]| {
            let worn = worn_of(&[&[MANDY_HEAD, MANDY_HIPS, MANDY_TORSO, MANDY_LEGS], pieces].concat());
            unsafe { worn_held(worn.component.as_ptr() as u64) }
        };
        let three = |p: u32| Some((Width::Three, p));
        for rigs in [0, MID, other, MID | other, u8::MAX] {
            waist::set_following(rigs);
            // Each by its own rig alone.
            for (piece, of) in [(cargo, MID), (loose, other)] {
                let on = rigs & of == of;
                assert_eq!((held(&[piece]).narrowed(), held(&[piece]).followed()), (if on { None } else { three(piece) }, on));
                if !on {
                    for with in [cargo, loose].into_iter().filter(|w| rigs & follows(*w) != 0) {
                        assert_eq!((held(&[piece, with]).narrowed(), held(&[with, piece]).narrowed()), (three(piece), three(piece)));
                    }
                }
            }
            assert_eq!((held(&[]).narrowed(), held(&[]).followed()), (None, false));
        }
        // As the hook of the shape takes it, and what the log says.
        ACTIVE.store(false, Relaxed);
        HIPS.store(true, Relaxed);
        LISTS.store(true, Relaxed);
        for (on, piece, marked, now) in [
            (MID, cargo, None, u64::from(cargo) << 8 | 0x16),
            (0, cargo, Width::Three.preset(), HIPS_OWN),
            (other, cargo, Width::Three.preset(), HIPS_OWN),
            (other, loose, None, u64::from(loose) << 8 | 0x16),
            (MID, loose, Width::Three.preset(), HIPS_OWN),
        ] {
            waist::set_following(on);
            HIPS_NOW.store(HIPS_OWN, Relaxed);
            let worn = worn_of(&[MANDY_HEAD, MANDY_HIPS, MANDY_TORSO, MANDY_LEGS, piece]);
            let mut r = Regs { rcx: worn.component.as_ptr() as u64, ..regs() };
            unsafe { shape_entered(&mut r) };
            assert_eq!((hips_marked(), HIPS_NOW.load(Relaxed)), (marked, now));
        }
        waist::set_following(MID);
        assert_eq!(hips_said(u64::from(cargo) << 8 | 0x16), "fitness: her hip width is her own, 0.6, with the garment 5d8591e7 on: its waistband follows her hips");
        assert!(hips_said(u64::from(cargo) << 8 | 0x23).ends_with("0.6 when she is next dressed)"));
        assert_eq!(hips_said(u64::from(cargo) << 8 | 3), "fitness: her hip width is 0.3 in place of 0.6, for the garment 5d8591e7");
        waist::set_following(0);
        assert_eq!(
            hips_said(u64::from(cargo) << 8 | 0x23),
            "fitness: her hip width is 0.3 in place of 0.6, for the garment 5d8591e7 (the waistbands' hook is not placed)"
        );
        HIPS.store(false, Relaxed);
        LISTS.store(false, Relaxed);
    }

    /// With no waistband following: 0.3 with a garment of `hipwear` on, only on her own body and with the mod on.
    #[test]
    fn her_hips_by_what_she_wears() {
        let _held = SWITCHES.lock().unwrap_or_else(|e| e.into_inner());
        waist::set_following(0);
        const HER: [u32; 4] = [MANDY_HEAD, MANDY_HIPS, MANDY_TORSO, MANDY_LEGS];
        const THREE: u32 = 0xda96_af65;
        let set = |training: bool, hips: bool, lists: bool| {
            ACTIVE.store(training, Relaxed);
            HIPS.store(hips, Relaxed);
            LISTS.store(lists, Relaxed);
        };
        // What the piece of her hip width gives where a list's shape is put on: the answer, and the lists.
        let hips_of = |pieces: &[(u32, u32)], fit: u32| {
            let worn = worn_as(pieces);
            let mut r = Regs { rcx: worn.component.as_ptr() as u64, ..regs() };
            unsafe { shape_entered(&mut r) };
            let l = lists_of(fit);
            let rax = put_on(MANDY_HIPS, &l);
            assert!([0, 1, 3, 4].iter().all(|i| l.of(*i).is_empty()));
            (rax, l.of(ZONE))
        };
        let with = |more: &[u32]| HER.iter().chain(more).map(|p| (*p, 0x44e2_1c90)).collect::<Vec<_>>();
        let (cargo, shorts, high) = (0x5d85_91e7, 0xf7b4_7268, 0x0595_ad5a);
        let hers = (0, vec![]);
        let narrow = (0x101, vec![THREE]);
        // Untrained, and at every level, with the training shown or not.
        for training in [true, false] {
            set(training, true, true);
            assert_eq!(hips_of(&with(&[cargo]), 0x20), narrow);
            assert_eq!(HIPS_NOW.load(Relaxed), u64::from(cargo) << 8 | 3 | HIPS_NOT_YET);
            assert_eq!(shape_marked(), None);
            // Another pair of trousers: 0.6 again.
            assert_eq!(hips_of(&with(&[high]), 0x20), hers);
            assert_eq!(HIPS_NOW.load(Relaxed), HIPS_OWN);
            assert_eq!(hips_of(&with(&[shorts]), 0x20), hers);
            assert_eq!(hips_of(&with(&[]), 0x20), hers);
            for m in MUSCLE {
                assert_eq!(hips_of(&with(&[m, cargo]), 0x20), narrow);
                assert_eq!(shape_marked(), training.then_some(Shape::Hers));
                assert_eq!(hips_of(&with(&[cargo, m]), 0x20), narrow);
                assert_eq!(hips_of(&with(&[m, high]), 0x20), hers);
            }
        }
        // The variant matters only for the pieces listed by exception.
        assert_eq!(hips_of(&[with(&[]), vec![(cargo, 0x0ca9_532a)]].concat(), 0x20), narrow);
        let (piece, but) = hipwear::FAILING_BUT[0];
        assert_eq!(hips_of(&[with(&[]), vec![(piece, but)]].concat(), 0x20), hers);
        assert_eq!(hips_of(&[with(&[]), vec![(piece, 0x44e2_1c90)]].concat(), 0x20), narrow);
        // Nothing on other bodies.
        for body in [vec![LUCIA_TORSO, LUCIA_LEGS, cargo], vec![MANDY_TORSO, MANDY_LEGS, MANDY_HIPS, cargo], vec![MANDY_HEAD, MANDY_HIPS, cargo], vec![MANDY_HEAD, MANDY_TORSO, cargo]] {
            let body: Vec<(u32, u32)> = body.into_iter().map(|p| (p, 0x44e2_1c90)).collect();
            HIPS_NOW.store(1, Relaxed);
            assert_eq!(hips_of(&body, 0x20), hers);
            assert_eq!(HIPS_NOW.load(Relaxed), 1);
        }
        // The mod off or Lucia not Mandy; the game's lists not as expected; no room in them.
        set(true, false, true);
        assert_eq!(hips_of(&with(&[cargo]), 0x20), hers);
        set(true, true, false);
        assert_eq!(hips_of(&with(&[cargo]), 0x20), hers);
        set(true, true, true);
        assert_eq!(hips_of(&with(&[cargo]), 0), hers);
        // Taken off, whatever is worn: her piece's own preset, of the same zone.
        assert_eq!(hips_of(&with(&[cargo]), 0x20), narrow);
        let l = lists_of(0x20);
        let mut r = Regs { rdx: u64::from(MANDY_HIPS), r8: l.at(), ..regs() };
        unsafe { taken_off_asked(&mut r) };
        assert_eq!((r.rax, l.of(ZONE).len()), (0, 0));
        // What the log says of it.
        assert_eq!(hips_said(0x00a1_2e9c << 8 | 3), "fitness: her hip width is 0.3 in place of 0.6, for the garment 00a12e9c");
        assert!(hips_said(HIPS_OWN).contains("her own, 0.6"));

        set(false, false, false);
    }

    /// The marks' table: each thread its own slot, kept, and none shared.
    #[test]
    fn the_marks_by_thread() {
        let all: Vec<_> = (0..8)
            .map(|i| {
                std::thread::spawn(move || {
                    let on = i % 2 == 0;
                    Marks::set(READY_TRAINED, on);
                    std::thread::yield_now();
                    let mine = Marks::get(READY_TRAINED);
                    Marks::set(READY_TRAINED, false);
                    (on, mine, Marks::get(READY_TRAINED))
                })
            })
            .collect();
        for t in all {
            let (on, mine, after) = t.join().unwrap();
            assert_eq!(mine, on);
            assert!(!after);
        }
        // Clearing a mark never takes a slot.
        let slot = std::thread::spawn(|| {
            Marks::set(SHAPE_TRAINED, false);
            Marks::slot(Marks::me(), false)
        });
        assert_eq!(slot.join().unwrap(), None);
    }
}
