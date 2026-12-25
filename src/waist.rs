//! 1.4.0: makes the waistband of the game's trousers and shorts follow a wide hip.
//! Nothing of the game's own tables is written: each rig in `waistrigs::RIGS` is pointed at a copy of its table
//! that is never freed, and only rows of the copy change (atomic writes; other threads may read them meanwhile).
//! The hook runs on the thread that loads: no lock, no allocation, no log in it. `step` does the logging.

use std::cell::UnsafeCell;
use std::ptr::{read_unaligned, read_volatile};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::*};
use std::sync::Mutex;

use crate::hook::{self, Patch, Regs};
use crate::settings;
use crate::waistrigs::RIGS;

/// The only call of the routine that makes a rig just read ready (rcx the rig).
const SITE: usize = 0x00fb_76ba;
const PREPARE: usize = 0x0152_ca50;
const SITE_BYTES: [u8; 5] = [0xe8, 0x91, 0x53, 0x57, 0x00];

/// The marks and places used to read a rig's parts.
const HEAD: u32 = 0x0247_4952;
const PARTS: usize = 0x100;
const PARTS_HEAD: u32 = 0x3047_4952;
const PARTS_COUNT: usize = 0x110;
const PARTS_AT: usize = 0x114;
/// Where the rig keeps the pointer to the table it is run with.
const TABLE_NOW: usize = 8;
const TABLE: u32 = 0xb00f_0959;
/// The part with its name.
const NAMED: u32 = 0x6257_c371;

/// A rig to be put right (`waistrigs`).
pub struct Rig {
    /// For the log.
    pub label: &'static str,
    /// The whole of it, with the 0 at its end.
    pub name: &'static [u8],
    /// Its table's length and `digest`: a rig that differs in either is left alone.
    pub len: usize,
    pub digest: u64,
    /// The rig's number for the hip width.
    pub width: u16,
    pub rows: &'static [Row],
}

/// A row of a table, as the bits of three f32. Places are from the start of the part.
pub struct Row {
    pub at: usize,
    pub games: [u32; 3],
    pub corrected: [u32; 3],
    /// For a row moved to the hip width: where its measure is and the measure it had.
    pub measure: Option<(usize, u16)>,
}

/// What the copies say.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(u8)]
pub enum Waistband {
    /// The game's own tables: the mod off or Lucia not Mandy.
    Games = 0,
    Corrected = 1,
}

impl Waistband {
    fn of(v: u8) -> Waistband {
        match v {
            1 => Waistband::Corrected,
            _ => Waistband::Games,
        }
    }
    fn values(self, row: &Row) -> &[u32; 3] {
        match self {
            Waistband::Games => &row.games,
            Waistband::Corrected => &row.corrected,
        }
    }
    fn said(self) -> &'static str {
        match self {
            Waistband::Games => "as the game has it",
            Waistband::Corrected => "corrected",
        }
    }
}

/// The longest table, and a margin.
const ROOM: usize = {
    let (mut most, mut i) = (0, 0);
    while i < RIGS.len() {
        if RIGS[i].len > most {
            most = RIGS[i].len;
        }
        i += 1;
    }
    most + 64
};

/// The room for a copy, and what is known of its rig.
#[repr(C, align(64))]
struct Seat {
    room: UnsafeCell<[u8; ROOM]>,
    /// The room: nothing in it, being filled, or the table's copy, which it stays.
    state: AtomicU8,
    /// What the copy says (`Waistband`).
    written: AtomicU8,
    /// How many times the rig was made ready, how the last went, and after how many rigs of any kind.
    seen: AtomicU32,
    last: AtomicU8,
    after: AtomicU64,
}
// SAFETY: the room is filled once, by the thread that takes `state` from EMPTY, before anybody is told of it;
// from then on only its rows change, by atomic writes.
unsafe impl Sync for Seat {}
static SEATS: [Seat; RIGS.len()] = [const {
    Seat {
        room: UnsafeCell::new([0; ROOM]),
        state: AtomicU8::new(EMPTY),
        written: AtomicU8::new(0),
        seen: AtomicU32::new(0),
        last: AtomicU8::new(NOT_SEEN),
        after: AtomicU64::new(0),
    }
}; RIGS.len()];
const EMPTY: u8 = 0;
const FILLING: u8 = 1;
const READY: u8 = 2;
const NOT_SEEN: u8 = 0;
const POINTED: u8 = 1;
const OTHER_LENGTH: u8 = 2;
const OTHER_PLACE: u8 = 3;
const OTHER_VALUES: u8 = 4;
const TWO_AT_ONCE: u8 = 5;

/// What the copies are to say (`step`).
static WANTED: AtomicU8 = AtomicU8::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);
static PLACED: AtomicBool = AtomicBool::new(false);
/// The rigs made ready since the hook was placed.
static LOADED: AtomicU64 = AtomicU64::new(0);

impl Seat {
    /// Where the copy of the table is: the start of the room.
    fn copy(&self) -> usize {
        self.room.get() as usize
    }
    fn ready(&self) -> bool {
        self.state.load(Acquire) == READY
    }
    fn follows(&self) -> bool {
        self.ready() && self.last.load(Acquire) == POINTED && self.written.load(Acquire) != Waistband::Games as u8
    }

    /// Writes the rows of the copy: whole values, never something added to what is there. A row that was of another
    /// measure is given the hip width once its new numbers are in, and its own again before the old ones are.
    fn write(&self, rig: &Rig, what: Waistband) {
        let to = self.copy() - 8;
        let measures = |width: bool| {
            for (at, games) in rig.rows.iter().filter_map(|r| r.measure) {
                // SAFETY: within the room (tested), at an even address, never freed.
                unsafe { &*((to + at) as *const AtomicU16) }.store(if width { rig.width } else { games }, Release);
            }
        };
        if what == Waistband::Games {
            measures(false);
        }
        for row in rig.rows {
            for (i, v) in what.values(row).iter().enumerate() {
                for (half, v) in [*v as u16, (*v >> 16) as u16].into_iter().enumerate() {
                    // SAFETY: as above.
                    unsafe { &*((to + row.at + i * 4 + half * 2) as *const AtomicU16) }.store(v, Release);
                }
            }
        }
        if what != Waistband::Games {
            measures(true);
        }
        self.written.store(what as u8, Release);
    }

    /// Points a rig known by its name at its copy, if its table is the very one this was made for.
    unsafe fn point(&self, rig: &Rig, at: usize) -> u8 {
        // SAFETY: as in `named`; the table is only read once its length is the one known.
        unsafe {
            let Some(table) = part(at, TABLE) else { return OTHER_LENGTH };
            if read_unaligned((table + 4) as *const u32) as usize != rig.len {
                return OTHER_LENGTH;
            }
            let body = table + 8;
            let now = &*((at + TABLE_NOW) as *const AtomicU64);
            let place = now.load(Relaxed);
            if place != body as u64 {
                // One that already is.
                return if self.ready() && place == self.copy() as u64 { POINTED } else { OTHER_PLACE };
            }
            // The whole table, and in it the rows and the measures as they are known.
            if digest(body, rig.len - 8) != rig.digest {
                return OTHER_VALUES;
            }
            match self.state.compare_exchange(EMPTY, FILLING, AcqRel, Acquire) {
                Ok(_) => {
                    std::ptr::copy_nonoverlapping(body as *const u8, self.copy() as *mut u8, rig.len - 8);
                    // Nobody reads it yet, and nobody else writes it while it is being filled.
                    self.write(rig, Waistband::of(WANTED.load(Relaxed)));
                    self.state.store(READY, Release);
                }
                Err(READY) => {}
                Err(_) => return TWO_AT_ONCE,
            }
            now.store(self.copy() as u64, Release);
        }
        POINTED
    }
}

fn plausible(a: u64) -> bool {
    (0x1_0000..0x8000_0000_0000).contains(&a)
}

/// The words of a table in one number, the last one filled up with zeros. `at`: `len` bytes that can be read.
unsafe fn digest(at: usize, len: usize) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |w: u64| {
        h = (h ^ w).wrapping_mul(0x100_0000_01b3);
        h ^= h >> 29;
    };
    // SAFETY: the caller's.
    unsafe {
        for i in 0..len / 8 {
            add(read_unaligned((at + i * 8) as *const u64));
        }
        if len % 8 != 0 {
            let mut last = [0u8; 8];
            std::ptr::copy_nonoverlapping((at + len / 8 * 8) as *const u8, last.as_mut_ptr(), len % 8);
            add(u64::from_le_bytes(last));
        }
    }
    h
}

/// Where the part `tag` of a rig is.
unsafe fn part(rig: usize, tag: u32) -> Option<usize> {
    // SAFETY: a rig the game has just made ready, read as it reads it.
    unsafe {
        let n = read_unaligned((rig + PARTS_COUNT) as *const u32) as usize;
        (0..n.min(64)).map(|i| rig + PARTS + read_unaligned((rig + PARTS_AT + i * 4) as *const u32) as usize).find(|at| read_unaligned(*at as *const u32) == tag)
    }
}

/// Which of `RIGS` a rig is, by its name.
unsafe fn named(at: usize) -> Option<usize> {
    // SAFETY: as above; the name is read no further than its part goes.
    unsafe {
        if read_unaligned(at as *const u32) != HEAD || read_unaligned((at + PARTS) as *const u32) != PARTS_HEAD {
            return None;
        }
        let name = part(at, NAMED)?;
        let len = read_unaligned((name + 4) as *const u32) as usize;
        RIGS.iter().position(|r| len >= 12 + r.name.len() && len < 0x400 && (0..r.name.len()).all(|i| read_volatile((name + 12 + i) as *const u8) == r.name[i]))
    }
}

/// A rig has just been made ready: if it is one of `RIGS`, with the very table this was made for, its copy is made
/// (the first time) and the rig pointed at it.
unsafe fn made_ready(rig: u64) {
    let before = LOADED.fetch_add(1, Relaxed);
    if !plausible(rig) || rig & 7 != 0 {
        return;
    }
    // SAFETY: the rig the game has just gone through itself.
    if let Some(i) = unsafe { named(rig as usize) } {
        let seat = &SEATS[i];
        // SAFETY: as above.
        let how = unsafe { seat.point(&RIGS[i], rig as usize) };
        seat.after.store(before, Relaxed);
        seat.last.store(how, Release);
        seat.seen.fetch_add(1, Release);
    }
}

/// In place of the call at `SITE`: the game's own routine first, then `made_ready`.
unsafe extern "C" fn rig_loaded(regs: *mut Regs) {
    // SAFETY: the registers the thunk saved.
    let r = unsafe { &mut *regs };
    let rig = r.rcx;
    // SAFETY: the very routine that was to be called, with its one argument.
    unsafe {
        let prepare: unsafe extern "C" fn(u64) = std::mem::transmute(BASE.load(Relaxed).wrapping_add(PREPARE));
        prepare(rig);
        made_ready(rig);
    }
    // The routine was run above, so it is not called again; the caller ignores the answer.
    r.rax = 1;
}

/// The seats of a set of rigs (a bit for each of `RIGS`, as `hipwear::FOLLOWING` tells a garment's).
fn seats(rigs: u8) -> impl Iterator<Item = (&'static Rig, &'static Seat)> {
    RIGS.iter().zip(&SEATS).enumerate().filter(move |(i, _)| rigs >> i & 1 != 0).map(|(_, s)| s)
}

/// The waistband of a garment of those rigs follows the hips now: the last time each of them was loaded it was
/// pointed at its copy, and the copy is corrected. Of no rig, or of one not known here: it does not. Read by the hook that shapes a body
/// (`fitness`).
pub fn following(rigs: u8) -> bool {
    rigs != 0 && u32::from(rigs) >> RIGS.len() == 0 && seats(rigs).all(|(_, s)| s.follows())
}

/// Why it does not, for the log.
pub fn why_not(rigs: u8) -> String {
    if !PLACED.load(Relaxed) {
        return "the waistbands' hook is not placed".into();
    }
    let Some((rig, seat)) = seats(rigs).find(|(_, s)| !s.follows()) else { return "its waistband is not one of those corrected".into() };
    match seat.last.load(Relaxed) {
        NOT_SEEN => format!("the rig of the {} has not been loaded since the hook was placed ({} others have)", rig.label, LOADED.load(Relaxed)),
        POINTED => format!("the waistband is {}", Waistband::of(seat.written.load(Relaxed)).said()),
        other => format!("the rig of the {} {}", rig.label, failed(other)),
    }
}

fn failed(how: u8) -> &'static str {
    match how {
        OTHER_LENGTH => "has a table of another length",
        OTHER_PLACE => "has its table elsewhere",
        OTHER_VALUES => "does not have the values this build has",
        _ => "was loaded twice at the same time",
    }
}

fn patch(base: usize) -> Result<Patch, String> {
    let p = hook::redirect_call(base + SITE, base + PREPARE, rig_loaded, true, "waist: a rig made ready")?;
    if p.expected == SITE_BYTES { Ok(p) } else { Err(format!("{}: the call is {:02x?}", p.what, p.expected)) }
}

/// Before a save is loaded, as the others.
pub fn install(base: usize) {
    BASE.store(base, Relaxed);
    WANTED.store(wanted() as u8, Relaxed);
    match patch(base).and_then(|p| hook::write_live(&[p])) {
        Ok(()) => {
            PLACED.store(true, Relaxed);
            crate::log(&format!("waist: hook placed: the waistbands of {} rigs of trousers and shorts are to follow the hips, each once its rig is loaded", RIGS.len()));
        }
        Err(e) => crate::log(&format!("waist: the hook was NOT placed, those trousers and shorts stay as the game has them and Mandy's hip width is 0.3 with them: {e}")),
    }
}

fn wanted() -> Waistband {
    if settings::restore() || settings::character(0).key != crate::roster::MANDY {
        return Waistband::Games;
    }
    chosen()
}

/// Writes the copies anew that are to say something else. On the mod's thread only; a room being filled is left
/// for the next time.
fn settle(to: Waistband) {
    WANTED.store(to as u8, Relaxed);
    for (rig, seat) in RIGS.iter().zip(&SEATS) {
        if seat.ready() && seat.written.load(Relaxed) != to as u8 {
            seat.write(rig, to);
        }
    }
}

/// What `step` said last: of each rig, whether it was loaded again and how the last went; and what the copies
/// said, once there was one.
static SAID: Mutex<([(u32, u8); RIGS.len()], Option<u8>)> = Mutex::new(([(0, NOT_SEEN); RIGS.len()], None));

/// Ten times a second, on the mod's thread.
pub fn step() {
    if !PLACED.load(Relaxed) {
        return;
    }
    let to = wanted();
    settle(to);
    let Ok(mut said) = SAID.lock() else { return };
    let (rigs, copies) = &mut *said;
    for ((rig, seat), before) in RIGS.iter().zip(&SEATS).zip(rigs) {
        let now = (seat.seen.load(Acquire), seat.last.load(Acquire));
        if let Some(line) = told(rig.label, *before, now, seat.after.load(Relaxed), Waistband::of(seat.written.load(Relaxed))) {
            crate::log(&line);
            copies.get_or_insert(to as u8);
        }
        *before = now;
    }
    if copies.is_some_and(|c| c != to as u8) {
        *copies = Some(to as u8);
        crate::log(&format!("waist: the waistbands loaded are {} now", to.said()));
    }
}

/// The line for the log of a rig, if there is something new to say. Loaded again as before is said once.
fn told(label: &str, before: (u32, u8), now: (u32, u8), after: u64, waistband: Waistband) -> Option<String> {
    let said = waistband.said();
    if now.0 == 0 {
        None
    } else if now.1 != POINTED {
        (now.1 != before.1).then(|| format!("waist: {label}: the rig was loaded and is NOT corrected: it {}; Mandy's hip width is 0.3 with them", failed(now.1)))
    } else if before.1 != POINTED {
        Some(format!("waist: {label}: the rig was loaded (after {after} others since the hook) and points at the mod's copy: the waistband is {said}"))
    } else if before.0 < 2 && now.0 >= 2 {
        Some(format!("waist: {label}: the rig was loaded again and points at the same copy: the waistband is {said} (later times are not said)"))
    } else {
        None
    }
}

fn chosen() -> Waistband {
    Waistband::Corrected
}

/// Some rigs followed and the rest not, for the tests of `fitness`; the rooms are left as they are.
#[cfg(test)]
pub fn set_following(rigs: u8) {
    for (i, seat) in SEATS.iter().enumerate() {
        let on = rigs >> i & 1 != 0;
        seat.state.store(if on { READY } else { EMPTY }, Relaxed);
        seat.last.store(if on { POINTED } else { NOT_SEEN }, Relaxed);
        seat.written.store(on as u8, Relaxed);
    }
}

/// Held by each test that turns this module's switches (they run at once).
#[cfg(test)]
pub static SWITCHES: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    /// Every write of a row or measure is inside the copy and leaves sound numbers; no two rigs with one name.
    #[test]
    fn the_rooms() {
        assert_eq!(std::mem::align_of::<Seat>(), 64);
        const { assert!(RIGS.len() <= 8) };
        for (i, (rig, seat)) in RIGS.iter().zip(&SEATS).enumerate() {
            let body = rig.len - 8;
            assert!(body.next_multiple_of(8) <= ROOM, "{}", rig.label);
            for row in rig.rows {
                assert!((seat.copy() + row.at - 8) % 2 == 0 && row.at >= 8 && row.at - 8 + 12 <= body, "{} {:x}", rig.label, row.at);
                let (f, near) = (|v: u32| f32::from_bits(v), |a: f32, b: f32| (a - b).abs() <= b.abs() / 100.0 + 1e-9);
                let each = [(row.games, row.corrected)];
                for (a, b) in each.into_iter().flat_map(|(a, b)| a.into_iter().zip(b)).flat_map(|(a, b)| [(a, b), (b, a)]) {
                    assert!(f(a).is_finite() && near(f(a & 0xffff_0000 | b & 0xffff), f(a)), "{} {a:x} {b:x}", rig.label);
                }
                if let Some((m, games)) = row.measure {
                    assert!((seat.copy() + m - 8) % 2 == 0 && m >= 8 && m - 8 + 2 <= body && games != rig.width);
                }
            }
            assert!(rig.name.ends_with(b"_Garment_Shapes_Female\0") && RIGS[..i].iter().all(|r| r.name != rig.name && r.label != rig.label));
        }
        assert_eq!((HEAD.to_le_bytes(), PARTS_HEAD.to_le_bytes()), (*b"RIG\x02", *b"RIG0"));
    }

    /// What the log says of a rig, and when.
    #[test]
    fn what_the_log_says() {
        let c = Waistband::Corrected;
        let label = RIGS[0].label;
        assert_eq!(told(label, (0, NOT_SEEN), (0, NOT_SEEN), 40, c), None);
        assert_eq!(
            told(label, (0, NOT_SEEN), (1, POINTED), 40, c).unwrap(),
            "waist: trousers of a middle waist: the rig was loaded (after 40 others since the hook) and points at the mod's copy: the waistband is corrected"
        );
        assert!(told(label, (0, NOT_SEEN), (1, POINTED), 41, Waistband::Games).unwrap().ends_with("the waistband is as the game has it"));
        assert_eq!(told(label, (1, POINTED), (1, POINTED), 50, c), None);
        assert!(told(label, (1, POINTED), (2, POINTED), 60, c).unwrap().contains("loaded again"));
        assert_eq!(told(label, (2, POINTED), (3, POINTED), 70, c), None);
        assert!(told(label, (0, NOT_SEEN), (1, OTHER_VALUES), 5, c).unwrap().contains("NOT corrected: it does not have the values"));
        assert_eq!(told(label, (1, OTHER_VALUES), (2, OTHER_VALUES), 5, c), None);
        assert!(told(label, (2, OTHER_VALUES), (3, POINTED), 5, c).unwrap().contains("points at the mod's copy"));
        for how in [OTHER_LENGTH, OTHER_PLACE, OTHER_VALUES, TWO_AT_ONCE] {
            assert!(told(label, (1, POINTED), (2, how), 5, c).unwrap().contains(failed(how)));
        }
    }

    /// The waistband is always the corrected one.
    #[test]
    fn corrected_in_the_final_build() {
        assert_eq!(chosen(), Waistband::Corrected);
        assert_eq!(Waistband::of(2), Waistband::Games);
        assert!(!include_str!("../menu/mandys-relove-reset.luau").contains("aistband"));
    }
}
