//! The picture of Mandy's own hairstyle in the salon's and the mirror's menus (1.3.3, test n).
//!
//! The hairstyle that stands for hers (`mirror::OURS`) came with its own picture, another hair than the
//! one she gets. Ours, the game's picture of the hairstyle most like hers
//! with dark hair as on the others, is `menu/mandys-relove/hair-default.png`: VISE makes a texture of the
//! game of it (`vise.gameui.picture_load`), which the script `menu/mandys-relove-reset.luau` asks for.
//! VISE's own way to show it (`picture_bind`) does not reach these menus.
//! Its colours are saved linear, and so look too dark in a picture viewer: VISE makes the texture without
//! sRGB, and the menu shows one made of the usual colours washed out (seen 2026-12-19: white hair).
//!
//! The menu works out what a hairstyle's frame shows once, when its picture is there (game+0x35e4ce0:
//! the place of the picture's view in the table of views, its colour, its marks). There the place of
//! ours is given (`shown`), and the frame is kept waiting until ours is there (`ready`), which takes
//! VISE some 50 ms. The game's own picture is loaded and let go of as ever. With no VISE or no script
//! it is the one seen.
//!
//! Tests p to u had the game find another picture by that key (`called.rs`), and changed that one. That
//! was good for the first menu opened and for no other: the game files what it loads under the key asked
//! for and takes it out under the key of what was found, so the key asked for went on standing for a
//! place that was soon another picture's (read in the running game, 2026-12-19).
//!
//! The game closed when a save was loaded with a picture of VISE's still in its store (seen with ReCast,
//! 2026-12-18), so ours is only there while one of the two menus is open. The script cannot see that:
//! it is told here, in a page of memory at an address both know, which the script only reads.
//!
//! Test n closed the game when the picture was given back (2026-12-19). VISE 0.4.0 does not fill in the
//! last three bytes of the description it makes a texture from, and what was on its stack goes into the
//! texture (`+0x43..+0x46`). With 0x40 at `+0x44` the game stops (`int3`, game+0x4fb0508) when it frees a
//! texture that has memory, and that is all the routine does with it. So the mark is taken off here,
//! in our picture only, and the script gives it back once it is told that it is off.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use crate::hook::{self, Patch, Regs};
use crate::{mem, mirror, wears::{self, say}};

/// What a hairstyle's frame shows: the hairstyle (its name at +0x38), out (place, colour, marks), out.
const SHOWN: usize = 0x35e_4ce0;
const SHOWN_SITE: usize = 0x22b_fe88;
/// "Is its picture there by now": marks the hairstyle as ready (+0x48). Called when it is asked for,
/// and in every frame until it is.
const READY: usize = 0x35e_2060;
const READY_SITES: [usize; 2] = [0x35e_1deb, 0x22b_f90f];
const NAME: usize = 0x38;
/// The mark of a frame that shows the hairstyle's own picture.
const HAS_PICTURE: u32 = 8;
/// The table of views, 32 bytes each.
const VIEWS: usize = 0xa94_3aa8;
/// How long a frame waits for ours: the first time, when there may be no script, and later.
const WAIT_FIRST: Duration = Duration::from_millis(700);
const WAIT: Duration = Duration::from_secs(8);

/// The page: "MNDY", 2, whether the picture is wanted, whether it can be given back.
const PAGE: usize = 0x4d52_4c00_0000;
const MARK: u32 = 0x5944_4e4d;
/// How long it is kept after the menu was opened or last seen open, and at most after it was opened.
const KEEP: Duration = Duration::from_secs(20);
const AT_MOST: Duration = Duration::from_secs(30 * 60);
/// The pictures of two hairstyles both menus offer (f37f3a4b, 9121fb18): in memory while one of the
/// two is open (read 2026-12-19). `called::ON_SCREEN` never has the pictures of these menus.
const OFFERED: [u64; 2] = [0x40c4_f068_2115_7c92, 0xaf9c_bf74_97fd_4580];

/// The key VISE makes of the picture's name in the script, "mandys_relove_hair" (`vise.mm3_64`).
const OURS: u64 = 0xee6d_cf80_6d59_b6ef;
/// The game's store of pictures, and what its first field points at.
const STORE: usize = 0xab4_2e88;
const STORE_KIND: usize = 0x61c_f7c0;

/// The game's pictures by their key, as `called::FIND_PICTURE` looks for them: whether the lists are
/// made, how many are in each of 4096, the lists, and the groups of records.
const LISTS_ON: usize = 0x929_df18;
const LIST_COUNTS: usize = 0x929_df20;
const LISTS: usize = 0x929_ff30;
const GROUPS: usize = 0x929_cf20;
/// Their textures, 16 bytes each: the texture, and at +0xc and +0xe how much of it is in memory.
const TEXTURES: usize = 0x9c3_e108;

static BOARD: AtomicUsize = AtomicUsize::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);
/// Whether our picture has been in the game since it was started.
static CAME: AtomicBool = AtomicBool::new(false);
static SAID: AtomicU32 = AtomicU32::new(0);
static TURN: AtomicU32 = AtomicU32::new(0);
static OPENED: Mutex<Option<Instant>> = Mutex::new(None);
static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// The hairstyle that waits for our picture: since when, and when it last asked.
static WAITS: Mutex<Option<(usize, Instant, Instant)>> = Mutex::new(None);

type Shown = unsafe extern "C" fn(usize, usize, usize) -> usize;

fn hers(hairstyle: usize) -> bool {
    mem::u32(hairstyle + NAME) == Some(mirror::OURS) && wears::mandy_played()
}

/// The place of a texture's view in the table of views.
fn place(texture: usize, views: usize) -> Option<u32> {
    let at = (mem::u64(mem::u64(texture + 0x28)? as usize + 0x18)? as usize).checked_sub(views)?;
    (views != 0 && at % 32 == 0).then(|| u32::try_from(at / 32).ok()).flatten()
}

/// In place of the one call of `SHOWN`: the game's answer, with the place of our picture in it.
unsafe extern "C" fn shown(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    let (hairstyle, out, more) = (regs.rcx as usize, regs.rdx as usize, regs.r8 as usize);
    let base = BASE.load(Relaxed);
    // SAFETY: the routine the call was to, with the call's own values.
    unsafe {
        let game: Shown = std::mem::transmute(base + SHOWN);
        game(hairstyle, out, more);
    }
    // The call is left out: the caller does not look at what it gives back.
    regs.rax = 1;
    if !hers(hairstyle) || mem::u32(out + 8).is_none_or(|marks| marks & HAS_PICTURE == 0) {
        return;
    }
    let at = ours(base).and_then(|texture| place(texture, mem::u64(base + VIEWS)? as usize));
    let done = at.is_some_and(|at| mem::write_u32(out, at));
    if SAID.fetch_add(1, Relaxed) < 100 {
        say(format_args!("tile: Mandy's own hairstyle is shown with {}", if done { "our picture" } else { "the game's: ours is not there" }));
    }
}

/// Before the calls of `READY`: Mandy's own hairstyle is not ready until our picture is there. It asks
/// for it itself: the menu's options may have been asked for long before its frames are made.
unsafe extern "C" fn ready(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    regs.rax = 0;
    let hairstyle = regs.rcx as usize;
    if BOARD.load(Relaxed) == 0 || !hers(hairstyle) || ours(BASE.load(Relaxed)).is_some() {
        return;
    }
    let wait = if CAME.load(Relaxed) { WAIT } else { WAIT_FIRST };
    if WAITS.lock().is_ok_and(|mut waits| still(&mut waits, hairstyle, Instant::now(), wait)) {
        want(false);
        regs.rax = 1;
    }
}

/// Whether this one is to wait on. One that has not asked for a second is another at its address.
fn still(waits: &mut Option<(usize, Instant, Instant)>, hairstyle: usize, now: Instant, wait: Duration) -> bool {
    let since = waits.filter(|w| w.0 == hairstyle && now.duration_since(w.2) < Duration::from_secs(1)).map_or(now, |w| w.1);
    *waits = Some((hairstyle, since, now));
    now.duration_since(since) < wait
}

pub fn install(base: usize) {
    BASE.store(base, Relaxed);
    let patches = || -> Result<Vec<Patch>, String> {
        let mut all = vec![hook::redirect_call(base + SHOWN_SITE, base + SHOWN, shown, true, "what a hairstyle shows")?];
        for site in READY_SITES {
            all.push(hook::redirect_call(base + site, base + READY, ready, true, "a hairstyle's picture")?);
        }
        Ok(all)
    };
    match patches().and_then(|p| hook::write_live(&p)) {
        Ok(()) => {
            board();
            say(format_args!("tile: 3 hooks placed"));
        }
        Err(e) => say(format_args!("tile: NOT placed, Mandy's own hairstyle keeps the game's picture: {e}")),
    }
}

fn board() {
    // SAFETY: a page of our own at a free address, or none.
    let page = unsafe { VirtualAlloc(PAGE as *const c_void, 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    if page != PAGE {
        say(format_args!("tile: no page at {PAGE:#x}: Mandy's own hairstyle keeps the game's picture"));
        return;
    }
    // SAFETY: the page just made, readable and writable.
    unsafe {
        (*((PAGE + 4) as *const AtomicU32)).store(2, Relaxed);
        (*(PAGE as *const AtomicU32)).store(MARK, Relaxed);
    }
    BOARD.store(page, Relaxed);
}

/// Whether one of the game's pictures is in memory.
fn in_memory(base: usize, key: u64) -> Option<bool> {
    if mem::u8(base + LISTS_ON)? == 0 {
        return None;
    }
    let list = (key & 0xfff) as usize;
    let count = (mem::u32(base + LIST_COUNTS + list * 2)? & 0xffff) as usize;
    let all = mem::u64(base + LISTS + list * 8).filter(|&a| a != 0)? as usize;
    let one = (0..count).filter_map(|i| mem::u64(all + i * 8)).find(|one| one & 0x1ff_ffff_ffff == key >> 23)?;
    let group = mem::u64(base + GROUPS + (one >> 41 & 0xff) as usize * 8)? as usize;
    let record = mem::u64(group)? as usize + (one >> 49) as usize * 8;
    let place = (mem::u32(record + 4)? >> 16) as usize;
    let entry = mem::u64(base + TEXTURES)? as usize + place * 16;
    Some(place != 0 && mem::u8(entry + 0xc)? != 0 && mem::u8(entry + 0xe)? != 0)
}

/// Our texture.
fn ours(base: usize) -> Option<usize> {
    let store = base + STORE;
    (mem::u64(store) == Some((base + STORE_KIND) as u64)).then(|| texture(store, OURS)).flatten()
}

fn tell(wanted: bool) {
    let board = BOARD.load(Relaxed);
    if board == 0 {
        return;
    }
    // SAFETY: our page, never freed.
    let was = unsafe { (*((board + 8) as *const AtomicU32)).swap(u32::from(wanted), Relaxed) } != 0;
    if was != wanted {
        if wanted {
            can_go(false);
        }
        say(format_args!("tile: the picture of Mandy's own hairstyle is {}", if wanted { "asked for" } else { "no longer needed" }));
    }
}

fn can_go(yes: bool) -> bool {
    let board = BOARD.load(Relaxed);
    // SAFETY: our page, never freed.
    board != 0 && unsafe { (*((board + 12) as *const AtomicU32)).swap(u32::from(yes), Relaxed) } != u32::from(yes)
}

/// The texture of a picture in the store: its place by its key, the set of one it is in, the texture
/// (as the game's own routines go, game+0x1d5a310, +0x3b530 and +0x274d5b2).
fn texture(store: usize, key: u64) -> Option<usize> {
    let heads = mem::u32(store + 0x98).filter(|&n| n != 0)?;
    let at = mem::u64(store + 0x90)? as usize + (key % u64::from(heads)) as usize * 4;
    let mut next = mem::u32(at)?;
    for _ in 0..64 {
        if next == u32::MAX {
            return None;
        }
        let node = mem::u64(store + 0x80)? as usize + next as usize * 16;
        if mem::u64(node)? != key {
            next = mem::u32(node + 12)?;
            continue;
        }
        let place = (mem::u32(node + 8)? & 0x3f_ffff) as usize;
        if place == 0x3f_ffff || mem::u8(mem::u64(store + 0x60)? as usize + place / 8)? >> (place % 8) & 1 == 0 {
            return None;
        }
        let set = mem::u64(mem::u64(store + 0x38)? as usize + place * mem::u32(store + 0x40)? as usize)? as usize;
        let texture = mem::u64(mem::u64(set + 0x30)? as usize)? as usize;
        // Ours: 256 x 256, in the format VISE asks for.
        return (mem::u32(texture + 0x38)? == 0x0100_0100 && mem::u8(texture + 0x3f)? == 0x1c).then_some(texture);
    }
    None
}

/// Every frame while `waited_for`, on the game's thread. `base`: the game's.
pub fn clean(base: usize) {
    if let Some(texture) = ours(base) {
        // SAFETY: a byte of our own texture, read just now through the game's store.
        let was = unsafe { unmark(texture) };
        CAME.store(true, Relaxed);
        if can_go(true) {
            say(format_args!("tile: our picture is in the game, its marks {was:#04x}{}", if was & 0x40 != 0 { ": the one the game stops at is taken off" } else { "" }));
        }
    } else {
        can_go(false);
    }
}

/// What the byte was.
unsafe fn unmark(texture: usize) -> u8 {
    (*((texture + 0x44) as *const AtomicU8)).fetch_and(!0x40, Relaxed)
}

/// The salon's or the mirror's hairstyles are asked for.
pub fn opened() {
    want(true);
}

/// The script is told with the lock held, here and in `frame`, so that the last one to say it is right.
fn want(opened: bool) {
    let now = Instant::now();
    if let Ok(mut at) = OPENED.lock() {
        if opened || at.is_none_or(|at| now >= at + AT_MOST) {
            *at = Some(now);
        }
    }
    if let Ok(mut until) = UNTIL.lock() {
        *until = Some(now + KEEP);
        tell(true);
    }
}

/// Whether one of the two was open a moment ago.
pub fn waited_for() -> bool {
    UNTIL.lock().is_ok_and(|until| until.is_some())
}

/// Every frame while `waited_for`, after `clean`.
pub fn frame(base: usize) {
    let now = Instant::now();
    // Not in every frame: the game's lists are long.
    let look = TURN.fetch_add(1, Relaxed) % 16 == 0;
    if look && base != 0 && OFFERED.iter().all(|&p| in_memory(base, p) == Some(true)) && OPENED.lock().is_ok_and(|o| o.is_some_and(|o| now < o + AT_MOST)) {
        if let Ok(mut until) = UNTIL.lock() {
            *until = Some(now + KEEP);
        }
    }
    if let Ok(mut until) = UNTIL.lock() {
        if over(&mut until, now) {
            tell(false);
        }
    }
}

fn over(until: &mut Option<Instant>, now: Instant) -> bool {
    until.take_if(|u| now >= *u).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store like the game's, with another picture before ours in the same list.
    #[test]
    fn the_mark_is_taken_off() {
        let put = |m: &mut [u8], at: usize, b: &[u8]| m[at..at + b.len()].copy_from_slice(b);
        let mut texture_of = [0u8; 0x50];
        put(&mut texture_of, 0x38, &[0, 1, 0, 1, 1, 0, 1, 0x1c, 0xff, 0, 1, 0xaa, 0xd8, 0xbb, 1, 0]);
        let textures = [texture_of.as_ptr() as u64];
        let mut set = [0u8; 0x40];
        put(&mut set, 0x30, &(textures.as_ptr() as u64).to_le_bytes());
        let places = [0u64, 0, 0, set.as_ptr() as u64];
        let used = [0b1000u8];
        let mut nodes = [0u8; 32];
        put(&mut nodes, 0, &(OURS + 5).to_le_bytes());
        put(&mut nodes, 12, &1u32.to_le_bytes());
        put(&mut nodes, 16, &OURS.to_le_bytes());
        put(&mut nodes, 24, &(0x1040_0000u32 | 3).to_le_bytes());
        put(&mut nodes, 28, &u32::MAX.to_le_bytes());
        let mut heads = [u32::MAX; 5];
        heads[(OURS % 5) as usize] = 0;
        let mut store = [0u8; 0xa0];
        for (at, value) in [(0x38, places.as_ptr() as u64), (0x40, 8), (0x60, used.as_ptr() as u64), (0x80, nodes.as_ptr() as u64), (0x90, heads.as_ptr() as u64), (0x98, 5)] {
            put(&mut store, at, &value.to_le_bytes());
        }
        let store = store.as_ptr() as usize;
        assert_eq!(texture(store, OURS + 10), None);
        let found = texture(store, OURS).unwrap();
        assert_eq!(found, texture_of.as_ptr() as usize);
        assert_eq!(unsafe { unmark(found) }, 0xd8);
        assert_eq!(mem::u32(found + 0x43), Some(0x0001_bb98_u32 << 8 | 0xaa));
    }

    /// As the game works it out (game+0x35e4950): the view's place less the table's, by 32.
    #[test]
    fn the_place_of_a_view() {
        let table = [[0u64; 4]; 8];
        let at = table.as_ptr() as usize;
        let view = [0, 0, 0, (at + 5 * 32) as u64];
        let texture = [0, 0, 0, 0, 0, view.as_ptr() as u64];
        let texture = texture.as_ptr() as usize;
        assert_eq!(place(texture, at), Some(5));
        assert_eq!(place(texture, at + 8), None);
        assert_eq!(place(texture, at + 6 * 32), None);
        assert_eq!(place(texture, 0), None);
    }

    /// The calls, and what the marks and the place are, against the game's file.
    #[test]
    fn the_game_is_as_read() {
        let Some(path) = std::env::var_os("GAME_EXE") else { return };
        let exe = std::fs::read(path).unwrap();
        let code = |at: usize, n: usize| &exe[at - 0x1000 + 0x400..][..n];
        for (site, target) in READY_SITES.map(|s| (s, READY)).into_iter().chain([(SHOWN_SITE, SHOWN)]) {
            assert!(hook::is_call_to(code(site, 5), site, target), "{site:#x}");
        }
        // The table's address is taken from the view's, by 32, and is the first of what is given.
        assert_eq!(0x35e_4968 + i32::from_le_bytes(code(0x35e_4964, 4).try_into().unwrap()) as usize, VIEWS);
        assert_eq!(code(0x35e_4968, 6), [0x48, 0xc1, 0xe8, 0x05, 0x89, 0x06]);
        // or edx, 8
        assert_eq!(code(0x35e_4c2b, 3), [0x83, 0xca, HAS_PICTURE as u8]);
        // What the first two give back is not looked at.
        assert_eq!(code(SHOWN_SITE + 5, 3), [0x48, 0x89, 0xf1]);
        assert_eq!(code(READY_SITES[0] + 5, 3), [0x48, 0x85, 0xdb]);
        assert_eq!(code(READY_SITES[1] + 5, 5), [0x48, 0x8d, 0x4c, 0x24, 0x28]);
    }

    /// What the game's code says of the mark: the routine that frees a texture stops at it, and does
    /// the same as without it after that.
    #[test]
    fn what_the_game_stops_at() {
        let Some(game) = std::env::var_os("GAME_EXE") else { return };
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(game).unwrap();
        let mut code = [0u8; 0xae];
        // The code starts at 0x1000 in memory and at 0x400 in the file.
        file.seek(SeekFrom::Start(0x4fb_0460 - 0x1000 + 0x400)).unwrap();
        file.read_exact(&mut code).unwrap();
        assert_eq!(code[5..9], [0xf6, 0x41, 0x44, 0x40]);
        assert_eq!(code[0xa8], 0xcc);
        assert_eq!(0xae + i32::from_le_bytes(code[0xaa..0xae].try_into().unwrap()), 0x19);
    }

    #[test]
    fn it_waits_so_long() {
        let (start, second) = (Instant::now(), Duration::from_secs(1));
        let mut waits = None;
        let mut asks = |hairstyle, after: f32| still(&mut waits, hairstyle, start + second.mul_f32(after), second * 2);
        assert!(asks(1, 0.0) && asks(1, 0.9) && asks(1, 1.8));
        assert!(!asks(1, 2.1) && !asks(1, 2.5));
        // Another, and one made later at the same address.
        assert!(asks(2, 2.6) && asks(1, 2.7));
        assert!(asks(1, 9.0));
    }

    #[test]
    fn over_once() {
        let now = Instant::now();
        let mut until = None;
        assert!(!over(&mut until, now));
        until = Some(now + KEEP);
        assert!(!over(&mut until, now));
        assert!(over(&mut until, now + KEEP));
        assert!(!over(&mut until, now + KEEP));
    }

    #[test]
    fn what_the_script_reads() {
        board();
        let read = || [0, 4, 8].map(|i| mem::u32(PAGE + i));
        assert_eq!(read(), [Some(MARK), Some(2), Some(0)]);
        opened();
        assert_eq!(read()[2], Some(1));
        frame(0);
        assert_eq!(read()[2], Some(1));
        assert_eq!(mem::u32(PAGE + 12), Some(0));
        assert!(can_go(true) && !can_go(true));
        assert_eq!(mem::u32(PAGE + 12), Some(1));
        // The script has the same address, mark and picture, and the file is there.
        let script = include_str!("../menu/mandys-relove-reset.luau");
        for needed in [format!("0x{PAGE:012X}"), format!("0x{MARK:08X}"), "\"mandys_relove_hair\"".into()] {
            assert!(script.contains(&needed), "{needed}");
        }
        let png = include_bytes!("../menu/mandys-relove/hair-default.png");
        // 256 x 256, eight bits, RGBA: the game makes no texture of one with a palette.
        assert_eq!((&png[12..16], &png[16..26]), (&b"IHDR"[..], &[0, 0, 1, 0, 0, 0, 1, 0, 8, 6][..]));
    }
}
