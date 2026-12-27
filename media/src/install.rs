//! Windows only: make Rusty Media the screensaver for the current user, straight
//! from the settings window, without going through Screen Saver Settings.
//!
//! Windows keeps the chosen screensaver as a file path in the registry (its big
//! settings store), under `HKEY_CURRENT_USER\Control Panel\Desktop`, in a value
//! called `SCRNSAVE.EXE`. The file must end in `.scr`. We copy this program to
//! our own folder first, so the screensaver keeps working when the downloaded
//! file is moved or deleted.

use crate::live::control;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETSCREENSAVEACTIVE, SPI_GETSCREENSAVETIMEOUT, SPI_SETSCREENSAVEACTIVE,
    SPI_SETSCREENSAVETIMEOUT,
};

const DESKTOP: &str = r"Control Panel\Desktop";
const SCR_NAME: &str = "RustyMedia.scr";

/// Text for Windows API calls: UTF-16 with a 0 at the end.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Copy this program into our settings folder under `name` (replacing an older
/// copy) and return where it is. Does nothing if we *are* that copy.
pub fn installed_copy(name: &str) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("could not find this program: {e}"))?;
    let folder = control::dir().ok_or("could not find your settings folder")?;
    std::fs::create_dir_all(&folder).map_err(|e| format!("could not create {}: {e}", folder.display()))?;
    let copy = folder.join(name);
    // `canonicalize` gives a file's one true path, so two spellings compare equal.
    let same = copy.exists() && std::fs::canonicalize(&exe).ok() == std::fs::canonicalize(&copy).ok();
    if !same {
        std::fs::copy(&exe, &copy).map_err(|e| format!("could not copy the program to {}: {e}", copy.display()))?;
    }
    Ok(copy)
}

/// Windows' screensaver launcher is unreliable with long paths that contain
/// spaces, so use the short "8.3" form of the path when there is one.
fn short_path(p: &Path) -> String {
    let long = wide(&p.display().to_string());
    let mut buf = vec![0u16; 1024];
    // SAFETY: `long` ends in 0 and `buf` is writable for the length we pass.
    let n = unsafe { GetShortPathNameW(long.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return p.display().to_string();
    }
    String::from_utf16_lossy(&buf[..n])
}

/// The path of the screensaver Windows is set to use, if any.
fn chosen_screensaver() -> Option<String> {
    let (key, value) = (wide(DESKTOP), wide("SCRNSAVE.EXE"));
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32; // in bytes
                                           // SAFETY: the names end in 0; `size` says how much room `buf` has, and
                                           // Windows fails instead of writing past it.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if result != 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

/// (Is Rusty Media the screensaver and switched on?, minutes of idle time before it starts)
pub fn status() -> (bool, u32) {
    let mut active: i32 = 0;
    let mut seconds: u32 = 0;
    // SAFETY: each call writes one number into a variable that outlives it.
    unsafe {
        SystemParametersInfoW(SPI_GETSCREENSAVEACTIVE, 0, (&mut active as *mut i32).cast(), 0);
        SystemParametersInfoW(SPI_GETSCREENSAVETIMEOUT, 0, (&mut seconds as *mut u32).cast(), 0);
    }
    // The short path of RustyMedia.scr is RUSTYM~1.SCR, so look the real name up
    // (canonicalize expands short names) before comparing.
    let ours = chosen_screensaver().is_some_and(|path| {
        let full = std::fs::canonicalize(&path).unwrap_or_else(|_| PathBuf::from(&path));
        full.file_name().is_some_and(|n| n.eq_ignore_ascii_case(SCR_NAME))
    });
    (ours && active != 0, (seconds / 60).max(1))
}

/// Make Rusty Media the screensaver, starting after `minutes` without input.
/// Returns a sentence for the settings window.
pub fn set_as_screensaver(minutes: u32) -> String {
    let minutes = minutes.max(1);
    let scr = match installed_copy(SCR_NAME) {
        Ok(p) => p,
        Err(e) => return format!("Could not set the screensaver: {e}"),
    };
    let (key, value, data) = (wide(DESKTOP), wide("SCRNSAVE.EXE"), wide(&short_path(&scr)));
    // SAFETY: all three texts end in 0 and outlive the call; the length is in bytes.
    let saved = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) == 0
    };
    if !saved {
        return "Windows refused the change (a work or school policy may control the screensaver).".into();
    }
    let flags = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
    // SAFETY: these calls take their value in the number argument; the pointer is unused.
    let ok = unsafe {
        SystemParametersInfoW(SPI_SETSCREENSAVETIMEOUT, minutes * 60, std::ptr::null_mut(), flags) != 0
            && SystemParametersInfoW(SPI_SETSCREENSAVEACTIVE, 1, std::ptr::null_mut(), flags) != 0
    };
    if ok {
        format!("Rusty Media is your screensaver. It starts after {minutes} min without input.")
    } else {
        "Set the screensaver, but Windows did not accept the wait time.".into()
    }
}

/// Switch the screensaver off.
pub fn turn_off() -> String {
    let (key, value) = (wide(DESKTOP), wide("SCRNSAVE.EXE"));
    // SAFETY: the names end in 0 and outlive the calls; the pointer is unused.
    unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr());
        SystemParametersInfoW(SPI_SETSCREENSAVEACTIVE, 0, std::ptr::null_mut(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
    }
    "Screensaver turned off.".into()
}
