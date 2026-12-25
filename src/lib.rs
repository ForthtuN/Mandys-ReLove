//! The Protagonist Swap mod, a standalone DLL (grown out of the Vicky mod): it loads into the
//! runtime (Darner or larp/CNF), finds the game's image in memory, places its hooks ("a lead
//! wears", `wears`), and reads its settings from `protagonist-swap.ini` (`settings`). This
//! build offers Mandy alone, in place of Lucia, and has no menu (the F5 menu was cut).
//!
//! Two ways in:
//! - as `winmm.dll` beside the runtime's exe (both darner.exe and larp.exe import winmm.dll):
//!   every winmm export is passed on to Windows' own winmm.dll (`exports`);
//! - from Darner's `mods` folder (any name): the exports are then unused.
//!
//! The log is `protagonist-swap.log` beside this DLL.

#![allow(non_snake_case, static_mut_refs, clippy::missing_safety_doc)]


mod anim;
mod event;
mod exports;
mod fitness;
mod hipwear;
mod called;
mod hook;
mod known;
mod letters;
mod mem;
mod men;
mod menu;
mod mirror;
mod orders;
mod people;
mod remembered;
mod roster;
mod settings;
mod slotnames;
mod slots;
mod states;
mod style;
mod tile;
mod waist;
mod waistrigs;
mod wears;
mod zrox;

use std::ffi::c_void;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HMODULE, SYSTEMTIME, TRUE};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::LibraryLoader::{
    DisableThreadLibraryCalls, GetModuleFileNameW, GetModuleHandleW, GetProcAddress, LoadLibraryW,
};
use windows_sys::Win32::System::Memory::{
    MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
};
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemDirectoryW};
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::{CreateMutexW, CreateThread, GetCurrentProcess, GetCurrentProcessId};


const VERSION: &str = "alpha 2.0, Mandy's ReLove 1.4.1+FortuN radio name fix";

/// The game this is for: game_scarlett_master.exe of the Xbox version 1.0.2.1, by its PE header.
const GAME_MACHINE: u16 = 0x8664;
const GAME_TIMESTAMP: u32 = 0x6AF7_83D4;
const GAME_SIZE_OF_IMAGE: u32 = 0x0B06_D000;

/// This DLL's own path, and how it came in.
pub(crate) static SELF_PATH: OnceLock<PathBuf> = OnceLock::new();
static mut AS_PROXY: bool = false;

#[no_mangle]
pub unsafe extern "system" fn DllMain(module: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        DisableThreadLibraryCalls(module);
        let path = module_path(module);
        let as_proxy = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("winmm.dll"));
        let _ = SELF_PATH.set(path);
        AS_PROXY = as_proxy;
        if as_proxy {
            // The host calls winmm (timeBeginPeriod) before any thread of ours runs: the real
            // functions must be in place now. Windows' winmm.dll needs nothing unusual to load.
            bind_real();
        }
        // One copy per process: installed twice (winmm.dll and a VISE plugin, say), the second
        // stays off instead of hooking the game a second time.
        let name: Vec<u16> = format!("Local\\MandyLove-{}", GetCurrentProcessId()).encode_utf16().chain([0]).collect();
        let mutex = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            log("another copy of the mod is already running in this game: this one stays off");
            return TRUE;
        }
        // The thread starts once the loader lock is released.
        CreateThread(std::ptr::null(), 0, Some(worker), std::ptr::null(), 0, std::ptr::null_mut());
    }
    TRUE
}

/// VISE plugin entry (VISE C ABI 1.1, sdk/include/vise.h), so that VISE loads this DLL from its
/// `plugins` folder as `mandy-love.asi` on any runner VISE supports. The mod needs nothing from
/// VISE: DllMain has already started it; this only tells VISE who it is and to keep it loaded.
#[repr(C)]
pub struct ViseStrView {
    data: *const u8,
    len: usize,
}

#[repr(C)]
pub struct VisePluginInfo {
    size: u32,
    abi_major: u16,
    abi_minor: u16,
    name: ViseStrView,
    version: ViseStrView,
    author: ViseStrView,
}

/// The first part of what VISE offers a plugin (vise_host_api_v1).
#[repr(C)]
struct ViseHost {
    size: u32,
    abi_major: u16,
    abi_minor: u16,
    ctx: *mut c_void,
    log: *const c_void,
    register_tick: Option<unsafe extern "C" fn(*mut c_void, unsafe extern "C" fn(*mut c_void, f64), *mut c_void, *mut [u32; 2]) -> i32>,
}

/// Every frame, on the game's script thread.
unsafe extern "C" fn vise_tick(_user: *mut c_void, _seconds: f64) {
    wears::frame();
    states::frame();
    called::frame(true);
    // Reads Lucia's exercise stats; must run on the game's script thread.
    fitness::frame();
}

#[no_mangle]
pub unsafe extern "C" fn vise_plugin_init(host: *const c_void, info: *mut VisePluginInfo) -> i32 {
    if info.is_null() {
        return 1; // VISE_ERR_INVALID_ARG
    }
    let view = |s: &'static str| ViseStrView { data: s.as_ptr(), len: s.len() };
    *info = VisePluginInfo {
        size: std::mem::size_of::<VisePluginInfo>() as u32,
        abi_major: 1,
        abi_minor: 1,
        name: view("mandy-love"),
        version: view(VERSION),
        author: view("Cosatal, from Sweet-Victory's Protagonist Swap Mod"),
    };
    log("loaded by VISE as a plugin");
    let host = host as *const ViseHost;
    if !host.is_null() && (*host).abi_major == 1 && (*host).size as usize >= std::mem::size_of::<ViseHost>() {
        if let Some(register) = (*host).register_tick {
            let mut handle = [0u32; 2];
            let answer = register((*host).ctx, vise_tick, std::ptr::null_mut(), &mut handle);
            log(&format!("VISE calls the mod in every frame: {}", if answer == 0 { "yes".to_string() } else { format!("NO ({answer})") }));
        }
    }
    0 // VISE_OK
}

#[no_mangle]
pub extern "C" fn vise_plugin_shutdown(_host: *const c_void) {}

/// Fills `VS_SLOTS` from Windows' own winmm.dll, by full path (so not this DLL again).
unsafe fn bind_real() {
    let mut dir = [0u16; 260];
    let n = GetSystemDirectoryW(dir.as_mut_ptr(), dir.len() as u32) as usize;
    if n == 0 || n >= dir.len() {
        return;
    }
    let mut path: Vec<u16> = dir[..n].to_vec();
    path.extend("\\winmm.dll".encode_utf16());
    path.push(0);
    let real = LoadLibraryW(path.as_ptr());
    if real.is_null() {
        return;
    }
    for (i, (name, ordinal)) in exports::EXPORTS.iter().enumerate() {
        let proc = if name.is_empty() {
            GetProcAddress(real, *ordinal as usize as *const u8)
        } else {
            let mut z = name.as_bytes().to_vec();
            z.push(0);
            GetProcAddress(real, z.as_ptr())
        };
        exports::VS_SLOTS[i] = proc.map_or(0, |f| f as usize);
    }
}

fn module_path(module: HMODULE) -> PathBuf {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    PathBuf::from(String::from_utf16_lossy(&buf[..n.min(buf.len())]))
}

/// One line at a time: the game's thread and the menu's both write.
static LOG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn log(line: &str) {
    let Some(path) = SELF_PATH.get() else { return };
    let file = path.with_file_name("protagonist-swap.log");
    let _held = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}  {line}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        );
    }
}

unsafe extern "system" fn worker(_: *mut c_void) -> u32 {
    let host = module_path(std::ptr::null_mut());
    let how = if AS_PROXY {
        let bound = exports::VS_SLOTS.iter().filter(|&&s| s != 0).count();
        format!("as winmm.dll ({bound} of {} winmm functions passed on)", exports::COUNT)
    } else {
        "from a mods folder".to_string()
    };
    // The log starts anew once it has grown past 4 MB.
    if let Some(path) = SELF_PATH.get() {
        let file = path.with_file_name("protagonist-swap.log");
        if std::fs::metadata(&file).is_ok_and(|m| m.len() > 4 * 1024 * 1024) {
            let _ = std::fs::remove_file(&file);
        }
    }
    log(&format!(
        "Protagonist Swap {VERSION} loaded {how}; host {} (pid {})",
        host.display(),
        GetCurrentProcessId()
    ));
    // 1.3.3: who else is in the process, for reports from other runners.
    log(&format!("runner: {}", runner_said()));

    // The game's image: looked for every 0.25 s for up to five minutes (the runtime maps it
    // some time after the start).
    let mut game = 0usize;
    let mut seen = Seen::default();
    let mut how = "";
    for i in 0..1200 {
        if let Some(base) = find_game(&mut seen) {
            game = base;
            how = "by its header";
            break;
        }
        // 1.3.3: after ten seconds, also an image whose header a runner left out or changed: told
        // by this build's code at every hook's place.
        if i >= 40 {
            if let Some(base) = find_game_by_code() {
                game = base;
                how = "by its code alone (its header is not the game's)";
                break;
            }
        }
        if i == 40 {
            if let Some(line) = seen.said() {
                log(&format!("still looking for the game after 10 s: {line}"));
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if game == 0 {
        log(&format!(
            "game NOT found within five minutes, the mod stays off: {}",
            seen.said().unwrap_or_else(|| "no image of game_scarlett_master.exe 1.0.2.1 in this process (another game, or a runner that maps it in a way not known)".to_string())
        ));
        return 0;
    }
    log(&format!("game found at 0x{game:X} (game_scarlett_master.exe 1.0.2.1), {how}; {}", image_named(game)));
    if let Some(line) = settings::reload() {
        log(&line);
    }

    // The hooks: once the code at every hook's place has been as this build has it for 3 s
    // (the runtime may still be setting the code up right after the image appears).
    let mut steady = 0;
    for _ in 0..1200 {
        steady = if wears::code_ready(game) { steady + 1 } else { 0 };
        if steady >= 12 {
            match wears::install(game) {
                Ok(()) => {
                    // Installed before a save is loaded; if their checks fail, the mod goes on without them.
                    fitness::install(game);
                    waist::install(game);
                    anim::start(game)
                }
                Err(e) => log(&format!("the hooks were NOT placed, the mod stays off: {e}")),
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if steady < 12 {
        log("the game's code never looked as this build has it: the mod stays off");
    }

    // From now on: the settings file, read again every second, and what is pressed in VISE's menu.
    loop {
        if let Some(line) = settings::reload() {
            log(&line);
        }
        states::poll();
        for _ in 0..10 {
            settings::resets();
            anim::step();
            waist::step();
            fitness::step();
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
/// 1.3.3: what the search for the game saw that was not it, for the log.
#[derive(Default)]
struct Seen {
    /// A big x64 image that is not this build of the game: (where, timestamp, size of image).
    other: Option<(usize, u32, u32)>,
    /// The game's header where its code is not as this build has it.
    header_only: Option<usize>,
}

impl Seen {
    fn said(&self) -> Option<String> {
        if let Some(at) = self.header_only {
            return Some(format!(
                "the game's header is at 0x{at:X} but its code is not as this build has it (a copy of the file, or code changed by the runner or another mod)"
            ));
        }
        self.other.map(|(at, stamp, size)| {
            format!(
                "game version not supported: an image at 0x{at:X} has timestamp {stamp:08X} and size {size:X}; this build is for 1.0.2.1 (timestamp {GAME_TIMESTAMP:08X}, size {GAME_SIZE_OF_IMAGE:X})"
            )
        })
    }
}

/// The runner, VISE and the game's module as Windows' loader knows them, for the log.
unsafe fn runner_said() -> String {
    let named = |name: &str| {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let module = GetModuleHandleW(wide.as_ptr());
        if module.is_null() { None } else { Some(module_path(module)) }
    };
    let vise = named("vise_core.dll").map_or("no VISE core".to_string(), |p| format!("VISE core {}", p.display()));
    let game = named("game_scarlett_master.exe").map_or("the game is not a module of Windows' loader (yet)".to_string(), |p| format!("the game's module {}", p.display()));
    format!("{vise}; {game}")
}

/// Whether the image at `base` is a DLL of Windows' loader.
unsafe fn is_dll(base: usize) -> bool {
    let mut buf = [0u16; 1024];
    let n = GetModuleFileNameW(base as HMODULE, buf.as_mut_ptr(), buf.len() as u32) as usize;
    n != 0 && String::from_utf16_lossy(&buf[..n.min(buf.len())]).to_ascii_lowercase().ends_with(".dll")
}

/// How the image at `base` is known to Windows' loader.
unsafe fn image_named(base: usize) -> String {
    let mut buf = [0u16; 1024];
    let n = GetModuleFileNameW(base as HMODULE, buf.as_mut_ptr(), buf.len() as u32) as usize;
    if n == 0 {
        "mapped by the runner itself, no module of Windows' loader".to_string()
    } else {
        format!("the module {}", String::from_utf16_lossy(&buf[..n.min(buf.len())]))
    }
}

/// 1.3.3: the start of an allocation that holds executable code and has this build's code at
/// every hook's place, header or not (a runner may leave the header out or write its own).
unsafe fn find_game_by_code() -> Option<usize> {
    const EXECUTABLE: u32 = PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
    let mut addr = 0x10000usize;
    let mut info: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
    let mut tried: Vec<usize> = Vec::new();
    while addr < 0x7FFF_FFFF_0000 {
        if VirtualQuery(addr as *const c_void, &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) == 0 {
            break;
        }
        let (base, size) = (info.BaseAddress as usize, info.RegionSize);
        let start = info.AllocationBase as usize;
        if info.State == MEM_COMMIT && info.Protect & EXECUTABLE != 0 && start >= 0x10000 && !tried.contains(&start) {
            tried.push(start);
            if wears::code_ready(start) {
                return Some(start);
            }
        }
        let next = base.saturating_add(size);
        if next <= addr {
            break;
        }
        addr = next;
    }
    None
}

/// Walks this process's memory for the start of a mapped image whose PE header is the game's.
/// Headers are read with ReadProcessMemory, so a page that goes away meanwhile is only a failed
/// read.
unsafe fn find_game(seen: &mut Seen) -> Option<usize> {
    let process = GetCurrentProcess();
    let mut addr = 0x10000usize;
    let mut info: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
    while addr < 0x7FFF_FFFF_0000 {
        if VirtualQuery(addr as *const c_void, &mut info, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) == 0 {
            break;
        }
        let base = info.BaseAddress as usize;
        let size = info.RegionSize;
        // Not only allocation starts: a runtime may map the image inside a larger reservation.
        if info.State == MEM_COMMIT && info.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0 && size >= 0x1000 {
            match pe_header(process, base) {
                // A copy of the file (Darner keeps one) has the same header: only the mapped image
                // has this build's code at the hooks' places.
                Some(h) if is_this_game(h) => {
                    if wears::code_ready(base) {
                        return Some(base);
                    }
                    seen.header_only.get_or_insert(base);
                }
                // Not a DLL (a graphics driver's may be as big).
                Some((machine, stamp, image)) if machine == GAME_MACHINE && image >= 0x0800_0000 && !is_dll(base) => {
                    seen.other.get_or_insert((base, stamp, image));
                }
                _ => {}
            }
        }
        let next = base.saturating_add(size);
        if next <= addr {
            break;
        }
        addr = next;
    }
    None
}

/// The machine, timestamp and size of image of the PE header at `base`, if there is one.
unsafe fn pe_header(process: *mut c_void, base: usize) -> Option<(u16, u32, u32)> {
    let mut h = [0u8; 0x400];
    let mut read = 0usize;
    if ReadProcessMemory(process, base as *const c_void, h.as_mut_ptr().cast(), h.len(), &mut read) == 0
        || read != h.len()
    {
        return None;
    }
    header_of(&h)
}

fn header_of(h: &[u8]) -> Option<(u16, u32, u32)> {
    if h.len() < 0x40 || &h[..2] != b"MZ" {
        return None;
    }
    let pe = u32::from_le_bytes([h[0x3c], h[0x3d], h[0x3e], h[0x3f]]) as usize;
    if pe.checked_add(24 + 60).is_none_or(|end| end > h.len()) || &h[pe..pe + 4] != b"PE\0\0" {
        return None;
    }
    let u16_at = |o: usize| u16::from_le_bytes([h[o], h[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]);
    Some((u16_at(pe + 4), u32_at(pe + 8), u32_at(pe + 24 + 56)))
}

fn is_this_game(header: (u16, u32, u32)) -> bool {
    header == (GAME_MACHINE, GAME_TIMESTAMP, GAME_SIZE_OF_IMAGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(machine: u16, stamp: u32, size: u32) -> Vec<u8> {
        let mut h = vec![0u8; 0x400];
        h[..2].copy_from_slice(b"MZ");
        h[0x3c..0x40].copy_from_slice(&0x100u32.to_le_bytes());
        h[0x100..0x104].copy_from_slice(b"PE\0\0");
        h[0x104..0x106].copy_from_slice(&machine.to_le_bytes());
        h[0x108..0x10c].copy_from_slice(&stamp.to_le_bytes());
        h[0x100 + 24 + 56..0x100 + 24 + 60].copy_from_slice(&size.to_le_bytes());
        h
    }

    /// 1.3.3: the game told by its header, another version of it told apart, and no header at all.
    #[test]
    fn the_games_header() {
        let game = header_of(&header(GAME_MACHINE, GAME_TIMESTAMP, GAME_SIZE_OF_IMAGE)).unwrap();
        assert!(is_this_game(game));
        let other = header_of(&header(GAME_MACHINE, 0x6B00_0000, 0x0B10_0000)).unwrap();
        assert!(!is_this_game(other));
        assert_eq!(other, (GAME_MACHINE, 0x6B00_0000, 0x0B10_0000));
        let mut bad = header(GAME_MACHINE, GAME_TIMESTAMP, GAME_SIZE_OF_IMAGE);
        bad[0x3c..0x40].copy_from_slice(&0x3F0u32.to_le_bytes());
        assert_eq!(header_of(&bad), None);
        bad[0x3c..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(header_of(&bad), None);
        assert_eq!(header_of(&[0u8; 0x400]), None);
        assert_eq!(header_of(b"MZ"), None);
    }
}
