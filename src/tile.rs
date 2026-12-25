//! The picture of Mandy's own hairstyle in the salon's and the mirror's menus (1.3.5), and the page of
//! memory that tells the mod's page in VISE's menu how its switches are.
//!
//! The hairstyle that stands for hers (`mirror::OURS`) came with its own picture, another hair than the
//! one she gets. The game has one with her kind of hair: the mannequin of `MANNEQUIN`, a hairstyle
//! neither menu offers. A frame of these menus asks for its hairstyle's picture in one place
//! (game+0x22bfd73), by the hairstyle's name. There the mannequin's name is given in place of hers, and
//! all that follows is the game's own: what it loads, shows and lets go of is the mannequin's picture,
//! by its own name and its own key, however often the menus are opened.
//!
//! Only the picture's name changes: the hairstyle put on is the one the menu knows, at another place.
//!
//! 1.3.3 had a copy of that picture beside it, which VISE loaded through a script: without either of
//! the two the wrong one was seen (GitHub issue #8). Before that the key was changed where the game
//! finds a picture (`called::FIND_PICTURE`): it files what it loads under the key asked for and takes
//! it out under the key of what was found, so that was good for the first menu opened only.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};

use crate::hook::{self, Regs};
use crate::{mirror, wears::{self, say}};

/// A frame asks for its picture: the pictures there are, the frame's two names, the hairstyle's (r9),
/// its colour. The frame's names and the hairstyle's are noted together, to let go of it by later.
const ASK: usize = 0x27f_8910;
const ASK_SITE: usize = 0x22b_fd73;
/// The hairstyle of the game whose mannequin has long dark hair parted in the middle.
const MANNEQUIN: u32 = 0xc803_c0b1;

/// The page: "MNDY", 2, two fields of 1.3.3's picture (0), and how the page's switches are: 4, with 1
/// when `names` is on, 2 when `map_letter` is and 8 when `fitness` is (0: not said yet). At +20: 64, with 1 to
/// 16 for the switches of the animations (`anim::step`), 32 for the gestures (never set)
/// and 128 for the special walks; at +24 the walk chosen (0: auto), at +28 the one in use (0: none yet).
const PAGE: usize = 0x4d52_4c00_0000;
const MARK: u32 = 0x5944_4e4d;

static BOARD: AtomicUsize = AtomicUsize::new(0);
static SAID: AtomicU32 = AtomicU32::new(0);

/// The hairstyle whose picture is to be asked for.
fn pictured(hairstyle: u32, mandy: impl FnOnce() -> bool) -> u32 {
    if hairstyle == mirror::OURS && mandy() { MANNEQUIN } else { hairstyle }
}

/// Before the one call of `ASK`.
unsafe extern "C" fn asked(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    let hairstyle = regs.r9 as u32;
    let shown = pictured(hairstyle, wears::mandy_played);
    if shown != hairstyle {
        regs.r9 = u64::from(shown);
        if SAID.fetch_add(1, Relaxed) < 100 {
            say(format_args!("tile: Mandy's own hairstyle is shown with the game's picture of {shown:08x}"));
        }
    }
}

pub fn install(base: usize) {
    board();
    match hook::redirect_call(base + ASK_SITE, base + ASK, asked, false, "a hairstyle's picture").and_then(|p| hook::write_live(&[p])) {
        Ok(()) => say(format_args!("tile: 1 hook placed")),
        Err(e) => say(format_args!("tile: NOT placed, Mandy's own hairstyle keeps its first picture: {e}")),
    }
}

fn board() {
    // SAFETY: a page of our own at a free address, or none.
    let page = unsafe { VirtualAlloc(PAGE as *const c_void, 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) } as usize;
    if page != PAGE {
        say(format_args!("tile: no page at {PAGE:#x}: no switches in VISE's menu"));
        return;
    }
    // SAFETY: the page just made, readable and writable.
    unsafe {
        (*((PAGE + 4) as *const AtomicU32)).store(2, Relaxed);
        (*(PAGE as *const AtomicU32)).store(MARK, Relaxed);
    }
    BOARD.store(page, Relaxed);
}

/// How the two switches of the mod's page are to be shown (`settings::resets`).
pub fn switches(names: bool, map_letter: bool, fitness: bool) {
    let board = BOARD.load(Relaxed);
    if board != 0 {
        // SAFETY: our page, never freed.
        unsafe { (*((board + 16) as *const AtomicU32)).store(4 | u32::from(names) | u32::from(map_letter) << 1 | u32::from(fitness) << 3, Relaxed) };
    }
}

/// How the animations' switches and walk are to be shown (`anim::step`).
pub fn anim_board(bits: u32, chosen: u32, in_use: u32) {
    let board = BOARD.load(Relaxed);
    if board != 0 {
        // SAFETY: our page, never freed.
        unsafe {
            (*((board + 24) as *const AtomicU32)).store(chosen, Relaxed);
            (*((board + 28) as *const AtomicU32)).store(in_use, Relaxed);
            (*((board + 20) as *const AtomicU32)).store(bits, Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem;

    #[test]
    fn only_hers_and_only_as_mandy() {
        assert_eq!(pictured(mirror::OURS, || true), MANNEQUIN);
        assert_eq!(pictured(mirror::OURS, || false), mirror::OURS);
        for other in [0, MANNEQUIN, 0xf37f_3a4b, 0x9121_fb18] {
            assert_eq!(pictured(other, || true), other);
        }
    }

    #[test]
    fn what_the_script_reads() {
        board();
        let read = || [0, 4, 8, 12, 16].map(|i| mem::u32(PAGE + i));
        assert_eq!(read(), [Some(MARK), Some(2), Some(0), Some(0), Some(0)]);
        switches(false, true, false);
        assert_eq!(read(), [Some(MARK), Some(2), Some(0), Some(0), Some(6)]);
        // Her training is bit 8.
        switches(true, false, true);
        assert_eq!(read()[4], Some(13));
        switches(false, true, false);
        anim_board(64 | 1 | 32, 0, 3);
        assert_eq!([20, 24, 28].map(|i| mem::u32(PAGE + i)), [Some(97), Some(0), Some(3)]);
        assert_eq!(read()[4], Some(6));
        // The special walks have their own bit.
        anim_board(64 | 128 | 2, 1, 1);
        assert_eq!(mem::u32(PAGE + 20), Some(194));
        // The script has the same address and mark, and no picture any more.
        let script = include_str!("../menu/mandys-relove-reset.luau");
        for needed in [format!("0x{PAGE:012X}"), format!("0x{MARK:08X}")] {
            assert!(script.contains(&needed), "{needed}");
        }
        assert!(!script.contains("picture_load"));
    }
}
