//! "A lead wears": a lead (Lucia or Jason) stays who they are (model, animations, phone, story
//! state) and is dressed in another character's look. Ported from the Vicky mod's
//! `playermodel.rs` (alpha 3.2), the part the released mod uses, and widened from "Lucia wears
//! cs_vicki" to either lead and any character of `settings::roster`. Game build 1.0.2.1;
//! addresses are offsets from the image's base (RVAs from the preferred base 0x140000000).
//!
//! Wherever a ped of a lead's model is dressed (`+0x2778520` dresses one that exists,
//! `+0xdc3fb0` builds one dressed), the appearance handed over is replaced by the other
//! character's look. The look's files are asked for with `+0x5bafa20`, again in every session.
//! A change of the character, of the look, or of the mod on/off asks the game to dress the
//! player at once through `+0x19e4e60`; that happens on the game's own thread, in the
//! every-frame hook.
//!
//! The wardrobe switch of each lead lets the game's own composed outfits through, but never
//! one with no body in it (the guard in `worn`). Lucia's only, as in the Vicky mod: AUTO (an
//! outfit with her own body is replaced), and the way back when the mod is off (a composed
//! outfit that holds none of her own body is replaced by her own default look). For Jason
//! nothing is done when he wears no character.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed};

use crate::hook::{self, Patch, Regs};
use crate::mem;
use crate::settings::{self, Wardrobe};
use crate::{event, known, slots, style, zrox};

pub(crate) fn say(text: std::fmt::Arguments) {
    crate::log(&text.to_string());
}

/// Where the game keeps its models: a key-to-number map and the models' records.
const MAP_COUNT: usize = 0x076d_5cd4;
const MAP_BUCKETS: usize = 0x076d_5cd8;
const IN_USE: usize = 0x076d_5cc0;
const RECORDS: usize = 0x076d_5c98;
const STRIDE: usize = 0x076d_5ca0;
const BUCKET: usize = 0x58;
const NO_MODEL: u32 = 0x3f_ffff;

const LOCAL_PLAYER: usize = 0x0ab5_6e38;
/// The make-the-player routine: `push rsi; push rdi; push rbx; sub rsp, 0x1c0`.
const CREATE_PLAYER: usize = 0x0267_38d0;
const CREATE_PLAYER_PROLOGUE: [u8; 10] = [0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xC0, 0x01, 0x00, 0x00];
const APPLY_OUTFIT: usize = 0x0277_8520;
const APPLY_OUTFIT_PROLOGUE: [u8; 19] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x08, 0x01, 0x00, 0x00];
const BUILD_PED: usize = 0x00dc_3fb0;
const BUILD_PED_PROLOGUE: [u8; 14] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x60];
/// The call of the dress routine in the game's wrapper `+0x19e4e60`.
const WRAPPER_DRESS_SITE: usize = 0x019e_4ec8;
/// The game's every-frame removal of peds: `call +0xc4ce10` at `+0x21f1fe4`.
const EVERY_FRAME_SITE: usize = 0x021f_1fe4;
const EVERY_FRAME_TARGET: usize = 0x00c4_ce10;
const DEFAULT_LOOK: usize = 0x05b5_6080;
const LOAD_LOOK: usize = 0x05ba_fa20;
/// Where the dress call of a ped just built returns to (a copy for a scene).
const COPY_DRESSED: usize = 0x006e_853a;
const OUTFIT_RECORD_OF: usize = 0x0277_8940;
const DRESS: usize = 0x019e_4e60;
/// Where a model record keeps the hash its outfits are filed under.
const RECORD_WARDROBE: usize = 0x21c;
/// A character has at most this many looks, as far as is looked.
const MOST_LOOKS: usize = 128;

const LUCIA_KEY: u64 = 0x6b13_b6b4_3f95_9856;
const JASON_KEY: u64 = 0xfbf1_dae4_1545_b75d;

/// Lucia's own body parts (bodypart components of her wardrobe that cs_vicki's has not).
#[rustfmt::skip]
const LUCIA_BODY: [u32; 28] = [
    0x0156_dbab, 0x06be_d6f8, 0x07d2_7af3, 0x144e_6ee3, 0x1c2a_333b, 0x1da9_07af, 0x202c_c73f, 0x343c_3d48,
    0x4086_335a, 0x492e_ee75, 0x4940_0ca6, 0x5ba5_864b, 0x5ca5_6403, 0x5f68_91a8, 0x6675_a3a8, 0x998d_7603,
    0x9b09_8d4e, 0xa4ee_28a8, 0xabc6_37da, 0xb669_3d58, 0xc4a5_0ff5, 0xc692_bc3f, 0xcd0b_9b15, 0xdc18_0dce,
    0xdd50_0b66, 0xdde9_3772, 0xf058_5a87, 0xf4bb_0664,
];

/// Jason's own body: the pieces that nearly all of his 228 whole outfits hold and none of the kits of
/// the men of `roster` nor Lucia's does (read from his kit 2026-12-16). Each of those outfits has some.
#[rustfmt::skip]
const JASON_BODY: [u32; 27] = [
    0x025f_155a, 0x0a10_293e, 0x1ffa_54dc, 0x2578_9079, 0x32fe_9e34, 0x38c9_2bd2, 0x4043_69b4, 0x4763_f298, 0x55a0_8b23, 0x5d08_bce5,
    0x6f26_d753, 0x7697_8833, 0x7d49_e472, 0x8580_b9d6, 0x8595_c4c1, 0x8797_57f2, 0x9035_5d25, 0x97ce_a2b6, 0x9b35_5f82, 0xaf03_009b,
    0xaf85_056d, 0xb0d5_2151, 0xb202_4167, 0xb543_c553, 0xb9ba_b173, 0xbb79_5106, 0xbdbf_ef4d,
];

/// An everyday outfit of Jason's own kit (30e2daa9), for a save that holds the character's own clothes.
const JASON_DAILY: [(u32, u32); 7] = [
    (0x8b4e_776f, 0x44e2_1c90), (0x6e7f_7bae, 0x44e2_1c90), (0x6a65_8c14, 0x44e2_1c90), (0x14d0_6dca, 0x44e2_1c90),
    (0x8459_f6c8, 0x44e2_1c90), (0xc8c1_9db6, 0x1465_a09b), (0xf454_bfe1, 0x6d32_54dc),
];

static BASE: AtomicUsize = AtomicUsize::new(0);
static WEARS_SAID: AtomicU64 = AtomicU64::new(0);
static WEARS_LAST: Mutex<Option<((u64, [u8; 12], u8, u32), std::time::Instant)>> = Mutex::new(None);
static WEARS_SKIPPED: AtomicU64 = AtomicU64::new(0);
const WEARS_RUN: std::time::Duration = std::time::Duration::from_millis(1000);
/// A look's pieces: {component, wardrobe} pairs.
type Pieces = Vec<(u32, u32)>;
/// The pieces of the looks read this session, by look id and filed hash. Emptied when a
/// session starts.
static PIECES_SEEN: Mutex<Vec<((u32, u32), Option<Pieces>)>> = Mutex::new(Vec::new());
/// The game's outfits the guard has replaced this session (id, filed), each said once.
static GUARDED: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
/// 1.3.3: why `clothes_merged` last gave no look, per lead: [`NONE_OTHER`] (not such an outfit,
/// or nothing to put together), [`NONE_FAILED`] (the composer made nothing: no state left, or
/// busy), [`NONE_SAME`] (the game's own outfit already holds what would be put together).
static NONE_WHY: [AtomicU8; settings::LEADS] = [const { AtomicU8::new(NONE_OTHER) }; settings::LEADS];
const NONE_OTHER: u8 = 0;
const NONE_FAILED: u8 = 1;
const NONE_SAME: u8 = 2;
/// What would have been put together for an outfit of the game's left on her (the pieces, the
/// filed hash, the key of `merge_made`): made into a look of ours only when one is needed. The last:
/// the look put together all the same, when only that showed it to be the game's own.
type Pending = (Pieces, u32, OutfitKey, Option<Composed>);
/// What a look made of an outfit is kept under: the outfit's id, its filed hash and the worn look.
type OutfitKey = (u32, u32, u64);

/// A look the composer made, not given to the game yet, and its state in `merge_states`. Only one
/// that is given to the game, or kept to be, needs an address that lasts. By Guanzhw (pull request 9).
struct Composed {
    state: u32,
    bytes: Box<[u8; 16]>,
}

impl Composed {
    fn keep(self) -> usize {
        Box::leak(self.bytes).as_ptr() as usize
    }

    /// Whether it is the game's own outfit `id` with the content `filed`, under another id.
    fn is_the_games(&self, id: u32, filed: u32) -> bool {
        filed != 0 && self.bytes[4..8] == filed.to_le_bytes() && self.bytes[..4] != id.to_le_bytes()
    }
}

/// The states of the looks of [`PENDING`] that were never given to the game, once she wears another
/// outfit: given back by `compose`, all but the last, which may still be what is seen on her.
static RETIRED: [Mutex<Vec<u32>>; settings::LEADS] = [const { Mutex::new(Vec::new()) }; settings::LEADS];
/// The contents of the game's outfits left on her this session: a copy of her for a scene asked for in
/// an earlier one is given what she wears now, as with the looks made here.
static LEFT: [Mutex<BTreeSet<u32>>; settings::LEADS] = [const { Mutex::new(BTreeSet::new()) }; settings::LEADS];

/// A state given back by other means (`recycle`, a session over) is forgotten at once: the game gives
/// its number to another look, which would be unmade on her.
fn still_ours(retired: &Mutex<Vec<u32>>, states: &[u32]) {
    if let Ok(mut retired) = retired.lock() {
        retired.retain(|s| states.contains(s));
    }
}

/// The states to give back now.
fn given_back(retired: &mut Vec<u32>) -> Vec<u32> {
    let older = retired.len().saturating_sub(1);
    retired.drain(..older).collect()
}
/// The last `NONE_SAME` outfit, as `clothes_merged` read it.
static SAME_SEEN: [Mutex<Option<Pending>>; settings::LEADS] = [const { Mutex::new(None) }; settings::LEADS];
/// The game's own outfit she wears now, left on her without a state spent (`Lead::settle`).
static PENDING: [Mutex<Option<Pending>>; settings::LEADS] = [const { Mutex::new(None) }; settings::LEADS];
/// A scene's own dirt for each lead, from the last outfit the game gave on her own body.
static SCENE: [Mutex<Pieces>; settings::LEADS] = [const { Mutex::new(Vec::new()) }; settings::LEADS];
thread_local! {
    /// Set while an outfit is made ahead on this thread: it is not what she wears yet.
    static MAKING_AHEAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Set while what she wears is made again without a scene's dirt (`Lead::mended`).
    static CLEANING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// The game's outfits left on a lead (lead, id, filed), each said once.
static LEFT_SAID: Mutex<Vec<(usize, u32, u32)>> = Mutex::new(Vec::new());
/// Set while our own code runs on the game's thread in the every-frame hook.
static IN_TICK: AtomicBool = AtomicBool::new(false);

/// 1.3.3 (test b), "Reset Hair" and "Reset Outfit" in VISE's menu (`orders`, GitHub issue #5). Lucia's
/// only, kept until the game is closed, for the save they were made in. The game's own record of what she wears is never touched: the
/// outfits it asks for her are made otherwise here (`Lead::reset`).
struct Reset {
    /// The salon's and the mirror's pieces she had at a Reset Hair (hairstyle, its colour, brows and
    /// make-up, by component): not put on the character again. A new one of theirs is.
    hair: Vec<u32>,
    /// The content hashes of what she wore at a reset, as the game asked for it and as made here: made
    /// again, not taken from what was made before.
    again: Vec<u32>,
    /// The same at a Reset Outfit: made of the character's own outfit in place of Lucia's clothes.
    outfit: Vec<u32>,
    /// Since a Reset Outfit: the character's own clothes in an outfit asked for her are hers (the game
    /// puts the wardrobe's and the shops' things together on what she wears), and Lucia's everyday
    /// clothes are not put in their place.
    own_clothes: bool,
    /// One more at each reset: a look made before it is not given again for the same outfit.
    count: u64,
    /// 1.3.3 (test d): what the game has on record for the save of the resets (content hashes): it
    /// still asks for it at a load, with what was reset in it. Another save's is not among these.
    saves: Vec<u32>,
    /// Whether the save played now is the one of the resets (`None`: a session starts, not told yet).
    here: Option<bool>,
    /// The outfit asked for now is for the ped shown in the salon, at the mirror or in the wardrobe:
    /// what is picked there is the player's choice, and goes on even if it was reset before.
    shown: bool,
    /// The last one shown there: its content hash and its pieces.
    last_shown: Option<(u32, Vec<u32>)>,
}

impl Reset {
    const fn new() -> Reset {
        Reset { hair: Vec::new(), again: Vec::new(), outfit: Vec::new(), own_clothes: false, count: 0, saves: Vec::new(), here: None, shown: false, last_shown: None }
    }

    /// Whether what was reset is left out of the outfit asked for now.
    fn on(&self) -> bool {
        self.here == Some(true) && !self.shown
    }

    /// An outfit the game asks for Lucia, not a copy of her nor a look put on again by us. Says what
    /// was picked again by the player, and is not left out any more.
    fn asked(&mut self, filed: u32, pieces: &[u32]) -> Vec<u32> {
        if self.count == 0 {
            return Vec::new();
        }
        if self.shown {
            self.last_shown = Some((filed, pieces.to_vec()));
            return Vec::new();
        }
        let here = *self.here.get_or_insert(self.saves.contains(&filed));
        if !here {
            return Vec::new();
        }
        // Put on her as it was last shown: picked again.
        let mut back = Vec::new();
        if let Some((shown, with)) = &self.last_shown {
            self.hair.retain(|h| {
                let picked = with.contains(h) && pieces.contains(h);
                if picked {
                    back.push(*h);
                }
                !picked
            });
            if *shown == filed && self.outfit.contains(&filed) {
                // With it, what was made of it here, which is in the list beside it.
                self.outfit.clear();
                back.push(filed);
            }
        }
        if !back.is_empty() {
            self.count += 1;
        }
        if self.outfit.contains(&filed) || self.hair.iter().any(|h| pieces.contains(h)) {
            keep_last(&mut self.saves, [filed]);
        }
        back
    }
}
static RESET: Mutex<Reset> = Mutex::new(Reset::new());
/// How many of each list are kept, the last ones.
const RESET_MOST: usize = 64;
/// The 12 bytes of the last outfit of the game's own asked for Lucia (not a copy of her, not a look
/// of ours). Cleared when a session starts: the game gives its ids to other looks later.
static LAST_ASKED: Mutex<Option<[u8; 12]>> = Mutex::new(None);

fn with_reset<T>(f: impl FnOnce(&mut Reset) -> T) -> T {
    f(&mut RESET.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Whether what has the content hash `filed` was worn at a reset, and is made again.
fn reset_again(filed: u32) -> bool {
    with_reset(|r| r.again.contains(&filed))
}

/// Whether what has the content hash `filed` was worn at a Reset Outfit.
fn reset_outfit(filed: u32) -> bool {
    with_reset(|r| r.on() && r.outfit.contains(&filed))
}

/// Whether a piece of the salon's or the mirror's is left out since a Reset Hair.
fn hair_reset(component: u32) -> bool {
    with_reset(|r| r.on() && r.hair.contains(&component))
}

fn own_clothes_kept() -> bool {
    with_reset(|r| r.here == Some(true) && r.own_clothes)
}

/// Mixed into the key a look made of an outfit is kept under: 0 until the first reset.
fn reset_salt(count: u64) -> u64 {
    if count == 0 { 0 } else { count.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1 }
}

/// The same, told apart by whether the resets count for the outfit asked for now.
fn reset_key() -> u64 {
    with_reset(|r| match r.count {
        0 => 0,
        n => reset_salt(n * 4 + u64::from(r.shown) + 2 * u64::from(r.here == Some(true))),
    })
}

/// While it lives, the outfit asked for is told to be for the ped shown in the salon, at the mirror
/// or in the wardrobe, or not: there the game dresses a ped of her beside the player's own (seen
/// 2026-12-18 in the log: every option there; at a load, the player's only).
struct Shown;

impl Shown {
    fn of(ped: u64, copy: bool) -> Shown {
        let player = local_player();
        let beside = !copy && player >= 0x1_0000 && ped != player && mem::u64(ped as usize + 0x20).is_some_and(|m| mem::u64(player as usize + 0x20) == Some(m));
        // One put on again by us (`tick`) is as it was made, and nothing is left out of it either.
        let shown = beside || IN_TICK.load(Relaxed);
        with_reset(|r| r.shown = shown);
        if beside && !IN_TICK.load(Relaxed) {
            if let Ok(mut last) = BESIDE_LAST.lock() {
                *last = Some(std::time::Instant::now());
            }
        }
        Shown
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        with_reset(|r| r.shown = false);
    }
}

/// The look last put on the ped shown there, the ped and when: put on it once more when its files are
/// in. Until then only the player's own ped was, and the one seen kept the make-up before (issue 8).
/// The last field: whether it has a hairstyle that stands for Mandy's own (`only_shown`).
static SHOWN_LAST: Mutex<Option<ShownLast>> = Mutex::new(None);
/// The look, the ped shown, when, and that flag.
type ShownLast = (usize, u64, std::time::Instant, bool);
/// After this long the ped may be gone, and is left alone.
const SHOWN_MOST: std::time::Duration = std::time::Duration::from_secs(12);

/// When the game last dressed another ped of hers (wardrobe, salon or mirror open).
static BESIDE_LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// After this long without one, nothing is being picked any more.
const BESIDE_MOST: std::time::Duration = std::time::Duration::from_secs(120);

/// The game's own outfit last left on the ped shown.
static SHOWN_LEFT: Mutex<Option<[u8; 12]>> = Mutex::new(None);
/// Where those bytes are handed to the game from: it copies them at once.
static SHOWN_GIVEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Whether two outfits are the same but for their number.
fn same_but_for_id(shown: &[u8; 12], ours: &[u8; 12]) -> bool {
    shown[4..] == ours[4..] && shown[4..8] != [0; 4]
}

/// The outfit on the ped shown if it matches `look` of ours and its files are in.
fn shown_alike(ped: u64, look: usize) -> Option<u64> {
    if ped != local_player() || IN_TICK.load(Relaxed) || with_reset(|r| r.shown) {
        return None;
    }
    let shown = (*SHOWN_LEFT.lock().ok()?)?;
    let mut ours = [0u8; 12];
    if !mem::bytes(look, &mut ours) || !same_but_for_id(&shown, &ours) {
        return None;
    }
    SHOWN_GIVEN[0].store(u64::from_le_bytes(shown[..8].try_into().ok()?), Relaxed);
    SHOWN_GIVEN[1].store(u64::from(u32::from_le_bytes(shown[8..].try_into().ok()?)), Relaxed);
    let at = SHOWN_GIVEN.as_ptr() as usize;
    // The game reuses outfit numbers: check it still has our pieces.
    let same = look_pieces(at as u64).zip(look_pieces(look as u64)).is_some_and(|(a, b)| same_pieces(&a, &b));
    (same && look_loaded(at)).then_some(at as u64)
}

/// Whether the game's own outfit can go on the player first, with ours over it once its files are
/// in. Only where the game's already shows her as she should be.
fn games_goes_first(asked: &[(u32, u32)], made: &[(u32, u32)], base: &[(u32, u32)], left: impl Fn(u32) -> bool, alien: impl Fn(u32) -> bool) -> bool {
    let worn = |p: &[(u32, u32)]| garments(p).into_iter().filter(|c| *c != ANKLE_MONITOR).collect::<Vec<_>>();
    !asked.iter().any(|p| crate::mirror::is_ours(p.0) || left(p.0)) && worn(asked) == worn(made) && game_look_unfit(asked, base, alien).is_none()
}

/// Whether a look is for the ped shown alone, not for the player. 1.3.5: "Mandy Default" only looked at
/// was put on the player too, and took away the hairstyle just chosen (seen 2026-12-20 00:51:52 in the
/// salon). Once it is chosen the game asks for it for the player's own ped, and that is not `shown`.
/// A ped that has become the player since is the player's.
fn only_shown(ped: u64, hers: bool, player: u64) -> bool {
    hers && ped != player
}

/// Adds to a list what is not in it yet, and keeps its last `RESET_MOST`.
fn keep_last(list: &mut Vec<u32>, new: impl IntoIterator<Item = u32>) {
    for x in new {
        if x != 0 && !list.contains(&x) {
            list.push(x);
        }
    }
    if list.len() > RESET_MOST {
        let extra = list.len() - RESET_MOST;
        list.drain(..extra);
    }
}

/// Tells the resets of every outfit the game puts together for Lucia (not of a look put on again by
/// us, nor of a copy of her for a scene), before anything is made of it: also of those left as they are.
fn note_reset(lead: &Lead, appearance: u64, copy: bool) {
    if copy || lead.index != 0 || appearance < 0x1_0000 || IN_TICK.load(Relaxed) {
        return;
    }
    if mem::u8(appearance as usize + 8).is_none_or(|k| k & 0xf != 3) {
        return;
    }
    if with_reset(|r| !r.shown) {
        keep_asked(appearance);
    }
    if with_reset(|r| r.count == 0) {
        return;
    }
    let (Some(filed), Some(pieces)) = (mem::u32(appearance as usize + 4), look_pieces(appearance)) else { return };
    let pieces: Vec<u32> = pieces.iter().map(|p| p.0).collect();
    let back = with_reset(|r| r.asked(filed, &pieces));
    if !back.is_empty() {
        say(format_args!("reset: picked again by the player, no longer left out: {back:08x?}"));
    }
}

/// The outfit of the game's own last asked for Lucia, for a reset.
fn note_asked(appearance: u64) {
    // Not one only looked at in the salon, at the mirror or in the wardrobe.
    if with_reset(|r| !r.shown) {
        keep_asked(appearance);
    }
}

fn keep_asked(appearance: u64) {
    let mut b = [0u8; 12];
    if appearance >= 0x1_0000 && mem::bytes(appearance as usize, &mut b) {
        if let Ok(mut last) = LAST_ASKED.lock() {
            *last = Some(b);
        }
    }
}
static TICKS: AtomicU64 = AtomicU64::new(0);

/// How it stands with the character a lead is to wear, for the menu.
pub const NOT_YET: usize = 0;
pub const READY: usize = 1;
pub const NO_LOOKS: usize = 2;
pub const NOT_FOUND: usize = 3;

/// One of the two leads, and what is known of the character they wear.
pub struct Lead {
    index: usize,
    name: &'static str,
    key: u64,
    /// The lead's own model: its record and number, and its own default look (16 bytes of
    /// ours); 0 until the game's model map has it.
    record: AtomicUsize,
    number: AtomicUsize,
    own_look: AtomicUsize,
    /// The 16 bytes of ours that hold the other character's look, handed to the game.
    look: AtomicUsize,
    /// The character those bytes are of (its model key; 0: none taken yet), the hash its looks
    /// are filed under, how many looks it has, and how it stands ([`READY`], ...).
    other: AtomicU64,
    /// That character's own model (number and record), for "swap places": peds of it are
    /// dressed as the lead. `NO_MODEL` and 0 while no character is taken.
    other_number: AtomicUsize,
    other_record: AtomicUsize,
    /// Cleared when a session starts: the lead's own look's files are then asked for again
    /// for the character's model.
    stand_in_asked: AtomicBool,
    /// Cleared when a session starts: "body: theirs" then asks for the look's files again.
    body_asked: AtomicBool,
    filed: AtomicUsize,
    looks: AtomicUsize,
    status: AtomicUsize,
    busy: AtomicBool,
    /// Cleared when a session starts: the look's files are then asked for again.
    loaded: AtomicBool,
    /// The pieces of the look the lead wears now (the other character's body and clothes), for
    /// the guard against outfits with no body. Empty: not known.
    wearing_pieces: Mutex<Pieces>,
    /// What the every-frame hook last acted on: the character's key, the look, whether off.
    seen: Mutex<Option<(u64, usize, bool)>>,
    /// "Lucia's clothes" (Mandy Love): an outfit of Lucia's own (her body in it) put on the
    /// worn character as the character's body with that outfit's clothes. The composer's state
    /// the made look lives in (0: none yet), the 16 bytes of ours that hold it, the outfit it
    /// was made from (id, filed), whether the state is of a session before, a guard against
    /// two at once, and the outfits already said in the log.
    merge_states: Mutex<Vec<u32>>,
    /// Every Lucia's-clothes look made this session: (outfit id, filed, worn look) and the look.
    merge_made: Mutex<Vec<(OutfitKey, usize)>>,
    /// The Lucia's-clothes look the lead was last dressed in: given to the copies the game builds
    /// of her (cutscenes), which it builds from her first outfit of the session (seen 2026-12-08:
    /// her black top in the prison cutscene, where she wears the orange jumpsuit).
    merge_current: AtomicUsize,
    /// The looks made this session by what they were made of.
    merge_content: Mutex<Vec<(Pieces, usize)>>,
    /// Set while the session's first ped is built: no Lucia's-clothes look then. Built in one, the
    /// game took another path in the prison (seen 2026-12-08: her tank top after the mugshot, not
    /// the orange jumpsuit she keeps when built in the character's own look).
    merge_hold: AtomicBool,
    /// A Lucia's-clothes look put on again a moment later, its files loaded by then (seen
    /// 2026-12-08: the diner's grey hoodie, eaba8bc0:a03cdd16, showed as the prison's orange top,
    /// eaba8bc0:9ed83011, which the look made in its place no longer held): look, when, times left.
    merge_redo: Mutex<Option<(usize, std::time::Instant, u8)>>,
    /// The ped the last Lucia's-clothes look was put on: dressed again when its files are loaded,
    /// also while the player is the other lead (seen 2026-12-14: left in Mandy's own outfit, the
    /// one she is built in, for as long as the story keeps the player on Jason).
    merge_ped: AtomicU64,
    /// The character's body, head and hair the last Lucia's-clothes look was put together on.
    merge_base: Mutex<Pieces>,
    merge_stale: AtomicBool,
    merge_busy: AtomicBool,
    merge_said: Mutex<Vec<(u32, u32)>>,
    /// The character whose person was last told apart in the log.
    person_said: AtomicUsize,
    /// The outfit an event of the story put on her, kept on while it loads.
    event: Mutex<event::Event>,
}

impl Lead {
    const fn new(index: usize, name: &'static str, key: u64) -> Lead {
        Lead {
            index,
            name,
            key,
            record: AtomicUsize::new(0),
            number: AtomicUsize::new(NO_MODEL as usize),
            own_look: AtomicUsize::new(0),
            look: AtomicUsize::new(0),
            other: AtomicU64::new(0),
            other_number: AtomicUsize::new(NO_MODEL as usize),
            other_record: AtomicUsize::new(0),
            stand_in_asked: AtomicBool::new(false),
            body_asked: AtomicBool::new(false),
            filed: AtomicUsize::new(0),
            looks: AtomicUsize::new(0),
            status: AtomicUsize::new(NOT_YET),
            busy: AtomicBool::new(false),
            loaded: AtomicBool::new(true),
            wearing_pieces: Mutex::new(Vec::new()),
            seen: Mutex::new(None),
            merge_states: Mutex::new(Vec::new()),
            merge_made: Mutex::new(Vec::new()),
            merge_content: Mutex::new(Vec::new()),
            merge_current: AtomicUsize::new(0),
            merge_hold: AtomicBool::new(false),
            merge_redo: Mutex::new(None),
            merge_ped: AtomicU64::new(0),
            merge_base: Mutex::new(Vec::new()),
            merge_stale: AtomicBool::new(false),
            merge_busy: AtomicBool::new(false),
            merge_said: Mutex::new(Vec::new()),
            person_said: AtomicUsize::new(0),
            event: Mutex::new(event::Event::new()),
        }
    }
}

static LEADS: [Lead; settings::LEADS] = [Lead::new(0, "Lucia", LUCIA_KEY), Lead::new(1, "Jason", JASON_KEY)];

fn at(rva: usize) -> usize {
    BASE.load(Relaxed) + rva
}

#[derive(Clone, Copy)]
struct Model {
    number: u32,
    record: usize,
}

fn record_of(number: u32) -> Option<usize> {
    if number == NO_MODEL {
        return None;
    }
    let in_use = mem::u64(at(IN_USE))? as usize;
    if mem::u8(in_use + (number >> 3) as usize)? >> (number & 7) & 1 == 0 {
        return None;
    }
    let records = mem::u64(at(RECORDS))? as usize;
    let stride = mem::u32(at(STRIDE))? as usize;
    if records == 0 {
        return None;
    }
    let record = mem::u64(records + number as usize * stride)? as usize;
    (record != 0).then_some(record)
}

/// The model of `key`, the way the game's own lookup goes through its map.
fn lookup(key: u64) -> Option<Model> {
    let buckets = u64::from(mem::u32(at(MAP_COUNT))?);
    if key == 0 || buckets == 0 {
        return None;
    }
    let bucket = at(MAP_BUCKETS) + (key % buckets) as usize * BUCKET;
    let entries = (mem::u32(bucket + 4)? as usize).min(1 << 20);
    let (keys, numbers) = (mem::u64(bucket + 8)? as usize, mem::u64(bucket + 0x18)? as usize);
    let i = (0..entries).find(|&i| mem::u64(keys + i * 8) == Some(key))?;
    let number = mem::u32(numbers + i * 4)? & NO_MODEL;
    Some(Model { number, record: record_of(number)? })
}

/// Whether the one played now is Lucia as Mandy, with the salon's hair on her.
pub fn mandy_played() -> bool {
    let lead = &LEADS[0];
    let player = local_player();
    player >= 0x1_0000
        && settings::character(0).key == crate::roster::MANDY
        && settings::lucia_hair()
        && lead.wearing()
        && lead.body_theirs()
        && mem::u64(player as usize + 0x20).is_some_and(|r| r != 0 && r == lead.other_record.load(Relaxed) as u64)
}

fn local_player() -> u64 {
    mem::u64(at(LOCAL_PLAYER)).unwrap_or(0)
}

/// The player's ped (0: none yet).
pub(crate) fn player() -> u64 {
    local_player()
}

/// The key of the lead built from the model with this key. `None`: no lead is.
pub(crate) fn lead_built_as(key: u64) -> Option<u64> {
    LEADS
        .iter()
        .find(|l| {
            let record = l.other_record.load(Relaxed);
            l.body_theirs() && record > 0x1_0000 && key != 0 && mem::u64(record + 0x60) == Some(key)
        })
        .map(|l| settings::LEAD_KEYS[l.index])
}

/// Whether a scene's own dirt is on Lucia now.
pub(crate) fn scene_dirt() -> bool {
    SCENE[0].try_lock().is_ok_and(|s| !s.is_empty())
}

/// Whether the every-frame hook is dressing someone now.
pub(crate) fn busy() -> bool {
    IN_TICK.load(Relaxed)
}

/// The pieces Lucia has on as Mandy, for the log. `None`: not so now.
pub fn worn_now() -> Option<Vec<(u32, u32)>> {
    let lead = &LEADS[0];
    if !lead.trains() || !lead.body_theirs() || lead.merge_stale.load(Relaxed) {
        return None;
    }
    if let Some(left) = PENDING[0].try_lock().ok()?.as_ref() {
        return Some(left.0.clone());
    }
    let now = lead.merge_current.load(Relaxed);
    lead.merge_content.try_lock().ok()?.iter().find(|c| c.1 == now).map(|c| c.0.clone())
}

/// Whether the game put the outfit together.
fn composed_by_the_game(appearance: u64) -> bool {
    mem::u8(appearance as usize + 8).is_some_and(|k| k & 0xf == 3)
}

/// The record of Mandy's model while Lucia is built from it (0: not now).
pub fn mandy_record() -> usize {
    let lead = &LEADS[0];
    if settings::character(0).key == crate::roster::MANDY && lead.body_theirs() { lead.other_record.load(Relaxed) } else { 0 }
}

type DefaultLook = unsafe extern "C" fn(*mut u8, u32, u32);
type LoadLook = unsafe extern "C" fn(*mut u8, u32, *const u8, u8);
type OutfitRecordOf = unsafe extern "C" fn(*const u8) -> u64;
type Dress = unsafe extern "C" fn(u64, *const u8, u8, u64, *const u8, *const u8) -> u8;

/// The game's routines this calls, on its own threads, with the arguments its own code gives them.
fn default_look() -> DefaultLook {
    unsafe { std::mem::transmute(at(DEFAULT_LOOK)) }
}
fn load_look() -> LoadLook {
    unsafe { std::mem::transmute(at(LOAD_LOOK)) }
}

/// A model's look of that number, as the game's routine fills it (12 bytes of the 16), and the
/// hash it is filed under.
fn look_of(number: u32, index: usize) -> ([u8; 16], u32) {
    let mut look = [0u8; 16];
    // SAFETY: the game's routine that fills a model's default appearance, 16 bytes of ours.
    unsafe { default_look()(look.as_mut_ptr(), number, index as u32) };
    (look, u32::from_le_bytes([look[4], look[5], look[6], look[7]]))
}

/// Lucia's own head-side pieces (head, hair base, eyes, teeth) and the ones that mark her as Lucia,
/// from the Modmee Character Editor (g_lucia_face, g_lucia_ident; GPL-3.0): never put on the character.
const LUCIA_FACE: [u32; 13] = [
    0x9b09_8d4e, 0x144e_6ee3, 0x2e50_b2e8, 0x5305_781b, 0x776b_20b8, 0xadb2_06b7, 0x9a20_772d, 0x72c8_3830, 0x07d2_7af3, 0x492e_ee75,
    0x1058_a252, 0x02b8_4ee7, 0xafa8_b4c2,
];

/// Lucia's pieces in no table that every outfit of hers holds (seen 2026-12-11 in all four of
/// her outfits of a save, the prison jumpsuit's included): her skin and body, not clothing.
/// Never put on the character.
const LUCIA_SKIN: [u32; 8] = [
    0x09ee_558b, 0x117d_2b10, 0x20b0_fcc8, 0x3556_a951, 0x446b_58a5, 0x9d40_f390, 0x9df0_6b83, 0xc59b_1098,
];

/// Mandy's pieces in no table that all nine of her looks hold (read 2026-12-13 by putting each
/// look on in turn): her body and skin, kept under Lucia's clothes. Her other pieces in no
/// table are a look's own clothes.
const MANDY_BODY: [u32; 23] = [
    0x03ff_7512, 0x0a2d_00a2, 0x14e0_819e, 0x1959_e557, 0x53f9_a174, 0x5d78_8b10, 0x72c8_3830, 0x75d9_6b01,
    0x7733_f39e, 0x78db_dd55, 0x8ee4_1e40, 0x9342_c964, 0x9a20_772d, 0xa28d_f068, 0xa58d_2940, 0xadb2_06b7,
    0xba26_c63b, 0xbdee_046e, 0xca9a_0cef, 0xe180_d739, 0xe2cf_81e3, 0xe50b_1137, 0xe989_04df,
];

/// The lipstick of Mandy's look, part of her make-up.
const MANDY_LIPSTICK: u32 = 0xb88e_9961;

/// Whether a piece of Mandy's look is her person.
fn mandys(component: u32) -> bool {
    zrox::is_identity(component) || MANDY_BODY.contains(&component) || component == MANDY_LIPSTICK
}

/// The outfit put together: the character's body pieces in no table (MANDY_BODY) go first, then Lucia's
/// outfit pieces in no table (the prison jumpsuit) over them, then the character's person from the
/// tables (head, hair, body), what the salon put on (`style`) and Lucia's clothing last. What is chosen
/// takes the place of the character's own; of Mandy's (`mandy`), her lipstick that of no make-up with
/// chosen takes the place of the character's own; Mandy's lipstick (`mandy`) stays off under a
/// make-up with lips.
fn put_together(base: &[(u32, u32)], unknown: &[(u32, u32)], style: &[(u32, u32)], wearable: &[(u32, u32)], mandy: bool) -> Pieces {
    let (person, own_unknown): (Pieces, Pieces) = base.iter().copied().partition(|p| zrox::is_identity(p.0));
    let stays = |p: &&(u32, u32)| !style::gives_way(p.0, style) && !(mandy && style::lips_give_way(p.0, style));
    let chosen = style.iter().filter(|p| !(mandy && p.0 == MANDY_LIPSTICK));
    own_unknown.iter().chain(unknown).chain(person.iter()).filter(stays).chain(chosen).chain(wearable).copied().collect()
}

/// Lucia's other skin and hair, in no table, that a story outfit brings in place of her usual
/// ones (the boat party, 2026-12-14: 14 pieces where LUCIA_SKIN and part of LUCIA_BODY go).
/// Put on Mandy they stayed for good: the game takes garments off, not a person's skin.
const LUCIA_ALT: [u32; 14] = [
    0x7a9e_12e3, 0x91cf_418b, 0x0050_0c4f, 0xf152_31f2, 0x5c47_ac5c, 0xb969_1420, 0x70da_e552, 0xa91a_1d63,
    0x5a6b_247b, 0x8b38_9e51, 0xbbbe_4fd0, 0x7dcc_630e, 0xfa9b_99fc, 0x0593_44fc,
];
/// Pieces in no table that her outfits with her usual skin hold: clothing, never learned as skin.
const LUCIA_KNOWN_CLOTHES: [u32; 2] = [0x6f49_ee5a, 0xc370_5dc9];

/// Lucia's everyday clothes, as {component, variant}: an outfit of the story's own (seen 2026-12-14
/// 04:39), tank top, black cargo trousers, high tops, necklace, bracelet and earrings. Put on when the save holds Mandy's own outfit as Lucia's: long stretches of the
/// story leave no way to change her clothes by hand. (Up to version 5 they were what she wears at
/// home, without trousers, and the game took them into the save.)
const LUCIA_DAILY: [(u32, u32); 6] = [
    (0x4653_283c, 0x44e2_1c90), (0x5d85_91e7, 0x44e2_1c90), (0xc3a0_87dc, 0x84ad_9a62),
    (0x6539_db49, 0x44e2_1c90), (0x4f4a_1246, 0x44e2_1c90), (0xdc09_f658, 0x1e2f_0834),
];

/// Her ankle monitor: the one piece of hers the game files under `anklets` (her catalogue). Until 1.3.5 it
/// was one of the everyday clothes, so she had it again after the story had taken it off (chapter 2), and
/// the game took it into the save. Now it goes by the story (`story_monitor`).
const ANKLE_MONITOR: u32 = 0x843b_3916;

/// Whether she is to wear it: as the stage of the story has it, or never with `ankle_monitor = off`.
/// `None`: not known, or just taken off: the outfit stays as the game gave it.
fn story_monitor() -> Option<bool> {
    if !settings::ankle_monitor() {
        return Some(false);
    }
    let now = crate::remembered::in_monitor(BASE.load(Relaxed), ANKLE_MONITOR);
    let told = now.map_or(0, |on| 1 + on as usize);
    if told != 0 && MONITOR_TOLD.swap(told, Relaxed) != told {
        say(format_args!("ankle monitor: at this stage of the story Lucia {}", if now == Some(true) { "wears it" } else { "no longer wears it: taken off every outfit" }));
    }
    now
}

/// What `story_monitor` said last; 0 when a session starts.
static MONITOR_TOLD: AtomicUsize = AtomicUsize::new(0);

/// An outfit as the story has it: past the first stage without it. In the first the game's own outfits
/// bring it, and the everyday clothes (`daily`) get it here.
fn as_the_story(pieces: Pieces, daily: bool, monitor: Option<bool>) -> Pieces {
    match monitor {
        Some(false) => without_monitor(pieces),
        Some(true) if daily && !pieces.iter().any(|p| p.0 == ANKLE_MONITOR) => pieces.into_iter().chain([(ANKLE_MONITOR, 0x44e2_1c90)]).collect(),
        _ => pieces,
    }
}

/// An outfit without it, unless nothing else is worn in it (no look could be made then).
fn without_monitor(pieces: Pieces) -> Pieces {
    if pieces.iter().any(|p| p.0 != ANKLE_MONITOR && zrox::is_wearable(p.0)) { pieces.into_iter().filter(|p| p.0 != ANKLE_MONITOR).collect() } else { pieces }
}

/// Lucia's everyday clothes in place of the character's own outfit, with what the story added to it.
fn everyday(pieces: &[(u32, u32)], worn: &[(u32, u32)]) -> Pieces {
    pieces.iter().filter(|p| p.0 == ANKLE_MONITOR || story_piece(p.0, worn)).chain(LUCIA_DAILY.iter()).copied().collect()
}

/// A story piece of Lucia's outfit: in no table, and none of the two persons' bodies.
fn story_piece(component: u32, worn: &[(u32, u32)]) -> bool {
    component != 0xc370_5dc9
        && !zrox::is_wearable(component)
        && !zrox::is_identity(component)
        && !LUCIA_BODY.contains(&component)
        && !LUCIA_FACE.contains(&component)
        && !LUCIA_SKIN.contains(&component)
        && !MANDY_BODY.contains(&component)
        && component != MANDY_LIPSTICK
        && !worn.iter().any(|w| w.0 == component)
        && !lucia_alt(component)
        // Dirt and make-up are the game's states, never the story's pieces.
        && !crate::states::is_state(component)
}

/// Whether an outfit asked for as Lucia's is the character's own: three or more garments of the
/// look she wears. (An outfit of Lucia's shares one at most, 4c8626cc.) Never the prison
/// jumpsuit (6f49ee5a), nor an outfit on Lucia's own body with a story piece: a scene's.
fn own_attire(pieces: &[(u32, u32)], worn: &[(u32, u32)]) -> bool {
    let own = pieces.iter().filter(|p| zrox::is_wearable(p.0) && worn.iter().any(|w| w.0 == p.0)).count();
    own >= 3
        && !pieces.iter().any(|p| p.0 == 0x6f49_ee5a)
        && !(lucias_body(pieces) && pieces.iter().any(|p| story_piece(p.0, worn)))
}

/// Whether a piece is a garment by the game's own slots. The tables, made for Lucia, take two pieces of
/// the men's bodies for garments (6f26d753, Jason's, and 255eb328, Raul's), so they only tell what the
/// game does not.
fn garment(component: u32) -> bool {
    slots::garment(component).unwrap_or_else(|| zrox::is_wearable(component) || !zrox::is_identity(component) && style::part(component).is_none())
}

/// As `own_attire` for a man: nearly all of the outfit's garments are the look's own (Jason has many in
/// common with them: 25 of Cal's, 75 of Dre'Quan's).
fn his_attire(pieces: &[(u32, u32)], worn: &[(u32, u32)]) -> bool {
    if pieces.iter().any(|p| JASON_BODY.contains(&p.0)) {
        return false;
    }
    let all: Vec<u32> = pieces.iter().map(|p| p.0).filter(|c| garment(*c)).collect();
    let own = all.iter().filter(|c| worn.iter().any(|w| w.0 == **c)).count();
    own >= 3 && own * 5 >= all.len() * 4
}

/// The same for story outfits met later: learned from the outfit, kept in a file beside the DLL.
static ALT_LEARNED: Mutex<Option<Vec<u32>>> = Mutex::new(None);

fn alt_file() -> Option<std::path::PathBuf> {
    crate::SELF_PATH.get().map(|p| p.with_file_name("protagonist-swap-learned.txt"))
}

/// Whether a piece is another skin or hair of Lucia's.
fn lucia_alt(component: u32) -> bool {
    // The game's exercise pieces are never left out.
    if crate::fitness::is_piece(component) {
        return false;
    }
    if LUCIA_ALT.contains(&component) {
        return true;
    }
    let Ok(mut learned) = ALT_LEARNED.lock() else { return false };
    learned
        .get_or_insert_with(|| {
            let text = alt_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
            text.lines().filter_map(|l| u32::from_str_radix(l.trim(), 16).ok()).collect()
        })
        .contains(&component)
}

/// The salon's and mirror's pieces that go on her, but those removed by a reset. A stand-in gives
/// Mandy's own hairstyle (`mirror::hers_for`), after the reset's filter.
fn salon_style(pieces: &[(u32, u32)], worn: &[(u32, u32)], reset: impl Fn(u32) -> bool) -> Pieces {
    style::chosen(pieces, worn, lucias_body(pieces)).into_iter().filter(|p| !reset(p.0)).map(crate::mirror::hers_for).collect()
}

/// The character's own look plus the exercise pieces of the outfit asked for.
fn with_training(own: &[(u32, u32)], asked: &[(u32, u32)]) -> Pieces {
    own.iter().copied().chain(asked.iter().filter(|p| crate::fitness::kept(p.0) && !own.iter().any(|o| o.0 == p.0)).copied()).collect()
}

/// An outfit with Lucia's own body but without most of her usual skin brings another skin: its
/// pieces in no table are that. The prison jumpsuit comes with her usual skin, so it is not.
fn learn_alt(pieces: &[(u32, u32)], worn: &[(u32, u32)]) {
    let has = |c: u32| pieces.iter().any(|p| p.0 == c);
    // Only what goes where her skins do: the tattoos she has are in no table either (1.3.5).
    let skins: Vec<u32> = LUCIA_SKIN.iter().chain(&LUCIA_ALT).filter_map(|c| slots::slot_of(*c)).collect();
    let usual = LUCIA_SKIN.iter().filter(|c| has(**c)).count();
    if !has(0x07d2_7af3) || !has(0x492e_ee75) || usual * 2 >= LUCIA_SKIN.len() {
        return;
    }
    let new: Vec<u32> = pieces
        .iter()
        .map(|p| p.0)
        .filter(|c| {
            !zrox::is_wearable(*c)
                && !zrox::is_identity(*c)
                && !LUCIA_BODY.contains(c)
                && !LUCIA_FACE.contains(c)
                && !LUCIA_SKIN.contains(c)
                && !LUCIA_KNOWN_CLOTHES.contains(c)
                && !MANDY_BODY.contains(c)
                && !worn.iter().any(|w| w.0 == *c)
                && style::part(*c).is_none()
                && !crate::fitness::is_piece(*c)
                && !lucia_alt(*c)
                && slots::slot_of(*c).is_none_or(|s| skins.contains(&s))
        })
        .collect();
    // One or two are more likely a garment missing from the tables than a whole skin.
    if new.len() < 4 {
        return;
    }
    let Ok(mut learned) = ALT_LEARNED.lock() else { return };
    let all = learned.get_or_insert_with(Vec::new);
    all.extend(&new);
    let text: String = all.iter().map(|c| format!("{c:08x}\n")).collect();
    let saved = alt_file().is_some_and(|f| std::fs::write(f, text).is_ok());
    let shown: Vec<String> = new.iter().map(|c| format!("{c:08x}")).collect();
    say(format_args!("a story outfit brings another skin or hair of Lucia's, {} pieces, never put on the character (saved: {saved}): {}", new.len(), shown.join(" ")));
}

/// Has the game load a look's files for a model, as its make-the-player routine does.
fn ask_files(number: u32, look: usize) {
    let out: &'static mut [u8; 0x40] = Box::leak(Box::new([0u8; 0x40]));
    // SAFETY: the game's loader with the arguments its make-the-player routine gives it.
    unsafe { load_look()(out.as_mut_ptr(), number, look as *const u8, 1) };
}

impl Lead {
    /// The lead's own model, once the game's model map has it: its record, its number, and
    /// its own default look.
    fn known(&self) -> bool {
        if self.record.load(Relaxed) != 0 {
            return true;
        }
        let Some(own) = lookup(self.key) else {
            return false;
        };
        if self.busy.swap(true, Relaxed) {
            return false;
        }
        if self.record.load(Relaxed) == 0 {
            let look: &'static mut [u8; 16] = Box::leak(Box::new(look_of(own.number, 0).0));
            self.own_look.store(look.as_ptr() as usize, Relaxed);
            self.number.store(own.number as usize, Relaxed);
            self.record.store(own.record, Relaxed);
        }
        self.busy.store(false, Relaxed);
        true
    }

    /// Whether the lead is to wear another character now, and that character's look is taken.
    fn wearing(&self) -> bool {
        let key = settings::character(self.index).key;
        if key == 0 || settings::restore() || !self.known() {
            return false;
        }
        if self.other.load(Relaxed) == key {
            return self.status.load(Relaxed) == READY;
        }
        if self.busy.swap(true, Relaxed) {
            return false;
        }
        let taken = self.take(key);
        self.busy.store(false, Relaxed);
        taken
    }

    /// Takes the character of `key`: counts its looks, takes the one asked for into our 16
    /// bytes, and has the game load that look's files for the lead's model.
    fn take(&self, key: u64) -> bool {
        let who = settings::character(self.index).name;
        self.other_number.store(NO_MODEL as usize, Relaxed);
        self.other_record.store(0, Relaxed);
        let Some(other) = lookup(key) else {
            self.looks.store(0, Relaxed);
            self.status.store(NOT_FOUND, Relaxed);
            self.other.store(key, Relaxed);
            say(format_args!("{} wears: {who} (key {key:#018x}) is not among the game's models: left as the game has them", self.name));
            return false;
        };
        let filed = mem::u32(other.record + RECORD_WARDROBE).unwrap_or(0);
        // The character's looks: numbers from 0 for as long as the look is filed under the
        // character's own hash and is not the first one again.
        let mut count = 0;
        let mut first = 0u32;
        while filed != 0 && count < MOST_LOOKS {
            let (look, under) = look_of(other.number, count);
            let id = u32::from_le_bytes([look[0], look[1], look[2], look[3]]);
            if under != filed || (count > 0 && id == first) {
                break;
            }
            if count == 0 {
                first = id;
            }
            count += 1;
        }
        if count == 0 {
            self.looks.store(0, Relaxed);
            self.status.store(NO_LOOKS, Relaxed);
            self.other.store(key, Relaxed);
            say(format_args!(
                "{} wears: {who} (model {}) has no looks of its own (filed under {filed:#010x}): cannot be worn, left as the game has them",
                self.name, other.number
            ));
            return false;
        }
        // The look asked for, or the character's last one.
        let index = settings::look(self.index).min(count - 1);
        let new = look_of(other.number, index).0;
        let look = match self.look.load(Relaxed) {
            0 => {
                let fresh: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
                self.look.store(fresh.as_ptr() as usize, Relaxed);
                fresh.as_ptr() as usize
            }
            there => there,
        };
        // SAFETY: the 16 bytes of ours for this lead's look, written on the game's own thread.
        unsafe { std::ptr::copy_nonoverlapping(new.as_ptr(), look as *mut u8, 12) };
        ask_files(self.number.load(Relaxed) as u32, look);
        self.note_pieces(look);
        self.filed.store(filed as usize, Relaxed);
        self.looks.store(count, Relaxed);
        // `loaded` is left as it is: the files are asked for again when the lead's ped is
        // built this session, as the built-in mod and alpha 4.0 did.
        self.other_number.store(other.number as usize, Relaxed);
        self.other_record.store(other.record, Relaxed);
        self.stand_in_asked.store(false, Relaxed);
        self.status.store(READY, Relaxed);
        self.other.store(key, Relaxed);
        say(format_args!(
            "{} wears: peds of {}'s model {} (record {:#x}) are dressed as {who} in {:02x?} (model {}, look {index} of {count}); its files were asked for",
            self.name,
            self.name,
            self.number.load(Relaxed),
            self.record.load(Relaxed),
            &new[..12],
            other.number
        ));
        true
    }

    /// Asks the game to dress the player (if a ped of this lead's model) in `look` at once.
    fn dress_player(&self, look: usize, what: &str) -> bool {
        let player = local_player();
        let model = mem::u64(player as usize + 0x20);
        let theirs = self.body_theirs() && model == Some(self.other_record.load(Relaxed) as u64);
        if player == 0 || (model != Some(self.record.load(Relaxed) as u64) && !theirs) {
            say(format_args!("  the player is not {} now: it shows when the game next dresses them", self.name));
            return true;
        }
        // SAFETY: two of the game's routines with the arguments its own code gives them.
        let (record_of, dress): (OutfitRecordOf, Dress) = unsafe { (std::mem::transmute(at(OUTFIT_RECORD_OF)), std::mem::transmute(at(DRESS))) };
        // SAFETY: as above, on the game's own thread.
        let record = unsafe { record_of(look as *const u8) } as usize;
        let Some(token) = mem::u64(record + 0x3d8).filter(|_| record >= 0x1_0000) else {
            say(format_args!("  the outfit record of {what} was not found: it shows when the game next dresses them"));
            return false;
        };
        let blocks = [[0u8; 32]; 2];
        // SAFETY: as above; the blocks are ours and empty.
        let done = unsafe { dress(player, look as *const u8, 2, token, blocks[0].as_ptr(), blocks[1].as_ptr()) };
        say(format_args!("  the game was asked to dress the player's ped at {player:#x} in {what}: {}", if done != 0 { "taken" } else { "refused" }));
        done != 0
    }

    /// The same for the lead's ped while the player is someone else: the ped the look was last
    /// put on, if it is still there and still of her model.
    fn dress_away(&self, look: usize, what: &str) {
        let ped = self.merge_ped.load(Relaxed);
        let hers = self.record.load(Relaxed) as u64;
        let theirs = self.body_theirs() && mem::u64(ped as usize + 0x20) == Some(self.other_record.load(Relaxed) as u64);
        if ped < 0x1_0000 || ((hers == 0 || mem::u64(ped as usize + 0x20) != Some(hers)) && !theirs) {
            say(format_args!("  {}'s ped is gone: it shows when the game next dresses her", self.name));
            return;
        }
        // SAFETY: as in `dress_player`: the same two routines, on the game's own thread, with a
        // ped just read to be of this lead's model.
        let (record_of, dress): (OutfitRecordOf, Dress) = unsafe { (std::mem::transmute(at(OUTFIT_RECORD_OF)), std::mem::transmute(at(DRESS))) };
        let record = unsafe { record_of(look as *const u8) } as usize;
        let Some(token) = mem::u64(record + 0x3d8).filter(|_| record >= 0x1_0000) else {
            say(format_args!("  the outfit record of {what} was not found"));
            return;
        };
        let blocks = [[0u8; 32]; 2];
        // SAFETY: as above; the blocks are ours and empty.
        let done = unsafe { dress(ped as _, look as *const u8, 2, token, blocks[0].as_ptr(), blocks[1].as_ptr()) };
        say(format_args!("  the game was asked to dress {}'s ped at {ped:#x} (not the player) in {what}: {}", self.name, if done != 0 { "taken" } else { "refused" }));
    }

    /// The same for the ped shown in the salon, at the mirror or in the wardrobe (`SHOWN_LAST`), if it
    /// is still one of the player's model and kind: the one the player looks at.
    fn dress_shown(&self, look: usize, ped: u64) {
        let player = local_player();
        let same = |at: usize| mem::u64(ped as usize + at).is_some_and(|v| v != 0 && mem::u64(player as usize + at) == Some(v));
        if player < 0x1_0000 || ped < 0x1_0000 || ped == player || !same(0) || !same(0x20) {
            return;
        }
        // SAFETY: as in `dress_player`: the same two routines, on the game's own thread, with a ped
        // just read to be of the player's class and model.
        let (record_of, dress): (OutfitRecordOf, Dress) = unsafe { (std::mem::transmute(at(OUTFIT_RECORD_OF)), std::mem::transmute(at(DRESS))) };
        let record = unsafe { record_of(look as *const u8) } as usize;
        let Some(token) = mem::u64(record + 0x3d8).filter(|_| record >= 0x1_0000) else { return };
        let blocks = [[0u8; 32]; 2];
        // SAFETY: as above; the blocks are ours and empty.
        let done = unsafe { dress(ped, look as *const u8, 2, token, blocks[0].as_ptr(), blocks[1].as_ptr()) };
        say(format_args!("  the ped shown to the player at {ped:#x} (salon, mirror or wardrobe) is dressed in it too, its files in: {}", if done != 0 { "taken" } else { "refused" }));
    }

    /// After a change of the character or of the look, or the mod turned on: the look asked
    /// for is taken into the same 16 bytes, its files asked for, and the player dressed in it.
    fn put_on(&self) {
        if !self.wearing() {
            return;
        }
        let Some(other) = lookup(self.other.load(Relaxed)) else {
            return;
        };
        let count = self.looks.load(Relaxed).max(1);
        let index = settings::look(self.index).min(count - 1);
        let (new, under) = look_of(other.number, index);
        if under as usize != self.filed.load(Relaxed) {
            say(format_args!("{} wears: {} has no look {index}: the look stays as it is", self.name, settings::character(self.index).name));
            return;
        }
        let look = self.look.load(Relaxed);
        // SAFETY: the 16 bytes of ours for this lead's look, written on the game's own thread.
        unsafe { std::ptr::copy_nonoverlapping(new.as_ptr(), look as *mut u8, 12) };
        ask_files(self.number.load(Relaxed) as u32, look);
        self.note_pieces(look);
        say(format_args!("{} wears: the look is now {:02x?} ({}, look {index})", self.name, &new[..12], settings::character(self.index).name));
        self.dress_player(look, "the other look");
    }

    /// The lead as the game has them again, at once: dressed in their own default look.
    fn take_off(&self) {
        let own = self.own_look.load(Relaxed);
        if !self.known() || own == 0 {
            return;
        }
        ask_files(self.number.load(Relaxed) as u32, own);
        self.dress_player(own, "their own default look");
    }

    /// Has the game load the look's files for the lead's model if this session has not yet.
    fn files_this_session(&self, look: u64) {
        // Never a look put together here while the mod is off: the load would not end.
        if !self.wearing() && mem::u8(look as usize + 8).is_some_and(|k| k & 0xf == 3) {
            return;
        }
        if self.loaded.swap(true, Relaxed) || look == 0 {
            return;
        }
        ask_files(self.number.load(Relaxed) as u32, look as usize);
        say(format_args!("{} wears: a new session: the look's files were asked for again", self.name));
    }

    /// 1.3.5 (GitHub issue #10), the way back for Lucia: the game remembers her person (body, skin, hair)
    /// from what her ped wore, so a save made with the mod has Mandy's. Without the mod her body was then
    /// in no outfit: only eyes, teeth and clothes were drawn. Her default look in its place (until 1.3.3)
    /// could not be changed, and a story outfit that brought a part of her body left Mandy's in with it.
    /// Now the outfit asked for is made again on her own body, with its clothes; the game takes her person
    /// from that the same way. `None`: it could not be made, her default look as before.
    fn own_body_again(&self, appearance: u64, asked: &[(u32, u32)], own: u64) -> Option<u64> {
        if let Some(look) = self.her_look(appearance) {
            return Some(look as u64);
        }
        let (id, filed) = (mem::u32(appearance as usize)?, mem::u32(appearance as usize + 4)?);
        let key = (id, filed, self.her_key());
        // Made without the outfit's states, with the game's current ones at the end.
        let live = self.live_state();
        let pieces = &if live.is_some() { crate::states::without_state(asked, crate::states::is_state) } else { asked.to_vec() };
        let all = if clean(pieces) { without_monitor(pieces.to_vec()) } else { as_the_story(on_her_body(pieces, &look_pieces(own)?)?, mandys_attire(pieces), story_monitor()) };
        let all = self.states_of(all, live.as_deref(), asked, true, mandys_attire(pieces));
        if same_pieces(&all, asked) {
            return None;
        }
        let look = match self.made_before(&all, false).filter(|_| !self.merge_stale.load(Relaxed)) {
            Some(look) => look,
            None => {
                let look = self.compose(&all, filed, false).0?.keep();
                if let Ok(mut c) = self.merge_content.lock() {
                    c.push((all.clone(), look));
                }
                look
            }
        };
        self.merge_made.lock().ok()?.push((key, look));
        say(format_args!(
            "{} is herself again: outfit id {id:#010x} filed {filed:#010x} ({} pieces) {}, {} pieces: {}",
            self.name,
            asked.len(),
            if clean(pieces) { "is her own, with the ankle monitor of another stage: taken off" } else { "has Mandy's body in it or none: put together on her own" },
            all.len(),
            shown(&all)
        ));
        Some(look as u64)
    }

    /// What tells the looks of `own_body_again` among those made.
    fn her_key(&self) -> u64 {
        mem::u64(self.own_look.load(Relaxed)).unwrap_or(0) ^ (1 << 61)
    }

    /// The look `own_body_again` made of this outfit before, in this session.
    fn her_look(&self, appearance: u64) -> Option<usize> {
        if self.merge_stale.load(Relaxed) {
            return None;
        }
        let key = (mem::u32(appearance as usize)?, mem::u32(appearance as usize + 4)?, self.her_key());
        let look = self.merge_made.lock().ok()?.iter().find(|m| m.0 == key).map(|m| m.1)?;
        // Not one with outdated states.
        self.state_fresh(look, false).then_some(look)
    }

    /// Whether `look` was made by `own_body_again`.
    fn is_way_back(&self, look: usize) -> bool {
        let own = self.her_key();
        self.index == 0 && look != 0 && !self.wearing() && self.merge_made.lock().is_ok_and(|m| m.iter().any(|l| l.1 == look && l.0.2 == own))
    }

    /// Whether a look of `own_body_again` still waits for its files and `appearance` is only what she has
    /// on until then, read back by the game: her default look, or another of those looks.
    fn still_waits(&self, appearance: u64) -> bool {
        if !self.merge_redo.lock().is_ok_and(|r| r.is_some()) {
            return false;
        }
        let Some(pieces) = look_pieces(appearance) else { return false };
        let own = self.her_key();
        let mut looks: Vec<u64> = self.merge_made.lock().map(|m| m.iter().filter(|l| l.0.2 == own).map(|l| l.1 as u64).collect()).unwrap_or_default();
        looks.push(self.own_look.load(Relaxed) as u64);
        looks.into_iter().any(|l| look_pieces(l).is_some_and(|p| same_pieces(&p, &pieces)))
    }

    /// Another outfit is on her, or the mod is on again: none of those looks is put on once more.
    fn way_back_over(&self) {
        self.merge_current.store(0, Relaxed);
        if let Ok(mut redo) = self.merge_redo.lock() {
            *redo = None;
        }
    }

    /// The mod is on again in the same session: what was made on Lucia's body is not for Mandy.
    fn forget_way_back(&self) {
        let own = self.her_key();
        let looks: Vec<usize> = self.merge_made.lock().map(|mut m| {
            let gone = m.iter().filter(|l| l.0.2 == own).map(|l| l.1).collect();
            m.retain(|l| l.0.2 != own);
            gone
        }).unwrap_or_default();
        if let Ok(mut c) = self.merge_content.lock() {
            c.retain(|c| !looks.contains(&c.1));
        }
        if looks.contains(&self.merge_current.load(Relaxed)) {
            self.way_back_over();
        }
    }

    /// The look to put on in place of `appearance`, if any.
    fn worn(&self, appearance: u64) -> Option<u64> {
        if appearance < 0x1_0000 {
            return None;
        }
        let filed = mem::u32(appearance as usize + 4)?;
        let composed = mem::u8(appearance as usize + 8).is_some_and(|k| k & 0xf == 3);
        if !self.wearing() {
            // The way back. Lucia's: a composed outfit that holds none of her own body (made
            // while she wore another character) is replaced by her own default look.
            //
            // Only once the lead has played as someone else (`settings::swapped`). Until then
            // nothing is read and nothing replaced: the game also makes outfits of Lucia's own
            // with only her head in them (20 of the 39 pieces of the whole one in the report of
            // 2026-12-06), and those hold none of the body parts either. And never one whose
            // pieces are all part of an outfit of hers seen this session with her body in it.
            //
            // Jason's (since alpha 1.4): he had none, and a save made while he played as Raul,
            // loaded with Jason as himself, showed him invisible (2026-12-06: the outfit on
            // record no longer fits him). There is no list of his body parts, so the outfit is
            // weighed against his own default look.
            let own = self.own_look.load(Relaxed) as u64;
            if !composed || own == 0 || !settings::swapped(self.index) {
                return None;
            }
            let pieces = look_pieces(appearance)?;
            if self.index == 0 {
                // Whole, but with the ankle monitor the mod had put back: only that is taken off.
                if clean(&pieces) && pieces.iter().any(|p| p.0 == ANKLE_MONITOR) && (settings::restore() || settings::character(0).key == 0) && story_monitor() == Some(false) {
                    return if self.merge_hold.load(Relaxed) { None } else { self.own_body_again(appearance, &pieces, own) };
                }
                if !mandys_person(&pieces) && (lucias_body(&pieces) || part_of_hers(&pieces) && self.her_look(appearance).is_none()) {
                    return None;
                }
                // Not while a ped is built: what it is dressed in next is.
                // Nor while the character is only not ready yet, with the mod on.
                if self.merge_hold.load(Relaxed) || !(settings::restore() || settings::character(0).key == 0) {
                    return Some(own);
                }
                return Some(self.own_body_again(appearance, &pieces, own).unwrap_or(own));
            }
            // Seen 2026-12-06 on the save itself: the outfit the game puts together for Jason
            // as himself after he played as Raul holds 13 pieces, 7 of the 37 of his own default
            // look: his hair and clothes with no body under them. The same guard as for a worn
            // look: under two thirds of his own look's pieces, and his own default look is put
            // on in its place.
            if self.own_body(&pieces) {
                return None;
            }
            let whole = look_pieces(own)?;
            let held = whole.iter().filter(|p| pieces.contains(p)).count();
            let bodiless = !whole.is_empty() && held * 3 < whole.len() * 2;
            let id = mem::u32(appearance as usize).unwrap_or(0);
            if let Ok(mut said) = GUARDED.lock() {
                if !said.contains(&(id, filed)) && said.len() < 4096 {
                    said.push((id, filed));
                    say(format_args!(
                        "{} wears: the game's outfit id {id:#010x} filed {filed:#010x} ({} pieces) holds {held} of his own default look's {}: {}",
                        self.name,
                        pieces.len(),
                        whole.len(),
                        if bodiless { "no body in it, his own default look is put on in its place" } else { "left as it is" }
                    ));
                }
            }
            return bodiless.then_some(own);
        }
        // The worn look itself, asked for again (the game copies a ped's look to another ped,
        // and the base skin is a composed look of our own): never replaced.
        let ours = self.look.load(Relaxed);
        if ours != 0 && mem::u64(appearance as usize).is_some() && mem::u64(appearance as usize) == mem::u64(ours) {
            return None;
        }
        self.note_level(appearance, false);
        // The look made of Lucia's clothes on the character's body, asked for again: kept. Not one
        // she wore at a reset (1.3.3 test b): made again.
        let asked = mem::u64(appearance as usize);
        let renew = self.index == 0 && reset_again(filed);
        // Not one with outdated states.
        let made = self.merge_made.lock().ok().and_then(|m| m.iter().find(|l| mem::u64(l.1) == asked).map(|l| l.1));
        if !renew && asked.is_some() && made.is_some_and(|l| self.state_fresh(l, self.ruled(appearance))) {
            return None;
        }
        if self.index == 0 && composed {
            note_asked(appearance);
        }
        if composed {
            let mode = settings::wardrobe(self.index);
            if mode != Wardrobe::Off {
                let pieces = look_pieces(appearance);
                // Lucia's own body in it: put together from nothing for Lucia herself.
                let hers = pieces.as_ref().is_some_and(|p| self.own_body(p));
                // The guard: an outfit of the game's that holds neither Lucia's own body nor
                // at least half of the pieces of the look the lead wears has no body to show
                // (seen 2026-12-05: 20 to 23 pieces, drawn as floating clothes). It is not let
                // through; the worn look is put on in its place.
                let (held, of) = pieces.as_ref().map_or((0, 0), |p| self.of_worn(p));
                // Two thirds since alpha 1.1 (0.6.2 had three quarters, 0.5.1 a half). Every
                // outfit seen without a body held 60% of the worn look's pieces or fewer (21 of
                // Vicki's 35, 15 of Raul's 26), every whole one 77% or more (27 of 35, with the
                // save's clothes in place of some of hers): two thirds leaves room both ways.
                // With the files asked for early (`ready_early`) the game should no longer
                // hand such an outfit over at a load at all; this stays for what is left.
                // An outfit the game put together on a Lucia's-clothes look (seen 2026-12-08: 25
                // of the worn look's 39, the prison clothes on Mandy's body) holds that body.
                let on_merged = pieces.as_ref().is_some_and(|p| {
                    self.merge_base.lock().is_ok_and(|b| !b.is_empty() && b.iter().filter(|x| p.contains(x)).count() * 3 >= b.len() * 2)
                });
                // Lucia's other skin left on the character by a story outfit, in a save too: taken off.
                let alt_left = self.index == 0 && pieces.as_ref().is_some_and(|p| p.iter().any(|x| lucia_alt(x.0)));
                // Mandy's own outfit, saved as Lucia's: Lucia's everyday clothes in its place.
                let attire = pieces.as_ref().is_some_and(|p| self.wearing_pieces.lock().is_ok_and(|w| if self.index == 0 { own_attire(p, &w) } else { his_attire(p, &w) }));
                if (on_merged || alt_left || attire) && !hers {
                    if let Some(look) = self.clothes_merged(appearance, true) {
                        return Some(look);
                    }
                }
                let bodiless = pieces.is_some() && of > 0 && !hers && !on_merged && held * 3 < of * 2;
                let through = match mode {
                    Wardrobe::On if self.index == 0 => !bodiless,
                    _ => !hers && !bodiless,
                };
                if through {
                    return None;
                }
                if bodiless {
                    let id = mem::u32(appearance as usize).unwrap_or(0);
                    if let Ok(mut said) = GUARDED.lock() {
                        if !said.contains(&(id, filed)) && said.len() < 4096 {
                            said.push((id, filed));
                            say(format_args!(
                                "{} wears: the game's outfit id {id:#010x} filed {filed:#010x} holds no body ({held} of the worn look's {of} pieces): the worn look is put on in its place",
                                self.name
                            ));
                        }
                    }
                }
            }
        }
        // A look of kind 1 is one piece the game adds on top of what the ped wears, not an
        // outfit: its id and filed hash are the piece's component and variant (read on
        // 2026-12-06: c23382aa:79928467 and ee2e4ae4:79928467 while a stash bag was carried,
        // asked for some ten times a second; b991af9e:44e21c90 after a grenade, 2026-12-02).
        // It is left to the game. Every version up to alpha 1.1 put the whole worn look in its
        // place: the bag's straps did not show, and a lead in an outfit of the game's wardrobe
        // was back in the character's plain look and hair ("picking up a bag or using
        // parachute/body armour causes the clothes to change back", reported 2026-12-06).
        if mem::u8(appearance as usize + 8).is_some_and(|k| k & 0xf == 1) {
            let id = mem::u32(appearance as usize).unwrap_or(0);
            if let Ok(mut said) = GUARDED.lock() {
                if !said.contains(&(id, filed)) && said.len() < 4096 {
                    said.push((id, filed));
                    say(format_args!("{} wears: a piece the game adds by itself ({id:08x}:{filed:08x}, a look of kind 1) is left to the game", self.name));
                }
            }
            return None;
        }
        if filed as usize == self.filed.load(Relaxed) {
            return None;
        }
        // An outfit of Lucia's own: her clothes on the character's body, if that can be made;
        // else the character's look, as before.
        Some(self.clothes_merged(appearance, false).unwrap_or(self.look.load(Relaxed) as u64))
    }

    /// "Lucia's clothes": for an outfit with Lucia's own body in it, a look put together by the
    /// game's composer from the pieces of the look the lead wears (the character's body and
    /// clothes) and then the outfit's pieces without Lucia's body parts, as the game's wardrobe
    /// adds a garment to what a ped wears. Kept until another outfit is asked for or a session
    /// starts. `None`: off, not such an outfit, or it could not be made.
    /// `rebuilt`: an outfit the game put together on such a look (it holds the character's body
    /// and may hold Lucia's hair back, seen 2026-12-08): made again the same way.
    fn clothes_merged(&self, appearance: u64, rebuilt: bool) -> Option<u64> {
        self.merge_outfit(appearance, rebuilt, false)
    }

    /// `direct`: asked for her herself, not for a copy, a scene or a reset: the game's own outfit can
    /// stay on her, and one made before can be used again.
    fn merge_outfit(&self, appearance: u64, rebuilt: bool, direct: bool) -> Option<u64> {
        NONE_WHY[self.index].store(NONE_OTHER, Relaxed);
        if let Ok(mut seen) = SAME_SEEN[self.index].lock() {
            *seen = None;
        }
        if self.merge_hold.load(Relaxed) || !self.clothes_on() {
            return None;
        }
        let (id, filed) = (mem::u32(appearance as usize)?, mem::u32(appearance as usize + 4)?);
        // The worn look's id and filed hash: another lucia_look makes the outfit again.
        let worn = mem::u64(self.look.load(Relaxed)).unwrap_or(0);
        // Nor is an outfit made with the hair setting otherwise given again, nor one made before a reset.
        let key = (id, filed, self.merge_worn(worn));
        if !self.merge_stale.load(Relaxed) {
            if let Some(look) = self.merge_made.lock().ok()?.iter().find(|m| m.0 == key).map(|m| m.1) {
                return Some(look as u64);
            }
        }
        let pieces = look_pieces(appearance)?;
        if !rebuilt && !self.own_body(&pieces) {
            return None;
        }
        if self.index != 0 {
            return self.his_clothes((id, filed), key, &pieces, rebuilt);
        }
        // The game's states are left out of the sources and added at the end as the game has them now.
        let live = self.live_state();
        let asked = pieces;
        let pieces = if live.is_some() { crate::states::without_state(&asked, crate::states::is_state) } else { asked.clone() };
        // 1.3.3 (test b): an outfit she wore at a Reset Outfit is made of the character's own outfit;
        // and since one, the character's own clothes in what the game puts together on her are hers.
        let own_outfit = reset_outfit(filed);
        let keep_own = own_outfit || own_clothes_kept();
        // Which piece is clothing and which is the person (head, hair, eyes, skin, body) is read
        // from the Z-ROX item tables (credit: KLVS and Z-ROX), the way the Modmee Character Editor
        // puts Mandy's look on Lucia: from Lucia's outfit only her clothing, from the character's
        // look everything but her clothing. Guessing it from the pieces (2026-12-08) took Lucia's
        // prison bun for clothes and Mandy's necklace for hair.
        // Local fix: of the character's look only her person is kept: the tables' head, hair and
        // body, and the pieces in no table that all nine of Mandy's looks hold (MANDY_BODY). Her
        // look's own clothes in no table (look 0: 9a933fc0 ec487e52) stayed on before,
        // with Lucia's clothes put beside them, so she kept her own outfit (seen 2026-12-13).
        // Read empty when the character was taken (the model not in yet): read again.
        if self.wearing_pieces.lock().is_ok_and(|w| w.is_empty()) {
            self.note_pieces(self.look.load(Relaxed));
        }
        let worn_all: Pieces = self.wearing_pieces.lock().ok()?.clone();
        let worn_all = if live.is_some() { crate::states::without_state(&worn_all, crate::states::is_state) } else { worn_all };
        // Mandy by her own list, seen right on the screen; another by the game's own slots, and what
        // those do not tell by whether all of her looks hold it, as Mandy's list was made.
        let key_now = self.other.load(Relaxed);
        let listed = key_now == crate::roster::MANDY;
        let her_looks = if listed { Vec::new() } else { looks_of(key_now) };
        let own_person = |c: u32| {
            if listed {
                return mandys(c);
            }
            match slots::what(c) {
                slots::Is::Person => true,
                slots::Is::Clothes => false,
                slots::Is::Either => style::part(c).is_some() || crate::roster::own(key_now).contains(&c) || her_looks.is_empty() || in_every(&her_looks, c),
            }
        };
        let base: Pieces = worn_all.iter().filter(|p| !zrox::is_wearable(p.0) && own_person(p.0)).copied().collect();
        // Her own clothes are never put on, not even from an outfit the game put together on
        // her look (`rebuilt`), which holds them.
        let own_clothes: Vec<u32> = worn_all.iter().filter(|p| !own_person(p.0)).map(|p| p.0).collect();
        let not_hers = |c: u32| keep_own || !(rebuilt && own_clothes.contains(&c));
        if !listed && self.person_said.swap(key_now as usize, Relaxed) != key_now as usize {
            let (hers, rest): (Pieces, Pieces) = worn_all.iter().partition(|p| own_person(p.0));
            say(format_args!("{}: of the {} pieces of her look, her person ({}): {}; her clothes: {}", settings::character(self.index).name, worn_all.len(), hers.len(), shown(&hers), shown(&rest)));
        }
        // A save made with another partner: what she wears was put together on that one's body.
        let mut pieces = pieces;
        let mut attire = !keep_own && own_attire(&pieces, &worn_all);
        if rebuilt && base.iter().any(|b| style::part(b.0).is_none() && !pieces.iter().any(|p| p.0 == b.0)) {
            for (_, name, key) in crate::roster::ALL.iter().filter(|c| c.2 != key_now) {
                let looks = looks_of(*key);
                let Some(person) = strangers(&pieces, &looks, &worn_all) else { continue };
                attire |= looks.iter().any(|l| own_attire(&pieces, l));
                let before = pieces.len();
                pieces.retain(|p| !person.contains(&p.0));
                say(format_args!("{} wears: an outfit put together on {name}: {} of its {before} pieces are {name}'s own and left out", self.name, before - pieces.len()));
                break;
            }
        }
        // And what is known to be another partner's, whose looks are not in to be read.
        pieces.retain(|p| !crate::roster::anothers(key_now, p.0) || worn_all.iter().any(|w| w.0 == p.0));
        let left = crate::roster::left_by_others(key_now, &pieces);
        pieces.retain(|p| !left.contains(&p.0) || worn_all.iter().any(|w| w.0 == p.0));
        // Lucia's other skins are told the same way for every partner. By their slot, the story's
        // wig (09ceab10, 44cb5cfa) was taken for one and left out (Vicki, 2026-12-15 23:26).
        learn_alt(&pieces, &worn_all);
        // Her hairstyle, its colour, her brows and make-up, where they are not just Lucia's own:
        // they take the place of the character's (asked for 2026-12-15).
        // Not those left out at a Reset Hair (1.3.3 test b).
        // A stand-in gives Mandy's own hairstyle (`mirror::hers_for`), after the reset's filter.
        let style: Pieces = if settings::lucia_hair() { salon_style(&pieces, &worn_all, hair_reset) } else { Vec::new() };
        // Reset Outfit: the character's own look in place of the outfit's pieces, with the hair above.
        if own_outfit {
            attire = false;
        }
        // With the character's own look the exercise piece stays on (before `states_of`, the last step).
        let pieces = if own_outfit { with_training(&worn_all, &pieces) } else { pieces };
        // A story piece added on top of it (one, seen 2026-12-11: 8af27f50, ea3555eb) is kept.
        let pieces: Pieces = if attire {
            everyday(&pieces, &worn_all)
        } else {
            pieces
        };
        let pieces = if self.index == 0 { as_the_story(pieces, attire || own_outfit, story_monitor()) } else { pieces };
        // Her pieces in no table are kept too, as Modmee does (keep_unknown): the prison jumpsuit
        // afbc682d and 6f49ee5a is in none (seen 2026-12-08). They go first, the character's
        // look over them (her eyes and skin, where Lucia's unknown pieces hold the same place),
        // then Lucia's clothing last: for one place, the game keeps the piece added last.
        let unknown: Pieces = pieces
            .iter()
            .filter(|p| {
                !zrox::is_wearable(p.0)
                    && !zrox::is_identity(p.0)
                    && !LUCIA_BODY.contains(&p.0)
                    && !LUCIA_FACE.contains(&p.0)
                    && !LUCIA_SKIN.contains(&p.0)
                    && !base.iter().any(|b| b.0 == p.0)
                    && !lucia_alt(p.0)
                    && style::part(p.0).is_none()
                    && not_hers(p.0)
            })
            .copied()
            .collect();
        let wearable: Pieces = pieces.iter().filter(|p| zrox::is_wearable(p.0) && not_hers(p.0)).copied().collect();
        let clothes: Pieces = unknown.iter().chain(wearable.iter()).copied().collect();
        if let Ok(mut b) = self.merge_base.lock() {
            *b = base.clone();
        }
        if base.is_empty() || clothes.is_empty() {
            return None;
        }
        let all = put_together(&base, &unknown, &style, &wearable, listed);
        let lipstick = match (listed && base.iter().any(|p| p.0 == MANDY_LIPSTICK), all.iter().any(|p| p.0 == MANDY_LIPSTICK)) {
            (true, true) => "; her lipstick is on",
            (true, false) => "; her lipstick gives way to that make-up",
            _ => "",
        };
        // Her exercise at its current level, on Mandy only.
        let all = if listed { crate::fitness::levelled(all, rebuilt && composed_by_the_game(appearance)) } else { all };
        let all = self.states_of(all, live.as_deref(), &asked, !rebuilt, attire || own_outfit);
        // The same pieces were put together before in this session, for another id of the game's:
        // that look again. Each one made takes a state (88 asked for in 22 minutes on 2026-12-15,
        // 36 of them different; past the 64th nothing could be made any more).
        // 1.3.3: on the character's own model, an outfit the game put together on her look (the
        // salon's and the wardrobe's: one for every option looked at) that already holds these very
        // pieces is left as it is, and no state is spent on it (48 to 96 a session; past them she
        // went back to her own look until a load).
        if rebuilt && self.body_theirs() && look_pieces(appearance).is_some_and(|asked| same_pieces(&all, &asked)) {
            NONE_WHY[self.index].store(NONE_SAME, Relaxed);
            if let Ok(mut seen) = SAME_SEEN[self.index].lock() {
                *seen = Some((all, filed, key, None));
            }
            return None;
        }
        let again = self.made_before(&all, direct && rebuilt);
        let (look, count) = match again {
            Some(look) => (Some(look), all.len() as u32),
            None => {
                let (made, count) = self.compose(&all, filed, rebuilt);
                match made {
                    // The same content as the game's own, though not told by its pieces: that one is
                    // left on her, and the state of ours is given back later (`RETIRED`).
                    Some(made) if direct && rebuilt && made.is_the_games(id, filed) => {
                        NONE_WHY[self.index].store(NONE_SAME, Relaxed);
                        if let Ok(mut seen) = SAME_SEEN[self.index].lock() {
                            *seen = Some((all, filed, key, Some(made)));
                        }
                        return None;
                    }
                    made => (made.map(Composed::keep), count),
                }
            }
        };
        if let (Some(look), None, Ok(mut c)) = (look, again, self.merge_content.lock()) {
            c.push((all.clone(), look));
        }
        let out = look.map_or([0u8; 12], |l| {
            let mut b = [0u8; 12];
            mem::bytes(l, &mut b);
            b
        });
        let made = look.is_some();
        let first = self.merge_said.lock().is_ok_and(|mut s| {
            let new = !s.contains(&(id, filed)) && s.len() < 4096;
            if new {
                s.push((id, filed));
            }
            new
        });
        if first && attire {
            say(format_args!("{} wears: her outfit id {id:#010x} filed {filed:#010x} is the character's own: Lucia's everyday clothes in its place", self.name));
        }
        if first {
            say(format_args!(
                "{} wears: Lucia's clothes: her outfit id {id:#010x} filed {filed:#010x} has {} pieces, {} of them her body; {} of the worn look + {} clothes put together into {} pieces: {}; the clothes: {}; hair and make-up: {}{lipstick}",
                self.name,
                pieces.len(),
                pieces.len() - clothes.len(),
                base.len(),
                clothes.len(),
                count,
                if again.is_some() {
                    format!("the look made before of the same pieces, {:02x?}", &out[..])
                } else if made {
                    format!("the look made is {:02x?}", &out[..])
                } else {
                    "no look came of it, the worn look is put on".to_string()
                },
                shown(&clothes),
                if style.is_empty() { "her own".to_string() } else { shown(&style) }
            ));
        }
        let look = look?;
        if let Ok(mut m) = self.merge_made.lock() {
            m.push((key, look));
        }
        Some(look as u64)
    }

    /// The look made before in this session of these very pieces, in the same order. On the character's
    /// own model only for an outfit asked for her herself (`direct`), and only one she has worn: one
    /// made ahead for a scene is kept apart until the scene puts it on (`make_ahead`).
    /// By Guanzhw (pull request 9).
    fn made_before(&self, pieces: &[(u32, u32)], direct: bool) -> Option<usize> {
        if self.merge_stale.load(Relaxed) {
            return None;
        }
        let theirs = self.body_theirs();
        if theirs && !direct {
            return None;
        }
        let worn: Option<Vec<usize>> = if theirs { Some(self.merge_made.lock().ok()?.iter().map(|m| m.1).collect()) } else { None };
        let content = self.merge_content.lock().ok()?;
        content.iter().find(|(made, look)| made == pieces && worn.as_ref().is_none_or(|w| w.contains(look))).map(|c| c.1)
    }

    /// The third part of the key a look made of an outfit is kept under: the worn look, told apart by
    /// the hair setting, the ankle monitor and, for Lucia, by the resets made (`reset_salt`).
    fn merge_worn(&self, worn: u64) -> u64 {
        let hair = if settings::lucia_hair() { worn } else { worn ^ (1 << 63) };
        let hair = match if self.index == 0 { story_monitor() } else { None } {
            Some(false) => hair ^ (1 << 62),
            Some(true) => hair ^ (1 << 60),
            None => hair,
        };
        // The key depends on the game's current states.
        let key = hair ^ if self.index == 0 { reset_key() } else { 0 } ^ crate::states::signature(&self.live_state().unwrap_or_default());
        // And on her level of exercise.
        let key = key ^ if self.trains() { crate::fitness::level_key() } else { 0 };
        key
    }

    /// The lead's current states. `None`: not readable.
    fn live_state(&self) -> Option<Pieces> {
        crate::states::live(LEAD_IDENTITY[self.index], crate::states::is_state)
    }

    /// Adds the game's current states, then a scene's own dirt, to a list made without states.
    /// `fresh`: one of the lead's own outfits; `none_of_its_own`: replaced by other clothes.
    fn states_of(&self, all: Pieces, live: Option<&[(u32, u32)]>, asked: &[(u32, u32)], fresh: bool, none_of_its_own: bool) -> Pieces {
        let Some(live) = live else { return all };
        let is = crate::states::is_state;
        let scene = if none_of_its_own || CLEANING.with(|c| c.get()) {
            Vec::new()
        } else if fresh {
            crate::states::scene_pieces(asked, is)
        } else {
            SCENE[self.index].lock().map(|s| s.iter().filter(|p| asked.contains(p)).copied().collect()).unwrap_or_default()
        };
        if fresh && !MAKING_AHEAD.with(|m| m.get()) {
            if let Ok(mut s) = SCENE[self.index].lock() {
                if *s != scene {
                    say(format_args!("{} wears: the scene's own dirt now: {}", self.name, if scene.is_empty() { "none".to_string() } else { shown(&scene) }));
                }
                *s = scene.clone();
            }
        }
        crate::states::with_live_state(&all, live, &scene, is)
    }

    /// Whether a look made here still has the current states and exercise level.
    fn state_fresh(&self, look: usize, ruled: bool) -> bool {
        let made = self.merge_content.lock().ok().and_then(|c| c.iter().find(|c| c.1 == look).map(|c| c.0.clone()));
        let Some(made) = made else { return true };
        self.live_state().is_none_or(|live| crate::states::holds_live(&made, &live, crate::states::is_state))
            && (!self.trains() || crate::fitness::holds_level(&made, ruled))
    }

    /// Whether an outfit asked for is to be at her current exercise level.
    fn ruled(&self, appearance: u64) -> bool {
        self.trains() && composed_by_the_game(appearance) && look_pieces(appearance).is_some_and(|p| !self.own_body(&p))
    }

    /// Notes the exercise level from what the game itself asks for her, not from copies of ours.
    fn note_level(&self, appearance: u64, copy: bool) {
        if copy || !self.trains() || !composed_by_the_game(appearance) || IN_TICK.load(Relaxed) || with_reset(|r| r.shown) {
            return;
        }
        if let Some(pieces) = look_pieces(appearance) {
            crate::fitness::asked(&pieces, !self.own_body(&pieces));
        }
    }

    /// Whether the exercise is shown: Lucia as Mandy.
    fn trains(&self) -> bool {
        self.index == 0 && self.other.load(Relaxed) == crate::roster::MANDY && settings::character(0).key == crate::roster::MANDY && !settings::restore()
    }

    /// Whether this lead's own outfits go on the character.
    fn clothes_on(&self) -> bool {
        settings::wardrobe(self.index) != Wardrobe::Off && (self.index != 0 || settings::lucia_clothes())
    }

    /// Whether `pieces` hold a part of this lead's own body.
    fn own_body(&self, pieces: &[(u32, u32)]) -> bool {
        if self.index == 0 { lucias_body(pieces) } else { pieces.iter().any(|p| JASON_BODY.contains(&p.0)) }
    }

    /// The garments among `pieces`, in order.
    fn garments(&self, pieces: &[(u32, u32)]) -> Vec<u32> {
        if self.index == 0 {
            return garments(pieces);
        }
        let mut all: Vec<u32> = pieces.iter().map(|p| p.0).filter(|c| garment(*c)).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// Jason's clothes on the character: as `clothes_merged`, told by the game's own slots alone. Of
    /// the look the character was given, the person; of the outfit, the garments. A person's piece of
    /// the outfit (his own, or another character's a save was made with) is left out, and said.
    fn his_clothes(&self, (id, filed): (u32, u32), key: (u32, u32, u64), pieces: &[(u32, u32)], rebuilt: bool) -> Option<u64> {
        if self.wearing_pieces.lock().is_ok_and(|w| w.is_empty()) {
            self.note_pieces(self.look.load(Relaxed));
        }
        let worn_all: Pieces = self.wearing_pieces.lock().ok()?.clone();
        // The game's states are its own, as in `merge_outfit`.
        let live = self.live_state();
        let asked = pieces;
        let (worn_all, pieces) = match live {
            Some(_) => (crate::states::without_state(&worn_all, crate::states::is_state), &crate::states::without_state(asked, crate::states::is_state)[..]),
            None => (worn_all, asked),
        };
        let who = settings::character(self.index).name;
        let (person, own): (Pieces, Pieces) = worn_all.iter().copied().partition(|p| !garment(p.0));
        let other = self.other.load(Relaxed) as usize;
        if !worn_all.is_empty() && self.person_said.swap(other, Relaxed) != other {
            say(format_args!("{who}: of the {} pieces of his look, his person ({}): {}; his clothes: {}", worn_all.len(), person.len(), shown(&person), shown(&own)));
        }
        let attire = rebuilt && his_attire(pieces, &worn_all);
        let clothes: Pieces = if attire { JASON_DAILY.to_vec() } else { pieces.iter().filter(|p| garment(p.0)).copied().collect() };
        if let Ok(mut b) = self.merge_base.lock() {
            *b = person.clone();
        }
        if person.is_empty() || clothes.is_empty() {
            say(format_args!("{} wears: nothing made of outfit id {id:#010x} filed {filed:#010x}: {} pieces of the person, {} garments of its {}", self.name, person.len(), clothes.len(), pieces.len()));
            return None;
        }
        let all: Pieces = person.iter().chain(clothes.iter()).copied().collect();
        let all = self.states_of(all, live.as_deref(), asked, !rebuilt, attire);
        let (look, count) = self.compose(&all, filed, rebuilt);
        let look = look.map(Composed::keep);
        if let (Some(look), Ok(mut c)) = (look, self.merge_content.lock()) {
            c.push((all, look));
        }
        let first = self.merge_said.lock().is_ok_and(|mut s| {
            let new = !s.contains(&(id, filed)) && s.len() < 4096;
            if new {
                s.push((id, filed));
            }
            new
        });
        if first {
            let left: Pieces = pieces.iter().filter(|p| !garment(p.0) && !JASON_BODY.contains(&p.0) && !person.iter().any(|w| w.0 == p.0)).copied().collect();
            say(format_args!(
                "{} wears: his clothes on {who}: outfit id {id:#010x} filed {filed:#010x} of {} pieces{}: {} of the person + {} garments, {count} taken: {}; the clothes: {}; left out, of a person: {}",
                self.name,
                pieces.len(),
                if attire { " is the character's own, everyday clothes in its place" } else if rebuilt { ", put together on the character" } else { "" },
                person.len(),
                clothes.len(),
                if look.is_some() { "made" } else { "no look came of it" },
                shown(&clothes),
                shown(&left)
            ));
        }
        let look = look?;
        if let Ok(mut m) = self.merge_made.lock() {
            m.push((key, look));
        }
        Some(look as u64)
    }

    /// The pool of composer states is full: gives back the older ones, so that the next look can
    /// still be made. Kept: the newest `KEEP` (scene outfits made ahead, what a ped was just
    /// dressed in), the look she wears now (`merge_current`) and the looks made ahead and not
    /// yet put on (`AHEAD`). What is given back is forgotten with its look (`merge_made`,
    /// `merge_content`), so that none of them is ever handed out again. Under the game's lock
    /// for the composer, as `compose` holds it. By tmntanno (issue 7, 2026-12-18).
    fn recycle(&self, c: &Composer, states: &mut Vec<u32>) {
        const KEEP: usize = 12;
        // Not waited for: if the list of looks made ahead is busy, nothing is given back now
        // (the look is not made this time, as before, and asked for again).
        let Ok(ahead) = AHEAD[self.index].try_lock() else { return };
        if states.len() <= KEEP {
            return;
        }
        let mut protect: Vec<u64> = Vec::new();
        protect.extend(mem::u64(self.merge_current.load(Relaxed)));
        protect.extend(ahead.iter().filter_map(|a| mem::u64(a.2)));
        drop(ahead);
        // And the looks whose files are held, which a copy of her in a scene may still wear, the one
        // about to be put on again and the event's: freed, she would be Lucia again in that scene.
        let Ok(held) = HELD[self.index].try_lock() else { return };
        protect.extend(held.iter().filter_map(|l| mem::u64(*l)));
        drop(held);
        let Ok(redo) = self.merge_redo.try_lock() else { return };
        protect.extend(redo.iter().filter_map(|r| mem::u64(r.0)));
        drop(redo);
        let Ok(event) = self.event.try_lock() else { return };
        protect.extend(event.look().and_then(mem::u64));
        drop(event);
        // And the last ones she was dressed in: one used again has an old state (`made_before`).
        let Ok(made) = self.merge_made.try_lock() else { return };
        protect.extend(made.iter().rev().take(KEEP).filter_map(|m| mem::u64(m.1)));
        drop(made);
        // And the one of the game's outfit she wears: a copy of her may be given it yet (`settle`).
        let Ok(pending) = PENDING[self.index].try_lock() else { return };
        protect.extend(pending.iter().filter_map(|p| p.3.as_ref()).map(|m| u64::from_le_bytes(std::array::from_fn(|i| m.bytes[i]))));
        drop(pending);
        let older = states.len() - KEEP;
        let mut kept: Vec<u32> = Vec::with_capacity(states.len());
        let mut gone = 0usize;
        for (i, state) in states.iter().copied().enumerate() {
            // SAFETY: a state of ours, still given out; its entry's first 8 bytes are its look's.
            let entry = unsafe { (c.entry_of)(state) } as usize;
            let id = if entry >= 0x1_0000 { mem::u64(entry) } else { None };
            if i >= older || id.is_some_and(|id| protect.contains(&id)) {
                kept.push(state);
            } else {
                // SAFETY: emptied, then given back, as `compose` does with the states of a
                // session that is over.
                unsafe {
                    (c.clear)(state);
                    (c.release)(state);
                }
                gone += 1;
            }
        }
        if gone == 0 {
            return;
        }
        *states = kept.clone();
        // The looks still standing: by the first 8 bytes of their entries.
        let live: Vec<u64> = kept
            .iter()
            .filter_map(|s| {
                // SAFETY: as above.
                let entry = unsafe { (c.entry_of)(*s) } as usize;
                if entry >= 0x1_0000 { mem::u64(entry) } else { None }
            })
            .collect();
        if let Ok(mut made) = self.merge_made.lock() {
            made.retain(|m| {
                let stays = mem::u64(m.1).is_some_and(|id| live.contains(&id));
                if let (false, Some(filed), Ok(mut left)) = (stays, mem::u32(m.1 + 4), LEFT[self.index].lock()) {
                    left.insert(filed);
                }
                stays
            });
        }
        if let Ok(mut content) = self.merge_content.lock() {
            content.retain(|m| mem::u64(m.1).is_some_and(|id| live.contains(&id)));
        }
        let worn = mem::u64(self.merge_current.load(Relaxed)).is_some_and(|id| live.contains(&id));
        say(format_args!("{} wears: the composer's states were used up: {gone} of the older outfits given back, {} kept (what she wears among them: {})", self.name, kept.len(), if worn { "yes" } else { "no" }));
    }

    /// A look made by the game's composer from `pieces`, in that order (for one place, the
    /// game keeps the piece added last), and its count of pieces. `filed`: the hash given to
    /// a look the composer leaves without one.
    /// `spare`: not the last places, which are left for the story's outfits.
    fn compose(&self, pieces: &[(u32, u32)], filed: u32, spare: bool) -> (Option<Composed>, u32) {
        if self.merge_busy.swap(true, Relaxed) {
            NONE_WHY[self.index].store(NONE_FAILED, Relaxed);
            return (None, 0);
        }
        let c = composer();
        let mut out = Sixteen([0; 16]);
        let (place, blocks) = (Sixteen([0; 16]), [[0u8; 32]; 2]);
        let mut count = 0u32;
        let (mut fresh, mut retired, mut room) = (0u32, 0usize, (0usize, 0usize, 0usize));
        // SAFETY: on the game's own thread, under the game's lock for its
        // composer, with states that are ours.
        unsafe {
            (c.lock)(c.the_lock);
            // A state of its own for every outfit, kept for the session: emptying a state does
            // not take its pieces away (seen 2026-12-08: each outfit's clothes over the last's),
            // and giving one back unmakes the look a ped still wears (Lucia again in cutscenes).
            if let Ok(mut states) = self.merge_states.lock() {
                if self.merge_stale.swap(false, Relaxed) {
                    for s in states.drain(..) {
                        (c.clear)(s);
                        (c.release)(s);
                    }
                    if let Ok(mut made) = self.merge_made.lock() {
                        made.clear();
                    }
                    if let Ok(mut content) = self.merge_content.lock() {
                        content.clear();
                    }
                }
                still_ours(&RETIRED[self.index], &states);
                // Those of looks no ped was ever given, and no longer needed.
                let back = RETIRED[self.index].lock().map(|mut r| given_back(&mut r)).unwrap_or_default();
                for state in back {
                    if let Some(i) = states.iter().position(|s| *s == state) {
                        states.remove(i);
                        (c.clear)(state);
                        (c.release)(state);
                        retired += 1;
                    }
                }
                let mut reused = 0u8;
                let free = free_states();
                let most = if free >= 72 { 112 } else { 64 };
                // The two leads share what there is.
                let others: usize = LEADS.iter().filter(|l| l.index != self.index).map(|l| l.merge_states.lock().map_or(0, |s| s.len())).sum();
                let reserve = if spare { 16 } else { 0 };
                // Used up: the oldest are given back, where nothing was before the next session
                // (issue 7: after some 48 outfits in a shop no new one could be made).
                if states.len() + others + reserve >= most {
                    self.recycle(&c, &mut states);
                    still_ours(&RETIRED[self.index], &states);
                }
                room = (states.len() + others, most - reserve, free);
                if states.len() + others + reserve < most {
                    (c.alloc)(&mut fresh, &mut reused, 1);
                }
                // 1.3.5: the game's own places used up before ours: the oldest of ours are given back too.
                if (fresh == 0 || fresh == u32::MAX) && states.len() + others + reserve < most {
                    self.recycle(&c, &mut states);
                    still_ours(&RETIRED[self.index], &states);
                    (c.alloc)(&mut fresh, &mut reused, 1);
                }
                if fresh != 0 && fresh != u32::MAX {
                    states.push(fresh);
                    (c.clear)(fresh);
                    for piece in pieces {
                        let pair = [piece.0, piece.1];
                        (c.add)(pair.as_ptr(), fresh, 0, 0);
                    }
                    let entry = (c.entry_of)(fresh) as usize;
                    if entry >= 0x1_0000 && mem::u32(entry + 4).is_some() {
                        if mem::u32(entry + 4) == Some(0) {
                            ((entry + 4) as *mut u32).write_unaligned(filed ^ 0x5a5a_0016);
                        }
                        count = mem::u32(entry + 0x4c).unwrap_or(0);
                        (c.recompute)(entry as u64);
                        (c.make)(out.0.as_mut_ptr(), entry as u64, 1, place.0.as_ptr(), blocks[0].as_ptr(), blocks[1].as_ptr());
                    }
                }
            }
            (c.unlock)(c.the_lock);
        }
        self.merge_busy.store(false, Relaxed);
        if retired != 0 {
            static TOLD: AtomicU64 = AtomicU64::new(0);
            let all = TOLD.fetch_add(retired as u64, Relaxed) + retired as u64;
            // The first, then every 50.
            if all == retired as u64 || all / 50 != (all - retired as u64) / 50 {
                say(format_args!("{} wears: states of outfits the game had already put together given back: {all} so far", self.name));
            }
        }
        if out.0[..8] == [0u8; 8] {
            NONE_WHY[self.index].store(NONE_FAILED, Relaxed);
            let why = if room.0 >= room.1 { "no state left for the mod" } else if fresh == 0 || fresh == u32::MAX { "the game gave no state" } else { "the look came out empty" };
            static TOLD: AtomicU64 = AtomicU64::new(0);
            if TOLD.fetch_add(1, Relaxed) < 200 {
                say(format_args!("{} wears: nothing composed for filed {filed:#010x}: {why} (the mod's states {} of {}, the game's free ones {})", self.name, room.0, room.1, room.2));
            }
            return (None, count);
        }
        let mut bytes = Box::new([0u8; 16]);
        bytes[..12].copy_from_slice(&out.0[..12]);
        (Some(Composed { state: fresh, bytes }), count)
    }

    /// EXPERIMENTAL (alpha 1.5), "body: theirs": whether this lead is to be built from the
    /// character's own model, skeleton and all, where otherwise the lead keeps their own model
    /// and wears the character's look. Asked for the other kind (a man for Lucia, a woman for
    /// Jason): on the lead's own skeleton such a look has stretched hands (2026-12-07). What it
    /// costs is not known yet; expected: the game's wardrobe does not fit (every outfit it
    /// puts together is replaced by the look picked), and what the game does by the lead's
    /// model may not happen. Takes effect when the ped is next built (a load). No side effects.
    fn body_theirs(&self) -> bool {
        let key = settings::character(self.index).key;
        settings::body_theirs(self.index)
            && key != 0
            // Never the other lead's model: a ped of it is that lead's.
            && !settings::LEAD_KEYS.contains(&key)
            && !settings::restore()
            && self.other.load(Relaxed) == key
            && self.status.load(Relaxed) == READY
            && self.other_number.load(Relaxed) != NO_MODEL as usize
    }

    /// Whether a scene's outfit is made, and its files asked for, before the scene puts it on: with
    /// either body (until 2026-12-15 only on the character's own model, so that on Lucia's every
    /// outfit came late again).
    fn makes_ahead(&self) -> bool {
        self.clothes_on() && (self.body_theirs() || self.wearing())
    }

    /// "Body: theirs": the look to put on a ped of the character's model in place of
    /// `appearance`: the look picked, unless what is asked for is that look, one of the
    /// character's own ordinary looks (the game's own ped of that character keeps its looks),
    /// or a single piece the game adds.
    fn body_worn(&self, appearance: u64) -> Option<u64> {
        let look = self.look.load(Relaxed) as u64;
        if look == 0 || appearance < 0x1_0000 {
            return None;
        }
        if mem::u64(appearance as usize) == mem::u64(look as usize) {
            return None;
        }
        let kind = mem::u8(appearance as usize + 8)? & 0xf;
        let filed = mem::u32(appearance as usize + 4)?;
        if kind == 1 || (kind == 4 && filed as usize == self.filed.load(Relaxed)) {
            return None;
        }
        Some(look)
    }

    /// Whether `appearance` is a look made here: the same look by its content hash (the game
    /// keeps one look under several ids).
    fn made_here(&self, appearance: u64) -> bool {
        let Some(filed) = mem::u32(appearance as usize + 4) else { return false };
        !self.merge_stale.load(Relaxed) && self.merge_made.lock().is_ok_and(|m| m.iter().any(|l| mem::u32(l.1 + 4) == Some(filed)))
    }

    /// Version 16: the look of Lucia's clothes she wears now, for a copy asked for in a look made
    /// here. `None`: none yet, or the scene asks for another outfit.
    fn theirs_now(&self, appearance: u64) -> Option<u64> {
        if !self.clothes_on() || self.merge_stale.load(Relaxed) {
            return None;
        }
        let filed = mem::u32(appearance as usize + 4)?;
        // The game's own outfit she wears: the copy has it already, and no state is spent.
        if self.left_is(filed) {
            return Some(appearance);
        }
        if !self.made_here(appearance) && !LEFT[self.index].lock().is_ok_and(|l| l.contains(&filed)) {
            return None;
        }
        self.settle();
        let now = self.merge_current.load(Relaxed) as u64;
        (now != 0).then_some(now)
    }

    /// Whether what she wears now is the game's own outfit with the content `filed`, left on her.
    fn left_is(&self, filed: u32) -> bool {
        filed != 0 && PENDING[self.index].lock().is_ok_and(|p| p.as_ref().is_some_and(|p| p.1 == filed))
    }

    /// The game's own outfit left on her is now `next`; the state of the one before, if it has one,
    /// is not needed any more.
    fn leave(&self, next: Option<Pending>) {
        let Ok(mut pending) = PENDING[self.index].lock() else { return };
        let before = std::mem::replace(&mut *pending, next);
        drop(pending);
        self.retire(before);
    }

    /// What she wears could not be made ours: a copy asked for in it keeps it, the look before is not it.
    fn not_left(&self, filed: u32) {
        if let Ok(mut left) = LEFT[self.index].lock() {
            left.remove(&filed);
        }
    }

    fn retire(&self, left: Option<Pending>) {
        if let (Some((.., Some(made))), Ok(mut retired)) = (left, RETIRED[self.index].lock()) {
            retired.push(made.state);
        }
    }

    /// Version 15, "body: theirs" with "Lucia's clothes": for a ped of the character's own model,
    /// `Some(Some(look))` the outfit asked for made of the character's person and Lucia's
    /// clothes, `Some(None)` a look of ours (left as it is: asked again, it must not be replaced
    /// or the game asks for its outfit without end, seen 2026-12-14: 148 times in 3 minutes),
    /// `None` not such an outfit (the look picked, as before).
    fn theirs_clothes(&self, appearance: u64, copy: bool) -> Option<Option<u64>> {
        if !self.clothes_on() || appearance < 0x1_0000 {
            return None;
        }
        let kind = mem::u8(appearance as usize + 8)? & 0xf;
        let filed = mem::u32(appearance as usize + 4)?;
        // A piece the game adds, or one of the character's own ordinary looks: as before.
        if kind == 1 || (kind == 4 && filed as usize == self.filed.load(Relaxed)) {
            return None;
        }
        self.note_level(appearance, copy);
        // 1.3.3 (test b): what she wore at a reset is made again, not taken as it was made.
        let renew = self.index == 0 && reset_again(filed);
        // 1.3.3: another outfit asked for her: the game's one left on her before is no longer worn.
        // The same one asked for again stays, unless the character or their hair was changed since.
        let key = self.merge_worn(mem::u64(self.look.load(Relaxed)).unwrap_or(0));
        let stays = kind == 3 && !renew && PENDING[self.index].lock().is_ok_and(|p| p.as_ref().is_some_and(|p| p.1 == filed && p.2.2 == key));
        if !copy && !stays {
            self.leave(None);
        }
        let asked = mem::u64(appearance as usize);
        if asked.is_some() && asked == mem::u64(self.look.load(Relaxed)) {
            return Some(None);
        }
        // Version 6: what she wore before the event's outfit, read by the game while that loads.
        if !copy && !self.merge_stale.load(Relaxed) {
            if let Some(look) = self.event_instead(appearance) {
                self.leave(None);
                return Some(Some(look));
            }
        }
        if stays {
            if !copy && self.index == 0 {
                note_asked(appearance);
            }
            return Some(None);
        }
        // `copy`: a copy of her for a scene; what it wears never becomes what she wears.
        let ruled = self.ruled(appearance);
        if let Some(ours) = self.same_content(filed, ruled).filter(|_| !renew) {
            // The look put on again by us is the one she wears already: its tries go on.
            let again = ours == self.merge_current.load(Relaxed) && mem::u64(ours) == asked;
            if !copy && !again {
                self.keep_asked(ours);
                self.event_dressed(appearance, ours);
            }
            return Some(None);
        }
        if !copy && self.index == 0 {
            note_asked(appearance);
        }
        let worn = mem::u64(self.look.load(Relaxed)).unwrap_or(0);
        let ahead = if self.merge_stale.load(Relaxed) || renew {
            None
        } else {
            // Not one made with outdated states.
            AHEAD[self.index].lock().ok().and_then(|mut a| a.iter().position(|x| x.0 == filed && x.1 == worn && self.state_fresh(x.2, ruled)).map(|i| a.remove(i).2))
        };
        let look = match ahead {
            Some(look) => {
                if let Ok(mut m) = self.merge_made.lock() {
                    m.push(((mem::u32(appearance as usize)?, filed, worn), look));
                }
                say(format_args!("ahead: filed {filed:#010x} is put on: files {}", if mem::u32(look + 4) == Some(filed) { "the game's" } else if look_loaded(look) { "in" } else { "not in yet" }));
                look as u64
            }
            None => {
                let pieces = look_pieces(appearance)?;
                let rebuilt = !self.own_body(&pieces);
                let direct = !copy && kind == 3 && self.index == 0 && !renew;
                match self.merge_outfit(appearance, rebuilt, direct) {
                    Some(look) => look,
                    None => return self.game_look_left(appearance, &pieces, rebuilt, copy),
                }
            }
        };
        if !copy {
            self.event_dressed(appearance, look as usize);
        }
        // Version 20: the look made is the very one asked for (the game put it together on the
        // character's body itself, some four seconds ahead for a scene, its files loaded). Put
        // in its place, ours showed the outfit before until its own files were in.
        if mem::u32(look as usize + 4) == Some(filed) {
            if !copy {
                self.keep_asked(look as usize);
            }
            return Some(None);
        }
        Some(Some(look))
    }

    /// 1.3.3: when no look of ours came of an outfit the game put together on the character's
    /// own model, the game's own is left on her (`Some(None)`) where it shows her as she should be:
    /// the character's body, none of Lucia's body or skin. `None`: as before, the look picked.
    /// Never an outfit with Lucia's own body in it (`rebuilt` false): on the character's model that
    /// would show Lucia's body.
    fn game_look_left(&self, appearance: u64, pieces: &[(u32, u32)], rebuilt: bool, copy: bool) -> Option<Option<u64>> {
        let why = NONE_WHY[self.index].load(Relaxed);
        if why == NONE_OTHER || !rebuilt {
            return None;
        }
        let (id, filed) = (mem::u32(appearance as usize).unwrap_or(0), mem::u32(appearance as usize + 4).unwrap_or(0));
        let first = LEFT_SAID.lock().is_ok_and(|mut s| {
            let new = !s.contains(&(self.index, id, filed)) && s.len() < 4096;
            if new {
                s.push((self.index, id, filed));
            }
            new
        });
        let base = self.merge_base.lock().map(|b| b.clone()).unwrap_or_default();
        let unfit = if why == NONE_SAME { None } else { game_look_unfit(pieces, &base, |c| self.index == 0 && lucia_alt(c)) };
        if let Some(reason) = unfit {
            if first {
                say(format_args!(
                    "{} wears: no look of ours came of outfit id {id:#010x} filed {filed:#010x} and the game's own cannot stay ({reason}): the look picked is put on",
                    self.name
                ));
            }
            return None;
        }
        if !copy {
            // Nothing of ours is put on again over it.
            if let Ok(mut redo) = self.merge_redo.lock() {
                *redo = None;
            }
            let same = if why == NONE_SAME { SAME_SEEN[self.index].lock().ok().and_then(|mut s| s.take()) } else { None };
            if let Some((all, filed, ..)) = &same {
                if let Ok(mut left) = LEFT[self.index].lock() {
                    left.insert(*filed);
                }
                // What she wore before an event of the story is told by it. Never an event's itself.
                if let Ok(mut e) = self.event.lock() {
                    e.dressed(0, self.garments(pieces), self.garments(all), false, std::time::Instant::now());
                }
            }
            if same.is_none() {
                self.not_left(filed);
            }
            self.leave(same);
        }
        if first {
            let held = base.iter().filter(|b| pieces.contains(b)).count();
            say(format_args!(
                "{} wears: left the game's own look: outfit id {id:#010x} filed {filed:#010x}{}: {}",
                self.name,
                if copy { " (a copy for a scene)" } else { "" },
                if why == NONE_SAME {
                    format!("it already is what we would put together of its {} pieces, no state kept", pieces.len())
                } else {
                    format!("no look of ours could be made (the composer gave none: no state left, or busy), and it holds {held} of the {} pieces of {}'s body and none of Lucia's", base.len(), settings::character(self.index).name)
                }
            ));
        }
        Some(None)
    }

    /// 1.3.3: the game's own outfit left on her (`game_look_left`) is made into a look of ours, one
    /// state, when one is needed: a copy of her for a scene, or her clothes asked for again in the
    /// menu, are given what she wears now (`merge_current`).
    fn settle(&self) {
        let Some((all, filed, key, made)) = PENDING[self.index].lock().ok().and_then(|mut p| p.take()) else { return };
        if self.merge_stale.load(Relaxed) || !self.clothes_on() {
            return;
        }
        let look = made.or_else(|| self.compose(&all, filed, true).0).map(Composed::keep);
        let Some(look) = look else {
            self.not_left(filed);
            say(format_args!("{} wears: the game's own look she wears (filed {filed:#010x}) could not be made ours (no state left): a copy of her keeps the look before", self.name));
            return;
        };
        if let Ok(mut m) = self.merge_made.lock() {
            m.push((key, look));
        }
        if let Ok(mut c) = self.merge_content.lock() {
            c.push((all, look));
        }
        self.keep_asked(look);
        say(format_args!("{} wears: the game's own look she wears (filed {filed:#010x}) is made ours now, for a copy of her: {}", self.name, if mem::u32(look + 4) == Some(filed) { "the same look" } else { "the same pieces" }));
    }

    /// "Put her clothes on again" in the menu: what she wears is put on her once more, as soon as
    /// its files are in.
    fn menu(&self) {
        type Show = Mutex<Option<(usize, std::time::Instant)>>;
        static SHOW: [Show; settings::LEADS] = [const { Mutex::new(None) }; settings::LEADS];
        let Ok(mut show) = SHOW[self.index].lock() else { return };
        let worn = || {
            let now = self.merge_current.load(Relaxed);
            if now != 0 && !self.merge_stale.load(Relaxed) { now } else { self.look.load(Relaxed) }
        };
        if settings::take_redress(self.index) {
            self.settle();
            let able = local_player() != 0 && self.wearing() && self.body_theirs();
            if able {
                let look = worn();
                if look == self.look.load(Relaxed) {
                    self.body_asked.store(false, Relaxed);
                    self.body_files();
                } else {
                    hold_look(self.index, look);
                }
                *show = Some((look, std::time::Instant::now()));
            }
            say(format_args!("menu: {}'s clothes are asked for again: {}", self.name, if able { "put on once their files are in" } else { "not now, themselves or not in the game" }));
        }
        let Some((look, since)) = *show else { return };
        if !look_loaded(look) && since.elapsed() < std::time::Duration::from_secs(10) {
            return;
        }
        *show = None;
        // Another outfit since: that one stays.
        if look == worn() && self.wearing() {
            self.dress_her(look, "the clothes she wears, asked for again in the menu");
        }
    }

    /// 1.3.3 (test b): "Reset Hair" and "Reset Outfit" pressed in VISE's menu (`orders`), Lucia as
    /// Mandy only. Hair: the salon's and the mirror's hairstyle, hair colour, brows and make-up she
    /// has now are no longer put on the character, who has her own again. Outfit: what she wears now
    /// is made of the character's own outfit (the look picked) in place of Lucia's clothes, with the
    /// hair she has. Either is made at once of the outfit the game last asked for her and put on as
    /// soon as its files are in; what the game asks for later that is new (the salon, the mirror, the
    /// wardrobe, a shop, the story) goes on as before.
    fn reset(&self, hair: bool, outfit: bool) {
        let what = match (hair, outfit) {
            (true, true) => "hair and outfit",
            (true, false) => "hair",
            _ => "outfit",
        };
        if self.index != 0 || !self.wearing() || settings::character(self.index).key != crate::roster::MANDY {
            say(format_args!("reset {what}: nothing done, {} is not Mandy now", self.name));
            return;
        }
        if !self.clothes_on() {
            say(format_args!("reset {what}: nothing to do, Mandy wears her own look already (wardrobe or lucia_clothes off)"));
            return;
        }
        let hair = hair && settings::lucia_hair();
        if !hair && !outfit {
            say(format_args!("reset hair: nothing to do, lucia_hair is off: Mandy has her own hair and make-up already"));
            return;
        }
        if hair {
            crate::remembered::forget(BASE.load(Relaxed));
        }
        if self.wearing_pieces.lock().is_ok_and(|w| w.is_empty()) {
            self.note_pieces(self.look.load(Relaxed));
        }
        let worn_all: Pieces = self.wearing_pieces.lock().map(|w| w.clone()).unwrap_or_default();
        let asked = LAST_ASKED.lock().ok().and_then(|a| *a);
        let mut buf = Sixteen([0; 16]);
        if let Some(b) = asked {
            buf.0[..12].copy_from_slice(&b);
        }
        let asked_at = buf.0.as_ptr() as u64;
        // The game's own outfit left on her is made ours first: it is the one that is reset, and what a
        // copy of her is given after it.
        self.settle();
        let current = if self.merge_stale.load(Relaxed) { 0 } else { self.merge_current.load(Relaxed) };
        // What she wears: the game's outfit and the look made of it here.
        let (mut hashes, mut styles) = (Vec::new(), Vec::new());
        for (look, there) in [(asked_at, asked.is_some()), (current as u64, current != 0)] {
            if !there {
                continue;
            }
            if let Some(filed) = mem::u32(look as usize + 4) {
                hashes.push(filed);
            }
            if let Some(pieces) = look_pieces(look) {
                styles.extend(style::chosen(&pieces, &worn_all, lucias_body(&pieces)).iter().map(|p| p.0));
            }
        }
        let left_out = with_reset(|r| {
            keep_last(&mut r.again, hashes.iter().copied());
            if hair {
                keep_last(&mut r.hair, styles.iter().copied());
            }
            if outfit {
                keep_last(&mut r.outfit, hashes.iter().copied());
                r.own_clothes = true;
            }
            // The save of this reset; what was reset in another one is not this one's.
            r.here = Some(true);
            r.last_shown = None;
            keep_last(&mut r.saves, hashes.iter().copied());
            r.count += 1;
            r.hair.len()
        });
        // What was made before is not given again: the scenes' outfits made ahead, the game's own
        // left on her.
        if let Ok(mut a) = AHEAD[self.index].lock() {
            a.clear();
        }
        for of in [&PENDING[self.index], &SAME_SEEN[self.index]] {
            if let Ok(mut p) = of.lock() {
                let left = p.take();
                drop(p);
                self.retire(left);
            }
        }
        let shown: Vec<String> = styles.iter().map(|c| format!("{c:08x}")).collect();
        say(format_args!(
            "reset {what}: pressed in VISE's menu; the outfits of content {:08x?} are made again{}{}",
            hashes,
            if hair { format!("; the salon's and the mirror's pieces she had are left out ({}), {left_out} in all", if shown.is_empty() { "none".to_string() } else { shown.join(" ") }) } else { String::new() },
            if outfit { "; those outfits are Mandy's own outfit, and her own clothes stay on in what the game puts together" } else { "" }
        ));
        if asked.is_none() {
            say(format_args!("reset {what}: nothing of the game's asked for her yet in this session: it shows when the game next dresses her"));
            return;
        }
        let Some(pieces) = look_pieces(asked_at) else {
            say(format_args!("reset {what}: the outfit she wears could not be read: it shows when the game next dresses her"));
            return;
        };
        let rebuilt = !self.own_body(&pieces);
        match self.clothes_merged(asked_at, rebuilt).map(|l| l as usize) {
            Some(look) if look != current => {
                self.merge_current.store(look, Relaxed);
                hold_look(self.index, look);
                let_go(self.index, look, false);
                // It is for the player, whatever was looked at before.
                if let Ok(mut last) = SHOWN_LAST.lock() {
                    *last = None;
                }
                if let Ok(mut redo) = self.merge_redo.lock() {
                    *redo = Some((look, std::time::Instant::now() + std::time::Duration::from_millis(300), 12));
                }
                say(format_args!("reset {what}: made of the outfit she wears (filed {:#010x}): put on as soon as its files are in", mem::u32(asked_at as usize + 4).unwrap_or(0)));
            }
            _ => say(format_args!("reset {what}: no other look came of the outfit she wears: it shows when the game next dresses her")),
        }
    }

    /// The save was just mended of a scene's dirt: what was made with it is not given again, and what
    /// she wears is made again without it. Else the game copies it from her into the save again
    /// (seen 2026-12-23, at the mirror, 12 seconds after a mend).
    fn mended(&self, taken: &[u32]) {
        let dirty = |pieces: &[(u32, u32)]| pieces.iter().any(|p| taken.contains(&p.0));
        if let Ok(mut s) = SCENE[self.index].lock() {
            s.clear();
        }
        if !self.wearing() || !self.clothes_on() || self.merge_stale.load(Relaxed) {
            return;
        }
        let asked = LAST_ASKED.lock().ok().and_then(|a| *a);
        self.settle();
        let looks: Vec<usize> = self.merge_content.lock().map(|c| c.iter().filter(|c| dirty(&c.0)).map(|c| c.1).collect()).unwrap_or_default();
        if let Ok(mut m) = self.merge_made.lock() {
            m.retain(|m| !looks.contains(&m.1));
        }
        if let Ok(mut c) = self.merge_content.lock() {
            c.retain(|c| !looks.contains(&c.1));
        }
        for of in [&PENDING[self.index], &SAME_SEEN[self.index]] {
            if let Ok(mut p) = of.lock() {
                let left = p.take();
                drop(p);
                self.retire(left);
            }
        }
        let mut buf = Sixteen([0; 16]);
        let current = self.merge_current.load(Relaxed);
        if let Some(b) = asked {
            buf.0[..12].copy_from_slice(&b);
        } else if current == 0 || !mem::bytes(current, &mut buf.0[..12]) {
            say(format_args!("state: mend: nothing asked for her yet: clean from her next outfit on"));
            return;
        }
        let asked_at = buf.0.as_ptr() as u64;
        let Some(pieces) = look_pieces(asked_at) else {
            say(format_args!("state: mend: what she wears could not be read: clean from her next outfit on"));
            return;
        };
        let rebuilt = !self.own_body(&pieces);
        CLEANING.with(|c| c.set(true));
        let made = self.clothes_merged(asked_at, rebuilt).map(|l| l as usize);
        CLEANING.with(|c| c.set(false));
        match made {
            Some(look) if look != current => {
                self.merge_current.store(look, Relaxed);
                hold_look(self.index, look);
                let_go(self.index, look, false);
                if let Ok(mut last) = SHOWN_LAST.lock() {
                    *last = None;
                }
                if let Ok(mut redo) = self.merge_redo.lock() {
                    *redo = Some((look, std::time::Instant::now() + std::time::Duration::from_millis(300), 12));
                }
                say(format_args!("state: mend: what she wears is made again without it ({} looks let go): put on as soon as its files are in", looks.len()));
            }
            _ => say(format_args!("state: mend: what she wears needs no change ({} looks let go)", looks.len())),
        }
    }

    /// Whether the player is someone of another model than this lead's own.
    fn away(&self) -> bool {
        let (own, player) = (self.record.load(Relaxed) as u64, mem::u64(local_player() as usize + 0x20));
        own != 0 && player.is_some_and(|p| p != own)
    }

    /// Her ped is dressed in `look`, be she the player or not.
    fn dress_her(&self, look: usize, what: &str) {
        let hers = self.record.load(Relaxed) as u64;
        let model = mem::u64(local_player() as usize + 0x20);
        let theirs = self.body_theirs() && model == Some(self.other_record.load(Relaxed) as u64);
        if (hers != 0 && model == Some(hers)) || theirs {
            self.dress_player(look, what);
        } else {
            self.dress_away(look, what);
        }
    }

    /// The event's look, if `appearance` is the outfit she wore before it (see `event`).
    fn event_instead(&self, appearance: u64) -> Option<u64> {
        let pieces = look_pieces(appearance)?;
        let look = self.event.lock().ok()?.instead(&self.garments(&pieces), self.own_body(&pieces), std::time::Instant::now(), look_loaded)?;
        say(format_args!("{} wears: the outfit before the event's is asked for again: the event's is kept on", self.name));
        Some(look as u64)
    }

    /// She is dressed in `look`, made here of the outfit `appearance`.
    fn event_dressed(&self, appearance: u64, look: usize) {
        let Some(pieces) = look_pieces(appearance) else { return };
        let made = self.merge_content.lock().ok().and_then(|c| c.iter().find(|c| c.1 == look).map(|c| self.garments(&c.0)));
        let asked = self.garments(&pieces);
        if let Ok(mut e) = self.event.lock() {
            e.dressed(look, asked.clone(), made.unwrap_or(asked), self.own_body(&pieces), std::time::Instant::now());
        }
    }

    /// The look made here with that content hash, if any.
    fn same_content(&self, filed: u32, ruled: bool) -> Option<usize> {
        if self.merge_stale.load(Relaxed) {
            return None;
        }
        let look = self.merge_made.lock().ok()?.iter().find(|m| mem::u32(m.1 + 4) == Some(filed)).map(|m| m.1)?;
        // Not one with outdated states.
        self.state_fresh(look, ruled).then_some(look)
    }

    /// Version 20: the game's own outfit is left on her. `ours` (the same content, held by us: the
    /// game's ids are given to other looks later) is what she wears now, and no other look is put
    /// on again over it (seen 2026-12-14: an older one and the game's by turns).
    /// Asked for the ped shown, the same look still due stays due (`still_due`).
    fn keep_asked(&self, ours: usize) {
        self.merge_current.store(ours, Relaxed);
        let beside = with_reset(|r| r.shown) && !IN_TICK.load(Relaxed);
        let kept = self.merge_redo.lock().is_ok_and(|mut redo| {
            let stays = still_due(redo.map(|r| r.0), ours, beside);
            if !stays {
                *redo = None;
            }
            stays
        });
        if kept {
            say(format_args!("  the ped shown asked for the same outfit: {} still gets it as soon as its files are in", self.name));
        }
        let_go(self.index, ours, false);
    }

    /// In the wardrobe, ours is refused while its files are not in and the pick is undone. So the
    /// game's own outfit goes on first, and `frame` puts ours over it.
    fn games_first(&self, ped: u64, appearance: u64, look: usize) -> bool {
        let open = BESIDE_LAST.lock().is_ok_and(|l| l.is_some_and(|l| l.elapsed() < BESIDE_MOST));
        if !open || self.index != 0 || ped != local_player() || IN_TICK.load(Relaxed) || with_reset(|r| r.shown) || mem::u8(appearance as usize + 8).is_none_or(|k| k & 0xf != 3) {
            return false;
        }
        let Some(filed) = mem::u32(appearance as usize + 4).filter(|f| !reset_outfit(*f)) else { return false };
        // An event's outfit kept on is not made of what is asked for.
        if !self.merge_made.lock().is_ok_and(|m| m.iter().any(|m| m.1 == look && m.0.1 == filed)) {
            return false;
        }
        let made = self.merge_content.lock().ok().and_then(|c| c.iter().find(|c| c.1 == look).map(|c| c.0.clone()));
        let (Some(made), Some(asked)) = (made, look_pieces(appearance)) else { return false };
        let base = self.merge_base.lock().map(|b| b.clone()).unwrap_or_default();
        games_goes_first(&asked, &made, &base, hair_reset, lucia_alt) && look_loaded(appearance as usize)
    }

    /// "Body: theirs": has the game load the look's files for the character's own model, once
    /// a session.
    fn body_files(&self) {
        if self.body_asked.swap(true, Relaxed) {
            return;
        }
        ask_files(self.other_number.load(Relaxed) as u32, self.look.load(Relaxed));
        say(format_args!(
            "{} wears: body: theirs (experimental): the look's files were asked for, for {}'s own model {}",
            self.name,
            settings::character(self.index).name,
            self.other_number.load(Relaxed)
        ));
    }
    /// "Swap places" (alpha 1.3): whether peds of the character this lead plays as are to be
    /// shown as the lead. No side effects: the character is taken elsewhere. Seen working on
    /// 2026-12-06 for Vicki (chapter 2) and Mandy (chapter 1), also while Jason was played:
    /// the game built and dressed the character's ped in one of its ordinary looks, and with
    /// the lead's own default look in its place the ped showed as Lucia.
    fn played(&self) -> bool {
        let key = settings::character(self.index).key;
        settings::swap_places() && !settings::body_theirs(self.index) && key != 0 && !settings::restore() && self.other.load(Relaxed) == key && self.status.load(Relaxed) == READY
    }

    /// "Swap places": the look to put on a ped of the character this lead plays as, in place of
    /// `appearance`: the lead's own default look. Only one of a model's ordinary looks (kind 4)
    /// is replaced, and never the lead's own look again; an outfit the game composed (kind 3)
    /// and a single piece it adds (kind 1) are left as they are.
    fn stand_in(&self, appearance: u64) -> Option<u64> {
        let own = self.own_look.load(Relaxed) as u64;
        if own == 0 || appearance < 0x1_0000 {
            return None;
        }
        if mem::u8(appearance as usize + 8)? & 0xf != 4 || mem::u32(appearance as usize + 4)? == mem::u32(own as usize + 4)? {
            return None;
        }
        Some(own)
    }

    /// "Swap places" with Lucia on the character's own model (7.6): the story's own peds of that
    /// character are to be shown as Lucia, on the model they have (the scenes ask for that one).
    fn stands_in(&self) -> bool {
        settings::swap_places() && self.body_theirs() && self.own_look.load(Relaxed) != 0
    }

    /// Whether a ped of the character's model asked for in `appearance` is the character as
    /// themselves: in one of the character's ordinary looks. Lucia's copies come in what she wears.
    /// Until she has clothes of her own on, the look picked may be hers.
    fn as_themselves(&self, appearance: u64) -> bool {
        if !self.stands_in() || appearance < 0x1_0000 {
            return false;
        }
        if mem::u8(appearance as usize + 8).is_none_or(|k| k & 0xf != 4) || mem::u32(appearance as usize + 4) != Some(self.filed.load(Relaxed) as u32) {
            return false;
        }
        mem::u64(appearance as usize) != mem::u64(self.look.load(Relaxed)) || self.merge_current.load(Relaxed) != 0
    }

    /// "Swap places": has the game load the lead's own look's files for the character's model,
    /// once a session.
    fn stand_in_files(&self) {
        let (number, own) = (self.other_number.load(Relaxed), self.own_look.load(Relaxed));
        if number == NO_MODEL as usize || own == 0 || self.stand_in_asked.swap(true, Relaxed) {
            return;
        }
        ask_files(number as u32, own);
        say(format_args!(
            "swap places: {}'s own look's files were asked for, for {}'s model {number}",
            self.name,
            settings::character(self.index).name
        ));
    }

    /// How many pieces of the look the lead wears `pieces` holds, and how many that look has.
    fn of_worn(&self, pieces: &[(u32, u32)]) -> (usize, usize) {
        match self.wearing_pieces.lock() {
            Ok(worn) => (worn.iter().filter(|p| pieces.contains(p)).count(), worn.len()),
            Err(_) => (0, 0),
        }
    }

    /// Reads the pieces of the look the lead now wears, for the guard, and writes them down.
    fn note_pieces(&self, look: usize) {
        let pieces = look_pieces(look as u64).unwrap_or_default();
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = pieces;
        }
    }
}
/// The lead whose model record is `record`, if the game's map has that lead yet.
fn lead_of_record(record: u64) -> Option<&'static Lead> {
    LEADS.iter().find(|l| l.known() && l.record.load(Relaxed) as u64 == record)
}

static PLACES_SAID: AtomicU64 = AtomicU64::new(0);

/// "Swap places": a ped of the character a lead plays as is dressed (`ped` its address) or built
/// (`ped` 0): the appearance in `rdx` is replaced by the lead's own default look where
/// [`Lead::stand_in`] says so. Every request is written down, the first 3000 of a run.
fn swap_in(lead: &Lead, regs: &mut Regs, what: &str, ped: u64) {
    let appearance = regs.rdx;
    let stand_in = lead.stand_in(appearance);
    if stand_in.is_some() {
        lead.stand_in_files();
    }
    if PLACES_SAID.fetch_add(1, Relaxed) < 3000 {
        let who = settings::character(lead.index).name;
        if appearance < 0x1_0000 {
            say(format_args!("swap places: a ped of {who}'s model is {what} with no look given: left as it is (ped {ped:#x})"));
        } else {
            say(format_args!(
                "swap places: a ped of {who}'s model is {what} {} (look id {:#010x} filed {:#010x} kind {:#010x}; ped {ped:#x}; asked from game+{:#x})",
                if stand_in.is_some() { format!("as {}, in {}'s own default look", lead.name, lead.name) } else { "in a look left as it is".to_string() },
                mem::u32(appearance as usize).unwrap_or(0),
                mem::u32(appearance as usize + 4).unwrap_or(0),
                mem::u32(appearance as usize + 8).unwrap_or(0),
                regs.ret.wrapping_sub(BASE.load(Relaxed) as u64)
            ));
        }
    }
    if let Some(own) = stand_in {
        regs.rdx = own;
    }
}

/// The story's peds of the character played that are shown as Lucia now.
static STAND_INS: [Mutex<Vec<u64>>; settings::LEADS] = [const { Mutex::new(Vec::new()) }; settings::LEADS];
/// The list as held, mirrored to `anim` for its hook whenever it is released.
struct Mirrored<'a>(std::sync::MutexGuard<'a, Vec<u64>>, usize);
impl std::ops::Deref for Mirrored<'_> {
    type Target = Vec<u64>;
    fn deref(&self) -> &Vec<u64> {
        &self.0
    }
}
impl std::ops::DerefMut for Mirrored<'_> {
    fn deref_mut(&mut self) -> &mut Vec<u64> {
        &mut self.0
    }
}
impl Drop for Mirrored<'_> {
    fn drop(&mut self) {
        crate::anim::stand_ins(self.1, &self.0);
    }
}
/// One was just built so: the next copy dressed in Lucia's own look is that one.
static STAND_IN_BUILT: [Mutex<Option<std::time::Instant>>; settings::LEADS] = [const { Mutex::new(None) }; settings::LEADS];

/// A ped of the character's model (`ped`) is dressed while Lucia has that model: whether it is the
/// story's own character and has been seen to here, as Lucia in her own default look.
fn stand_in_dressed(lead: &Lead, regs: &mut Regs, copy: bool) -> bool {
    if !lead.stands_in() || regs.rdx < 0x1_0000 {
        return false;
    }
    let (ped, own) = (regs.rcx, lead.own_look.load(Relaxed) as u64);
    let Ok(all) = STAND_INS[lead.index].lock() else { return false };
    let mut all = Mirrored(all, lead.index);
    if copy {
        // A ped just built: whoever had this address before is gone.
        all.retain(|p| *p != ped);
        let built = STAND_IN_BUILT[lead.index].lock().ok().and_then(|mut b| if mem::u64(regs.rdx as usize) == mem::u64(own as usize) { b.take() } else { None });
        if built.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(10)) {
            all.push(ped);
            wears_said(lead, "swap places: the story's own character, dressed as Lucia", regs.rdx, ped, regs.ret);
            return true;
        }
    } else if ped == lead.merge_ped.load(Relaxed) {
        all.retain(|p| *p != ped);
        return false;
    }
    if lead.as_themselves(regs.rdx) {
        lead.stand_in_files();
        if !all.contains(&ped) {
            all.push(ped);
        }
        wears_said(lead, "swap places: the story's own character, now dressed as Lucia", regs.rdx, ped, regs.ret);
        regs.rdx = own;
        return true;
    }
    let one = all.contains(&ped);
    if one {
        wears_said(lead, "swap places: the story's own character, in an outfit left as it is", regs.rdx, ped, regs.ret);
    }
    one
}

/// The looks of the character of `key`, each as its pieces. Read once; empty if one cannot be.
fn looks_of(key: u64) -> Vec<Pieces> {
    static READ: Mutex<Vec<(u64, Vec<Pieces>)>> = Mutex::new(Vec::new());
    if let Some(looks) = READ.lock().ok().and_then(|r| r.iter().find(|r| r.0 == key).map(|r| r.1.clone())) {
        return looks;
    }
    let Some(model) = lookup(key) else { return Vec::new() };
    let filed = mem::u32(model.record + RECORD_WARDROBE).unwrap_or(0);
    let (mut looks, mut first) = (Vec::new(), None);
    for i in 0..MOST_LOOKS {
        let (bytes, under) = look_of(model.number, i);
        if filed == 0 || under != filed || first == Some(bytes[..4].to_vec()) {
            break;
        }
        first.get_or_insert(bytes[..4].to_vec());
        let look = Sixteen(bytes);
        let Some(pieces) = look_pieces(look.0.as_ptr() as u64) else {
            say(format_args!("look {i} of the character {key:#x} could not be read"));
            return Vec::new();
        };
        // Its files are not in: nothing is known of it yet, and nothing is kept.
        if pieces.is_empty() {
            return Vec::new();
        }
        looks.push(pieces);
    }
    if let (Ok(mut r), false) = (READ.lock(), looks.is_empty()) {
        r.push((key, looks.clone()));
    }
    looks
}

/// Whether every one of `looks` holds `piece`: a part of the person, not of one look's clothes.
fn in_every(looks: &[Pieces], piece: u32) -> bool {
    !looks.is_empty() && looks.iter().all(|l| l.iter().any(|p| p.0 == piece))
}

/// For an outfit put together on the character of `looks`, another than the one worn now (`worn`):
/// that character's pieces that are no garments. `None`: not put together on them.
fn strangers(pieces: &[(u32, u32)], looks: &[Pieces], worn: &[(u32, u32)]) -> Option<Vec<u32>> {
    let theirs = |c: u32| {
        !zrox::is_wearable(c)
            && !worn.iter().any(|w| w.0 == c)
            && ![&LUCIA_BODY[..], &LUCIA_FACE[..], &LUCIA_SKIN[..]].iter().any(|l| l.contains(&c))
    };
    let body: Vec<u32> = looks.first()?.iter().map(|p| p.0).filter(|c| theirs(*c) && in_every(looks, *c)).collect();
    let held = body.iter().filter(|c| pieces.iter().any(|p| p.0 == **c)).count();
    if body.len() < 4 || held * 2 < body.len() {
        return None;
    }
    let mut all: Vec<u32> = looks.iter().flatten().map(|p| p.0).filter(|c| theirs(*c)).collect();
    all.sort_unstable();
    all.dedup();
    Some(all)
}

/// Whether a piece is of Lucia's own body, face or skin.
pub fn lucias(piece: u32) -> bool {
    LUCIA_BODY.contains(&piece) || LUCIA_FACE.contains(&piece) || LUCIA_SKIN.contains(&piece)
}

/// Whether `pieces` hold one of Lucia's own body parts.
fn lucias_body(pieces: &[(u32, u32)]) -> bool {
    pieces.iter().any(|(component, _)| LUCIA_BODY.contains(component))
}

/// Whether four or more of `pieces` are of Mandy's person alone (none is in any of the 279 outfits of
/// Lucia's own catalogue, checked 2026-12-19).
fn mandys_person(pieces: &[(u32, u32)]) -> bool {
    pieces.iter().filter(|p| MANDY_BODY.contains(&p.0) && !LUCIA_FACE.contains(&p.0)).count() >= 4
}

/// Whether an outfit is all Lucia's: her body, and not Mandy's.
fn clean(pieces: &[(u32, u32)]) -> bool {
    lucias_body(pieces) && !mandys_person(pieces)
}

/// What `tell_person` said last; 0 when a session starts.
static PERSON_TOLD: AtomicUsize = AtomicUsize::new(0);

/// With the mod off, says whose person the game has on record for Lucia, when that changes: a save made
/// while it is Mandy's shows Lucia without a body once the mod is gone (issue #10). Only reads.
fn tell_person() {
    let Some(person) = crate::remembered::person(BASE.load(Relaxed)) else { return };
    let pieces: Pieces = person.iter().map(|p| (*p, 0)).collect();
    let now = match (lucias_body(&pieces), mandys_person(&pieces)) {
        (true, false) => 1,
        (false, true) => 2,
        (true, true) => 3,
        _ => 4,
    };
    if PERSON_TOLD.swap(now, Relaxed) != now {
        let what = match now {
            1 => "Lucia's own: a save made now is clean, and the mod can be removed after it",
            2 => "still Mandy's: do not remove the mod yet; change Lucia's clothes at the wardrobe",
            3 => "Lucia's with Mandy's in it: do not remove the mod yet; change Lucia's clothes at the wardrobe",
            _ => "neither Lucia's nor Mandy's",
        };
        say(format_args!("removal: the body the game has on record for Lucia ({} pieces) is {what}", pieces.len()));
    }
}

/// The clothes of Mandy's own outfits (her catalogue and, the last two kinds, her first look as worn). Of
/// Lucia's 279 outfits none has more than one of them. A list, as with the mod off her looks may not be in
/// to be read.
const MANDY_CLOTHES: [u32; 29] = [
    0x00f9_06ae, 0x0578_91bc, 0x0f04_1bfd, 0x191c_995c, 0x255d_a35f, 0x2bef_8f94, 0x4c86_26cc, 0x515a_25c4,
    0x614c_ddf5, 0x61ad_21ef, 0x662d_9bf7, 0x7c6c_19e0, 0x808a_45fc, 0x8824_ce5a, 0x8871_00b9, 0x9690_a6d0,
    0x9a93_3fc0, 0x9ace_2691, 0xa285_e721, 0xa3d8_46fc, 0xaa7a_4bd8, 0xbcb9_eef9, 0xcb95_73b8, 0xd7fd_97fb,
    0xdfbf_3156, 0xe043_fc8f, 0xea10_17fb, 0xec48_7e52, 0xf7b4_7268,
];

/// Whether an outfit is Mandy's own.
fn mandys_attire(pieces: &[(u32, u32)]) -> bool {
    own_attire(pieces, &MANDY_CLOTHES.map(|c| (c, 0)))
}

/// An outfit on Lucia's own body: her person from her default look `own`, then what of the outfit is
/// worn. Mandy's own clothes give way to Lucia's everyday ones. `None`: her
/// body is not in `own`, or too little is worn in the outfit to be one.
fn on_her_body(pieces: &[(u32, u32)], own: &[(u32, u32)]) -> Option<Pieces> {
    let hers = |c: u32| LUCIA_BODY.contains(&c) || LUCIA_FACE.contains(&c) || LUCIA_SKIN.contains(&c) || zrox::is_identity(c) || slots::garment(c) != Some(true);
    let person: Pieces = own.iter().filter(|p| !zrox::is_wearable(p.0) && hers(p.0)).copied().collect();
    if !lucias_body(&person) {
        return None;
    }
    let look = MANDY_CLOTHES.map(|c| (c, 0));
    let clothes: Pieces = if mandys_attire(pieces) {
        everyday(pieces, &look)
    } else {
        // The story's pieces in no table first, as `merge_outfit` does.
        let story = pieces.iter().filter(|p| story_piece(p.0, &look) && style::part(p.0).is_none());
        story.chain(pieces.iter().filter(|p| zrox::is_wearable(p.0))).copied().collect()
    };
    if clothes.len() < 2 {
        return None;
    }
    Some(person.into_iter().filter(|p| !clothes.iter().any(|c| c.0 == p.0)).chain(clothes.iter().copied()).collect())
}

/// Whether every one of `pieces` is in an outfit read this session that holds Lucia's own body:
/// a part of her own outfit (her head alone, for one), not an outfit made as someone else.
fn part_of_hers(pieces: &[(u32, u32)]) -> bool {
    let Ok(seen) = PIECES_SEEN.lock() else {
        return false;
    };
    seen.iter().any(|(_, whole)| whole.as_ref().is_some_and(|w| lucias_body(w) && pieces.iter().all(|p| w.contains(p))))
}

/// The garments among `pieces`, in order.
fn garments(pieces: &[(u32, u32)]) -> Vec<u32> {
    let mut all: Vec<u32> = pieces.iter().map(|p| p.0).filter(|c| zrox::is_wearable(*c)).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// 1.3.3: whether two lists hold the same pieces, whatever their order.
fn same_pieces(a: &[(u32, u32)], b: &[(u32, u32)]) -> bool {
    let sorted = |p: &[(u32, u32)]| {
        let mut v = p.to_vec();
        v.sort_unstable();
        v.dedup();
        v
    };
    !a.is_empty() && sorted(a) == sorted(b)
}

/// 1.3.3: why an outfit the game put together on the character's own model cannot be left on her
/// (`None`: it can). `base`: the character's person (body, head, hair) the last look of ours was
/// put together on; `alien`: Lucia's other skins. A piece of the salon's (hair, its colour, brows,
/// make-up) is never in the way, nor one the character's person holds too (some of Lucia's face
/// pieces are Mandy's as well).
fn game_look_unfit(pieces: &[(u32, u32)], base: &[(u32, u32)], alien: impl Fn(u32) -> bool) -> Option<&'static str> {
    if base.is_empty() {
        return Some("the character's body is not known yet");
    }
    if pieces.iter().any(|p| LUCIA_BODY.contains(&p.0)) {
        return Some("Lucia's body is in it");
    }
    if pieces.iter().any(|p| (lucias(p.0) || alien(p.0)) && style::part(p.0).is_none() && !base.iter().any(|b| b.0 == p.0)) {
        return Some("Lucia's face or skin is in it");
    }
    let held = base.iter().filter(|b| pieces.contains(b)).count();
    if held * 3 < base.len() * 2 {
        return Some("too little of the character's body is in it");
    }
    None
}

/// A look's pieces as text for the log: `component:wardrobe` in hex.
fn shown(pieces: &[(u32, u32)]) -> String {
    pieces.iter().map(|(c, w)| format!("{c:08x}:{w:08x}")).collect::<Vec<_>>().join(" ")
}

/// The pieces of the look at `asked` ({component, wardrobe} pairs), opened with the game's own
/// composer under its lock: a state of our own, emptied, the look added, its entry read (the
/// count at `+0x4c`, the pairs behind `+0x50`), the state emptied and given back. Kept for the
/// session by look id and filed hash, and written to the log the first time. `None`: the look
/// could not be read.
fn look_pieces(asked: u64) -> Option<Pieces> {
    let (Some(id), Some(filed)) = (mem::u32(asked as usize), mem::u32(asked as usize + 4)) else {
        return None;
    };
    if let Some(pieces) = PIECES_SEEN.lock().ok().and_then(|seen| kept(&seen, (id, filed))) {
        return pieces;
    }
    type Alloc = unsafe extern "C" fn(*mut u32, *mut u8, u8);
    type OnState = unsafe extern "C" fn(u32);
    type AddLook = unsafe extern "C" fn(u32, *const u8, u8, u32) -> u8;
    type Get = unsafe extern "C" fn(u32) -> u64;
    type Lock = unsafe extern "C" fn(usize);
    // SAFETY: the game's routines (see playermodel.rs), with the arguments read for them.
    let (alloc, release, clear, add_look, get, lock, unlock): (Alloc, OnState, OnState, AddLook, Get, Lock, Lock) = unsafe {
        (
            std::mem::transmute(at(0x01ad_8d40)),
            std::mem::transmute(at(0x01ad_8a70)),
            std::mem::transmute(at(0x0277_50b0)),
            std::mem::transmute(at(0x0277_5560)),
            std::mem::transmute(at(0x0277_2490)),
            std::mem::transmute(at(0x0000_4b40)),
            std::mem::transmute(at(0x04d9_dab0)),
        )
    };
    let the_lock = at(0x0789_5ab8);
    let (mut state, mut reused) = (0u32, 0u8);
    let mut pieces: Option<Pieces> = None;
    // SAFETY: on the game's own thread, at a request to dress a lead; the lock is taken and
    // left as the game's composing routine does, and the state is ours until given back.
    unsafe {
        lock(the_lock);
        alloc(&mut state, &mut reused, 1);
        if state != 0 && state != u32::MAX {
            clear(state);
            add_look(state, asked as *const u8, 0, 0);
            let entry = get(state) as usize;
            if entry >= 0x1_0000 {
                if let (Some(count), Some(pairs)) = (mem::u32(entry + 0x4c).filter(|n| *n <= 128), mem::u64(entry + 0x50)) {
                    pieces = (0..count as usize)
                        .map(|i| Some((mem::u32(pairs as usize + i * 8)?, mem::u32(pairs as usize + i * 8 + 4)?)))
                        .collect();
                }
            }
            clear(state);
            release(state);
        }
        unlock(the_lock);
    }
    // Read empty before and again now: said once.
    let again = PIECES_SEEN.lock().is_ok_and(|seen| seen.iter().any(|s| s.0 == (id, filed) && s.1 == pieces));
    if !again {
        say(format_args!(
            "pieces of look id {id:#010x} filed {filed:#010x} kind {:#010x}: {}",
            mem::u32(asked as usize + 8).unwrap_or(0),
            match &pieces {
                Some(p) => format!("{} (Lucia's own body among them: {}): {}", p.len(), lucias_body(p), shown(p)),
                None => "could not be read".to_string(),
            }
        ));
    }
    if let Ok(mut seen) = PIECES_SEEN.lock() {
        seen.retain(|s| s.0 != (id, filed));
        if seen.len() < 4096 {
            seen.push(((id, filed), pieces.clone()));
        }
    }
    pieces
}

/// What was read of a look before, if it holds anything. A character's look reads as empty while
/// their model is not loaded: kept, it left Mandy with no body when she was picked again (Vicki,
/// Mandy, Vicki, Mandy in one run, 2026-12-15 23:53: her own clothes, put on again without end).
/// Nor is one that could not be read (1.3.5): until a load, that outfit would give her the look picked.
fn kept(seen: &[((u32, u32), Option<Pieces>)], look: (u32, u32)) -> Option<Option<Pieces>> {
    seen.iter().find(|s| s.0 == look).map(|s| s.1.clone()).filter(|p| p.as_ref().is_some_and(|p| !p.is_empty()))
}

/// How many of the composer's 192 states nobody has (the two marks its `alloc` looks at, read
/// 2026-12-15). Called under the composer's lock.
fn free_states() -> usize {
    let first = at(0x078a_3552);
    let all = mem::u32(at(0x078a_34d4)).unwrap_or(0).min(192) as usize;
    (0..all).filter(|i| mem::u8(first + i * 0x80) == Some(0) && mem::u8(first + i * 0x80 + 4) == Some(0)).count()
}

/// The game's composer, as the base skin calls it (addresses read on 2026-12-02 and 03; the
/// test builds 0.5.3 to 0.5.6 made looks with it): a state is given (`alloc`) and given back
/// (`release`), emptied (`clear`), has one piece added (`add`); its entry (`entry_of`: the
/// look's 12 bytes at `+0`, the count of pieces at `+0x4c`, the pairs behind `+0x50`) is
/// recomputed (`recompute`) and made into a look (`make`). All under the game's lock for it.
struct Composer {
    alloc: unsafe extern "C" fn(*mut u32, *mut u8, u8),
    release: unsafe extern "C" fn(u32),
    clear: unsafe extern "C" fn(u32),
    add: unsafe extern "C" fn(*const u32, u32, u8, u8) -> u8,
    entry_of: unsafe extern "C" fn(u32) -> u64,
    recompute: unsafe extern "C" fn(u64),
    make: unsafe extern "C" fn(*mut u8, u64, u8, *const u8, *const u8, *const u8),
    lock: unsafe extern "C" fn(usize),
    unlock: unsafe extern "C" fn(usize),
    the_lock: usize,
}

fn composer() -> Composer {
    // SAFETY: the game's routines named above, each with the signature read for it.
    unsafe {
        Composer {
            alloc: std::mem::transmute(at(0x01ad_8d40)),
            release: std::mem::transmute(at(0x01ad_8a70)),
            clear: std::mem::transmute(at(0x0277_50b0)),
            add: std::mem::transmute(at(0x01d8_e120)),
            entry_of: std::mem::transmute(at(0x0277_2490)),
            recompute: std::mem::transmute(at(0x0277_43b0)),
            make: std::mem::transmute(at(0x007a_0e80)),
            lock: std::mem::transmute(at(0x0000_4b40)),
            unlock: std::mem::transmute(at(0x04d9_dab0)),
            the_lock: at(0x0789_5ab8),
        }
    }
}

#[repr(C, align(16))]
struct Sixteen([u8; 16]);

fn wears_said(lead: &Lead, what: &str, appearance: u64, ped: u64, asker: u64) {
    let n = WEARS_SAID.fetch_add(1, Relaxed);
    if n >= 20_000 {
        return;
    }
    say(format_args!(
        "{} wears: {what} (look id {:#010x} filed {:#010x} kind {:#010x}; ped {ped:#x}; asked from game+{:#x}; time {})",
        lead.name,
        mem::u32(appearance as usize).unwrap_or(0),
        mem::u32(appearance as usize + 4).unwrap_or(0),
        mem::u32(appearance as usize + 8).unwrap_or(0),
        asker.wrapping_sub(BASE.load(Relaxed) as u64),
        n + 1
    ));
}

/// The characters the leads wear are taken, and their looks' files asked for, at the first
/// request to dress or build ANY ped, not only one of a lead's own model. The built-in mod and
/// alpha 4.0 did so (their `wears_ready` ran before the ped was looked at); 0.5.0 to alpha 1.0
/// took a character when the lead's own ped was first built, and the game then put the save's
/// outfit together half a second later from a look not loaded yet: 13, then 20 of Vicki's 35
/// pieces, no body, the wardrobe's things lost (own tests of 2026-12-05: the same save gave 37
/// pieces under the built-in mod and alpha 4.0, 22 under alpha 1.0).
fn ready_early() {
    if settings::restore() {
        return;
    }
    for lead in &LEADS {
        let key = settings::character(lead.index).key;
        // Only once both models are in the game's map: `take` gives a character up for good
        // when it is not found.
        if key != 0 && lead.other.load(Relaxed) != key && lead.known() && lookup(key).is_some() {
            let _ = lead.wearing();
        }
    }
}

/// Version 21 (2026-12-14, the user's idea): the mod's outfit is made and its files asked for as soon
/// as the game has its own ready (some four seconds before a scene shows it), not when it is
/// to be put on. The game refuses an outfit whose files are not in: the one before stayed on.
///
/// The game's own routines for any appearance, an outfit put together of pieces too (its
/// collections call it on theirs when made): not the model loader, which a composed look hung.
const HOLD_LOOK: usize = 0x007a_0e80;
const LET_GO_LOOK: usize = 0x00c3_c670;
const LOOK_LOADED: usize = 0x019e_4dd0;
const COLLECTION_OF: usize = 0x0277_2490;
/// A scene outfit being made ready, `rcx` the event: called until it is.
const SCENE_READY: usize = 0x04c3_8590;
const SCENE_READY_PROLOGUE: [u8; 5] = [0x41, 0x57, 0x41, 0x56, 0x56];

/// The collections scene events have asked for, to be looked at on the game's next frames.
static SCENE_ASKED: [Mutex<Vec<(u32, std::time::Instant)>>; settings::LEADS] = [const { Mutex::new(Vec::new()) }; settings::LEADS];
/// The looks made ahead: (the content hash of the game's outfit, the worn look, ours).
static AHEAD: [Mutex<Vec<(u32, u64, usize)>>; settings::LEADS] = [const { Mutex::new(Vec::new()) }; settings::LEADS];
/// The looks whose files we asked for and have not let go.
static HELD: [Mutex<Vec<usize>>; settings::LEADS] = [const { Mutex::new(Vec::new()) }; settings::LEADS];

fn look_loaded(look: usize) -> bool {
    // SAFETY: the game's own check, on a look of ours that lasts for the session.
    let of: unsafe extern "C" fn(*const u8) -> u8 = unsafe { std::mem::transmute(at(LOOK_LOADED)) };
    unsafe { of(look as *const u8) != 0 }
}

fn hold_look(lead: usize, look: usize) {
    let Ok(mut held) = HELD[lead].lock() else { return };
    if held.contains(&look) {
        return;
    }
    held.push(look);
    drop(held);
    let (mut out, none) = (Sixteen([0; 16]), Sixteen([0; 16]));
    let calls = [[0u8; 32]; 2];
    // SAFETY: the arguments a scene event gives it (0x4c391db): no one to be told when done.
    let of: unsafe extern "C" fn(*mut u8, *const u8, u8, *const u8, *const u8, *const u8) = unsafe { std::mem::transmute(at(HOLD_LOOK)) };
    unsafe { of(out.0.as_mut_ptr(), look as *const u8, 0x1d, none.0.as_ptr(), calls[0].as_ptr(), calls[1].as_ptr()) };
}

/// Lets go of every look held but `worn` and, unless `all`, the ones made ahead.
fn let_go(lead: usize, worn: usize, all: bool) {
    let ahead: Vec<usize> = if all { Vec::new() } else { AHEAD[lead].lock().map(|a| a.iter().map(|x| x.2).collect()).unwrap_or_default() };
    let gone: Vec<usize> = {
        let Ok(mut held) = HELD[lead].lock() else { return };
        let (stay, gone) = held.iter().partition(|l| **l == worn || ahead.contains(l));
        *held = stay;
        gone
    };
    for look in gone {
        // SAFETY: the routine that undoes `HOLD_LOOK`, once for each look held.
        let of: unsafe extern "C" fn(*const u8) = unsafe { std::mem::transmute(at(LET_GO_LOOK)) };
        unsafe { of(look as *const u8) };
    }
}

unsafe extern "C" fn scene_ready(regs: *mut Regs) {
    let regs = unsafe { &*regs };
    let event = regs.rcx as usize;
    if event < 0x1_0000 || !LEADS.iter().any(Lead::makes_ahead) {
        return;
    }
    // By collection, and asked for.
    if mem::u8(event + 0x98) != Some(1) || mem::u8(event + 0x99) != Some(1) {
        return;
    }
    let Some(handle) = mem::u32(event + 0x9c).filter(|h| h & 0xffff != 0xffff) else { return };
    let Some(actor) = mem::u64(event + 0x70).filter(|a| *a != 0).and_then(|a| mem::u32(a as usize + 0x110)) else { return };
    // SAFETY: the game's own lookup, with the argument its scene event gives it a moment later.
    let of: unsafe extern "C" fn(u32) -> u64 = unsafe { std::mem::transmute(at(SCENE_ENTITY)) };
    let ped = unsafe { of(actor) };
    if ped == 0 {
        return;
    }
    let model = mem::u64(ped as usize + 0x20);
    let of_lead = |l: &&Lead| l.makes_ahead() && model == Some(if l.body_theirs() { &l.other_record } else { &l.record }.load(Relaxed) as u64);
    let Some(lead) = LEADS.iter().find(of_lead) else { return };
    if let Ok(mut asked) = SCENE_ASKED[lead.index].lock() {
        if !asked.iter().any(|a| a.0 == handle) && asked.len() < 16 {
            asked.push((handle, std::time::Instant::now()));
        }
    }
}

/// On the game's every frame: one outfit of those scenes have asked for, once the game has it.
fn make_ahead(lead: &Lead) {
    if !lead.makes_ahead() || lead.merge_stale.load(Relaxed) {
        return;
    }
    let ready = {
        let Ok(mut asked) = SCENE_ASKED[lead.index].lock() else { return };
        asked.retain(|a| a.1.elapsed() < std::time::Duration::from_secs(20));
        // SAFETY: the game's lookup of a collection by its handle, as its scene event calls it.
        let of: unsafe extern "C" fn(u32) -> u64 = unsafe { std::mem::transmute(at(COLLECTION_OF)) };
        let found = asked.iter().enumerate().find_map(|(i, a)| {
            let c = unsafe { of(a.0) } as usize;
            (c != 0 && mem::u8(c + 0x7c) == Some(1) && mem::u8(c + 0x7d) == Some(1)).then_some((i, c))
        });
        let Some((i, c)) = found else { return };
        asked.remove(i);
        c
    };
    let mut look = Sixteen([0; 16]);
    if !mem::bytes(ready, &mut look.0[..12]) {
        return;
    }
    let filed = u32::from_le_bytes([look.0[4], look.0[5], look.0[6], look.0[7]]);
    let worn = mem::u64(lead.look.load(Relaxed)).unwrap_or(0);
    let asked = look.0.as_ptr() as u64;
    let ruled = lead.ruled(asked);
    if filed == 0 || lead.same_content(filed, ruled).is_some() || AHEAD[lead.index].lock().is_ok_and(|a| a.iter().any(|x| x.0 == filed && x.1 == worn && lead.state_fresh(x.2, ruled))) {
        return;
    }
    // Made before in this session: only its files are asked for.
    let key = lead.merge_worn(worn);
    let before = lead.merge_made.lock().ok().and_then(|m| m.iter().find(|x| x.0.1 == filed && (x.0.2 == worn || x.0.2 == key)).map(|x| x.1));
    let before = before.filter(|l| lead.state_fresh(*l, ruled));
    if let Some(made) = before {
        if let Ok(mut a) = AHEAD[lead.index].lock() {
            a.push((filed, worn, made));
        }
        hold_look(lead.index, made);
        say(format_args!("ahead: {}'s scene outfit filed {filed:#010x}: ours made before, its files asked for", lead.name));
        return;
    }
    let Some(pieces) = look_pieces(asked) else { return };
    MAKING_AHEAD.with(|m| m.set(true));
    let made = lead.clothes_merged(asked, !lead.own_body(&pieces));
    MAKING_AHEAD.with(|m| m.set(false));
    let Some(made) = made else { return };
    let made = made as usize;
    // Not worn yet: kept apart, so that a copy of her for a scene does not take it for what she wears.
    // (On Lucia's own model a copy is always built in what she wears, and the look may be in use.)
    if lead.body_theirs() {
        if let Ok(mut m) = lead.merge_made.lock() {
            m.retain(|x| x.1 != made);
        }
    }
    let same = mem::u32(made + 4) == Some(filed);
    if let Ok(mut a) = AHEAD[lead.index].lock() {
        a.push((filed, worn, made));
        if a.len() > 12 {
            a.remove(0);
        }
    }
    if !same {
        hold_look(lead.index, made);
    }
    say(format_args!("ahead: {}'s scene outfit filed {filed:#010x}: {}", lead.name, if same { "the game's own serves as it is" } else { "ours made, its files asked for" }));
}

/// Version 19 (2026-12-14): a cutscene makes ready an actor's outfit as "outfit K of the model the
/// actor has now". With the character's own model on Lucia that outfit does not exist, the event
/// fails while it is made ready and is switched off (the formal, the sleep and other outfits of
/// the story never came). In the event's own calls only, the model's number is Lucia's where the
/// outfit is not one of the character's own looks (the character as herself in a scene is left).
const SCENE_LOOK_SITES: [(usize, hook::Before, &str); 2] =
    [(0x04c3_8ce4, scene_look_model, "scene outfit's look"), (0x04c3_916d, scene_look_model, "scene outfit's look, direct")];
const SCENE_LOOK_OF: usize = 0x0075_e940;
const SCENE_PARTS_SITES: [(usize, hook::Before, &str); 2] =
    [(0x04c3_8c1f, scene_parts_model, "scene outfit's parts"), (0x04c3_8d38, scene_parts_model, "scene outfit's parts, first")];
const SCENE_PARTS_OF: usize = 0x027a_56a0;

/// `look_of_model(out, model number, outfit)`.
unsafe extern "C" fn scene_look_model(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    if let Some(number) = scene_model(regs.rdx as u32, regs.r8 as u32) {
        regs.rdx = u64::from(number);
    }
}

/// `parts(collection, list, outfit, model number)`.
unsafe extern "C" fn scene_parts_model(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    if let Some(number) = scene_model(regs.r9 as u32, regs.r8 as u32) {
        regs.r9 = u64::from(number);
    }
}

/// Lucia's model number in the place of `model`, the character's own, for a scene's `outfit`.
fn scene_model(model: u32, outfit: u32) -> Option<u32> {
    if outfit == 0 {
        return None;
    }
    let lead = LEADS.iter().find(|l| l.clothes_on() && l.known() && l.body_theirs() && model & NO_MODEL == l.other_number.load(Relaxed) as u32)?;
    let number = lead.other_number.load(Relaxed) as u32;
    let hers = (0..lead.looks.load(Relaxed)).any(|i| {
        let look = look_of(number, i).0;
        u32::from_le_bytes([look[0], look[1], look[2], look[3]]) == outfit
    });
    static SAID: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    if SAID.lock().is_ok_and(|mut s| !s.contains(&outfit) && s.len() < 1024 && { s.push(outfit); true }) {
        say(format_args!("scene outfit {outfit:#010x} made ready for {}: {}", lead.name, if hers { "the character's own, left" } else { "asked of the lead's own model" }));
    }
    (!hers).then(|| (model & !NO_MODEL) | (lead.number.load(Relaxed) as u32 & NO_MODEL))
}

/// The entity of a scene actor's handle, as the event itself asks for it.
const SCENE_ENTITY: usize = 0x04ea_e890;

unsafe extern "C" fn outfit_entered(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    if regs.rcx < 0x1_0000 {
        return;
    }
    ready_early();
    let record = mem::u64(regs.rcx as usize + 0x20);
    let Some(lead) = record.and_then(lead_of_record) else {
        // "Body: theirs": a ped of the character's own model, which the lead is built from.
        if let Some(lead) = record.and_then(|r| LEADS.iter().find(|l| l.body_theirs() && r != 0 && l.other_record.load(Relaxed) as u64 == r)) {
            // Version 16: a copy for a scene (dressed from its building) wears what she wears
            // now. The game makes it from what she wore a moment before (seen 2026-12-14: the
            // everyday clothes, 0.15 s after the work clothes were put on her), and the copy's
            // look must not become the one she wears, nor be the one put on again.
            let copy = regs.ret as usize == at(COPY_DRESSED);
            if stand_in_dressed(lead, regs, copy) {
                return;
            }
            let _shown = Shown::of(regs.rcx, copy);
            note_reset(lead, regs.rdx, copy);
            if copy {
                if let Some(now) = lead.theirs_now(regs.rdx) {
                    if mem::u32(now as usize + 4) != mem::u32(regs.rdx as usize + 4) {
                        wears_said(lead, "body: theirs: a copy for a scene, dressed in what she wears now", regs.rdx, regs.rcx, regs.ret);
                        regs.rdx = now;
                    }
                    return;
                }
            }
            // Version 15: an outfit of Lucia's on the character's own model: her clothes on it.
            match lead.theirs_clothes(regs.rdx, copy) {
                Some(Some(look)) if copy => {
                    hold_look(lead.index, look as usize);
                    wears_said(lead, "body: theirs: a copy for a scene, in the scene's own outfit", regs.rdx, regs.rcx, regs.ret);
                    regs.rdx = look;
                    return;
                }
                Some(Some(look)) => {
                    lead.merge_current.store(look as usize, Relaxed);
                    lead.merge_ped.store(regs.rcx, Relaxed);
                    hold_look(lead.index, look as usize);
                    let_go(lead.index, look as usize, false);
                    // With its files in it is taken now; else as soon as they are (`tick`).
                    // Once more in either case, in the next frame that has them.
                    let loaded = look_loaded(look as usize);
                    if let Ok(mut last) = SHOWN_LAST.lock() {
                        let hers = || look_pieces(regs.rdx).is_some_and(|p| p.iter().any(|p| crate::mirror::is_ours(p.0)));
                        *last = with_reset(|r| r.shown).then(|| (look as usize, regs.rcx, std::time::Instant::now(), hers()));
                    }
                    if let Ok(mut redo) = lead.merge_redo.lock() {
                        *redo = Some((look as usize, std::time::Instant::now() + std::time::Duration::from_millis(300), 12));
                    }
                    // A refused look makes the pick be lost (`games_first`). Best is the same outfit from the ped
                    // shown, if already in.
                    if let Some(alike) = (!loaded).then(|| shown_alike(regs.rcx, look as usize)).flatten() {
                        wears_said(lead, "body: theirs: dressed in the same outfit the ped shown has on, its files in; ours once its own are", regs.rdx, regs.rcx, regs.ret);
                        regs.rdx = alike;
                        return;
                    }
                    if !loaded && lead.games_first(regs.rcx, regs.rdx, look as usize) {
                        wears_said(lead, "body: theirs: the game's own outfit goes on first, ours over it once its files are in", regs.rdx, regs.rcx, regs.ret);
                        return;
                    }
                    wears_said(lead, if loaded { "body: theirs: dressed in the lead's clothes on the character's own model, files in" } else { "body: theirs: dressed in the lead's clothes on the character's own model, files not in yet" }, regs.rdx, regs.rcx, regs.ret);
                    regs.rdx = look;
                    return;
                }
                Some(None) => {
                    if !copy && !IN_TICK.load(Relaxed) && with_reset(|r| r.shown) {
                        let mut b = [0u8; 12];
                        if let (true, Ok(mut left)) = (mem::bytes(regs.rdx as usize, &mut b), SHOWN_LEFT.lock()) {
                            *left = Some(b);
                        }
                    }
                    wears_said(lead, "body: theirs: left as it is", regs.rdx, regs.rcx, regs.ret);
                    return;
                }
                None => {}
            }
            if let Some(look) = lead.body_worn(regs.rdx) {
                lead.body_files();
                wears_said(lead, "body: theirs: dressed in the look picked", regs.rdx, regs.rcx, regs.ret);
                regs.rdx = look;
            }
            return;
        }
        // "Swap places": a ped of the character a lead plays as.
        if let Some(lead) = record.and_then(|r| LEADS.iter().find(|l| l.played() && r != 0 && l.other_record.load(Relaxed) as u64 == r)) {
            let ped = regs.rcx;
            swap_in(lead, regs, "dressed", ped);
        }
        return;
    };
    let wearing = lead.wearing();
    let copy = regs.ret as usize == at(COPY_DRESSED);
    let _shown = Shown::of(regs.rcx, copy);
    note_reset(lead, regs.rdx, copy);
    match lead.worn(regs.rdx) {
        // 1.3.5: the mod off, her clothes on her own body.
        Some(look) if !wearing && lead.is_way_back(look as usize) => {
            // Only her default look's files are asked for by its number: asked for a look made here, the
            // game never ended loading.
            lead.files_this_session(lead.own_look.load(Relaxed) as u64);
            hold_look(lead.index, look as usize);
            // What is put on again is the player's own outfit, not that of a copy or of the ped shown.
            // While Jason is played, hers is the ped beside him: not put on again, the game refused it, read
            // her default clothes off her and took them for hers (seen 2026-12-19 21:29 and 21:40).
            if !copy && (regs.rcx == local_player() || lead.away()) && !IN_TICK.load(Relaxed) {
                lead.merge_current.store(look as usize, Relaxed);
                lead.merge_ped.store(regs.rcx, Relaxed);
                let_go(lead.index, look as usize, false);
                if let Ok(mut redo) = lead.merge_redo.lock() {
                    *redo = Some((look as usize, std::time::Instant::now() + std::time::Duration::from_millis(300), 12));
                }
            }
            wears_said(lead, "dressed in her clothes on her own body", regs.rdx, regs.rcx, regs.ret);
            regs.rdx = look;
        }
        Some(look) => {
            lead.files_this_session(look);
            if lead.merge_made.lock().is_ok_and(|m| m.iter().any(|l| l.1 as u64 == look)) {
                // The very pieces asked for (the wardrobe's and the salon's are, put together on
                // her body by the game): its own is left on, its files are the first in.
                if mem::u32(look as usize + 4) == mem::u32(regs.rdx as usize + 4) {
                    lead.merge_ped.store(regs.rcx, Relaxed);
                    lead.keep_asked(look as usize);
                    wears_said(lead, "left as it is, the game's own is what we would make", regs.rdx, regs.rcx, regs.ret);
                    return;
                }
                lead.merge_current.store(look as usize, Relaxed);
                lead.merge_ped.store(regs.rcx, Relaxed);
                let was_ahead = AHEAD[lead.index].lock().is_ok_and(|mut a| {
                    let n = a.len();
                    a.retain(|x| x.2 != look as usize);
                    a.len() != n
                });
                hold_look(lead.index, look as usize);
                let_go(lead.index, look as usize, false);
                say(format_args!("{} wears: that look was {}, its files are {}", lead.name, if was_ahead { "made ahead" } else { "made now" }, if look_loaded(look as usize) { "in" } else { "not in yet" }));
                if let Ok(mut redo) = lead.merge_redo.lock() {
                    *redo = Some((look as usize, std::time::Instant::now() + std::time::Duration::from_millis(300), 12));
                }
            }
            wears_said(lead, if wearing { "dressed in the other look" } else { "dressed in their own default look" }, regs.rdx, regs.rcx, regs.ret);
            regs.rdx = look;
        }
        None if wearing => wears_said(lead, "dressed in a look left as it is", regs.rdx, regs.rcx, regs.ret),
        // An outfit of hers that is whole: the one before is not put on over it.
        None => {
            let composed = mem::u8(regs.rdx as usize + 8).is_some_and(|k| k & 0xf == 3);
            if composed && !copy && (regs.rcx == local_player() || regs.rcx == lead.merge_ped.load(Relaxed)) && !IN_TICK.load(Relaxed) && lead.is_way_back(lead.merge_current.load(Relaxed)) && !lead.still_waits(regs.rdx) {
                lead.way_back_over();
            }
        }
    }
}

/// Before the dress call in the game's wrapper: a repeat of the last replaced request for the
/// same ped within a second is answered "done" (`rax` = 1) and left out.
unsafe extern "C" fn dress_called(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    regs.rax = 0;
    if regs.rcx < 0x1_0000 {
        return;
    }
    let Some(lead) = mem::u64(regs.rcx as usize + 0x20).and_then(lead_of_record) else {
        return;
    };
    let _shown = Shown::of(regs.rcx, false);
    if lead.worn(regs.rdx).is_none() {
        return;
    }
    let mut look = [0u8; 12];
    if !mem::bytes(regs.rdx as usize, &mut look) {
        return;
    }
    let asked = (regs.rcx, look, regs.r8 as u8, regs.r9 as u32);
    let now = std::time::Instant::now();
    let Ok(mut last) = WEARS_LAST.lock() else {
        return;
    };
    // Never an outfit the game put together itself (kind 3: the wardrobe's, a shop's, a
    // save's). The filter was made for a look of kind 1 asked for 14 times a second without
    // end (after a grenade, 2026-12-02). Answered "done" without the call, the game waits for
    // an outfit that never comes: on 2026-12-05 one such answer in the wardrobe (as Mandy,
    // 22:36:22) was followed by a load that never finished, and the same answer given on
    // purpose in 0.5.6 left the quick menu dead.
    let composed = look[8] & 0xf == 3;
    if let Some((before, when)) = last.as_ref() {
        if !composed && *before == asked && now.duration_since(*when) < WEARS_RUN {
            regs.rax = 1;
            let n = WEARS_SKIPPED.fetch_add(1, Relaxed) + 1;
            if n == 1 || n % 1000 == 0 {
                say(format_args!("{} wears: a repeat of the last request for the same ped was left out ({n} so far)", lead.name));
            }
        }
    }
    *last = Some((asked, now));
}

/// From Protagonist Swap alpha 2.1 and 2.2 (Sweet-Victory). A lead built from a character's own
/// model had no voice, no punches and a red health bar, because the game reads who a ped is from
/// its model's record. So the words of the lead's record that say it are written into the
/// character's record while the lead is built from that model, and the character's own go back
/// when the lead is built otherwise.
/// `+0x174` is who this is (also the key the lead's outfits are filed under), `+0x25c` the
/// fighting style, `+0x1c0` the health bar; the others load safely with them.
const RECORD_IDENTITY: usize = 0x174;
/// The model's 64-bit key in its record.
const RECORD_KEY: usize = 0x60;
/// 0x244 is the group a ped starts in, friend or foe to the others (read in the game 2026-12-16: Petra's
/// is the guards').
/// The last five came with dodging, which failed with any model but hers (tried by ini as Petra and as
/// Mandy, 2026-12-16): `+0x110`, `+0x114` and `+0x118` name her own set, `lucia`; `+0x11c` is
/// `defaultplayer` with the leads and `default` with everyone else; `+0x10c` is not known. Which of
/// them it takes was not looked for: all five together are what was seen to work.
const RECORD_LENT: [usize; 26] = [
    RECORD_IDENTITY, 0x25c, 0x170, 0x17c, 0x1fc, 0x218, 0x228, 0x240, 0x244, 0x19c, 0x1c0, 0x1cc, 0x1d4, 0x1d8, 0x204, 0x208, 0x234, 0x268, 0x26c,
    0x288, 0x294, 0x10c, 0x110, 0x114, 0x118, 0x11c,
];
/// The identity each lead's own record must hold: checked before anything is written.
const LEAD_IDENTITY: [u32; 2] = [0xd058_819f, 0x072b_3ff4];
/// Per lead: the character's record and its own words (offset, word).
type Lent = Option<(usize, Vec<(usize, u32)>)>;
static LENT: Mutex<[Lent; 2]> = Mutex::new([None, None]);

/// The lead is about to be built from the character's own model.
fn body_lend(lead: &Lead) {
    let (own, other) = (lead.record.load(Relaxed), lead.other_record.load(Relaxed));
    if own < 0x1_0000 || other < 0x1_0000 || own == other {
        return;
    }
    let Ok(mut lent) = LENT.lock() else { return };
    if lent[1 - lead.index].as_ref().is_some_and(|l| l.0 == other) {
        return;
    }
    let offs: Vec<usize> = RECORD_LENT.into_iter().chain(settings::lucia_more().filter(|off| lead.index == 0 && !RECORD_LENT.contains(off))).collect();
    // With Mandy's own gestures wanted, that word stays hers (still noted as lent). Currently never.
    let own_gestures = lead.index == 0 && crate::anim::gestures_own();
    // Version 5: every copy for a scene comes here too. What is lent already stays, where it
    // went back and was lent again under the game's other threads.
    if lent[lead.index].as_ref().is_some_and(|(record, words)| {
        *record == other && words.iter().map(|w| w.0).eq(offs.iter().copied()) && offs.iter().all(|off| own_gestures && *off == GESTURES || mem::u32(other + off) == mem::u32(own + off))
    }) {
        return;
    }
    // What this lead lent before goes back first (a load right after a load).
    if let Some((record, words)) = lent[lead.index].take() {
        for (off, word) in words {
            mem::write_u32(record + off, word);
        }
    }
    let identity = mem::u32(own + RECORD_IDENTITY);
    if identity != Some(LEAD_IDENTITY[lead.index]) {
        say(format_args!("{}: body: theirs: nothing lent: the lead's record holds {identity:08x?} (another game build?)", lead.name));
        return;
    }
    let mut kept = Vec::new();
    for off in offs.iter().copied() {
        let (Some(mine), Some(theirs)) = (mem::u32(own + off), mem::u32(other + off)) else { continue };
        if mem::write_u32(other + off, mine) {
            kept.push((off, theirs));
        }
    }
    if let Some((_, theirs)) = kept.iter().find(|w| own_gestures && w.0 == GESTURES) {
        mem::write_u32(other + GESTURES, *theirs);
    }
    say(format_args!(
        "{}: body: theirs: voice, fighting and health: {} of {} words lent to the character's record{}",
        lead.name,
        kept.len(),
        offs.len(),
        if own_gestures { " (the gestures' word left the character's own)" } else { "" }
    ));
    lent[lead.index] = Some((other, kept));
}

/// The record's gestures word, lent with the rest.
const GESTURES: usize = 0x110;

/// Puts Mandy's gestures word (`own`) or Lucia's in her record. Returns before and after if changed.
pub(crate) fn gestures_own(own: bool) -> Option<(u32, u32)> {
    let lent = LENT.lock().ok()?;
    let (record, words) = lent[0].as_ref()?;
    let theirs = words.iter().find(|w| w.0 == GESTURES)?.1;
    let lucias = mem::u32(LEADS[0].record.load(Relaxed) + GESTURES)?;
    let want = if own { theirs } else { lucias };
    let now = mem::u32(record + GESTURES)?;
    (now != want && mem::write_u32(record + GESTURES, want)).then_some((now, want))
}

/// Version 5 (`known`): the game is to take the character's model for Lucia's, or no longer.
fn body_known(lead: &Lead, on: bool) {
    let base = BASE.load(Relaxed);
    // The key as the game compares it: the one in the records themselves.
    let of = |record: usize| mem::u64(record + RECORD_KEY).unwrap_or(0);
    let (own, key) = (of(lead.record.load(Relaxed)), of(lead.other_record.load(Relaxed)));
    let lend = on && settings::lucia_known();
    if lend && (own != settings::LEAD_KEYS[lead.index] || key == 0) {
        say(format_args!("{}: body: theirs: the models' keys are not where they are looked for ({own:#x}, {key:#x}): nothing changed", lead.name));
        return;
    }
    let done = if lend { known::lend(base, lead.index, key) } else { known::give_back(base, lead.index) };
    match done {
        Ok(0) => {}
        Ok(n) if on => say(format_args!("{}: body: theirs: the game takes the character's model for the lead's now ({n} places of its code)", lead.name)),
        Ok(n) => say(format_args!("{}: the game knows the lead by their own model again ({n} places)", lead.name)),
        Err(e) => say(format_args!("{}: body: theirs: the game does not take the character's model for the lead's: {e}", lead.name)),
    }
}

/// Puts the character's own words back into its record.
fn body_give_back(lead: &Lead) {
    body_known(lead, false);
    let Ok(mut lent) = LENT.lock() else { return };
    if let Some((record, words)) = lent[lead.index].take() {
        let done = words.iter().filter(|(off, word)| mem::write_u32(record + off, *word)).count();
        say(format_args!("{}: body: theirs: {done} of {} words are the character's own again", lead.name, words.len()));
    }
}

/// Entry of the routine that builds a ped dressed: `ecx` the model number, `rdx` the appearance.
unsafe extern "C" fn build_entered(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    ready_early();
    let number = (regs.rcx as u32 & NO_MODEL) as usize;
    let Some(lead) = LEADS.iter().find(|l| l.known() && l.number.load(Relaxed) == number) else {
        // Version 16, "body: theirs": a copy of her for a scene is of the character's model too.
        if let Some(lead) = LEADS.iter().find(|l| l.body_theirs() && number != NO_MODEL as usize && l.other_number.load(Relaxed) == number) {
            if lead.as_themselves(regs.rdx) {
                lead.stand_in_files();
                wears_said(lead, "swap places: the story's own character, built as Lucia", regs.rdx, 0, regs.ret);
                if let Ok(mut built) = STAND_IN_BUILT[lead.index].lock() {
                    *built = Some(std::time::Instant::now());
                }
                regs.rdx = lead.own_look.load(Relaxed) as u64;
                return;
            }
            if let Some(now) = lead.theirs_now(regs.rdx) {
                if mem::u32(now as usize + 4) != mem::u32(regs.rdx as usize + 4) {
                    wears_said(lead, "body: theirs: a copy for a scene, built in what she wears now", regs.rdx, 0, regs.ret);
                    regs.rdx = now;
                }
                return;
            }
        }
        // "Swap places": a ped of the character a lead plays as.
        if let Some(lead) = LEADS.iter().find(|l| l.played() && number != NO_MODEL as usize && l.other_number.load(Relaxed) == number) {
            swap_in(lead, regs, "built", 0);
        }
        return;
    };
    let wearing = lead.wearing();
    if !(wearing && lead.body_theirs()) {
        body_give_back(lead);
    }
    if wearing && lead.body_theirs() {
        // "Body: theirs": the model's number is the character's, the look the one picked.
        let (other, look) = (lead.other_number.load(Relaxed) as u64, lead.look.load(Relaxed) as u64);
        lead.body_files();
        body_lend(lead);
        body_known(lead, true);
        wears_said(lead, "body: theirs (experimental): built from the character's own model, in the look picked", regs.rdx, 0, regs.ret);
        regs.rcx = (regs.rcx & !u64::from(NO_MODEL)) | other;
        // Version 15: a copy for a cutscene in the look of Lucia's clothes she wears now.
        lead.settle();
        let current = lead.merge_current.load(Relaxed) as u64;
        if lead.clothes_on() && current != 0 && !lead.merge_stale.load(Relaxed) {
            regs.rdx = current;
        } else if look != 0 {
            regs.rdx = look;
        }
        return;
    }
    let current = lead.merge_current.load(Relaxed) as u64;
    if wearing && current != 0 && lead.clothes_on() && !lead.merge_stale.load(Relaxed) {
        wears_said(lead, "built in the Lucia's-clothes look she wears now (a copy of her, for a cutscene)", regs.rdx, 0, regs.ret);
        regs.rdx = current;
        return;
    }
    // With the mod off too: a look made on her own body is never given to a ped being built (`worn`).
    lead.merge_hold.store(current == 0 || !wearing, Relaxed);
    let worn = lead.worn(regs.rdx);
    lead.merge_hold.store(false, Relaxed);
    if let Some(look) = worn {
        lead.files_this_session(look);
        wears_said(lead, if wearing { "built in the other look" } else { "built in their own default look" }, regs.rdx, 0, regs.ret);
        regs.rdx = look;
    }
}

/// Entry of the make-the-player routine (a session starts): the looks' files are asked for anew.
unsafe extern "C" fn create_entered(_regs: *mut Regs) {
    if IN_TICK.load(Relaxed) {
        return;
    }
    // Who the two are changes here; the every-frame hook has nothing to do about it.
    settings::session_starts();
    // A new load: its save is mended and no scene's dirt is kept.
    crate::states::session_starts();
    crate::fitness::session_starts();
    for s in &SCENE {
        if let Ok(mut s) = s.lock() {
            s.clear();
        }
    }
    PERSON_TOLD.store(0, Relaxed);
    MONITOR_TOLD.store(0, Relaxed);
    for lead in &LEADS {
        if let Ok(mut seen) = lead.seen.lock() {
            let key = settings::character(lead.index).key;
            *seen = Some((key, settings::look(lead.index), settings::restore() || key == 0));
        }
    }
    for lead in &LEADS {
        // Asked for at once, and again when the lead's ped is built (`files_this_session`):
        // the game puts the save's outfit together from what is loaded by then.
        if lead.wearing() {
            ask_files(lead.number.load(Relaxed) as u32, lead.look.load(Relaxed));
            say(format_args!("{} wears: a session starts: the look's files are asked for", lead.name));
        } else if settings::swapped(lead.index) && lead.known() && lead.own_look.load(Relaxed) != 0 {
            // A lead who is themselves again after playing as someone else: their own look's
            // files, asked for as early as a worn look's are, so that the game has them when it
            // puts the save's outfit together.
            ask_files(lead.number.load(Relaxed) as u32, lead.own_look.load(Relaxed));
            say(format_args!("{} is themselves again: a session starts: their own look's files are asked for", lead.name));
        }
        lead.loaded.store(false, Relaxed);
        // Lucia's clothes: the made look went with the session before too.
        if !lead.merge_stale.load(Relaxed) {
            let_go(lead.index, 0, true);
            if let Ok(mut a) = AHEAD[lead.index].lock() {
                a.clear();
            }
            if let Ok(mut s) = SCENE_ASKED[lead.index].lock() {
                s.clear();
            }
            if let Ok(mut redo) = lead.merge_redo.lock() {
                *redo = None;
            }
        }
        lead.merge_stale.store(true, Relaxed);
        lead.merge_current.store(0, Relaxed);
        // Their states go with all the others of the session before (`compose`).
        for of in [&PENDING[lead.index], &SAME_SEEN[lead.index]] {
            if let Ok(mut p) = of.lock() {
                *p = None;
            }
        }
        if let Ok(mut retired) = RETIRED[lead.index].lock() {
            retired.clear();
        }
        if let Ok(mut left) = LEFT[lead.index].lock() {
            left.clear();
        }
        let picked = lead.wearing_pieces.lock().map(|p| lead.garments(&p)).unwrap_or_default();
        if let Ok(mut e) = lead.event.lock() {
            e.starts(picked);
        }
        // "Swap places": the lead's own look for the character's model, asked for at once too.
        lead.stand_in_asked.store(false, Relaxed);
        lead.body_asked.store(false, Relaxed);
        if lead.body_theirs() {
            lead.body_files();
        }
        if lead.played() || lead.stands_in() {
            lead.stand_in_files();
        }
    }
    if let Ok(mut last) = WEARS_LAST.lock() {
        *last = None;
    }
    if let Ok(mut last) = LAST_ASKED.lock() {
        *last = None;
    }
    with_reset(|r| r.here = None);
    if let Ok(mut last) = SHOWN_LAST.lock() {
        *last = None;
    }
    if let (Ok(mut left), Ok(mut last)) = (SHOWN_LEFT.lock(), BESIDE_LAST.lock()) {
        (*left, *last) = (None, None);
    }
    for lead in 0..settings::LEADS {
        if let Ok(all) = STAND_INS[lead].lock() {
            Mirrored(all, lead).clear();
        }
        if let Ok(mut built) = STAND_IN_BUILT[lead].lock() {
            *built = None;
        }
    }
    if let Ok(mut seen) = PIECES_SEEN.lock() {
        seen.clear();
    }
    if let Ok(mut said) = GUARDED.lock() {
        said.clear();
    }
}

/// Every frame, on the game's script thread, from VISE: what the player waits for. The mod's own hook
/// (`tick`) runs only every 2 to 5 seconds (read in the log of 2026-12-18): make-up picked at the
/// mirror was seen that much after its files were in, and a reset that much after its press.
pub fn frame() {
    let ready = |lead: &Lead| {
        let waits = lead.merge_redo.try_lock().ok().and_then(|r| r.map(|r| r.0));
        waits.is_some_and(|look| (lead.body_theirs() || lead.is_way_back(look)) && look_loaded(look))
    };
    let due = BASE.load(Relaxed) != 0 && LEADS[0].known() && local_player() >= 0x1_0000;
    if !due || !(settings::reset_waits() || LEADS.iter().any(ready)) || IN_TICK.swap(true, Relaxed) {
        return;
    }
    for lead in LEADS.iter().filter(|l| ready(l)) {
        let look = lead.merge_redo.lock().ok().and_then(|mut r| r.take()).map(|r| r.0);
        if let Some(look) = look {
            put_again(lead, look);
        }
    }
    let (hair, outfit) = settings::take_reset();
    if hair || outfit {
        LEADS[0].reset(hair, outfit);
    }
    IN_TICK.store(false, Relaxed);
}

/// A look made here, put on again now that its files are in, while it is still the one worn: on the
/// ped shown in the salon or at the mirror, if it was for that one, and on the lead.
fn put_again(lead: &Lead, look: usize) {
    if lead.merge_current.load(Relaxed) != look {
        return;
    }
    if !lead.wearing() {
        if lead.is_way_back(look) {
            lead.dress_her(look, "her clothes on her own body, again");
        }
        return;
    }
    let player = local_player();
    // While the files are not in, the ped shown keeps its turn.
    let loaded = look_loaded(look);
    let shown = SHOWN_LAST.lock().ok().and_then(|mut l| shown_turn(&mut l, look, loaded, player));
    if loaded {
        if let Some((_, ped, since, _)) = shown.filter(|l| l.2.elapsed() < SHOWN_MOST) {
            say(format_args!("  shown {} ms after it was asked for", since.elapsed().as_millis()));
            lead.dress_shown(look, ped);
        }
    }
    if shown.is_some_and(|l| only_shown(l.1, l.3, player)) {
        if loaded {
            say(format_args!("  only looked at: the player keeps what she has on"));
        }
        return;
    }
    lead.dress_her(look, "the Lucia's-clothes look, again (its files loaded by now)");
}

/// Whether a delayed look stays due when `ours` is asked for: only the same one, for the ped shown.
fn still_due(due: Option<usize>, ours: usize, beside: bool) -> bool {
    beside && due == Some(ours)
}

/// What `put_again` takes of `SHOWN_LAST` for `look`. Without the files in, it is kept for the
/// next try.
fn shown_turn(last: &mut Option<ShownLast>, look: usize, loaded: bool, player: u64) -> Option<ShownLast> {
    let this = (*last).filter(|l| l.0 == look);
    if loaded || this.is_none() {
        *last = this.filter(|l| only_shown(l.1, l.3, player));
    }
    this
}

/// Before the game's every-frame removal of peds, on its own thread: acts on a change of a
/// lead's character or look, or of the mod on/off.
unsafe extern "C" fn tick(_regs: *mut Regs) {
    if TICKS.fetch_add(1, Relaxed) == 0 {
        say(format_args!("the every-frame hook runs"));
    }
    if IN_TICK.swap(true, Relaxed) {
        return;
    }
    for lead in &LEADS {
        make_ahead(lead);
        // A Lucia's-clothes look, put on again while it is still the one she wears.
        let due = lead.merge_redo.lock().ok().and_then(|mut r| match *r {
            // Version 21: on the character's own model, in the first frame its files are in.
            Some((look, _, _)) if (lead.body_theirs() || lead.is_way_back(look)) && look_loaded(look) => {
                *r = None;
                Some(look)
            }
            // On Lucia's own model too, and once more a second later, as a last try.
            Some((look, _, left)) if left > 1 && lead.makes_ahead() && look_loaded(look) => {
                *r = Some((look, std::time::Instant::now() + std::time::Duration::from_millis(1000), 1));
                Some(look)
            }
            Some((look, at, left)) if std::time::Instant::now() >= at => {
                // Version 8: every 0.3 s for the first nine tries (the files are often in within a
                // second or two, seen 2026-12-14), then every 2.5 s as before.
                let next = if left > 4 { 300 } else { 2500 };
                *r = (left > 1).then(|| (look, at + std::time::Duration::from_millis(next), left - 1));
                Some(look)
            }
            _ => None,
        });
        if let Some(look) = due {
            put_again(lead, look);
        }
        let key = settings::character(lead.index).key;
        let now = (key, settings::look(lead.index), settings::restore() || key == 0);
        let before = {
            let Ok(mut seen) = lead.seen.lock() else { continue };
            seen.replace(now)
        };
        // What the run started with is no change.
        let Some(before) = before else { continue };
        if before == now {
            continue;
        }
        let who = settings::character(lead.index).name;
        if now.2 {
            if !before.2 {
                say(format_args!("{} is now as the game has them ({})", lead.name, if settings::restore() { "the mod is OFF" } else { "no character chosen" }));
                lead.take_off();
            }
        } else {
            say(format_args!("{} now plays as {who}, look {}", lead.name, now.1));
            if before.2 && lead.index == 0 {
                lead.forget_way_back();
            }
            if lead.wearing() {
                lead.put_on();
            } else {
                // The character cannot be worn: not left in the one before.
                lead.take_off();
            }
        }
    }
    if settings::restore() {
        tell_person();
    }
    LEADS.iter().for_each(Lead::menu);
    let (hair, outfit) = settings::take_reset();
    if hair || outfit {
        LEADS[0].reset(hair, outfit);
    }
    let taken = crate::states::taken();
    if !taken.is_empty() {
        LEADS[0].mended(&taken);
    }
    crate::called::frame(false);
    crate::letters::frame();
    IN_TICK.store(false, Relaxed);
}

/// Places the hooks, all at once with the game's other threads held.
pub fn install(base: usize) -> Result<(), String> {
    BASE.store(base, Relaxed);
    if !slots::install(base) {
        say(format_args!("the game's lookup of a piece is not as expected: only Mandy's body is known"));
    }
    let mut patches: Vec<Patch> = vec![
        hook::hook_entry(base + APPLY_OUTFIT, &APPLY_OUTFIT_PROLOGUE, outfit_entered, "dress hook")?,
        hook::hook_entry(base + BUILD_PED, &BUILD_PED_PROLOGUE, build_entered, "build hook")?,
        // The call site is checked against the routine's address, so it is made before the
        // entry above is written (the call's bytes do not change).
        hook::redirect_call(base + WRAPPER_DRESS_SITE, base + APPLY_OUTFIT, dress_called, true, "repeat filter")?,
        hook::hook_entry(base + CREATE_PLAYER, &CREATE_PLAYER_PROLOGUE, create_entered, "session hook")?,
        hook::redirect_call(base + EVERY_FRAME_SITE, base + EVERY_FRAME_TARGET, tick, false, "every-frame hook")?,
    ];
    for (site, before, what) in SCENE_LOOK_SITES {
        patches.push(hook::redirect_call(base + site, base + SCENE_LOOK_OF, before, false, what)?);
    }
    for (site, before, what) in SCENE_PARTS_SITES {
        patches.push(hook::redirect_call(base + site, base + SCENE_PARTS_OF, before, false, what)?);
    }
    patches.push(hook::hook_entry(base + SCENE_READY, &SCENE_READY_PROLOGUE, scene_ready, "scene outfit made ready")?);
    hook::write_live(&patches)?;
    say(format_args!("{} hooks placed (dress, build, repeat filter, session, every frame)", patches.len()));
    crate::called::install(base);
    known::install(base);
    crate::letters::install(base);
    crate::mirror::install(base);
    crate::states::install(base);
    Ok(())
}

/// Whether the bytes at every hook's place are as this game build has them (the runtime may
/// still be setting the code up right after the image appears).
pub fn code_ready(base: usize) -> bool {
    let check = |rva: usize, bytes: &[u8]| {
        let mut b = vec![0u8; bytes.len()];
        mem::bytes(base + rva, &mut b) && b == bytes
    };
    let call = |site: usize, target: usize| {
        let mut b = [0u8; 5];
        mem::bytes(base + site, &mut b) && hook::is_call_to(&b, base + site, base + target)
    };
    check(SCENE_READY, &SCENE_READY_PROLOGUE)
        && check(APPLY_OUTFIT, &APPLY_OUTFIT_PROLOGUE)
        && check(BUILD_PED, &BUILD_PED_PROLOGUE)
        && check(CREATE_PLAYER, &CREATE_PLAYER_PROLOGUE)
        && SCENE_LOOK_SITES.iter().all(|s| call(s.0, SCENE_LOOK_OF))
        && SCENE_PARTS_SITES.iter().all(|s| call(s.0, SCENE_PARTS_OF))
        && call(WRAPPER_DRESS_SITE, APPLY_OUTFIT)
        && call(EVERY_FRAME_SITE, EVERY_FRAME_TARGET)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(list: &[u32]) -> Pieces {
        list.iter().map(|c| (*c, 0x44e2_1c90)).collect()
    }

    /// Reset Outfit keeps the exercise piece of the outfit asked for, once, at the end.
    #[test]
    fn reset_outfit_keeps_her_training() {
        let own = of(&[0x806b_7d17, 0x2d33_8191, 0x4f8b_73eb, 0x9a93_3fc0]);
        let asked = of(&[0x492e_ee75, 0x07d2_7af3, 0x9d40_f390, 0x4f23_a9d1, 0x1234_5678, 0x0493_f95d]);
        assert_eq!(with_training(&own, &asked), of(&[0x806b_7d17, 0x2d33_8191, 0x4f8b_73eb, 0x9a93_3fc0, 0x4f23_a9d1, 0x0493_f95d]));
        // None in the outfit, or already there.
        assert_eq!(with_training(&own, &of(&[0x492e_ee75, 0x9d40_f390])), own);
        let trained = of(&[0x806b_7d17, 0x60b2_aa8f]);
        assert_eq!(with_training(&trained, &of(&[0x60b2_aa8f])), trained);
        // Exercise pieces are no state of the game's.
        assert!(!crate::states::is_state(0x4f23_a9d1) && !crate::states::is_state(0x0493_f95d));
    }

    /// Exercise pieces are never learned as another skin or left out.
    #[test]
    fn training_is_no_other_skin() {
        let training = [0xe321_3548, 0xd3dd_051d, 0x595d_fcfc, 0x7a9c_f563, 0x4f23_a9d1, 0x4eec_8703, 0x60b2_aa8f, 0x0493_f95d, 0x22a1_5897, 0x29a6_278b];
        if let Ok(mut l) = ALT_LEARNED.lock() {
            l.get_or_insert_with(Vec::new).extend([0x60b2_aa8f, 0x7e57_00ff]);
        }
        assert!(training.iter().all(|t| !lucia_alt(*t)));
        assert!(lucia_alt(0x7e57_00ff));
        let mut pieces = of(&[0x07d2_7af3, 0x492e_ee75, 0x9d40_f390, 0x7e57_0001, 0x7e57_0002, 0x7e57_0003, 0x7e57_0004]);
        pieces.extend(of(&training));
        learn_alt(&pieces, &[]);
        let learned = ALT_LEARNED.lock().unwrap().clone().unwrap();
        assert!([0x7e57_0001, 0x7e57_0002, 0x7e57_0003, 0x7e57_0004].iter().all(|c| learned.contains(c)));
        assert!(training.iter().all(|t| !lucia_alt(*t)));
        let few = of(&[0x07d2_7af3, 0x492e_ee75, 0x7e57_0011, 0x7e57_0012, 0x7e57_0013, 0xe321_3548, 0x22a1_5897]);
        learn_alt(&few, &[]);
        assert!(!lucia_alt(0x7e57_0011));
    }

    /// A stand-in gives Mandy's hairstyle; a reset removes it.
    #[test]
    fn her_other_hairstyles() {
        let mandy = of(&[0x806b_7d17, 0x4f8b_73eb]);
        let salon = |hair: u32| of(&[0x492e_ee75, hair]);
        let none = |_: u32| false;
        assert_eq!(salon_style(&salon(0x0c51_7518), &mandy, none), of(&[0xf7d5_f3de]));
        assert_eq!(salon_style(&salon(0xf95f_2035), &mandy, none), of(&[0x87d0_59e0]));
        assert_eq!(salon_style(&salon(0x1a13_788b), &mandy, none), of(&[0xa039_49f3]));
        assert_eq!(salon_style(&salon(0xf2dd_4d8d), &mandy, none), of(&[0x8833_040c]));
        assert!(salon_style(&salon(crate::mirror::OURS), &mandy, none).is_empty());
        // Reset Hair removes it.
        assert!(salon_style(&salon(0x0c51_7518), &mandy, |c| c == 0x0c51_7518).is_empty());
        assert_eq!(salon_style(&salon(0x0c51_7518), &mandy, |c| c == 0xf7d5_f3de), of(&[0xf7d5_f3de]));
        // A game hairstyle: unchanged.
        assert_eq!(salon_style(&salon(0x1d01_3211), &mandy, none), of(&[0x1d01_3211]));
    }

    /// 1.3.5: "Mandy Default" looked at stays on the ped shown; all else is as before.
    #[test]
    fn a_hairstyle_only_looked_at() {
        let (player, shown) = (0x2_6268_86c0, 0x2_6269_46c0);
        assert!(only_shown(shown, true, player));
        assert!(!only_shown(shown, false, player));
        assert!(!only_shown(player, true, player));
    }

    /// Mandy's look read while her model was not loaded is read again when she is picked.
    /// One lent twice would go back as Lucia's: the second time hers is what is found there.
    /// 1.3.3 (test b): the resets' lists keep what is new, never 0, and their last ones.
    #[test]
    fn the_reset_lists() {
        let mut list = vec![1, 2];
        keep_last(&mut list, [2, 0, 3]);
        assert_eq!(list, vec![1, 2, 3]);
        keep_last(&mut list, 10..10 + RESET_MOST as u32);
        assert_eq!(list.len(), RESET_MOST);
        assert_eq!(list[0], 10);
        assert_eq!(*list.last().unwrap(), 9 + RESET_MOST as u32);
        // No reset yet: the keys are as before; each reset gives other ones.
        assert_eq!(reset_salt(0), 0);
        assert_ne!(reset_salt(1), 0);
        assert_ne!(reset_salt(1), reset_salt(2));
    }

    /// 1.3.3 (test d), as played on 2026-12-18: hair 7 reset in the save that asks for outfit 100.
    #[test]
    fn a_reset_is_not_for_ever() {
        let mut r = Reset::new();
        assert!(r.asked(100, &[7, 1]).is_empty() && r.here.is_none());
        (r.hair, r.outfit, r.saves, r.again) = (vec![7], vec![100], vec![100], vec![100]);
        (r.here, r.count) = (Some(true), 1);
        // Loaded again: still left out. Another outfit on record with it is remembered as this save's.
        r.here = None;
        assert!(r.asked(100, &[7, 1]).is_empty() && r.on());
        assert!(r.asked(101, &[7, 2]).is_empty() && r.saves == vec![100, 101]);
        // Another save with the same hair: not touched.
        r.here = None;
        assert!(r.asked(200, &[7, 3]).is_empty() && !r.on());
        // Back in the first one, only looked at in the salon and another one taken: still left out.
        r.here = None;
        assert!(r.asked(101, &[7, 2]).is_empty() && r.on());
        r.shown = true;
        assert!(!r.on() && r.asked(102, &[7, 2]).is_empty() && r.asked(103, &[8, 2]).is_empty());
        r.shown = false;
        assert!(r.asked(103, &[8, 2]).is_empty() && r.on() && r.hair == vec![7]);
        // Picked there and put on her: hers again, and so is the outfit.
        r.shown = true;
        r.asked(102, &[7, 2]);
        r.shown = false;
        assert_eq!(r.asked(102, &[7, 2]), vec![7]);
        assert!(r.hair.is_empty() && r.count == 2);
        r.shown = true;
        r.asked(100, &[9]);
        r.shown = false;
        assert_eq!(r.asked(100, &[9]), vec![100]);
        assert!(r.outfit.is_empty());
    }

    #[test]
    fn each_word_is_lent_once() {
        let all: Vec<usize> = RECORD_LENT.into_iter().chain(settings::MORE.into_iter().filter(|off| !RECORD_LENT.contains(off))).collect();
        let mut once = all.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), all.len());
        assert_eq!(all.len(), 27);
        // Her files are found by these two, and the third is the size she bumps into things with.
        assert!([RECORD_KEY, RECORD_WARDROBE, 0x22c].iter().all(|off| !all.contains(off)));
    }

    #[test]
    fn an_empty_read_is_not_kept() {
        let mandy = (0xefe7_506b, 0xd7c0_cdff);
        assert_eq!(kept(&[(mandy, Some(Vec::new()))], mandy), None);
        assert_eq!(kept(&[], mandy), None);
        assert_eq!(kept(&[(mandy, Some(of(&[0xda41_b1ae])))], mandy), Some(Some(of(&[0xda41_b1ae]))));
        assert_eq!(kept(&[(mandy, None)], mandy), None);
    }

    /// A save made as Mandy, loaded with another partner: Mandy's body is left out, the story's
    /// clothes stay; an outfit on the partner's own body, or on Lucia's, is nobody else's.
    #[test]
    fn another_partners_body() {
        let shared = 0x72c8_3830;
        let hair = 0x7733_f39e;
        let jeans = LUCIA_DAILY[1].0;
        let mut looks = vec![of(&MANDY_BODY), of(&MANDY_BODY)];
        looks[0].push((0x9a93_3fc0, 0x44e2_1c90));
        let worn = of(&[shared, 0x614a_8cef, 0xce4d_ee0e, 0xb6eb_5ca8]);
        let mut save = of(&MANDY_BODY);
        save.retain(|p| p.0 != hair);
        save.extend(of(&[jeans, 0x9a93_3fc0]));
        let person = strangers(&save, &looks, &worn).unwrap();
        // (Two of them are in Lucia's face too, left out with it.)
        save.retain(|p| !person.contains(&p.0) && !LUCIA_FACE.contains(&p.0) || p.0 == shared);
        assert_eq!(save.iter().map(|p| p.0).collect::<Vec<_>>(), [shared, jeans]);
        assert!(strangers(&of(&[shared, 0x614a_8cef, 0xce4d_ee0e, jeans]), &looks, &worn).is_none());
        assert!(strangers(&of(&LUCIA_BODY), &looks, &worn).is_none());
        assert!(strangers(&save, &[], &worn).is_none());
    }

    /// 1.3.5: the everyday clothes bring no ankle monitor; one the game's outfit has stays, once.
    #[test]
    fn the_ankle_monitor_is_not_put_back() {
        let worn = of(&MANDY_BODY);
        let with = |p: &[(u32, u32)]| everyday(p, &worn).iter().filter(|p| p.0 == ANKLE_MONITOR).count();
        let mut own = of(&MANDY_BODY);
        assert_eq!(with(&own), 0);
        assert_eq!(everyday(&own, &worn).len(), LUCIA_DAILY.len());
        own.push((ANKLE_MONITOR, 0x44e2_1c90));
        assert_eq!(with(&own), 1);
        // `ankle_monitor = off`.
        let jeans = LUCIA_DAILY[1];
        assert_eq!(without_monitor(vec![(ANKLE_MONITOR, 0xa087_2cbe), jeans]), [jeans]);
        assert_eq!(without_monitor(vec![(ANKLE_MONITOR, 0x44e2_1c90)]).len(), 1);
        // By the story: the first stage, a later one, and one that is not known.
        let count = |p: Pieces| p.iter().filter(|p| p.0 == ANKLE_MONITOR).count();
        let daily = LUCIA_DAILY.to_vec();
        let had: Pieces = daily.iter().copied().chain([(ANKLE_MONITOR, 0xa087_2cbe)]).collect();
        assert_eq!((count(as_the_story(daily.clone(), true, Some(true))), count(as_the_story(had.clone(), true, Some(true)))), (1, 1));
        // A scene's own outfit without it stays so.
        assert_eq!(as_the_story(daily.clone(), false, Some(true)), daily);
        assert_eq!(as_the_story(had.clone(), false, Some(false)), daily);
        assert_eq!(as_the_story(had.clone(), false, None), had);
    }

    /// 1.3.5 (issue #10): a save made as Mandy, with the mod off.
    #[test]
    fn lucia_has_her_body_again() {
        let mut own = of(&LUCIA_BODY);
        own.extend(of(&LUCIA_SKIN));
        own.extend(of(&[0x4653_283c]));
        let clothes = of(&[0x843b_3916, 0xc3a0_87dc, 0x5d85_91e7, 0x6539_db49]);
        // Mandy's person with the clothes; the same with a part of Lucia's body, from a scene.
        let mut save = of(&MANDY_BODY);
        save.extend(clothes.iter().copied());
        let mut both = save.clone();
        both.extend(of(&LUCIA_BODY[..2]));
        assert!(mandys_person(&save) && mandys_person(&both) && !mandys_person(&own));
        for outfit in [&save, &both] {
            let made = on_her_body(outfit, &own).unwrap();
            assert!(!mandys_person(&made) && lucias_body(&made));
            assert!(clothes.iter().all(|c| made.contains(c)));
            assert!(!made.iter().any(|p| p.0 == 0x4653_283c));
            assert_eq!(made.len(), LUCIA_BODY.len() + LUCIA_SKIN.len() + clothes.len());
        }
        // Her body not known, or hardly anything worn: her default look, as before.
        assert!(on_her_body(&save, &clothes).is_none());
        assert!(on_her_body(&of(&MANDY_BODY), &own).is_none());
        // In Mandy's own clothes: Lucia's everyday ones.
        let hers = of(&[0xec48_7e52, 0x9a93_3fc0, 0xbcb9_eef9, 0x4c86_26cc, 0xe043_fc8f]);
        let mut attire = of(&MANDY_BODY);
        attire.extend(hers.iter().copied());
        assert!(mandys_attire(&attire) && !mandys_attire(&save) && !mandys_attire(&both));
        let made = on_her_body(&attire, &own).unwrap();
        assert!(LUCIA_DAILY.iter().all(|c| made.contains(c)) && !hers.iter().any(|c| made.contains(c)));
        // Few clothes, most in no table: kept (filed fe26b72f and the like, 2026-12-19).
        let few = of(&[0x9d40_0001, 0x9d40_0002]);
        let mut scene = of(&MANDY_BODY);
        scene.extend(few.iter().copied());
        assert!(few.iter().all(|c| on_her_body(&scene, &own).unwrap().contains(c)));
    }

    /// Mandy's lipstick stays with Lucia's clothes unless a make-up has lips.
    #[test]
    fn her_lipstick_stays_with_lucias_clothes() {
        let mut worn = of(&MANDY_BODY);
        worn.extend(of(&[0x4f8b_73eb, 0x4ede_6da6, 0x5821_a41a, MANDY_LIPSTICK, 0x9a93_3fc0, 0xec48_7e52]));
        let base: Pieces = worn.iter().filter(|p| !zrox::is_wearable(p.0) && mandys(p.0)).copied().collect();
        assert_eq!(base.len(), worn.len() - 2);
        let clothes = of(&[0x4653_283c, 0x5d85_91e7]);
        let count = |all: &Pieces, c: u32| all.iter().filter(|p| p.0 == c).count();
        let make = |makeup: &[u32]| {
            let asked: Pieces = base.iter().chain(&clothes).copied().chain(of(makeup)).collect();
            let all = put_together(&base, &[], &salon_style(&asked, &worn, |_| false), &clothes, true);
            assert!([0x4ede_6da6, 0x5821_a41a, 0x8ee4_1e40].iter().all(|c| count(&all, *c) == 1));
            all
        };
        for hers in [&[][..], &[crate::mirror::MAKEUP], &[0xdd9c_f41b]] {
            assert_eq!(count(&make(hers), MANDY_LIPSTICK), 1, "{hers:08x?}");
        }
        assert!(same_pieces(&make(&[]), &[base.clone(), clothes.clone()].concat()));
        for makeup in [0xcd31_8bac, 0xf40e_f51f] {
            let all = make(&[makeup]);
            assert_eq!((count(&all, MANDY_LIPSTICK), count(&all, makeup)), (0, 1));
        }
        // Reset Hair leaves the make-up out.
        let asked = [base.clone(), of(&[0xcd31_8bac]), clothes.clone()].concat();
        let reset = salon_style(&asked, &worn, |c| c == 0xcd31_8bac);
        assert_eq!(count(&put_together(&base, &[], &reset, &clothes, true), MANDY_LIPSTICK), 1);
        // A story outfit's own lipstick wins.
        let story = put_together(&base, &[], &of(&[0x9880_cfa1, 0xf113_08d5]), &clothes, true);
        assert_eq!((count(&story, MANDY_LIPSTICK), count(&story, 0xf113_08d5)), (0, 1));
        // Another of her looks: not carried over.
        let other: Pieces = base.iter().filter(|p| p.0 != MANDY_LIPSTICK).copied().collect();
        assert_eq!(count(&put_together(&other, &[], &of(&[MANDY_LIPSTICK]), &clothes, true), MANDY_LIPSTICK), 0);
    }

    /// Her lipstick is make-up, not a state, garment or story piece.
    #[test]
    fn her_lipstick_is_not_lucias() {
        let garment = 0x4653_283c;
        assert_eq!(style::part(MANDY_LIPSTICK), Some(style::Part::Lipstick));
        assert!(!crate::states::known_state(MANDY_LIPSTICK) && !zrox::is_wearable(MANDY_LIPSTICK));
        assert!(!story_piece(MANDY_LIPSTICK, &[]) && !story_piece(MANDY_LIPSTICK, &of(&MANDY_CLOTHES)));
        assert_eq!(everyday(&of(&[MANDY_LIPSTICK, garment]), &[]), LUCIA_DAILY.to_vec());
        let live = of(&[0x21bb_b052, 0xb4b6_6455]);
        let is = crate::states::known_state;
        let all = crate::states::with_live_state(&of(&[MANDY_LIPSTICK, garment]), &live, &[], is);
        assert_eq!(all, [of(&[MANDY_LIPSTICK, garment]), live].concat());
        // With the mod off, Lucia on her own body has none of it.
        let own = [of(&LUCIA_BODY), of(&LUCIA_SKIN)].concat();
        let hers = [0xec48_7e52, 0x9a93_3fc0, 0xbcb9_eef9, 0x4c86_26cc, 0xe043_fc8f];
        for clothes in [&[garment, 0x5d85_91e7][..], &hers] {
            let save = [of(&MANDY_BODY), of(&[MANDY_LIPSTICK, 0x4ede_6da6, 0x5821_a41a]), of(clothes)].concat();
            let made = on_her_body(&save, &own).unwrap();
            assert!(lucias_body(&made) && made.iter().all(|p| style::part(p.0).is_none() || own.contains(p)), "{made:08x?}");
        }
        // Another partner: it is known as hers and left out.
        for c in crate::roster::ALL.iter().filter(|c| c.2 != crate::roster::MANDY) {
            assert!(crate::roster::anothers(c.2, MANDY_LIPSTICK), "{}", c.0);
        }
    }

    /// Other partners' lists are unchanged.
    #[test]
    fn the_others_lipsticks_are_as_before() {
        let clothes = of(&[0x4653_283c]);
        for p in &crate::people::ALL {
            let base = of(p.own);
            for style in [of(&[]), of(&[0xcd31_8bac]), of(&[0x1d01_3211, 0xf40e_f51f]), of(&[0xf113_08d5])] {
                let (person, rest): (Pieces, Pieces) = base.iter().copied().partition(|p| zrox::is_identity(p.0));
                let before: Pieces = rest.iter().chain(person.iter()).filter(|p| !style::gives_way(p.0, &style)).chain(style.iter()).chain(clothes.iter()).copied().collect();
                assert_eq!(put_together(&base, &[], &style, &clothes, false), before, "{}", p.id);
            }
        }
    }

    fn composed(state: u32, id: u32, filed: u32) -> Composed {
        let mut bytes = Box::new([0; 16]);
        bytes[..4].copy_from_slice(&id.to_le_bytes());
        bytes[4..8].copy_from_slice(&filed.to_le_bytes());
        bytes[8] = 3;
        Composed { state, bytes }
    }

    /// Only a look with the game's content under another id is not given to the game.
    #[test]
    fn which_look_is_the_games() {
        assert!(composed(1, 5, 10).is_the_games(101, 10));
        assert!(!composed(1, 101, 10).is_the_games(101, 10));
        assert!(!composed(1, 5, 10).is_the_games(101, 11));
        assert!(!composed(1, 5, 0).is_the_games(101, 0));
    }

    /// 200 outfits looked at, each with a copy of her: no more than three states are kept. Then a copy in
    /// an earlier one is given what she wears now, made ours once. (One test: the lists are shared.)
    #[test]
    fn looking_at_outfits_keeps_no_states() {
        let lead = Lead::new(0, "Lucia", LUCIA_KEY);
        let left = |i: u32| (of(&[i]), i + 1000, (i, i + 1000, 1), Some(composed(i, i + 5000, i + 1000)));
        let mut states: Vec<u32> = Vec::new();
        for i in 1..=200u32 {
            let back = given_back(&mut RETIRED[0].lock().unwrap());
            states.retain(|s| !back.contains(s));
            states.push(i);
            LEFT[0].lock().unwrap().insert(i + 1000);
            lead.leave(Some(left(i)));
            assert!(states.len() <= 3 && states.contains(&i));
            let copy = [i + 100, i + 1000, 3];
            assert_eq!(lead.theirs_now(copy.as_ptr() as u64), Some(copy.as_ptr() as u64));
        }
        assert!(lead.merge_made.lock().unwrap().is_empty());
        let earlier = [101u32, 1001, 3];
        let now = lead.theirs_now(earlier.as_ptr() as u64).unwrap() as usize;
        assert_eq!(mem::u32(now + 4), Some(1200));
        assert_eq!(lead.theirs_now(earlier.as_ptr() as u64), Some(now as u64));
        assert_eq!(lead.same_content(1200, false), Some(now));
        assert_eq!(lead.merge_made.lock().unwrap().len(), 1);
        // Given to the game: its state is never given back.
        lead.leave(None);
        assert!(!RETIRED[0].lock().unwrap().contains(&200));
        let other = [7u32, 77, 3];
        assert_eq!(lead.theirs_now(other.as_ptr() as u64), None);
    }

    /// State 4 was given back as one of the oldest: its number is another look's by the next time.
    #[test]
    fn a_state_given_back_is_forgotten() {
        let retired = Mutex::new(vec![4, 9]);
        still_ours(&retired, &[7, 8, 9]);
        assert_eq!(*retired.lock().unwrap(), [9]);
    }

    /// On Mandy's own model only an outfit she has worn is used again, for the same pieces in order.
    #[test]
    fn which_outfit_is_used_again() {
        let lead = Lead::new(0, "Lucia", LUCIA_KEY);
        lead.other.store(crate::roster::MANDY, Relaxed);
        lead.status.store(READY, Relaxed);
        lead.other_number.store(3853, Relaxed);
        assert!(lead.body_theirs());
        let pieces: Pieces = vec![(11, 1), (12, 2)];
        // Made ahead for a scene, not worn yet.
        lead.merge_content.lock().unwrap().push((pieces.clone(), 101));
        assert_eq!(lead.made_before(&pieces, true), None);
        lead.merge_content.lock().unwrap().push((pieces.clone(), 102));
        lead.merge_made.lock().unwrap().push(((1, 2, 3), 102));
        assert_eq!(lead.made_before(&pieces, true), Some(102));
        assert_eq!(lead.made_before(&pieces, false), None);
        assert_eq!(lead.made_before(&[(12, 2), (11, 1)], true), None);
        assert_eq!(lead.made_before(&[(11, 1), (12, 3)], true), None);
        lead.merge_stale.store(true, Relaxed);
        assert_eq!(lead.made_before(&pieces, true), None);
    }

    /// 1.3.3: what the game put together is compared as a set of pieces, not in order.
    #[test]
    fn the_same_pieces_in_any_order() {
        let a = of(&[0x9342_c964, 0xe0a5_3c0f, 0x843b_3916]);
        let b = of(&[0x843b_3916, 0x9342_c964, 0xe0a5_3c0f]);
        assert!(same_pieces(&a, &b));
        assert!(same_pieces(&a, &[b.clone(), of(&[0x843b_3916])].concat()));
        assert!(!same_pieces(&a, &b[..2]));
        assert!(!same_pieces(&a, &[(0x9342_c964, 0x44e2_1c90), (0xe0a5_3c0f, 0x44e2_1c90), (0x843b_3916, 0x1e2f_0834)]));
        assert!(!same_pieces(&[], &[]));
    }

    /// 1.3.3: the salon's outfit on Mandy's body stays; one with Lucia's body or skin, or without
    /// Mandy's body, does not.
    #[test]
    fn which_outfit_of_the_game_stays() {
        let base = of(&MANDY_BODY);
        let clothes = of(&[0xe0a5_3c0f, 0xca1f_c812, 0x843b_3916]);
        let none = |_: u32| false;
        // Lucia's clothes on Mandy's body, a new hair and the salon's dark brown (one of Lucia's
        // face pieces too) in place of three of hers.
        let mut salon: Pieces = base[3..].iter().chain(clothes.iter()).copied().collect();
        salon.extend(of(&[0x0060_fe0e, 0xafa8_b4c2]));
        assert!(style::part(0xafa8_b4c2).is_some() && LUCIA_FACE.contains(&0xafa8_b4c2));
        assert_eq!(game_look_unfit(&salon, &base, none), None);
        // Mandy's own pieces that are Lucia's face pieces too.
        assert!(base.iter().any(|b| LUCIA_FACE.contains(&b.0)));
        assert_eq!(game_look_unfit(&base, &base, none), None);
        // Lucia's body, her skin, her other skin.
        assert!(game_look_unfit(&[salon.clone(), of(&LUCIA_BODY[..1])].concat(), &base, none).is_some());
        assert!(game_look_unfit(&[salon.clone(), of(&LUCIA_SKIN[..1])].concat(), &base, none).is_some());
        assert!(game_look_unfit(&[salon.clone(), of(&[0x1234_5678])].concat(), &base, |c| c == 0x1234_5678).is_some());
        // Clothes with no body under them, and a body not known.
        assert!(game_look_unfit(&[base[..10].to_vec(), clothes.clone()].concat(), &base, none).is_some());
        assert!(game_look_unfit(&salon, &[], none).is_some());
    }

    const PLAIN: u32 = 0x44e2_1c90;
    const RUN: u32 = 0xa84f_7441;

    /// Every way of making a list ends with the game's current states; a scene's dirt stays on its
    /// outfit only.
    #[test]
    fn the_games_states_in_every_list() {
        let is = crate::states::is_state;
        let lucia = Lead::new(0, "Lucia", LUCIA_KEY);
        let person = of(&MANDY_BODY[..6]);
        let clothes = of(&[0xe0a5_3c0f, 0xca1f_c812, 0x843b_3916]);
        let live: Pieces = vec![(0xb4b6_6455, PLAIN), (0x0159_f203, PLAIN), (0x21bb_b052, RUN)];
        let made: Pieces = person.iter().chain(clothes.iter()).copied().collect();
        let with_live: Pieces = made.iter().chain(live.iter()).copied().collect();
        // A scene's outfit with its own dirt.
        let scene = vec![(0xb0b0_c1e7, PLAIN), (0xfcc0_71c8, PLAIN)];
        let mut asked: Pieces = of(&LUCIA_BODY[..2]).into_iter().chain(clothes.iter().copied()).collect();
        asked.extend(scene.iter().copied());
        asked.push((0xc043_efd4, PLAIN));
        assert!(crate::states::without_state(&asked, is).iter().all(|p| !is(p.0)));
        // The game's outfit: her states, then the scene's.
        let all = lucia.states_of(made.clone(), Some(&live), &asked, true, false);
        assert_eq!(all, [with_live.clone(), scene.clone()].concat());
        assert_eq!(*SCENE[0].lock().unwrap(), scene);
        // Put together during the scene: the scene's dirt stays; old levels do not.
        let rebuilt: Pieces = made.iter().chain(&[(0xb0b0_c1e7, PLAIN), (0xc043_efd4, PLAIN), (0x21bb_b052, PLAIN)]).copied().collect();
        let all = lucia.states_of(made.clone(), Some(&live), &rebuilt, false, false);
        assert_eq!(all, [with_live.clone(), vec![(0xb0b0_c1e7, PLAIN)]].concat());
        // Everyday clothes instead: none of the scene's.
        assert_eq!(lucia.states_of(made.clone(), Some(&live), &asked, true, true), with_live);
        assert!(SCENE[0].lock().unwrap().is_empty());
        // Another outfit without it: the scene is over.
        lucia.states_of(made.clone(), Some(&live), &clothes, true, false);
        assert_eq!(lucia.states_of(made.clone(), Some(&live), &rebuilt, false, false), with_live);
        // Made ahead: nothing changes.
        lucia.states_of(made.clone(), Some(&live), &asked, true, false);
        MAKING_AHEAD.with(|m| m.set(true));
        lucia.states_of(made.clone(), Some(&live), &clothes, true, false);
        MAKING_AHEAD.with(|m| m.set(false));
        assert_eq!(*SCENE[0].lock().unwrap(), scene);
        // Made again after a mend: none of the scene's, asked for with it or not.
        CLEANING.with(|c| c.set(true));
        assert_eq!(lucia.states_of(made.clone(), Some(&live), &asked, true, false), with_live);
        CLEANING.with(|c| c.set(false));
        assert!(SCENE[0].lock().unwrap().is_empty());
        lucia.states_of(made.clone(), Some(&live), &asked, true, false);
        // No states: no dirt.
        assert_eq!(lucia.states_of(made.clone(), Some(&[]), &clothes, true, false), made);
        // States not readable.
        assert_eq!(lucia.states_of(made.clone(), None, &asked, true, false), made);
        // Jason's states the same way.
        let jason = Lead::new(1, "Jason", JASON_KEY);
        let his = vec![(0x9920_ad2a, PLAIN)];
        assert_eq!(jason.states_of(made.clone(), Some(&his), &clothes, true, true), [made.clone(), his].concat());
        // The mod off.
        let mut own = of(&LUCIA_BODY);
        own.extend(of(&LUCIA_SKIN));
        let mut save = of(&MANDY_BODY);
        save.extend(clothes.iter().copied());
        save.push((0xc043_efd4, PLAIN));
        let body = on_her_body(&crate::states::without_state(&save, is), &own).unwrap();
        assert!(!body.iter().any(|p| is(p.0)));
        let all = lucia.states_of(body.clone(), Some(&live), &save, true, false);
        assert_eq!(all, [body, live.clone()].concat());
        // A look holds the current states, or not.
        assert!(crate::states::holds_live(&with_live, &live, is));
        assert!(!crate::states::holds_live(&with_live, &[], is));
        // Keys differ by states.
        assert_eq!(crate::states::signature(&[]), 0);
        assert_ne!(crate::states::signature(&live), crate::states::signature(&live[..2]));
    }

    /// Dirt and make-up are never taken as story pieces.
    #[test]
    fn dirt_is_no_story_piece() {
        let worn = of(&MANDY_BODY);
        let story = 0x8af2_7f50;
        assert!(story_piece(story, &worn));
        for p in [0xb0b0_c1e7, 0xfcc0_71c8, 0xc043_efd4, 0x21bb_b052] {
            assert!(!story_piece(p, &worn), "{p:08x}");
        }
        let outfit = of(&[story, 0xb0b0_c1e7, 0x21bb_b052]);
        let daily = everyday(&outfit, &worn);
        assert!(daily.iter().any(|p| p.0 == story) && !daily.iter().any(|p| crate::states::is_state(p.0)));
    }

    /// Without the files in, the ped shown keeps its turn.
    #[test]
    fn the_shown_ped_keeps_its_turn() {
        let (look, player, shown) = (0x7000, 0x2_6268_86c0u64, 0x2_6269_46c0u64);
        let at = std::time::Instant::now();
        // Files not in: kept and given.
        let mut last = Some((look, shown, at, false));
        assert_eq!(shown_turn(&mut last, look, false, player), Some((look, shown, at, false)));
        assert_eq!(last, Some((look, shown, at, false)));
        // Files in: used up.
        assert_eq!(shown_turn(&mut last, look, true, player), Some((look, shown, at, false)));
        assert_eq!(last, None);
        // Only looked at: kept either way.
        let mut last = Some((look, shown, at, true));
        assert!(shown_turn(&mut last, look, false, player).is_some_and(|l| only_shown(l.1, l.3, player)));
        assert!(shown_turn(&mut last, look, true, player).is_some());
        assert_eq!(last, Some((look, shown, at, true)));
        // Another look's: dropped.
        for loaded in [false, true] {
            let mut last = Some((0x7100, shown, at, false));
            assert_eq!(shown_turn(&mut last, look, loaded, player), None);
            assert_eq!(last, None);
        }
        // Nothing shown.
        let mut last = None;
        assert_eq!(shown_turn(&mut last, look, false, player), None);
    }

    /// The ped shown does not take the player's turn.
    #[test]
    fn the_ped_shown_leaves_the_players_turn() {
        let ours = 0x7000;
        // The same outfit: still due.
        assert!(still_due(Some(ours), ours, true));
        // Another, or for the player: not.
        assert!(!still_due(Some(0x7100), ours, true));
        assert!(!still_due(Some(ours), ours, false));
        // Nothing due.
        assert!(!still_due(None, ours, true));
    }

    /// The same outfit on the ped shown, whoever put it together.
    #[test]
    fn the_same_outfit_from_the_ped_shown() {
        let look = |id: u32, filed: u32| {
            let mut b = [0u8; 12];
            b[..4].copy_from_slice(&id.to_le_bytes());
            b[4..8].copy_from_slice(&filed.to_le_bytes());
            b[8..].copy_from_slice(&0xff0f_0403u32.to_le_bytes());
            b
        };
        // Same content, other number.
        assert!(same_but_for_id(&look(0x4c4e_183c, 0x8d88_248f), &look(0x0bf8_0d0d, 0x8d88_248f)));
        // Another outfit, and none.
        assert!(!same_but_for_id(&look(0x4c4e_183c, 0x3210_691e), &look(0x4c4e_183c, 0x8d88_248f)));
        assert!(!same_but_for_id(&[0; 12], &[0; 12]));
    }

    /// The game's outfit goes on first while ours has no files.
    #[test]
    fn the_games_outfit_goes_on_first() {
        const PLAIN: u32 = 0x44e2_1c90;
        let of = |c: &[u32]| c.iter().map(|c| (*c, PLAIN)).collect::<Pieces>();
        let with = |p: &Pieces, more: &[u32]| p.iter().copied().chain(of(more)).collect::<Pieces>();
        let base = of(&MANDY_BODY[..6]);
        let garment = LUCIA_DAILY.iter().map(|p| p.0).find(|c| zrox::is_wearable(*c)).unwrap();
        let other = LUCIA_DAILY.iter().map(|p| p.0).filter(|c| zrox::is_wearable(*c)).nth(1).unwrap();
        let none = |_: u32| false;
        let asked = with(&base, &[garment]);
        // Ours is the game's plus her training.
        let made = with(&asked, &[0x595d_fcfc]);
        assert!(games_goes_first(&asked, &made, &base, none, none));
        // The ankle monitor and order do not matter.
        assert!(games_goes_first(&with(&asked, &[ANKLE_MONITOR]), &made, &base, none, none));
        assert!(games_goes_first(&asked, &made.iter().rev().copied().collect::<Pieces>(), &base, none, none));
        // Other clothes: no.
        assert!(!games_goes_first(&asked, &with(&base, &[other]), &base, none, none));
        // Lucia's own body, or none: no.
        assert!(!games_goes_first(&with(&asked, &[LUCIA_BODY[0]]), &made, &base, none, none));
        assert!(!games_goes_first(&asked, &made, &[], none, none));
        assert!(!games_goes_first(&of(&[garment]), &made, &base, none, none));
        // "Mandy Default" and reset pieces stay as they were.
        assert!(!games_goes_first(&with(&asked, &[crate::mirror::OURS]), &made, &base, none, none));
        assert!(!games_goes_first(&with(&asked, &[0x1234_5678]), &made, &base, |c| c == 0x1234_5678, none));
    }
}
