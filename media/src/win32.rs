//! Windows-only helpers, using the raw Windows API through the `windows-sys`
//! crate.
//!
//! Calling the Windows API is `unsafe` in Rust: the compiler cannot check what
//! code inside Windows does with the pointers we pass, so every call sits in an
//! `unsafe { ... }` block. Each block has a `SAFETY:` comment saying why the
//! call is fine.
//!
//! ## The motion wallpaper trick ("WorkerW")
//! Windows draws the desktop wallpaper in a window owned by Explorer called
//! `Progman`. Sending `Progman` the undocumented message `0x052C` makes Explorer
//! create a window called `WorkerW` that sits *behind the desktop icons*. Any
//! window we make a child of that `WorkerW` shows up as the wallpaper, under the
//! icons. Programs like Wallpaper Engine and Lively use the same trick.
//! Windows 11 24H2 moved `WorkerW` inside `Progman`, so we look in both places,
//! and the window has to be prepared differently there (see [`attach_to_desktop`]).

use std::ffi::c_void;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Text for Windows API calls: UTF-16 with a 0 at the end.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The `HWND` (window handle number) of a winit window.
fn hwnd_of(window: &winit::window::Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

/// Does the window with this handle still exist?
pub fn window_exists(hwnd: isize) -> bool {
    // SAFETY: IsWindow accepts any value and just answers yes or no.
    unsafe { IsWindow(hwnd as HWND) != 0 }
}

/// Is the process with this number still running, and is it Rusty Media? (Windows
/// reuses the numbers, so after a restart it can belong to something else.)
pub fn process_alive(pid: u32) -> bool {
    // SAFETY: OpenProcess returns null on failure, which we check; the handle is
    // closed before returning.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code) != 0;
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let named = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, name.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        const STILL_ACTIVE: u32 = 259;
        let path = String::from_utf16_lossy(&name[..if named { len as usize } else { 0 }]).to_lowercase();
        // The file can be called rusty-media.exe or RustyMedia.scr.
        let file = path.rsplit('\\').next().unwrap_or_default().replace('-', "");
        ok && code == STILL_ACTIVE && file.starts_with("rustymedia")
    }
}

/// Window settings for drawing inside the Screen Saver Settings preview box
/// (`/p <parent>`): a borderless child window filling the parent.
pub fn preview_attrs(base: winit::window::WindowAttributes, parent: isize) -> Result<winit::window::WindowAttributes, String> {
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: `rect` is a valid RECT to write into.
    if unsafe { GetClientRect(parent as HWND, &mut rect) } == 0 {
        return Err("the preview box was not found".into());
    }
    let handle = winit::raw_window_handle::Win32WindowHandle::new(std::num::NonZeroIsize::new(parent).ok_or("no preview box handle")?);
    let attrs = base
        .with_decorations(false)
        .with_inner_size(winit::dpi::PhysicalSize::new((rect.right - rect.left).max(1) as u32, (rect.bottom - rect.top).max(1) as u32))
        .with_position(winit::dpi::PhysicalPosition::new(0, 0));
    // SAFETY: the parent handle comes from Windows itself (the /p argument) and
    // outlives our window (we quit when it disappears).
    Ok(unsafe { attrs.with_parent_window(Some(RawWindowHandle::Win32(handle))) })
}

/// Where the motion wallpaper goes.
enum DesktopLayer {
    /// Windows 11 24H2 and later: `Progman` holds both the icons and the normal
    /// wallpaper (`WorkerW`). We go inside `Progman`, between the two.
    Progman { progman: HWND, icons: HWND, worker: HWND },
    /// Older Windows: a separate `WorkerW` window behind the icons.
    Worker(HWND),
}

/// Find the desktop layer behind the icons (see the top of this file).
fn find_desktop_layer() -> Option<DesktopLayer> {
    // SAFETY: all calls take valid (or null) handles and null-terminated text.
    unsafe {
        let progman = FindWindowW(wide("Progman").as_ptr(), std::ptr::null());
        if progman.is_null() {
            return None;
        }
        let mut result: usize = 0;
        SendMessageTimeoutW(progman, 0x052C, 0xD, 0x1, SMTO_NORMAL, 1000, &mut result);
        SendMessageTimeoutW(progman, 0x052C, 0, 0, SMTO_NORMAL, 1000, &mut result);

        // Windows 11 24H2 and later: WorkerW is a child of Progman.
        let inner = FindWindowExW(progman, std::ptr::null_mut(), wide("WorkerW").as_ptr(), std::ptr::null());
        if !inner.is_null() {
            let icons = FindWindowExW(progman, std::ptr::null_mut(), wide("SHELLDLL_DefView").as_ptr(), std::ptr::null());
            return Some(DesktopLayer::Progman { progman, icons, worker: inner });
        }

        // Older Windows: the WorkerW that comes right after the top-level window
        // holding the desktop icons (SHELLDLL_DefView).
        unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> windows_sys::core::BOOL {
            let defview = FindWindowExW(hwnd, std::ptr::null_mut(), wide("SHELLDLL_DefView").as_ptr(), std::ptr::null());
            if !defview.is_null() {
                let worker = FindWindowExW(std::ptr::null_mut(), hwnd, wide("WorkerW").as_ptr(), std::ptr::null());
                *(out as *mut HWND) = worker;
            }
            1 // keep going
        }
        let mut found: HWND = std::ptr::null_mut();
        EnumWindows(Some(each), &mut found as *mut HWND as LPARAM);
        (!found.is_null()).then_some(DesktopLayer::Worker(found))
    }
}

/// Wait for the desktop to be there. Right after signing in, the wallpaper can
/// start before Explorer has made the desktop, so keep looking for a while.
pub fn wait_for_desktop() -> bool {
    for _ in 0..60 {
        if find_desktop_layer().is_some() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    false
}

/// Move a window behind the desktop icons, covering the monitor whose top-left
/// corner is at (`x`, `y`) and whose size is `w` x `h`. Returns what was done, for
/// the log file.
pub fn attach_to_desktop(window: &winit::window::Window, x: i32, y: i32, w: i32, h: i32) -> Result<String, String> {
    let hwnd = hwnd_of(window).ok_or("the wallpaper window has no handle")?;
    let layer = find_desktop_layer().ok_or("could not find the desktop layer behind the icons")?;
    // SAFETY: `hwnd` is our own live window; the others are Explorer's desktop
    // windows, found just above. These calls only change styles, parent and order.
    unsafe {
        // Make it a child window (no title bar, no taskbar button).
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let style = (style & !((WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU) as isize)) | (WS_CHILD | WS_VISIBLE) as isize;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);
        // Inside the desktop, positions count from the top-left corner of all the
        // monitors together, which is not 0,0 if a monitor sits left of the main one.
        let (left, top) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (x, y) = (x - left, y - top);
        match layer {
            DesktopLayer::Progman { progman, icons, worker } => {
                if SetParent(hwnd, progman).is_null() {
                    return Err(format!("could not move into the desktop (error {})", GetLastError()));
                }
                // This desktop only shows child windows that are "layered" (able to
                // be see-through), and only if they become layered *after* moving in.
                // The landscape screensaver found this out on Windows 11 26H2.
                let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & !(WS_EX_LAYERED as isize);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
                SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, keep | SWP_NOZORDER | SWP_FRAMECHANGED);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
                if SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
                    return Err(format!("Windows refused to show the wallpaper (error {})", GetLastError()));
                }
                // Just below the icons, above the normal wallpaper.
                let after = if icons.is_null() { HWND_TOP } else { icons };
                SetWindowPos(hwnd, after, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED);
                SetWindowPos(worker, HWND_BOTTOM, 0, 0, 0, 0, keep);
                Ok(format!("attached inside Progman (24H2 or later) at {x},{y} {w}x{h}"))
            }
            DesktopLayer::Worker(worker) => {
                if SetParent(hwnd, worker).is_null() {
                    return Err(format!("could not move into the desktop (error {})", GetLastError()));
                }
                let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED;
                SetWindowPos(hwnd, std::ptr::null_mut(), x, y, w, h, flags);
                Ok(format!("attached to WorkerW (older desktop) at {x},{y} {w}x{h}"))
            }
        }
    }
}

/// Where the mouse pointer is, counted over all monitors together.
pub fn cursor_position() -> Option<(i32, i32)> {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: `p` is a valid POINT to write into.
    (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
}

/// Is the monitor with these edges (left, top, right, bottom) filled by the window
/// in use, such as a game, a full-screen video or a maximised browser? Then nobody
/// can see the wallpaper there, and drawing it would waste power.
pub fn covered_by_foreground([left, top, right, bottom]: [i32; 4]) -> bool {
    // SAFETY: these calls only read; `name` and `r` are valid to write into.
    unsafe {
        let front = GetForegroundWindow();
        if front.is_null() || IsIconic(front) != 0 || IsWindowVisible(front) == 0 {
            return false;
        }
        // Clicking the desktop or the taskbar makes *that* the window in use.
        let mut name = [0u16; 64];
        let n = GetClassNameW(front, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        let name = String::from_utf16_lossy(&name[..n]);
        if matches!(name.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetWindowRect(front, &mut r) == 0 {
            return false;
        }
        let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let on_this_monitor = cx >= left && cx < right && cy >= top && cy < bottom;
        let covers = r.left <= left && r.top <= top && r.right >= right && r.bottom >= bottom;
        covers || (on_this_monitor && IsZoomed(front) != 0)
    }
}

/// Re-apply the current desktop picture, so the static wallpaper comes back
/// after the motion wallpaper stops.
pub fn refresh_desktop_wallpaper() {
    let mut buf = [0u16; 1024];
    // SAFETY: `buf` is large enough for MAX_PATH characters as the API requires.
    unsafe {
        if SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, buf.as_mut_ptr() as *mut c_void, 0) != 0 {
            SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, buf.as_mut_ptr() as *mut c_void, SPIF_SENDCHANGE);
        }
    }
}

/// A `reg.exe` command that runs without flashing a console window.
fn reg() -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = std::process::Command::new("reg");
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

/// Start (or stop starting) the motion wallpaper when you sign in to Windows,
/// using the per-user "Run" list in the registry.
pub fn set_wallpaper_at_login(enable: bool) -> Result<(), String> {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let status = if enable {
        // Run our own copy, so it keeps working if the downloaded file is moved.
        let exe = crate::install::installed_copy("rusty-media.exe")?;
        reg()
            .args(["add", key, "/v", "RustyMediaWallpaper", "/t", "REG_SZ", "/f", "/d", &format!("\"{}\" --wallpaper", exe.display())])
            .status()
    } else {
        reg().args(["delete", key, "/v", "RustyMediaWallpaper", "/f"]).status()
    };
    match status {
        Ok(s) if s.success() || !enable => Ok(()),
        Ok(s) => Err(format!("reg.exe failed ({s})")),
        Err(e) => Err(e.to_string()),
    }
}

/// Is the motion wallpaper set to start at sign-in?
pub fn wallpaper_at_login() -> bool {
    reg()
        .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "RustyMediaWallpaper"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}
