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


mod event;
mod exports;
mod called;
mod hook;
mod known;
mod letters;
mod mem;
mod men;
mod menu;
mod people;
mod roster;
mod settings;
mod slots;
mod style;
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
    DisableThreadLibraryCalls, GetModuleFileNameW, GetProcAddress, LoadLibraryW,
};
use windows_sys::Win32::System::Memory::{
    MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
};
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemDirectoryW};
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::{CreateMutexW, CreateThread, GetCurrentProcess, GetCurrentProcessId};


const VERSION: &str = "alpha 2.0, Mandy's ReLove 1.3.0+FortuN radio name fix, Mandy's own model with Lucia's clothes (the two change places), her letter on the map";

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
    called::frame(true);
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

    // The game's image: looked for every 0.25 s for up to five minutes (the runtime maps it
    // some time after the start).
    let mut game = 0usize;
    for _ in 0..1200 {
        if let Some(base) = find_game() {
            game = base;
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if game == 0 {
        log("game NOT found within five minutes (another game version?): the mod stays off");
        return 0;
    }
    log(&format!("game found at 0x{game:X} (game_scarlett_master.exe 1.0.2.1)"));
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
                Ok(()) => {}
                Err(e) => log(&format!("the hooks were NOT placed, the mod stays off: {e}")),
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if steady < 12 {
        log("the game's code never looked as this build has it: the mod stays off");
    }

    // From now on: the settings file, read again every second.
    loop {
        if let Some(line) = settings::reload() {
            log(&line);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}
/// Walks this process's memory for the start of a mapped image whose PE header is the game's.
/// Headers are read with ReadProcessMemory, so a page that goes away meanwhile is only a failed
/// read.
unsafe fn find_game() -> Option<usize> {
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
        if info.State == MEM_COMMIT
            && info.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0
            && size >= 0x1000
            && is_game_header(process, base)
            // A copy of the file (Darner keeps one) has the same header: only the mapped image
            // has this build's code at the hooks' places.
            && wears::code_ready(base)
        {
            return Some(base);
        }
        let next = base.saturating_add(size);
        if next <= addr {
            break;
        }
        addr = next;
    }
    None
}

unsafe fn is_game_header(process: *mut c_void, base: usize) -> bool {
    let mut h = [0u8; 0x400];
    let mut read = 0usize;
    if ReadProcessMemory(process, base as *const c_void, h.as_mut_ptr().cast(), h.len(), &mut read) == 0
        || read != h.len()
    {
        return false;
    }
    if &h[..2] != b"MZ" {
        return false;
    }
    let pe = u32::from_le_bytes([h[0x3c], h[0x3d], h[0x3e], h[0x3f]]) as usize;
    if pe + 24 + 60 > h.len() || &h[pe..pe + 4] != b"PE\0\0" {
        return false;
    }
    let u16_at = |o: usize| u16::from_le_bytes([h[o], h[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]);
    u16_at(pe + 4) == GAME_MACHINE
        && u32_at(pe + 8) == GAME_TIMESTAMP
        && u32_at(pe + 24 + 56) == GAME_SIZE_OF_IMAGE
}
