//! Lucia and the partner played, and Jason and the man played, change places on the game's screens: their names in the game's texts
//! and their pictures in the phone.
//!
//! The name: every text of the game is an entry found by a hash, and the entry points to its words.
//! The entries that name either (`NAMED`) are pointed to a copy of the same words with the two names
//! changed over, the way VISE's own `_SET_TEXT_LABEL` does it (that one holds 64 texts at most). The names
//! are the game's own, in the language it runs in. What is spoken is left as it is said.
//!
//! The pictures: a picture is found by its key twice over: in one routine for its size and its
//! drawing, and by the loader in the archives themselves. The keys of the two are changed over in
//! both, where a frame's picture is asked to be loaded and in that routine (7.6 did only the second,
//! and the game drew pictures it had never loaded: an empty circle, seen 2026-12-16).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

use crate::hook::{self, Patch, Regs};
use crate::{men, mem, mirror, people, roster, settings, wears::say};

/// The texts' lock, its two routines, and the routine that finds a text's entry. All from VISE
/// 0.4.0's description of this build and read in the game's "does this text exist" (0x1cd5270).
const TEXT_LOCK: usize = 0xab4_44b8;
const LOCK: usize = 0x4b40;
const LOCK_PROLOGUE: [u8; 12] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28];
const UNLOCK: usize = 0x4d9_dab0;
const UNLOCK_PROLOGUE: [u8; 7] = [0x48, 0x8B, 0x01, 0xFF, 0x49, 0x10, 0x75];
const FIND_ENTRY: usize = 0x375_80d0;
const FIND_ENTRY_PROLOGUE: [u8; 16] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x78];
/// What follows its first 16 bytes. VISE hooks this routine too, by writing over those: its own code
/// is called in the game's place, with the same values, and calls the game's.
const FIND_ENTRY_REST: [u8; 6] = [0xC5, 0xF9, 0x7F, 0x74, 0x24, 0x60];
/// The game's "words of this text", and its call to the routine above.
const WORDS_OF: usize = 0x375_d280;
const WORDS_OF_PROLOGUE: [u8; 12] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x45, 0x31, 0xC9, 0x31, 0xF6];
const WORDS_OF_FINDS: usize = WORDS_OF + 12;
/// The second routine of a plain text's kind: an entry that has another is no plain text.
const GET_WORDS: usize = 0x375_6770;

/// Finds a picture by its key (rcx), for its size and its drawing.
const FIND_PICTURE: usize = 0x4f6_6ac0;
const FIND_PICTURE_PROLOGUE: [u8; 12] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53];
/// Where a frame's picture is asked to be loaded: `rdx` a list (its keys' address, how many), here
/// always of one. The routine called copies the keys.
const LOAD_SITE: usize = 0x196_9bee;
const LOAD: usize = 0x2e_aeb0;
const LOAD_PROLOGUE: [u8; 10] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30];
/// Whether what a handle of `LOAD` stands for is in memory.
const IS_IN: usize = 0x4e3_ee00;
const IS_IN_PROLOGUE: [u8; 10] = [0x48, 0x8B, 0x05, 0xC1, 0xD4, 0xA8, 0x04, 0x48, 0x85, 0xC0];
/// The pictures on the screens or kept for them, by the key they were asked by: how many groups, and
/// the groups, each of 16 marks (the key's lowest 7 bits; 0x80, never used) and 16 times
/// key, handle and count. Only read here.
const ON_SCREEN: usize = 0x98d_4ad8;
const NO_HANDLE: u32 = 0x8000_0000;

/// The names, as the game's own characters' texts have them.
const LUCIAS_NAME: u32 = 0x18cb_2583;
const MANDYS_NAME: u32 = 0x2cf6_1041;
const VICKIS_NAME: u32 = 0xee41_9864;

/// The pictures, as the game's list of contacts has them (read 2026-12-16): Lucia's and Vicki's are
/// cartoon faces, Mandy has only her photo. The photos of Lucia and Vicki are `contact_lucia` (in a
/// message of the story) and `contact_vicki`.
const LUCIA: u64 = 0x3a05_722d_58c8_1772;
const LUCIA_PHOTO: u64 = 0x36ee_9397_ef89_c669;
const MANDY_PHOTO: u64 = 0x7027_4b59_cd28_5231;
const VICKI: u64 = 0x7d68_b243_a5c4_fe94;
const VICKI_PHOTO: u64 = 0x9fa9_6a34_6534_3c0d;
/// Lucia's photo among the racers; Mandy's photo is shown instead.
const LUCIA_RACER: u64 = 0xa27b_0ebc_09c9_2015;
/// `sm_avatar_vicki`, in the phone's social network.
const VICKI_AVATAR: u64 = 0x656e_a71a_b8a6_8372;

/// What is shown for what with each partner. Mandy's one photo stands for all of Lucia's.
const WITH_MANDY: [(u64, u64); 4] = [(LUCIA, MANDY_PHOTO), (LUCIA_PHOTO, MANDY_PHOTO), (MANDY_PHOTO, LUCIA), (LUCIA_RACER, MANDY_PHOTO)];
const WITH_VICKI: [(u64, u64); 5] = [(LUCIA, VICKI), (VICKI, LUCIA), (LUCIA_PHOTO, VICKI_PHOTO), (VICKI_PHOTO, LUCIA_PHOTO), (VICKI_AVATAR, LUCIA_PHOTO)];

/// No picture has this key.
const NOTHING: u64 = u64::MAX;
/// The pairs as our code in `FIND_PICTURE` reads them: the key asked for, the key to look for.
const MOST: usize = 7;
static PAIRS: [AtomicU64; MOST * 2] = [const { AtomicU64::new(NOTHING) }; MOST * 2];

fn pairs() -> std::slice::ChunksExact<'static, AtomicU64> {
    PAIRS.chunks_exact(2)
}

/// Messages of Jason's and Lucia's that call Vicki "vic": only there is it her name.
const SHORT: [u32; 6] = [0x277940c2, 0x3d3cf5e0, 0x6ce10248, 0x88a6c1e0, 0x9c65aa9d, 0xdb973296];

/// How many texts are looked at in a frame: all of them in about a second and a half.
const A_FRAME: usize = 16;

static BASE: AtomicUsize = AtomicUsize::new(0);
static NAMES_ON: AtomicBool = AtomicBool::new(false);
/// Who has changed places with Lucia and who with Jason; 0: nobody.
type Keys = [u64; settings::LEADS];
static WHOSE: [AtomicU64; settings::LEADS] = [AtomicU64::new(0), AtomicU64::new(0)];
static PICTURES_SAID: AtomicU64 = AtomicU64::new(0);
/// VISE calls us in every frame: the mod's own hook, which runs far less often, need not.
static BY_VISE: AtomicBool = AtomicBool::new(false);
static NAMES: Mutex<Option<Names>> = Mutex::new(None);

/// A text of ours in the game's table. Its words are never freed: the game may be showing them.
struct Put {
    ours: usize,
    theirs: usize,
    keys: Keys,
}

#[derive(Default)]
struct Names {
    /// The game's texts are in: it can be asked for pictures too (1.3.5: told apart from the names,
    /// which `names = off` leaves alone).
    ready: bool,
    at: usize,
    keys: Keys,
    /// The texts looked after with these two: those that name any of them, and those still changed for
    /// the ones before.
    all: Vec<u32>,
    /// Each lead's name and that of who has changed places with them, in the game's language; `None`
    /// with nobody, and until both are read.
    names: [Option<(String, String)>; settings::LEADS],
    /// Whether the hairstyle that stands for Mandy's own hair is hers now, and her name in the game's
    /// language (1.3.5: told apart from the names, which `names = off` leaves alone).
    hair: bool,
    hers: Option<String>,
    put: HashMap<u32, Put>,
    /// What was made of a text, so that it is made once: the words it was made from, and ours.
    made: HashMap<(u32, Keys), (String, usize)>,
    changed: usize,
    said: Option<(Keys, usize)>,
}

fn pairs_of(key: u64) -> &'static [(u64, u64)] {
    match key {
        roster::MANDY => &WITH_MANDY,
        roster::VICKI => &WITH_VICKI,
        _ => &[],
    }
}

/// What is shown for what with these two. Lucia's partners of `people.rs` have their contact's
/// picture, which stands for both of Lucia's, and some another one.
fn shown_with(keys: Keys) -> Vec<(u64, u64)> {
    let mut all = with_lucia(keys[0]);
    if let Some(m) = men::of(keys[1]) {
        all.extend([(men::JASONS_PICTURE, m.picture), (m.picture, men::JASONS_PICTURE)]);
    }
    all
}

fn with_lucia(key: u64) -> Vec<(u64, u64)> {
    let Some(p) = people::of(key) else { return pairs_of(key).to_vec() };
    let mut all = vec![(LUCIA, p.picture), (LUCIA_PHOTO, p.picture), (p.picture, LUCIA)];
    if p.other_picture != 0 {
        all.push((p.other_picture, LUCIA_PHOTO));
    }
    all
}

/// Our code before `FIND_PICTURE`: the key in `rcx` is looked up in `pairs` and changed. Only `rax`
/// is used besides, which holds nothing at a routine's entry. Then the bytes taken, and back.
fn change_over(pairs: usize, resume: usize) -> Vec<u8> {
    const ONE: usize = 12;
    let mut c = vec![0x48, 0xB8];
    c.extend((pairs as u64).to_le_bytes()); // mov rax, pairs
    for i in 0..MOST {
        c.extend([0x48, 0x3B, 0x48, (i * 16) as u8]); // cmp rcx, [rax+i*16]
        c.extend([0x75, 6]); // jne the next
        c.extend([0x48, 0x8B, 0x48, (i * 16 + 8) as u8]); // mov rcx, [rax+i*16+8]
        c.extend([0xEB, ((MOST - 1 - i) * ONE) as u8]); // jmp the end
    }
    c.extend(FIND_PICTURE_PROLOGUE);
    c.extend([0xFF, 0x25, 0, 0, 0, 0]); // jmp [rip]
    c.extend((resume as u64).to_le_bytes());
    c
}

/// The key to look for where `asked` is asked for: what our code in `FIND_PICTURE` answers.
fn given_for(asked: u64) -> u64 {
    pairs().find(|p| p[0].load(Relaxed) == asked).map_or(asked, |p| p[1].load(Relaxed))
}

/// Who has changed places with the two from here on.
fn pictures(keys: Keys) {
    if (0..settings::LEADS).all(|i| WHOSE[i].load(Relaxed) == keys[i]) {
        return;
    }
    (0..settings::LEADS).for_each(|i| WHOSE[i].store(keys[i], Relaxed));
    for pair in pairs() {
        pair[0].store(NOTHING, Relaxed);
    }
    for (pair, (asked, given)) in pairs().zip(shown_with(keys)) {
        pair[1].store(given, Relaxed);
        pair[0].store(asked, Relaxed);
    }
}

fn name_of(key: u64) -> Option<u32> {
    match key {
        roster::MANDY => Some(MANDYS_NAME),
        roster::VICKI => Some(VICKIS_NAME),
        _ => None,
    }
}

/// The texts that name a partner of `people.rs` alone, looked at after those of `NAMED`.
fn named_too(key: u64) -> &'static [u32] {
    people::of(key).map_or(&[], |p| p.named)
}

/// All the texts that name one of these two or the lead they are in the place of, each once.
fn texts(keys: Keys) -> Vec<u32> {
    let mut all = NAMED.to_vec();
    all.extend(named_too(keys[0]));
    if let Some(m) = men::of(keys[1]) {
        all.extend(men::JASONS.iter().chain(m.named));
    }
    all.sort_unstable();
    all.dedup();
    all
}

/// What the hairstyle that stands for her own hair is called.
fn hairstyles_name(hers: &str, which: &str) -> String {
    format!("{hers} {which}")
}

/// The short names to look for in a text: Lucia's, in the language of her name, and the partner's.
fn shorts(key: u64, label: u32, lucia: &str) -> [&'static [&'static str]; 2] {
    let hers: &[&str] = match lucia {
        _ if LU.binary_search(&label).is_err() => &[],
        "Лусия" => &["Лу"],
        "ルシア" => &["ルー"],
        "루시아" => &["루"],
        "露西亞" => &["小露"],
        "露西娅" => &["露"],
        _ => &["Lu"],
    };
    let theirs: &[&str] = match people::of(key) {
        Some(p) if p.by_short.contains(&label) => p.shorts,
        None if key == roster::VICKI && SHORT.contains(&label) => &["Vick", "Vic"],
        _ => &[],
    };
    [hers, theirs]
}

/// `words` with the two names changed over; `None` when neither is in them. `short`: the partner is
/// called "vic" in them.
fn renamed(words: &str, lucia: &str, partner: &str, shorts: [&[&str]; 2]) -> Option<String> {
    if lucia.is_empty() || partner.is_empty() || words.contains("~sl:") {
        return None;
    }
    let alone = |c: Option<char>| !c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let forms = |name: &str| [name.to_string(), name.to_uppercase(), name.to_lowercase()];
    let (hers, theirs) = (forms(lucia), forms(partner));
    let mut out = words.to_string();
    // First a mark of our own for every name found, then the names for the marks: so that one put in
    // is not found again as the other.
    const MARKS: [[char; 3]; 2] = [['\u{f8f0}', '\u{f8f1}', '\u{f8f2}'], ['\u{f8f3}', '\u{f8f4}', '\u{f8f5}']];
    for (who, names) in [&hers, &theirs].into_iter().enumerate() {
        // As it is written. ("Garcia" in Japanese ends in "Lucia".)
        // A name as short as Kat begins other words ("Katzenstreu"): after it only a German genitive.
        let short = names[0].is_ascii() && names[0].len() < 4;
        // Cal, in Japanese and Korean, is a part of many words: only where it stands by itself.
        let kana = |c: Option<char>| c.is_some_and(|c| ('\u{30a1}'..='\u{30fc}').contains(&c) && c != '\u{30fb}');
        let hangul = |c: Option<char>| c.is_some_and(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c));
        let first = names[0].chars().next();
        let (tiny_kana, tiny_hangul) = (kana(first) && names[0].chars().count() < 3, hangul(first) && names[0].chars().count() < 2);
        out = replaced(&out, &names[0], &MARKS[who][0].to_string(), |before, after| before != Some('ガ') && !(tiny_kana && (kana(before) || kana(after))) && !(tiny_hangul && hangul(before)) && !(short && after.is_some_and(|c| c.is_alphabetic() && c != 's')));
        // In capitals and in small letters only as a word of its own: ~BLIP_PICKER_LUCIA~ is an icon.
        for form in 1..3 {
            if names[form] != names[0] {
                out = replaced(&out, &names[form], &MARKS[who][form].to_string(), |before, after| alone(before) && alone(after));
            }
        }
    }
    for (who, names) in shorts.into_iter().enumerate() {
        for name in names {
            // Japanese, Korean and Chinese are written on without a space: there the text is enough.
            let apart = name.chars().all(|c| c < '\u{500}');
            for (form, name) in forms(name).iter().enumerate() {
                out = replaced(&out, name, &MARKS[who][form].to_string(), |before, after| !apart || alone(before) && alone(after));
            }
        }
    }
    for (who, names) in [&theirs, &hers].into_iter().enumerate() {
        for form in 0..3 {
            out = out.replace(MARKS[who][form], &names[form]);
        }
    }
    (out != words).then_some(out)
}

fn replaced(text: &str, from: &str, to: &str, fits: impl Fn(Option<char>, Option<char>) -> bool) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut done = 0;
    for (at, _) in text.match_indices(from) {
        let end = at + from.len();
        if fits(text[..at].chars().next_back(), text[end..].chars().next()) {
            out.push_str(&text[done..at]);
            out.push_str(to);
            done = end;
        }
    }
    out.push_str(&text[done..]);
    out
}

/// A text of the game, up to 4 KB; `None` when it cannot be read or is no UTF-8.
fn words_at(address: usize) -> Option<String> {
    let mut all = Vec::new();
    let mut at = address;
    while all.len() < 4096 {
        // Not across a page: the next one may not be there.
        let mut part = vec![0u8; (0x1000 - at % 0x1000).min(256)];
        if !mem::bytes(at, &mut part) {
            return None;
        }
        if let Some(end) = part.iter().position(|b| *b == 0) {
            all.extend(&part[..end]);
            return String::from_utf8(all).ok();
        }
        at += part.len();
        all.extend(part);
    }
    None
}

/// The entry of a text. The texts' lock must be held.
unsafe fn entry(base: usize, label: u32) -> Option<usize> {
    // SAFETY: the routine named above, called as the game's "does this text exist" and VISE do.
    let find: unsafe extern "C" fn(*mut u64, u32, u8, u64) -> usize = unsafe { std::mem::transmute(base + FIND_ENTRY) };
    let mut from = 0xffff_ffff_0000_0000u64;
    let found = unsafe { find(&mut from, label, 1, 0) };
    (found != 0 && mem::u64(mem::u64(found)? as usize + 8)? == (base + GET_WORDS) as u64).then_some(found)
}

impl Names {
    /// The game's own words of a text, whatever is put in their place now.
    unsafe fn own_words(&self, base: usize, label: u32) -> Option<String> {
        let now = mem::u64(unsafe { entry(base, label) }? + 8)? as usize;
        words_at(self.put.get(&label).filter(|p| p.ours == now).map_or(now, |p| p.theirs))
    }

    unsafe fn look_at(&mut self, base: usize, label: u32) {
        let Some(entry) = (unsafe { entry(base, label) }) else { return };
        let Some(now) = mem::u64(entry + 8).map(|w| w as usize) else { return };
        let ours = self.put.get(&label).filter(|p| p.ours == now);
        if let Some(p) = ours {
            if p.keys == self.keys && (mirror::named(label).is_none() || self.hair) {
                self.changed += 1;
                return;
            }
        }
        let theirs = ours.map_or(now, |p| p.theirs);
        let ours = mirror::named(label);
        let new = if ours.is_some() && !self.hair || ours.is_none() && self.names.iter().all(Option::is_none) {
            None
        } else {
            words_at(theirs).and_then(|words| match self.made.get(&(label, self.keys)) {
                Some((from, made)) if *from == words => Some(*made),
                _ => {
                    // One pair after the other: no name is in both.
                    let mut now = None;
                    for (lead, names) in self.names.iter().enumerate() {
                        let Some((own, other)) = names else { continue };
                        // Only where it is known to be his name: "Cal" is a calibre too.
                        if lead == 1 && men::JASONS.binary_search(&label).is_err() && !men::of(self.keys[1]).is_some_and(|m| m.named.binary_search(&label).is_ok()) {
                            continue;
                        }
                        let short: [&[&str]; 2] = if lead == 0 { shorts(self.keys[0], label, own) } else { [&[], &[]] };
                        now = renamed(now.as_deref().unwrap_or(&words), own, other, short).or(now);
                    }
                    // The hairstyles that stand for Mandy's own are called by her name, "Default" or "1" to "4".
                    if let Some(which) = ours {
                        now = self.hers.as_deref().map(|hers| hairstyles_name(hers, which));
                    }
                    let made = std::ffi::CString::new(now?).ok()?.into_raw() as usize;
                    self.made.insert((label, self.keys), (words, made));
                    Some(made)
                }
            })
        };
        match new {
            Some(new) => {
                if mem::write_u64(entry + 8, new as u64) {
                    self.put.insert(label, Put { ours: new, theirs, keys: self.keys });
                    self.changed += 1;
                }
            }
            None if theirs != now => {
                if mem::write_u64(entry + 8, theirs as u64) {
                    self.put.remove(&label);
                }
            }
            None => {}
        }
    }

    /// Some of the texts, again and again: the game lets go of its texts and loads them anew.
    unsafe fn frame(&mut self, base: usize, keys: Keys, hair: bool) {
        if keys != self.keys || hair != self.hair || self.all.is_empty() {
            self.keys = keys;
            self.hair = hair;
            self.hers = None;
            self.names = [None, None];
            self.at = 0;
            self.all = texts(keys);
            if hair {
                self.all.extend(mirror::labels());
                self.all.sort_unstable();
            }
            // Those of the ones before have their own words back.
            let more: Vec<u32> = self.put.keys().filter(|l| self.all.binary_search(l).is_err()).copied().collect();
            self.all.extend(more);
        }
        // SAFETY: the two routines named above, called as the game calls them, on its own thread.
        let lock: unsafe extern "C" fn(usize) = unsafe { std::mem::transmute(base + LOCK) };
        let unlock: unsafe extern "C" fn(usize) = unsafe { std::mem::transmute(base + UNLOCK) };
        unsafe { lock(base + TEXT_LOCK) };
        if self.at == 0 {
            self.changed = 0;
            // Read again each time around: the language can be changed in the settings.
            let lucia = unsafe { self.own_words(base, LUCIAS_NAME) };
            self.ready = lucia.is_some();
            self.hers = if hair { unsafe { self.own_words(base, MANDYS_NAME) } } else { None };
            self.names = match &lucia {
                None => [None, None],
                Some(lucia) => {
                    let partner = match people::of(keys[0]) {
                        Some(p) => Some(p.called(lucia).to_string()),
                        None => name_of(keys[0]).and_then(|label| unsafe { self.own_words(base, label) }),
                    };
                    let man = men::of(keys[1]).map(|m| m.called(lucia));
                    [partner.map(|p| (lucia.clone(), p)), man.map(|(jason, his)| (jason.to_string(), his.to_string()))]
                }
            };
        }
        let end = (self.at + A_FRAME).min(self.all.len());
        for i in self.at..end {
            let label = self.all[i];
            unsafe { self.look_at(base, label) };
        }
        unsafe { unlock(base + TEXT_LOCK) };
        self.at = end;
        if self.at >= self.all.len() {
            self.at = 0;
            if self.said != Some((keys, self.changed)) {
                self.said = Some((keys, self.changed));
                let who: Vec<String> = self.names.iter().flatten().map(|(own, other)| format!("{own} and {other}")).collect();
                if who.is_empty() {
                    say(format_args!("names: the game's own ({} of ours left)", self.put.len()));
                } else {
                    say(format_args!("names: {} have changed places in {} of the game's {} texts", who.join(", "), self.changed, self.all.len()));
                }
            }
        }
    }
}

/// Every frame, on the game's thread, from VISE; without VISE, from the mod's own hook.
pub fn frame(by_vise: bool) {
    if by_vise {
        BY_VISE.store(true, Relaxed);
    } else if BY_VISE.load(Relaxed) {
        return;
    }
    if BASE.load(Relaxed) == 0 {
        return;
    }
    crate::letters::frame();
    let keys = if settings::restore() || !settings::swap_places() { [0; settings::LEADS] } else { [settings::character(0).key, settings::character(1).key] };
    pictures(keys);
    if !NAMES_ON.load(Relaxed) {
        return;
    }
    if let Ok(mut names) = NAMES.lock() {
        // SAFETY: the routines' code was checked in `install`.
        let names = names.get_or_insert_with(Names::default);
        // 1.3.5: `names = off` leaves the game's own, as with the mod off; the pictures still change.
        let named = if settings::names() { keys } else { [0; settings::LEADS] };
        let hair = !settings::restore() && settings::character(0).key == roster::MANDY;
        unsafe { names.frame(BASE.load(Relaxed), named, hair) };
        // Before that the game may not be ready to be asked for anything.
        if !names.ready || keys == [0; settings::LEADS] || !KEEP_ON.load(Relaxed) {
            return;
        }
    }
    if let Ok(mut kept) = KEPT.lock() {
        // SAFETY: as above.
        unsafe { kept.get_or_insert_with(Kept::default).frame(BASE.load(Relaxed), keys) };
    }
}

/// The pictures given with the partner, asked for by the mod and kept in memory: what it asked for and
/// the game's handles. A frame's picture stays in memory by the key it was asked by: after a change of
/// partner with the game open, the partner before was what had been loaded, and the new one's picture
/// never was (seen 2026-12-16 with version 8).
#[derive(Default)]
struct Kept {
    keys: Keys,
    /// A picture, its handle, and whether it has been seen in memory.
    all: Vec<(u64, u32, bool)>,
    /// The pictures of the people here that a screen asked for with this partner, for the log.
    seen: Vec<u64>,
    turn: u32,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
static KEEP_ON: AtomicBool = AtomicBool::new(false);

impl Kept {
    /// Once a session goes on (the names are there), on the game's thread.
    unsafe fn frame(&mut self, base: usize, keys: Keys) {
        if keys != self.keys {
            self.keys = keys;
            self.seen.clear();
            self.turn = 0;
            for (_, picture) in shown_with(keys) {
                if !self.all.iter().any(|k| k.0 == picture) {
                    self.all.push((picture, unsafe { load(base, picture) }, false));
                }
            }
        }
        self.turn += 1;
        if self.turn % 64 != 0 {
            return;
        }
        // SAFETY: as the game calls it, with a handle of its own; it only reads.
        let is_in: unsafe extern "C" fn(u32) -> u8 = unsafe { std::mem::transmute(base + IS_IN) };
        for kept in &mut self.all {
            let now = unsafe { is_in(kept.1) } != 0;
            if now != kept.2 {
                kept.2 = now;
                if PICTURES_SAID.fetch_add(1, Relaxed) < 200 {
                    say(format_args!("picture: {:016x} ({}) {}", kept.0, whose(kept.0), if now { "is in memory, and kept" } else { "is no longer in memory: asked for again" }));
                }
                if !now {
                    kept.1 = unsafe { load(base, kept.0) };
                }
            }
        }
        for picture in everyones() {
            if !self.seen.contains(&picture) && on_screen(base + ON_SCREEN, picture) {
                self.seen.push(picture);
                let given = given_for(picture);
                say(format_args!("picture: a screen has {picture:016x} ({}): {given:016x} ({}) is drawn", whose(picture), whose(given)));
            }
        }
    }
}

/// Asks the game to load a picture, as it does at `LOAD_SITE`, for good.
unsafe fn load(base: usize, picture: u64) -> u32 {
    let one = OneKey { keys: &picture, count: 1, key: picture };
    let mut handle = NO_HANDLE;
    // SAFETY: its bytes were checked in `install`; it copies the keys.
    let load: unsafe extern "C" fn(*mut u32, *const OneKey, u8, u8, u8) -> usize = unsafe { std::mem::transmute(base + LOAD) };
    unsafe { load(&mut handle, &one, 3, 6, 0) };
    handle
}

/// Whether a picture asked for by this key is on a screen, or kept for one.
fn on_screen(table: usize, picture: u64) -> bool {
    let (Some(groups), Some(all)) = (mem::u32(table), mem::u64(table + 8)) else { return false };
    if !groups.is_power_of_two() || all < 0x1_0000 {
        return false;
    }
    let mark = picture as u8 & 0x7f;
    for step in 0..groups.min(64) {
        let group = all as usize + ((picture as u32 >> 7).wrapping_add(step) & (groups - 1)) as usize * 0x110;
        let mut marks = [0u8; 16];
        if !mem::bytes(group, &mut marks) {
            return false;
        }
        if (0..16).any(|i| marks[i] == mark && mem::u64(group + 16 + i * 16) == Some(picture)) {
            return true;
        }
        if marks.contains(&0x80) {
            return false;
        }
    }
    false
}

/// The pictures of Lucia and of everyone who can take her place.
fn everyones() -> impl Iterator<Item = u64> {
    [LUCIA, LUCIA_PHOTO, LUCIA_RACER, MANDY_PHOTO, VICKI, VICKI_PHOTO, VICKI_AVATAR, men::JASONS_PICTURE].into_iter().chain(people::ALL.iter().flat_map(|p| [p.picture, p.other_picture])).chain(men::ALL.iter().map(|m| m.picture)).filter(|p| *p != 0)
}

fn whose(picture: u64) -> &'static str {
    match picture {
        LUCIA | LUCIA_PHOTO => "Lucia",
        LUCIA_RACER => "Lucia, as a racer",
        men::JASONS_PICTURE => "Jason",
        MANDY_PHOTO => "Mandy",
        VICKI | VICKI_PHOTO | VICKI_AVATAR => "Vicki",
        _ => people::ALL.iter().find(|p| p.picture == picture || p.other_picture == picture).map(|p| p.name).or_else(|| men::ALL.iter().find(|m| m.picture == picture).map(|m| m.name)).unwrap_or("another"),
    }
}

/// A list of one key, as the game's loader takes it.
#[repr(C)]
struct OneKey {
    keys: *const u64,
    count: u32,
    key: u64,
}

/// A frame's picture is about to be loaded: the one to be shown is, in its place.
unsafe extern "C" fn picture_loaded(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    let list = regs.rdx as usize;
    if mem::u32(list + 8) != Some(1) {
        return;
    }
    let Some(asked) = mem::u64(list).and_then(|keys| mem::u64(keys as usize)) else { return };
    let given = given_for(asked);
    if given == asked {
        return;
    }
    // One list for each key, kept: there are four at most.
    static LISTS: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());
    let Ok(mut lists) = LISTS.lock() else { return };
    let at = match lists.iter().find(|l| l.0 == given) {
        Some(l) => l.1,
        None => {
            let one = Box::leak(Box::new(OneKey { keys: std::ptr::null(), count: 1, key: given }));
            one.keys = &one.key;
            let at = one as *const OneKey as usize;
            lists.push((given, at));
            at
        }
    };
    regs.rdx = at as u64;
    if PICTURES_SAID.fetch_add(1, Relaxed) < 200 {
        say(format_args!("picture: {asked:016x} is asked for, {given:016x} is loaded in its place"));
    }
}

/// Allow the specific Custom Radio detour, keeping the untouched bytes and original call check.
/// We do not call WORDS_OF ourselves; names use FIND_ENTRY directly.
fn words_of_prefix_ok(code: &[u8], site: usize, radio_relay: impl FnOnce(usize) -> bool) -> bool {
    if code == WORDS_OF_PROLOGUE { return true; }
    if code.len() != WORDS_OF_PROLOGUE.len() || code[0] != 0xE9
        || code[5..] != WORDS_OF_PROLOGUE[5..] { return false; }
    let displacement = i32::from_le_bytes(code[1..5].try_into().unwrap());
    let Some(relay) = site.checked_add(5).and_then(|next| next.checked_add_signed(displacement as isize)) else { return false; };
    radio_relay(relay)
}

/// The observed radio hook uses jmp [rip+0] to code inside its loaded ASI.
fn radio_relay_target(code: &[u8]) -> Option<usize> {
    if code.len() != 14 || code[..6] != [0xFF, 0x25, 0, 0, 0, 0] { return None; }
    usize::try_from(u64::from_le_bytes(code[6..14].try_into().ok()?)).ok().filter(|target| *target != 0)
}

fn radio_relay(relay: usize) -> bool {
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetModuleHandleExA, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};
    let mut code = [0u8; 14];
    if !mem::bytes(relay, &mut code) { return false; }
    let Some(target) = radio_relay_target(&code) else { return false; };
    let mut owner: HMODULE = std::ptr::null_mut();
    unsafe {
        let radio = GetModuleHandleA(b"gta6-custom-radio.asi\0".as_ptr());
        !radio.is_null() && GetModuleHandleExA(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            target as *const u8, &mut owner,
        ) != 0 && owner == radio
    }
}

/// Apart from the mod's other hooks: when this cannot be placed, the rest works as before.
pub fn install(base: usize) {
    BASE.store(base, Relaxed);
    let is = |rva: usize, bytes: &[u8]| {
        let mut b = vec![0u8; bytes.len()];
        mem::bytes(base + rva, &mut b) && b == bytes
    };
    let mut call = [0u8; 5];
    let mut words_of = [0u8; WORDS_OF_PROLOGUE.len()];
    let checks = [
        is(LOCK, &LOCK_PROLOGUE),
        is(UNLOCK, &UNLOCK_PROLOGUE),
        mem::bytes(base + WORDS_OF, &mut words_of) && words_of_prefix_ok(&words_of, base + WORDS_OF, radio_relay) && mem::bytes(base + WORDS_OF_FINDS, &mut call) && hook::is_call_to(&call, base + WORDS_OF_FINDS, base + FIND_ENTRY),
        is(FIND_ENTRY + FIND_ENTRY_PROLOGUE.len(), &FIND_ENTRY_REST),
        // As the game has it, or a whole jump (`jmp [rip]` or `jmp rel32`) to who hooked it.
        is(FIND_ENTRY, &FIND_ENTRY_PROLOGUE) || is(FIND_ENTRY, &[0xFF, 0x25, 0, 0, 0, 0]) || is(FIND_ENTRY, &[0xE9]),
    ];
    if checks == [true; 5] {
        NAMES_ON.store(true, Relaxed);
        say(format_args!("names: {} texts looked after{}", NAMED.len(), if is(FIND_ENTRY, &FIND_ENTRY_PROLOGUE) { "" } else { " (through VISE)" }));
    } else {
        say(format_args!("names: the game's texts are not as expected ({checks:?}): Lucia's name stays"));
    }
    let placed = patches(base).and_then(|p| hook::write_live(&p));
    match placed {
        Ok(()) => {
            KEEP_ON.store(is(LOAD, &LOAD_PROLOGUE) && is(IS_IN, &IS_IN_PROLOGUE), Relaxed);
            say(format_args!("picture: 2 hooks placed{}", if KEEP_ON.load(Relaxed) { ", the partner's are kept in memory" } else { "; the loader is not as expected: none is kept" }));
        }
        Err(e) => say(format_args!("picture: NOT placed, the phone keeps its own: {e}")),
    }
}

fn patches(base: usize) -> Result<Vec<Patch>, String> {
    let find = base + FIND_PICTURE;
    let mut found = [0u8; FIND_PICTURE_PROLOGUE.len()];
    if !mem::bytes(find, &mut found) || found != FIND_PICTURE_PROLOGUE {
        return Err(format!("picture found: bytes at {find:#x} are {found:02x?}"));
    }
    Ok(vec![
        hook::redirect_call(base + LOAD_SITE, base + LOAD, picture_loaded, false, "picture loaded")?,
        hook::replace_entry(find, &FIND_PICTURE_PROLOGUE, &change_over(PAIRS.as_ptr() as usize, find + FIND_PICTURE_PROLOGUE.len()), "picture found")?,
    ])
}

/// The texts that name Lucia, Mandy or Vicki in one of the game's 13 languages (read 2026-12-16 from 1.0.2.1),
/// without the spoken ones, the St. Lucia lighthouse and Mandy Moore.
#[rustfmt::skip]
const NAMED: &[u32] = &[
    0x0001_768b, 0x000d_a605, 0x0082_ec87, 0x0087_a099, 0x00c4_7de7, 0x0131_312f, 0x01e6_79b2, 0x020f_6b85, 0x0277_24df, 0x02ac_22df, 0x0307_527a, 0x032a_64e9,
    0x0365_afea, 0x0373_1e31, 0x0388_9453, 0x0389_ea0f, 0x03ff_f36e, 0x044e_29fa, 0x0531_280e, 0x0580_3b60, 0x059b_780a, 0x05f1_bd2e, 0x061c_4099, 0x0630_dcde,
    0x0666_3381, 0x06b5_4139, 0x0724_0767, 0x0764_8480, 0x079f_8707, 0x07ca_5c21, 0x0800_5afe, 0x08b3_2063, 0x091b_4793, 0x095a_2900, 0x099d_e54f, 0x0a53_8a12,
    0x0ad9_ce94, 0x0afd_c8d6, 0x0b16_c771, 0x0b18_c0e0, 0x0b51_a8c5, 0x0c28_85ed, 0x0c28_e85e, 0x0c75_449f, 0x0cca_fd86, 0x0cec_aaca, 0x0d53_10e1, 0x0d53_530f,
    0x0d59_f0ad, 0x0dac_dead, 0x0dfb_ea52, 0x0e32_99a2, 0x0e44_80a6, 0x0edc_e9bf, 0x0f6c_bf50, 0x0f7b_3dfe, 0x0f7b_8ac4, 0x0fdb_b2ec, 0x0fe7_099d, 0x1021_f1d1,
    0x1081_defc, 0x113a_36ef, 0x1165_2fb2, 0x11c9_481d, 0x11ce_1ee2, 0x12bf_b138, 0x1344_7ef2, 0x1394_2b9c, 0x13c9_dfee, 0x1442_e0ee, 0x15f4_d5af, 0x15f9_7d28,
    0x166a_0437, 0x1687_7e8a, 0x16fd_dc02, 0x17c0_99c6, 0x1821_5c27, 0x189a_df02, 0x18ac_ee47, 0x18cb_2583, 0x1996_0277, 0x19f4_89fe, 0x1a2b_d835, 0x1a8c_5b6a,
    0x1aa2_d84d, 0x1aad_c512, 0x1b05_23d6, 0x1b17_1895, 0x1ba1_908b, 0x1ca0_0095, 0x1cbe_e19f, 0x1ced_2f80, 0x1d1a_9422, 0x1d39_bcd7, 0x1d81_1f39, 0x1e1b_d359,
    0x1e32_61f0, 0x1e47_609f, 0x1e7d_e32b, 0x1f77_8757, 0x1f7b_d063, 0x1f7f_b903, 0x1fd4_5c87, 0x2004_1916, 0x20f9_f07f, 0x2124_1135, 0x2158_2acc, 0x2166_9bba,
    0x21af_a8ea, 0x21d4_d8a8, 0x2227_ebc8, 0x2248_17ef, 0x224e_9a8c, 0x2383_8d6c, 0x23f5_28e8, 0x2426_21ca, 0x243e_2539, 0x2498_7bb5, 0x2562_d88f, 0x25b6_72a2,
    0x25c4_5e20, 0x2650_9418, 0x267b_98c1, 0x2779_40c2, 0x277e_0349, 0x27bb_44cc, 0x2832_6cf0, 0x28bb_39a0, 0x2933_3fa6, 0x299e_3b8f, 0x29d7_bf23, 0x2a0f_c64c,
    0x2a49_28cb, 0x2ad3_8f85, 0x2b2e_8bc0, 0x2b4b_c464, 0x2b4f_0009, 0x2b7c_b84d, 0x2c04_12c8, 0x2cdb_7ed5, 0x2cf6_1041, 0x2cf7_7844, 0x2d00_bc68, 0x2d1a_562a,
    0x2d29_36c4, 0x2dd0_a744, 0x2e3b_1469, 0x2e75_5ae2, 0x2e78_7893, 0x2e9d_ccd6, 0x2ec3_3c5b, 0x2ec6_fa56, 0x2ed6_660d, 0x2ef9_30c5, 0x2f78_8fed, 0x2f81_24f4,
    0x2faf_21cc, 0x2fec_f3e8, 0x3034_6b26, 0x3078_301e, 0x3144_c0ef, 0x3293_0b90, 0x3314_5697, 0x3316_98a7, 0x333d_f4ff, 0x339e_1c48, 0x33a7_eb65, 0x345f_c923,
    0x3488_be84, 0x348f_f1dc, 0x3502_582b, 0x351e_180c, 0x3524_4a98, 0x3565_edea, 0x3574_01b9, 0x35a5_654c, 0x3622_1223, 0x365a_68a8, 0x366e_e206, 0x36a5_6863,
    0x36f9_d1d6, 0x3706_d937, 0x379c_d071, 0x37a1_071f, 0x37b8_0ae1, 0x37e5_86ff, 0x37ed_7c42, 0x380b_dd19, 0x388f_8ca4, 0x38b2_332c, 0x390f_fe3f, 0x3990_4ccd,
    0x39ac_af09, 0x3a0d_0930, 0x3ac5_82d5, 0x3b18_36b0, 0x3b43_2430, 0x3c67_786a, 0x3cc3_aafb, 0x3cff_47dd, 0x3d3c_f5e0, 0x3d4f_b052, 0x3dad_a528, 0x3dc2_bd03,
    0x3dd3_e71f, 0x3e5a_68a3, 0x3e67_76c4, 0x3e85_9ded, 0x3ea5_a7e3, 0x3ebe_08da, 0x3ecc_cc9c, 0x3f88_9fff, 0x3fab_d680, 0x3fdd_93de, 0x401f_6058, 0x4033_77e0,
    0x403e_e8d3, 0x414b_35b2, 0x41b6_546b, 0x41f9_28f8, 0x4208_1a61, 0x4249_0472, 0x424e_bbb8, 0x43e4_66ce, 0x4457_2089, 0x44ca_d60a, 0x44e2_5d18, 0x4531_f2dd,
    0x4582_4fee, 0x45b9_6571, 0x462f_cce1, 0x4630_f5ee, 0x4664_7cd1, 0x4676_26b6, 0x4676_9bca, 0x4676_b8a3, 0x46fb_c8a8, 0x46ff_33cc, 0x474a_1c5c, 0x4757_181c,
    0x4782_7255, 0x47a4_ef91, 0x47ea_2de5, 0x480b_7428, 0x483d_bc9b, 0x488d_ec29, 0x48a5_5122, 0x48d0_6e9b, 0x48d8_9e37, 0x4926_4f7d, 0x49b5_6050, 0x49b6_43bb,
    0x49f6_0b49, 0x4a0e_4751, 0x4a20_4dde, 0x4a50_0d1c, 0x4aab_ade4, 0x4aaf_cb54, 0x4b5e_b8d0, 0x4c47_3970, 0x4c60_dbf4, 0x4c6e_f702, 0x4d92_5697, 0x4da6_35f4,
    0x4db7_80e3, 0x4db8_e029, 0x4e8f_e4b0, 0x4ea8_4c51, 0x4ec0_9559, 0x4ec1_d9b6, 0x4ee1_4ef7, 0x4efb_625e, 0x4f0c_df42, 0x4f19_9a7a, 0x4f21_1a10, 0x4f65_5a75,
    0x4f92_94ca, 0x5007_5784, 0x50b4_2c51, 0x50c7_e572, 0x50e3_0fca, 0x5198_98f0, 0x522f_f13f, 0x527b_9351, 0x52a8_6d17, 0x52ab_f5e4, 0x52b8_7568, 0x5332_52bf,
    0x533d_f973, 0x53d4_c5e0, 0x53ef_90fa, 0x5461_5b8c, 0x5514_036f, 0x5527_2d1f, 0x557a_f31c, 0x5597_c8a5, 0x560a_ae26, 0x5651_c180, 0x56e2_3d33, 0x5708_3da6,
    0x57be_027b, 0x57ca_a6b3, 0x57d9_b99a, 0x57e6_3398, 0x5827_432e, 0x58ac_6d7e, 0x5900_f1d4, 0x592c_1de3, 0x5939_08e5, 0x5985_b4cf, 0x59cd_64c8, 0x5adb_9a61,
    0x5ae2_9ea4, 0x5b1a_a9d5, 0x5bae_946f, 0x5bf8_f496, 0x5c8b_1224, 0x5c8d_6296, 0x5c97_0848, 0x5d69_b36d, 0x5db4_fe17, 0x5db5_8977, 0x5e0d_9ae1, 0x5e66_2f14,
    0x5ed4_309e, 0x5f69_6658, 0x5f6e_5283, 0x5fd6_0f1e, 0x600f_6f33, 0x607e_9d90, 0x609e_c45b, 0x6108_f517, 0x6129_1fad, 0x6140_aaae, 0x6158_9ab0, 0x61d3_031d,
    0x6299_fd28, 0x632a_5e6a, 0x6332_219b, 0x635a_d8fa, 0x6373_cbac, 0x639c_6415, 0x63a9_6f75, 0x63c5_dda1, 0x63ca_ae00, 0x63ef_ce86, 0x63f7_0711, 0x6421_7917,
    0x652d_2412, 0x6589_e530, 0x659f_dd1e, 0x65ac_b9cd, 0x65ca_2fa1, 0x65f7_808e, 0x661d_6dc1, 0x6657_c810, 0x66c0_e88b, 0x66cb_5d67, 0x66f3_8ded, 0x674b_b72a,
    0x6764_a5b6, 0x6793_1268, 0x6803_1568, 0x680c_1e6c, 0x6832_b5f0, 0x689a_b604, 0x689d_5051, 0x68dd_cbba, 0x6921_7754, 0x6964_7cd3, 0x6973_6d1c, 0x6ad2_95f0,
    0x6b61_95d7, 0x6b7f_53d4, 0x6bc9_9825, 0x6bed_805b, 0x6c07_da76, 0x6c6c_b2cd, 0x6ce1_0248, 0x6d51_8877, 0x6d64_d120, 0x6d6b_a4df, 0x6d8d_548d, 0x6e47_045d,
    0x6ee3_3ba4, 0x6f40_85e6, 0x6f41_5d71, 0x6f73_f28e, 0x6fc0_1936, 0x70d7_0afc, 0x712e_9b92, 0x7148_50d5, 0x71a6_61c7, 0x71ad_4c20, 0x71c3_1a94, 0x7247_5c7e,
    0x72a3_9bb5, 0x730e_955a, 0x7320_588e, 0x735e_3031, 0x73d6_2026, 0x7462_a85a, 0x74e0_fd0e, 0x74e2_e42f, 0x74f0_5588, 0x7502_04fd, 0x7565_02df, 0x75d4_28e8,
    0x75ee_cdc8, 0x7609_f9ef, 0x761a_130a, 0x7632_1373, 0x767b_aab6, 0x7686_e216, 0x7718_1506, 0x7743_a958, 0x7754_cc06, 0x7758_da75, 0x77a5_fcce, 0x77ad_05d7,
    0x77b0_f65e, 0x782c_9a75, 0x7861_674c, 0x7866_b6d2, 0x787b_7875, 0x7897_3167, 0x78db_aac3, 0x78eb_1c29, 0x7901_c2fd, 0x7931_c78a, 0x7992_15d0, 0x79da_b905,
    0x7ab1_e160, 0x7aec_78ab, 0x7b0a_db1b, 0x7b57_cfb6, 0x7c71_7d2a, 0x7cad_b586, 0x7cd5_b7b0, 0x7cec_a0c6, 0x7d46_1bf1, 0x7df8_55dd, 0x7dff_1ebd, 0x7e8a_f2e5,
    0x7f3c_e1a3, 0x7f49_b046, 0x7f95_e99f, 0x8044_f0ed, 0x805c_b653, 0x8072_9c12, 0x8073_29c2, 0x8122_0b96, 0x8143_9ccd, 0x8196_1f83, 0x81c4_0e33, 0x828d_6e9c,
    0x82d1_e788, 0x82ec_71c2, 0x8331_d962, 0x8366_b861, 0x8368_aa98, 0x8409_81f4, 0x8497_7251, 0x84a4_77b4, 0x84f6_9d47, 0x8562_ff34, 0x8589_70b5, 0x8590_3ab7,
    0x85d3_8510, 0x86c1_1fce, 0x8725_60c6, 0x87f4_92a6, 0x881c_78b4, 0x8876_b32c, 0x8896_0990, 0x88a6_c1e0, 0x88db_0faf, 0x88e4_ebfb, 0x892f_8e14, 0x89f4_50be,
    0x8b01_a69f, 0x8b28_99f3, 0x8bb0_d35a, 0x8c53_7e88, 0x8c6a_43b1, 0x8d4a_9dd1, 0x8d81_2e2d, 0x8dab_1afc, 0x8e20_d9bf, 0x8e41_4f47, 0x8e60_3c73, 0x8e9b_2c92,
    0x8fea_9fe3, 0x90f8_228c, 0x9116_da3c, 0x9122_d0be, 0x9129_dbec, 0x9136_f88e, 0x919a_a3e7, 0x9229_5fdb, 0x94d3_f99c, 0x94e0_e128, 0x956f_7ddd, 0x960c_08ec,
    0x9694_f01f, 0x96ee_0985, 0x970c_4262, 0x9722_a20d, 0x974f_f613, 0x982e_7f60, 0x987c_a417, 0x98ca_27d1, 0x98eb_61b2, 0x992f_7325, 0x9950_0083, 0x999e_95fb,
    0x99ef_1346, 0x9a16_f9f2, 0x9a5a_36be, 0x9a65_d04c, 0x9aa5_363d, 0x9ae6_9219, 0x9b5e_19a9, 0x9bbe_b63c, 0x9bfe_fcb3, 0x9c65_aa9d, 0x9d2c_bcea, 0x9e1d_f43a,
    0x9e3a_820c, 0x9e5f_e730, 0x9e8a_4479, 0x9ee5_dc40, 0x9f51_79cc, 0x9fb1_761b, 0x9fbe_9f09, 0x9fe3_71d9, 0xa041_fc64, 0xa09f_aad3, 0xa1d2_b846, 0xa26d_02fa,
    0xa273_da0b, 0xa282_5b11, 0xa2cc_4434, 0xa39a_4ec9, 0xa405_c9e8, 0xa417_5456, 0xa47f_3390, 0xa4a5_ece2, 0xa4b4_b242, 0xa4e7_bbfe, 0xa531_80f1, 0xa56e_0efa,
    0xa580_6882, 0xa68e_d6a6, 0xa6c6_0964, 0xa6e8_98ed, 0xa765_7e20, 0xa76c_1e25, 0xa832_40bc, 0xa860_14ce, 0xa93b_0878, 0xa995_34c5, 0xaa18_621a, 0xaa2a_1581,
    0xab09_2973, 0xab3b_3738, 0xab58_9405, 0xab9f_349a, 0xabc6_9017, 0xabdf_9be0, 0xac26_ea9e, 0xaca0_51f0, 0xacb2_96a4, 0xacd4_48f1, 0xacdc_0d6e, 0xad6d_ce33,
    0xad92_99a3, 0xae0f_08e2, 0xae99_9917, 0xaeb0_9881, 0xaebd_2dc4, 0xaf03_1874, 0xb020_de74, 0xb034_2a97, 0xb03c_f56b, 0xb090_e63f, 0xb0de_34b6, 0xb15a_fa8a,
    0xb185_6612, 0xb2a5_001c, 0xb2d6_34eb, 0xb2eb_528f, 0xb2ff_b4a8, 0xb324_c68f, 0xb36a_a767, 0xb376_694e, 0xb385_6033, 0xb43f_72b7, 0xb474_c693, 0xb47c_45df,
    0xb4d4_769b, 0xb4df_16d2, 0xb54a_f29e, 0xb582_5cd8, 0xb59b_6c9a, 0xb5dd_7a7d, 0xb614_6a4a, 0xb676_0c8f, 0xb6db_2127, 0xb6ef_7835, 0xb735_ae0e, 0xb7c2_e43e,
    0xb7e5_dee0, 0xb81e_4667, 0xb8aa_4189, 0xb8dd_3cce, 0xb958_715c, 0xb9ba_4664, 0xba52_d3a0, 0xbaff_d2a7, 0xbbb4_25ee, 0xbbe4_da7a, 0xbbf0_2ae7, 0xbbf3_5e27,
    0xbc09_a269, 0xbc20_d963, 0xbc4e_7438, 0xbc7d_61d4, 0xbd7d_4595, 0xbda6_1734, 0xbe0c_ff43, 0xbe33_53bf, 0xbeb2_4578, 0xbef5_789e, 0xbf1b_c618, 0xbf7b_1c6f,
    0xbf7c_2cd8, 0xbfe5_043b, 0xc039_ad29, 0xc054_048b, 0xc0bb_74c5, 0xc0ee_c830, 0xc121_29cd, 0xc1c1_ad84, 0xc21f_a8ff, 0xc347_ecb0, 0xc3b7_cb28, 0xc411_ae7f,
    0xc54f_c165, 0xc55a_8558, 0xc58e_aba0, 0xc5d6_edc9, 0xc63a_5d0e, 0xc65c_396d, 0xc686_e1a6, 0xc7b8_b796, 0xc896_c94f, 0xc982_bd7e, 0xc9ac_9a0a, 0xc9bb_c9bc,
    0xc9f9_c3cd, 0xcae7_907f, 0xcb2e_6356, 0xcb44_02b8, 0xcb70_1e17, 0xcb84_e839, 0xcbb9_91b6, 0xcc07_53f0, 0xcc55_9d00, 0xccef_81e1, 0xcd71_4d91, 0xcde7_ca87,
    0xceca_0849, 0xcefe_272b, 0xcf7b_c6a0, 0xcfa5_326d, 0xcff3_595e, 0xcff7_6a8d, 0xd016_9ed8, 0xd029_0701, 0xd058_36b4, 0xd080_4357, 0xd0ae_f80c, 0xd0b1_4983,
    0xd0bb_a3ea, 0xd0d7_1978, 0xd120_95ec, 0xd13a_253e, 0xd19d_d3c6, 0xd1b0_1d61, 0xd1e5_1597, 0xd226_5c44, 0xd272_8351, 0xd2d5_f922, 0xd333_dfa1, 0xd343_1ec7,
    0xd345_8387, 0xd349_6f27, 0xd3b1_423a, 0xd3c9_8455, 0xd41a_6cce, 0xd431_1a67, 0xd45c_a86b, 0xd473_c12a, 0xd47b_dc2a, 0xd557_c92f, 0xd571_34b3, 0xd5c8_a0cc,
    0xd603_7885, 0xd60a_a65f, 0xd65e_da04, 0xd6b4_7abf, 0xd6e0_6594, 0xd70e_c32e, 0xd740_13af, 0xd789_863f, 0xd7ac_8b5d, 0xd7b3_091f, 0xd7b4_0383, 0xd7bf_f1ef,
    0xd7fb_1ba4, 0xd808_be40, 0xd80e_e344, 0xd813_cca2, 0xd83b_f5de, 0xd84c_41f7, 0xd856_5bd6, 0xd89b_f552, 0xd91a_04f3, 0xd98a_d52f, 0xd9bf_1307, 0xd9dd_071a,
    0xd9e9_9b1e, 0xda70_5f11, 0xdae1_7301, 0xdafa_a537, 0xdb48_2afb, 0xdb5a_4b88, 0xdb96_6431, 0xdb97_3296, 0xdbc9_9c5d, 0xdc0a_34be, 0xdd35_1b72, 0xddc2_825e,
    0xde5f_1702, 0xde9f_c050, 0xdf3c_7904, 0xdf42_5a68, 0xdf74_29dc, 0xdf82_cbd8, 0xdffc_8f7d, 0xe078_0718, 0xe0fe_bbc7, 0xe122_4f1b, 0xe146_9517, 0xe165_a331,
    0xe19e_c02d, 0xe31c_d48c, 0xe362_0903, 0xe37c_0e60, 0xe506_ef8b, 0xe53d_d0d5, 0xe573_6134, 0xe5a7_6bc9, 0xe621_946b, 0xe639_a0d9, 0xe688_da18, 0xe696_340c,
    0xe6a6_8cda, 0xe6db_6abc, 0xe6e3_e7ee, 0xe813_fad4, 0xe852_c634, 0xe8fa_26c2, 0xe90f_7269, 0xe915_733b, 0xe927_a1dc, 0xe933_457d, 0xe939_1ce1, 0xe980_a018,
    0xea64_e1d0, 0xeab4_8702, 0xeab9_412c, 0xeb2c_3a0a, 0xeb3e_636e, 0xeb54_2b54, 0xeb5d_d316, 0xebdf_f3a7, 0xec5e_db03, 0xedf3_a7ab, 0xee32_cd68, 0xee41_9864,
    0xeea5_cddd, 0xeec4_5621, 0xeeec_9d4e, 0xef44_0937, 0xefeb_4908, 0xeff9_8ea2, 0xf00d_3b91, 0xf03d_5cbf, 0xf079_d540, 0xf0be_e00f, 0xf0e3_d84b, 0xf116_7027,
    0xf1b9_539e, 0xf28e_7484, 0xf304_6e1a, 0xf331_df3f, 0xf478_1bca, 0xf484_4055, 0xf497_8e6a, 0xf4d7_169c, 0xf50e_9964, 0xf556_6e2f, 0xf5be_60dd, 0xf61b_b49f,
    0xf740_7683, 0xf84d_6c36, 0xf89b_dcfd, 0xf8a3_499b, 0xf8a8_ae29, 0xf91e_d17a, 0xf9fe_036d, 0xfa11_caf4, 0xfa6b_7e6d, 0xfaa7_56a7, 0xfac9_4707, 0xfb5d_bc80,
    0xfb67_f47e, 0xfb68_c57b, 0xfb9b_d181, 0xfbb0_6746, 0xfbe3_132f, 0xfbfa_459f, 0xfd51_3b01, 0xfe2f_136c, 0xfe34_d70b, 0xfe3d_c9b5, 0xff43_3f8f, 0xff5e_c45f,
    0xff9c_db30, 0xff9d_cd73,
];

/// Those that call Lucia by her short name, where it is hers for certain ("Hey Lu, ...").
#[rustfmt::skip]
const LU: &[u32] = &[
    0x0082_ec87, 0x05f1_bd2e, 0x0f6c_bf50, 0x113a_36ef, 0x1b17_1895, 0x2158_2acc, 0x2248_17ef, 0x2d00_bc68, 0x348f_f1dc, 0x3524_4a98, 0x3706_d937, 0x3b43_2430,
    0x3e85_9ded, 0x3f88_9fff, 0x46fb_c8a8, 0x48d8_9e37, 0x4926_4f7d, 0x4aaf_cb54, 0x4c47_3970, 0x4e8f_e4b0, 0x52a8_6d17, 0x52ab_f5e4, 0x58ac_6d7e, 0x5adb_9a61,
    0x5e66_2f14, 0x5f6e_5283, 0x609e_c45b, 0x6421_7917, 0x6589_e530, 0x6793_1268, 0x6bed_805b, 0x6ee3_3ba4, 0x735e_3031, 0x74e0_fd0e, 0x74e2_e42f, 0x74f0_5588,
    0x7743_a958, 0x7861_674c, 0x7897_3167, 0x8562_ff34, 0x88e4_ebfb, 0x8e20_d9bf, 0x9694_f01f, 0x974f_f613, 0x987c_a417, 0x98eb_61b2, 0xa4a5_ece2, 0xa531_80f1,
    0xa580_6882, 0xa995_34c5, 0xabc6_9017, 0xaca0_51f0, 0xacb2_96a4, 0xb8aa_4189, 0xbfe5_043b, 0xc982_bd7e, 0xcefe_272b, 0xcfa5_326d, 0xd016_9ed8, 0xd029_0701,
    0xd272_8351, 0xd571_34b3, 0xd7b4_0383, 0xd856_5bd6, 0xd9dd_071a, 0xdae1_7301, 0xe0fe_bbc7, 0xe696_340c, 0xe813_fad4, 0xe915_733b, 0xeb54_2b54, 0xef44_0937,
    0xf331_df3f, 0xf484_4055, 0xf5be_60dd, 0xf84d_6c36, 0xfb67_f47e, 0xfbe3_132f, 0xfe34_d70b,
];

/// The places and their bytes, for the test against the game's file.
#[cfg(test)]
pub(crate) const AS_READ: [(usize, &[u8]); 8] = [
    (WORDS_OF, &WORDS_OF_PROLOGUE),
    (FIND_ENTRY + FIND_ENTRY_PROLOGUE.len(), &FIND_ENTRY_REST),
    (LOCK, &LOCK_PROLOGUE),
    (UNLOCK, &UNLOCK_PROLOGUE),
    (FIND_ENTRY, &FIND_ENTRY_PROLOGUE),
    (FIND_PICTURE, &FIND_PICTURE_PROLOGUE),
    (LOAD, &LOAD_PROLOGUE),
    (IS_IN, &IS_IN_PROLOGUE),
];
/// The last two: a picture's size and its drawing find it by the routine that leads there.
#[cfg(test)]
pub(crate) const CALLS: [(usize, usize); 7] = [
    (WORDS_OF_FINDS, FIND_ENTRY),
    (0x1cd_5283, LOCK),
    (0x1cd_52ad, UNLOCK),
    (0x4f6_6985, FIND_PICTURE),
    (LOAD_SITE, LOAD),
    (0x15b_e977, 0x4f6_6960),
    (0x403_7a28, 0x4f6_6960),
];

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: [&[&str]; 2] = [&[], &[]];

    #[test]
    fn radio_name_compat() {
        let site = 0x10000usize;
        assert!(words_of_prefix_ok(&WORDS_OF_PROLOGUE, site, |_| panic!("pristine needs no relay")));
        let mut hooked = WORDS_OF_PROLOGUE;
        hooked[..5].copy_from_slice(&[0xE9, 0xFB, 0xEF, 0xFF, 0xFF]);
        assert!(words_of_prefix_ok(&hooked, site, |relay| relay == 0xF000));
        assert!(!words_of_prefix_ok(&hooked, site, |_| false));
        let mut bad = hooked;
        bad[5] ^= 1;
        assert!(!words_of_prefix_ok(&bad, site, |_| true));
        bad = hooked;
        bad[0] = 0xE8;
        assert!(!words_of_prefix_ok(&bad, site, |_| true));
        assert!(!words_of_prefix_ok(&hooked[..5], site, |_| true));
        let mut relay = [0u8; 14];
        relay[..6].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
        assert_eq!(radio_relay_target(&relay), None);
        relay[6..].copy_from_slice(&0x1234u64.to_le_bytes());
        assert_eq!(radio_relay_target(&relay), Some(0x1234));
        relay[2] = 1;
        assert_eq!(radio_relay_target(&relay), None);
    }

    #[test]
    fn her_name_and_nothing_else() {
        let m = |words| renamed(words, "Lucia", "Mandy", NONE);
        assert_eq!(m("Lucia").as_deref(), Some("Mandy"));
        assert_eq!(m("Follow ~o~Lucia~s~").as_deref(), Some("Follow ~o~Mandy~s~"));
        assert_eq!(m("~BLIP_PICKER_LUCIA~ Lucia's Hair").as_deref(), Some("~BLIP_PICKER_LUCIA~ Mandy's Hair"));
        assert_eq!(m("@LuciaCaminos").as_deref(), Some("@MandyCaminos"));
        assert_eq!(m("JASON & LUCIA").as_deref(), Some("JASON & MANDY"));
        assert_eq!(m("ciao lucia how r u doing?").as_deref(), Some("ciao mandy how r u doing?"));
        assert_eq!(m("~BLIP_PICKER_LUCIA~ Wardrobe"), None);
        assert_eq!(m("~sl:0.0:3.6~Lucia. Lucia..."), None);
        assert_eq!(m("Jason"), None);
        assert_eq!(renamed("Pídele a Lucía que conduzca.", "Lucía", "Vicki", NONE).as_deref(), Some("Pídele a Vicki que conduzca."));
        assert_eq!(renamed("ルシアと話す", "ルシア", "マンディ", NONE).as_deref(), Some("マンディと話す"));
        assert_eq!(renamed("ガルシア", "ルシア", "マンディ", NONE), None);
        assert_eq!(renamed("Lucia", "", "Mandy", NONE), None);
    }

    #[test]
    fn the_two_change_places() {
        let v = |words, short| renamed(words, "Lucia", "Vicki", if short { [&[], &["Vick", "Vic"]] } else { NONE });
        assert_eq!(renamed("Follow ~o~Mandy~s~", "Lucia", "Mandy", NONE).as_deref(), Some("Follow ~o~Lucia~s~"));
        assert_eq!(v("Lucia meets Vicki, a dancer", false).as_deref(), Some("Vicki meets Lucia, a dancer"));
        assert_eq!(v("Delights~n~VICKI~n~", false).as_deref(), Some("Delights~n~LUCIA~n~"));
        assert_eq!(v("thanks vic. see u around?", true).as_deref(), Some("thanks lucia. see u around?"));
        assert_eq!(v("Just saw Moses. Thx Vic.", true).as_deref(), Some("Just saw Moses. Thx Lucia."));
        assert_eq!(v("u manager Vick", true).as_deref(), Some("u manager Lucia"));
        assert_eq!(v("victim", true), None);
        assert_eq!(v("Vic", false), None);
        assert_eq!(v("Mandy", false), None);
        let k = |words| renamed(words, "Lucia", "Kat", NONE);
        assert_eq!(k("Lucia, Katzenstreu").as_deref(), Some("Kat, Katzenstreu"));
        assert_eq!(k("Kats Wehen").as_deref(), Some("Lucias Wehen"));
        // Twice is as it was.
        let once = v("Vicki and Lucia, VICKI", false).unwrap();
        assert_eq!(v(&once, false).as_deref(), Some("Vicki and Lucia, VICKI"));
    }

    #[test]
    fn her_own_hairstyle() {
        assert_eq!(hairstyles_name("Mandy", mirror::named(mirror::LABEL).unwrap()), "Mandy Default");
        let names: Vec<String> = mirror::labels().map(|l| hairstyles_name("Mandy", mirror::named(l).unwrap())).collect();
        assert_eq!(names, ["Mandy Default", "Mandy Default"]);
    }

    /// Our code, with a routine of its own after it that answers the key it is handed.
    #[test]
    fn the_pictures_change_places() {
        let near = the_pictures_change_places as *const () as usize;
        // What `FIND_PICTURE` goes on with, here: its eight registers back, and the key answered.
        let back = [0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0x48, 0x89, 0xC8, 0xC3];
        let resume = hook::place(near, &back).unwrap();
        let code = hook::place(near, &change_over(PAIRS.as_ptr() as usize, resume)).unwrap();
        // SAFETY: the code just made, with the argument it takes.
        let find: unsafe extern "system" fn(u64) -> u64 = unsafe { std::mem::transmute(code) };
        let women = roster::ALL.iter().map(|c| c.2).chain([0]);
        for key in women.flat_map(|w| roster::MEN.iter().map(|c| c.2).chain([0]).map(move |m| [w, m])) {
            pictures(key);
            assert!(shown_with(key).len() <= MOST);
            let theirs = people::ALL.iter().flat_map(|p| [p.picture, p.other_picture]).chain(men::ALL.iter().map(|m| m.picture)).chain([men::JASONS_PICTURE]);
            for asked in [LUCIA, LUCIA_PHOTO, LUCIA_RACER, MANDY_PHOTO, VICKI, VICKI_PHOTO, VICKI_AVATAR, 77, 0].into_iter().chain(theirs) {
                let given = shown_with(key).iter().find(|p| p.0 == asked).map_or(asked, |p| p.1);
                assert_eq!(unsafe { find(asked) }, given, "{asked:x} with {key:x?}");
                // What is loaded is what is drawn.
                let (keys, mut regs) = ([asked], unsafe { std::mem::zeroed::<Regs>() });
                let list = OneKey { keys: keys.as_ptr(), count: 1, key: 0 };
                regs.rdx = &list as *const OneKey as u64;
                unsafe { picture_loaded(&mut regs) };
                let loaded = unsafe { &*(regs.rdx as *const OneKey) };
                assert_eq!((loaded.count, unsafe { *loaded.keys }), (1, given), "{asked:x} with {key:x?}");
            }
        }
        pictures([roster::MANDY, 0]);
        assert_eq!((unsafe { find(LUCIA) }, unsafe { find(MANDY_PHOTO) }, unsafe { find(VICKI) }), (MANDY_PHOTO, LUCIA, VICKI));
        // The racer's photo changes with Mandy alone.
        assert_eq!(unsafe { find(LUCIA_RACER) }, MANDY_PHOTO);
        for keys in [[roster::VICKI, 0], [people::ALL[0].key, 0], [0, men::ALL[0].key], [0, 0]] {
            pictures(keys);
            assert_eq!(unsafe { find(LUCIA_RACER) }, LUCIA_RACER, "{keys:x?}");
        }
    }

    /// The game's table of pictures, with one group full and the key in the next.
    #[test]
    fn a_picture_on_a_screen() {
        let mut groups = [[0u64; 34]; 2];
        let first = (LUCIA as u32 >> 7 & 1) as usize;
        let mark = u64::from_le_bytes([LUCIA as u8 & 0x7f; 8]);
        groups[first][0] = mark;
        groups[first][1] = mark;
        groups[1 - first][0] = 0x8080_8080_8080_8000 | (LUCIA & 0x7f);
        groups[1 - first][1] = 0x8080_8080_8080_8080;
        groups[1 - first][2] = LUCIA;
        let table = [2u64, groups.as_ptr() as u64];
        let at = table.as_ptr() as usize;
        assert!(on_screen(at, LUCIA) && !on_screen(at, VICKI) && !on_screen(at, LUCIA ^ 1 << 40));
        assert!(!on_screen([0u64, 0].as_ptr() as usize, LUCIA));
        assert_eq!((whose(LUCIA), whose(VICKI_PHOTO), whose(people::ALL[0].picture), whose(77)), ("Lucia", "Vicki", "Valentina", "another"));
        assert_eq!(everyones().count(), 7 + 8 + 2 + 1 + 4);
        assert_eq!(whose(LUCIA_RACER), "Lucia, as a racer");
        assert_eq!((whose(men::JASONS_PICTURE), whose(men::ALL[1].picture)), ("Jason", "Raul"));
    }

    /// "Lu" in the messages, in the languages there are.
    #[test]
    fn short_names() {
        let label = 0x67931268; // "Knew you could do it, Lu"
        let petra = people::ALL.iter().find(|p| p.id == "petra").unwrap().key;
        let m = |words, lucia, partner| renamed(words, lucia, partner, shorts(petra, label, lucia));
        assert_eq!(m("Knew you could do it, Lu", "Lucia", "Petra").as_deref(), Some("Knew you could do it, Petra"));
        assert_eq!(m("LU! Lulu, Lucia's", "Lucia", "Petra").as_deref(), Some("PETRA! Lulu, Petra's"));
        assert_eq!(m("Петра, Лу! Лулу", "Лусия", "Петра").as_deref(), Some("Лусия, Петра! Лулу"));
        assert_eq!(m("ルーと話す", "ルシア", "ペトラ").as_deref(), Some("ペトラと話す"));
        assert_eq!(m("露西娅，露！", "露西娅", "佩特拉").as_deref(), Some("佩特拉，佩特拉！"));
        assert_eq!(renamed("Lu", "Lucia", "Petra", shorts(petra, LUCIAS_NAME, "Lucia")), None);
        let roxy = people::ALL.iter().find(|p| p.id == "roxy").unwrap();
        assert_eq!(renamed("Hey Lu, Rox was trippin", "Lucia", "Roxy", shorts(roxy.key, 0xd856_5bd6, "Lucia")).as_deref(), Some("Hey Roxy, Lucia was trippin"));
        for p in &people::ALL {
            assert!(p.by_short.iter().all(|l| p.named.contains(l) || NAMED.contains(l)), "{}", p.id);
        }
    }

    /// Jason and the four men, in the languages there are.
    #[test]
    fn the_men() {
        let cal = &men::ALL[0];
        let c = |words, lucia| {
            let (jason, his) = cal.called(lucia);
            renamed(words, jason, his, NONE)
        };
        assert_eq!(c("Find ~o~Cal~s~", "Lucia").as_deref(), Some("Find ~o~Jason~s~"));
        assert_eq!(c("Jason, hope u okay. Been chatting with Cal. CAL!", "Lucia").as_deref(), Some("Cal, hope u okay. Been chatting with Jason. JASON!"));
        assert_eq!(c("Diana Calhoun, ~BLIP_PICKER_JASON~", "Lucia"), None);
        assert_eq!(c("カルとジェイソン、メディカル", "ルシア").as_deref(), Some("ジェイソンとカル、メディカル"));
        assert_eq!(c("칼과 제이슨, 스칼렛", "루시아").as_deref(), Some("제이슨과 칼, 스칼렛"));
        assert_eq!(men::ALL[1].called("Lucía"), ("Jason", "Raúl"));
        assert_eq!(men::ALL[1].called("Lucia"), ("Jason", "Raul"));
        assert!(men::JASONS.windows(2).all(|w| w[0] < w[1]));
        for m in &men::ALL {
            assert!(m.named.windows(2).all(|w| w[0] < w[1]) && m.picture != 0);
            for lucia in people::LUCIA_ELSEWHERE.into_iter().chain(["Lucia", "Lucía"]) {
                let (jason, his) = m.called(lucia);
                assert_eq!(renamed(&format!("{jason}, {his}"), jason, his, NONE), Some(format!("{his}, {jason}")), "{}", m.id);
            }
        }
    }

    /// Both pairs at once, and what is looked after then.
    #[test]
    fn two_pairs() {
        let once = renamed("Jason and Lucia help Dre'Quan", "Lucia", "Kat", NONE).unwrap();
        assert_eq!(renamed(&once, "Jason", "Dre'Quan", NONE).as_deref(), Some("Dre'Quan and Kat help Jason"));
        let (none, both) = (texts([0, 0]), texts([roster::MANDY, men::ALL[0].key]));
        assert_eq!(none, NAMED);
        assert!(both.windows(2).all(|w| w[0] < w[1]) && men::JASONS.iter().chain(men::ALL[0].named).chain(NAMED).all(|l| both.binary_search(l).is_ok()));
    }

    #[test]
    fn the_list() {
        assert!(NAMED.windows(2).all(|w| w[0] < w[1]));
        for label in [LUCIAS_NAME, MANDYS_NAME, VICKIS_NAME].iter().chain(&SHORT).chain(LU) {
            assert!(NAMED.contains(label), "{label:#x}");
        }
        for p in &people::ALL {
            assert!(p.named.iter().all(|l| !NAMED.contains(l)), "{}", p.id);
            assert_eq!((p.called("Lucia"), p.called("Lucía")), (p.name, p.name));
            for lucia in people::LUCIA_ELSEWHERE {
                let words = format!("{lucia}, {}", p.called(lucia));
                assert_eq!(renamed(&words, lucia, p.called(lucia), NONE), Some(format!("{}, {lucia}", p.called(lucia))), "{}", p.id);
            }
        }
    }

    #[test]
    fn a_text_is_read_to_its_end() {
        let long = std::ffi::CString::new("é".repeat(700)).unwrap();
        assert_eq!(words_at(long.as_ptr() as usize), Some("é".repeat(700)));
        assert_eq!(words_at(8), None);
    }
}
