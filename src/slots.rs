//! What a piece of an outfit is, told by the game itself: every piece has a record with the slot
//! it goes in (a T-shirt, a shoe, a head, a skin tone). A slot is clothing or the person, never
//! both: of the 19,830 pieces of the game's main catalogue, none of the slots below holds a
//! piece that the Z-ROX tables call the person (checked 2026-12-14). With it a character's own
//! body is found without a list made by hand.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::{mem, zrox};

/// The game's piece record by its hash, `(0, piece)`: reads a table and calls on.
pub const ITEM_DEF: usize = 0x0006_5fb0;
pub const ITEM_DEF_TAIL: [u8; 10] = [0x48, 0x8D, 0x0C, 0x40, 0xC1, 0xE1, 0x04, 0x48, 0x03, 0x0D];

/// The slots of clothing and of things worn.
#[rustfmt::skip]
const CLOTHES: [u32; 98] = [
    0x0070_9f57, 0x0129_0b85, 0x05cb_9f45, 0x05e4_7ca6, 0x1058_a252, 0x119f_1244, 0x192e_2c0b, 0x1a5c_8a82,
    0x1b2a_e76c, 0x1b3e_549c, 0x1d4c_528a, 0x1ee1_efb2, 0x1f46_faee, 0x1fa3_2872, 0x2385_8dce, 0x2558_4db6,
    0x284f_1925, 0x2a22_b906, 0x3459_6ce1, 0x3f50_f104, 0x4217_f5c3, 0x4741_de6a, 0x485e_e834, 0x4940_0ca6,
    0x4e34_7dc1, 0x4f8b_73eb, 0x5ba5_864b, 0x5d78_8b10, 0x5fc2_9285, 0x6283_5de4, 0x647d_89bd, 0x690f_fee0,
    0x6bc9_3976, 0x6bf6_6a42, 0x70d4_be6a, 0x70dd_e480, 0x7505_ef42, 0x768b_c00a, 0x768f_20fb, 0x76f0_e272,
    0x777e_c6ef, 0x7939_aa29, 0x7a4c_dfc3, 0x7b42_0f92, 0x7fe8_4e9e, 0x8024_7d56, 0x889e_f311, 0x8ac8_0303,
    0x8d15_0d40, 0x8e88_bcde, 0x9043_c230, 0x9173_11a8, 0x93d8_d754, 0x96b7_9275, 0x9925_c067, 0xa0d2_7180,
    0xa0e3_ab7f, 0xa292_6f9b, 0xa478_703e, 0xa618_c5c9, 0xa6d1_34c6, 0xa902_11c3, 0xa90a_e93c, 0xa997_270c,
    0xaa76_2282, 0xac64_1c9a, 0xac82_ad6b, 0xb26e_035d, 0xb448_9362, 0xb6db_b95b, 0xb712_aa9f, 0xb717_4333,
    0xb82d_0dba, 0xb8f8_d0ae, 0xbcc9_a791, 0xbcfe_ad6c, 0xbf71_8b3a, 0xc295_9683, 0xc4a5_0ff5, 0xc612_ee21,
    0xcb93_90d3, 0xcc22_98f7, 0xcec8_ada4, 0xd49a_5421, 0xd7c6_badd, 0xd915_aece, 0xe067_789f, 0xe06d_30ce,
    0xe193_801e, 0xe42f_a6f7, 0xe883_28f4, 0xeabe_0032, 0xf2a8_5059, 0xf408_b0aa, 0xf8bb_65be, 0xf964_bfb7,
    0xf9ad_1a06, 0xf9ca_e184,
];
/// Slots that hold layers of both kinds (the prison jumpsuit's, the everyday clothes').
const EITHER: [u32; 2] = [0x47f5_5cd6, 0x864b_03ae];

/// Hair, of which no piece is clothing.
const HAIR: u32 = 0x864b_03ae;

static GAME: AtomicUsize = AtomicUsize::new(0);

/// Checks the lookup's bytes; without it only the tables tell.
pub fn install(base: usize) -> bool {
    let mut found = [0u8; 10];
    let right = mem::bytes(base + ITEM_DEF + 3, &mut found) && found == ITEM_DEF_TAIL;
    GAME.store(if right { base } else { 0 }, Relaxed);
    right
}

/// A piece's slot, its parent's where it names none. `None`: not known. Game's thread only.
pub fn slot_of(piece: u32) -> Option<u32> {
    let base = GAME.load(Relaxed);
    if base == 0 || piece == 0 {
        return None;
    }
    // SAFETY: the game's own lookup, its bytes checked, with the arguments its code gives it.
    let def_of: unsafe extern "C" fn(u8, u32) -> usize = unsafe { std::mem::transmute(base + ITEM_DEF) };
    let mut piece = piece;
    for _ in 0..5 {
        let def = unsafe { def_of(0, piece) };
        if def < 0x1_0000 {
            return None;
        }
        match (mem::u32(def + 0x18)?, mem::u32(def + 4)?) {
            (0, parent) if parent != 0 && parent != piece => piece = parent,
            (0, _) => return None,
            (slot, _) => return Some(slot),
        }
    }
    None
}

/// Whether a piece is a garment by its slot alone; `None`: in no slot the game tells of.
pub fn garment(piece: u32) -> Option<bool> {
    slot_of(piece).map(|slot| CLOTHES.binary_search(&slot).is_ok() || EITHER.contains(&slot) && slot != HAIR)
}

pub enum Is {
    Clothes,
    Person,
    /// In a slot that holds both, or of no known slot.
    Either,
}

pub fn what(piece: u32) -> Is {
    if zrox::is_wearable(piece) {
        return Is::Clothes;
    }
    if zrox::is_identity(piece) {
        return Is::Person;
    }
    match slot_of(piece) {
        Some(slot) if CLOTHES.binary_search(&slot).is_ok() => Is::Clothes,
        Some(slot) if !EITHER.contains(&slot) => Is::Person,
        _ => Is::Either,
    }
}
