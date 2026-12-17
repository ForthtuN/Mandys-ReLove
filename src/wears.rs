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

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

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
/// Set while our own code runs on the game's thread in the every-frame hook.
static IN_TICK: AtomicBool = AtomicBool::new(false);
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
    merge_made: Mutex<Vec<((u32, u32, u64), usize)>>,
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

fn local_player() -> u64 {
    mem::u64(at(LOCAL_PLAYER)).unwrap_or(0)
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
/// 04:39), tank top, black cargo trousers, high tops, necklace, bracelet and earrings, with the
/// ankle monitor. Put on when the save holds Mandy's own outfit as Lucia's: long stretches of the
/// story leave no way to change her clothes by hand. (Up to version 5 they were what she wears at
/// home, without trousers, and the game took them into the save.)
const LUCIA_DAILY: [(u32, u32); 7] = [
    (0x843b_3916, 0x44e2_1c90), (0x4653_283c, 0x44e2_1c90), (0x5d85_91e7, 0x44e2_1c90), (0xc3a0_87dc, 0x84ad_9a62),
    (0x6539_db49, 0x44e2_1c90), (0x4f4a_1246, 0x44e2_1c90), (0xdc09_f658, 0x1e2f_0834),
];

/// A story piece of Lucia's outfit: in no table, and none of the two persons' bodies.
fn story_piece(component: u32, worn: &[(u32, u32)]) -> bool {
    component != 0xc370_5dc9
        && !zrox::is_wearable(component)
        && !zrox::is_identity(component)
        && !LUCIA_BODY.contains(&component)
        && !LUCIA_FACE.contains(&component)
        && !LUCIA_SKIN.contains(&component)
        && !MANDY_BODY.contains(&component)
        && !worn.iter().any(|w| w.0 == component)
        && !lucia_alt(component)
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

/// An outfit with Lucia's own body but without most of her usual skin brings another skin: its
/// pieces in no table are that. The prison jumpsuit comes with her usual skin, so it is not.
fn learn_alt(pieces: &[(u32, u32)], worn: &[(u32, u32)]) {
    let has = |c: u32| pieces.iter().any(|p| p.0 == c);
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
                && !lucia_alt(*c)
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
        if self.loaded.swap(true, Relaxed) || look == 0 {
            return;
        }
        ask_files(self.number.load(Relaxed) as u32, look as usize);
        say(format_args!("{} wears: a new session: the look's files were asked for again", self.name));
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
                if lucias_body(&pieces) || part_of_hers(&pieces) {
                    return None;
                }
                return Some(own);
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
        // The look made of Lucia's clothes on the character's body, asked for again: kept.
        let asked = mem::u64(appearance as usize);
        if asked.is_some() && self.merge_made.lock().is_ok_and(|m| m.iter().any(|l| mem::u64(l.1) == asked)) {
            return None;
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
        if self.merge_hold.load(Relaxed) || !self.clothes_on() {
            return None;
        }
        let (id, filed) = (mem::u32(appearance as usize)?, mem::u32(appearance as usize + 4)?);
        // The worn look's id and filed hash: another lucia_look makes the outfit again.
        let worn = mem::u64(self.look.load(Relaxed)).unwrap_or(0);
        // Nor is an outfit made with the hair setting otherwise given again.
        let key = (id, filed, if settings::lucia_hair() { worn } else { worn ^ (1 << 63) });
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
        // Which piece is clothing and which is the person (head, hair, eyes, skin, body) is read
        // from the Z-ROX item tables (credit: KLVS and Z-ROX), the way the Modmee Character Editor
        // puts Mandy's look on Lucia: from Lucia's outfit only her clothing, from the character's
        // look everything but her clothing. Guessing it from the pieces (2026-12-08) took Lucia's
        // prison bun for clothes and Mandy's necklace for hair.
        // Local fix: of the character's look only her person is kept: the tables' head, hair and
        // body, and the pieces in no table that all nine of Mandy's looks hold (MANDY_BODY). Her
        // look's own clothes in no table (look 0: 9a933fc0 b88e9961 ec487e52) stayed on before,
        // with Lucia's clothes put beside them, so she kept her own outfit (seen 2026-12-13).
        // Read empty when the character was taken (the model not in yet): read again.
        if self.wearing_pieces.lock().is_ok_and(|w| w.is_empty()) {
            self.note_pieces(self.look.load(Relaxed));
        }
        let worn_all: Pieces = self.wearing_pieces.lock().ok()?.clone();
        // Mandy by her own list, seen right on the screen; another by the game's own slots, and what
        // those do not tell by whether all of her looks hold it, as Mandy's list was made.
        let key_now = self.other.load(Relaxed);
        let listed = key_now == crate::roster::MANDY;
        let her_looks = if listed { Vec::new() } else { looks_of(key_now) };
        let own_person = |c: u32| {
            if listed {
                return zrox::is_identity(c) || MANDY_BODY.contains(&c);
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
        let not_hers = |c: u32| !(rebuilt && own_clothes.contains(&c));
        if !listed && self.person_said.swap(key_now as usize, Relaxed) != key_now as usize {
            let (hers, rest): (Pieces, Pieces) = worn_all.iter().partition(|p| own_person(p.0));
            say(format_args!("{}: of the {} pieces of her look, her person ({}): {}; her clothes: {}", settings::character(self.index).name, worn_all.len(), hers.len(), shown(&hers), shown(&rest)));
        }
        // A save made with another partner: what she wears was put together on that one's body.
        let mut pieces = pieces;
        let mut attire = own_attire(&pieces, &worn_all);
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
        let style: Pieces = if settings::lucia_hair() { style::chosen(&pieces, &worn_all, lucias_body(&pieces)) } else { Vec::new() };
        // A story piece added on top of it (one, seen 2026-12-11: 8af27f50, ea3555eb) is kept.
        let pieces: Pieces = if attire {
            pieces.iter().filter(|p| story_piece(p.0, &worn_all)).chain(LUCIA_DAILY.iter()).copied().collect()
        } else {
            pieces
        };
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
        // The character's body pieces in no table (MANDY_BODY) go first, then Lucia's outfit
        // pieces in no table (the prison jumpsuit) over them, then the character's person from
        // the tables (head, hair, body) and Lucia's clothing last.
        let (person, own_unknown): (Pieces, Pieces) = base.iter().copied().partition(|p| zrox::is_identity(p.0));
        let all: Pieces = own_unknown.iter().chain(unknown.iter()).chain(person.iter()).filter(|p| !style::gives_way(p.0, &style)).chain(style.iter()).chain(wearable.iter()).copied().collect();
        // The same pieces were put together before in this session, for another id of the game's:
        // that look again. Each one made takes a state (88 asked for in 22 minutes on 2026-12-15,
        // 36 of them different; past the 64th nothing could be made any more).
        let again = if self.merge_stale.load(Relaxed) || self.body_theirs() {
            None
        } else {
            self.merge_content.lock().ok().and_then(|c| c.iter().find(|c| c.0 == all).map(|c| c.1))
        };
        let (look, count) = match again {
            Some(look) => (Some(look), all.len() as u32),
            None => self.compose(&all, filed, rebuilt),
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
                "{} wears: Lucia's clothes: her outfit id {id:#010x} filed {filed:#010x} has {} pieces, {} of them her body; {} of the worn look + {} clothes put together into {} pieces: {}; the clothes: {}; hair and make-up: {}",
                self.name,
                pieces.len(),
                pieces.len() - clothes.len(),
                base.len(),
                clothes.len(),
                count,
                if made { format!("the look made is {:02x?}", &out[..]) } else { "no look came of it, the worn look is put on".to_string() },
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
        let (look, count) = self.compose(&all, filed, rebuilt);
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

    /// A look made by the game's composer from `pieces`, in that order (for one place, the
    /// game keeps the piece added last), and its count of pieces. `filed`: the hash given to
    /// a look the composer leaves without one.
    /// `spare`: not the last places, which are left for the story's outfits.
    fn compose(&self, pieces: &[(u32, u32)], filed: u32, spare: bool) -> (Option<usize>, u32) {
        if self.merge_busy.swap(true, Relaxed) {
            return (None, 0);
        }
        let c = composer();
        let mut out = Sixteen([0; 16]);
        let (place, blocks) = (Sixteen([0; 16]), [[0u8; 32]; 2]);
        let mut count = 0u32;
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
                let (mut fresh, mut reused) = (0u32, 0u8);
                let most = if free_states() >= 72 { 112 } else { 64 };
                // The two leads share what there is.
                let others: usize = LEADS.iter().filter(|l| l.index != self.index).map(|l| l.merge_states.lock().map_or(0, |s| s.len())).sum();
                if states.len() + others + if spare { 16 } else { 0 } < most {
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
        if out.0[..8] == [0u8; 8] {
            return (None, count);
        }
        let look: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
        look[..12].copy_from_slice(&out.0[..12]);
        (Some(look.as_ptr() as usize), count)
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
        let now = self.merge_current.load(Relaxed) as u64;
        (self.clothes_on() && now != 0 && self.made_here(appearance)).then_some(now)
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
        let asked = mem::u64(appearance as usize);
        if asked.is_some() && asked == mem::u64(self.look.load(Relaxed)) {
            return Some(None);
        }
        // Version 6: what she wore before the event's outfit, read by the game while that loads.
        if !copy && !self.merge_stale.load(Relaxed) {
            if let Some(look) = self.event_instead(appearance) {
                return Some(Some(look));
            }
        }
        // `copy`: a copy of her for a scene; what it wears never becomes what she wears.
        if let Some(ours) = self.same_content(filed) {
            // The look put on again by us is the one she wears already: its tries go on.
            let again = ours == self.merge_current.load(Relaxed) && mem::u64(ours) == asked;
            if !copy && !again {
                self.keep_asked(ours);
                self.event_dressed(appearance, ours);
            }
            return Some(None);
        }
        let worn = mem::u64(self.look.load(Relaxed)).unwrap_or(0);
        let ahead = if self.merge_stale.load(Relaxed) {
            None
        } else {
            AHEAD[self.index].lock().ok().and_then(|mut a| a.iter().position(|x| x.0 == filed && x.1 == worn).map(|i| a.remove(i).2))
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
                self.clothes_merged(appearance, rebuilt)?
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

    /// The look made here with the content hash `filed`, if any.
    fn same_content(&self, filed: u32) -> Option<usize> {
        if self.merge_stale.load(Relaxed) {
            return None;
        }
        self.merge_made.lock().ok()?.iter().find(|m| mem::u32(m.1 + 4) == Some(filed)).map(|m| m.1)
    }

    /// Version 20: the game's own outfit is left on her. `ours` (the same content, held by us: the
    /// game's ids are given to other looks later) is what she wears now, and no other look is put
    /// on again over it (seen 2026-12-14: an older one and the game's by turns).
    fn keep_asked(&self, ours: usize) {
        self.merge_current.store(ours, Relaxed);
        if let Ok(mut redo) = self.merge_redo.lock() {
            *redo = None;
        }
        let_go(self.index, ours, false);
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
/// One was just built so: the next copy dressed in Lucia's own look is that one.
static STAND_IN_BUILT: [Mutex<Option<std::time::Instant>>; settings::LEADS] = [const { Mutex::new(None) }; settings::LEADS];

/// A ped of the character's model (`ped`) is dressed while Lucia has that model: whether it is the
/// story's own character and has been seen to here, as Lucia in her own default look.
fn stand_in_dressed(lead: &Lead, regs: &mut Regs, copy: bool) -> bool {
    if !lead.stands_in() || regs.rdx < 0x1_0000 {
        return false;
    }
    let (ped, own) = (regs.rcx, lead.own_look.load(Relaxed) as u64);
    let Ok(mut all) = STAND_INS[lead.index].lock() else { return false };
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
fn kept(seen: &[((u32, u32), Option<Pieces>)], look: (u32, u32)) -> Option<Option<Pieces>> {
    seen.iter().find(|s| s.0 == look).map(|s| s.1.clone()).filter(|p| !p.as_ref().is_some_and(|p| p.is_empty()))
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
    if filed == 0 || lead.same_content(filed).is_some() || AHEAD[lead.index].lock().is_ok_and(|a| a.iter().any(|x| x.0 == filed && x.1 == worn)) {
        return;
    }
    // Made before in this session (a scene's outfit again): only its files are asked for.
    let before = lead.merge_made.lock().ok().and_then(|m| m.iter().find(|x| x.0.1 == filed && x.0.2 == worn).map(|x| x.1));
    if let Some(made) = before {
        if let Ok(mut a) = AHEAD[lead.index].lock() {
            a.push((filed, worn, made));
        }
        hold_look(lead.index, made);
        say(format_args!("ahead: {}'s scene outfit filed {filed:#010x}: ours made before, its files asked for", lead.name));
        return;
    }
    let asked = look.0.as_ptr() as u64;
    let Some(pieces) = look_pieces(asked) else { return };
    let Some(made) = lead.clothes_merged(asked, !lead.own_body(&pieces)) else { return };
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
                    if let Ok(mut redo) = lead.merge_redo.lock() {
                        *redo = Some((look as usize, std::time::Instant::now() + std::time::Duration::from_millis(300), 12));
                    }
                    wears_said(lead, if loaded { "body: theirs: dressed in the lead's clothes on the character's own model, files in" } else { "body: theirs: dressed in the lead's clothes on the character's own model, files not in yet" }, regs.rdx, regs.rcx, regs.ret);
                    regs.rdx = look;
                    return;
                }
                Some(None) => {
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
    match lead.worn(regs.rdx) {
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
        None => {}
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
    // Version 5: every copy for a scene comes here too. What is lent already stays, where it
    // went back and was lent again under the game's other threads.
    if lent[lead.index].as_ref().is_some_and(|(record, words)| {
        *record == other && words.iter().map(|w| w.0).eq(offs.iter().copied()) && offs.iter().all(|off| mem::u32(other + off) == mem::u32(own + off))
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
    say(format_args!("{}: body: theirs: voice, fighting and health: {} of {} words lent to the character's record", lead.name, kept.len(), offs.len()));
    lent[lead.index] = Some((other, kept));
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
    lead.merge_hold.store(current == 0, Relaxed);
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
        } else if settings::swapped(lead.index) && !settings::restore() && lead.known() && lead.own_look.load(Relaxed) != 0 {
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
    for lead in 0..settings::LEADS {
        if let Ok(mut all) = STAND_INS[lead].lock() {
            all.clear();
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
            Some((look, _, _)) if lead.body_theirs() && look_loaded(look) => {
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
            if lead.wearing() && lead.merge_current.load(Relaxed) == look {
                lead.dress_her(look, "the Lucia's-clothes look, again (its files loaded by now)");
            }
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
            if lead.wearing() {
                lead.put_on();
            } else {
                // The character cannot be worn: not left in the one before.
                lead.take_off();
            }
        }
    }
    LEADS.iter().for_each(Lead::menu);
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
    crate::letters::install(base);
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

    /// Mandy's look read while her model was not loaded is read again when she is picked.
    /// One lent twice would go back as Lucia's: the second time hers is what is found there.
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
        assert_eq!(kept(&[(mandy, None)], mandy), Some(None));
    }

    /// A save made as Mandy, loaded with another partner: Mandy's body is left out, the story's
    /// clothes stay; an outfit on the partner's own body, or on Lucia's, is nobody else's.
    #[test]
    fn another_partners_body() {
        let shared = 0x72c8_3830;
        let hair = 0x7733_f39e;
        let jeans = LUCIA_DAILY[2].0;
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
}
