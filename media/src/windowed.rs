//! Full-screen and windowed drawing with **winit** (the window library egui
//! uses too). This one file covers:
//!
//! * the **screensaver**: one borderless full-screen window per monitor, mouse
//!   pointer hidden, quits on any key, click, scroll or real mouse movement;
//! * a **single full-screen window** (Omarchy starts one of these per monitor,
//!   see `hyprland.rs`);
//! * a **normal window** (`--window`), handy for trying things out;
//! * the **Windows preview box** (`/p`): drawing inside the little monitor
//!   picture in Windows' Screen Saver Settings;
//! * the **Windows motion wallpaper**: windows tucked behind the desktop icons
//!   (see `win32.rs`).
//!
//! ## How a winit program runs
//! winit owns the "event loop": it waits for things to happen (a window opened,
//! a key pressed, the screen ready for a new frame) and calls our methods on the
//! [`ApplicationHandler`] trait. A *trait* is a list of methods a type promises
//! to have; `impl ApplicationHandler for App` is where we keep that promise.

use crate::gpu::{Gpu, Painter, WindowTarget};
use crate::live::Live;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Fullscreen, Window, WindowId, WindowLevel};

/// Input this soon after starting doesn't close the screensaver.
const SETTLE: Duration = Duration::from_millis(1000);

/// What the windows are for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Purpose {
    /// Screensaver on every monitor.
    ScreensaverAllMonitors,
    /// Screensaver on the current monitor only.
    ScreensaverOneMonitor,
    /// An ordinary resizable window.
    Window,
    /// Inside Windows' preview box; the number is the parent window's handle.
    #[allow(dead_code)] // only used on Windows
    Preview(isize),
    /// Behind the desktop icons (Windows only).
    #[allow(dead_code)]
    Wallpaper,
}

impl Purpose {
    fn quits_on_input(self) -> bool {
        matches!(self, Purpose::ScreensaverAllMonitors | Purpose::ScreensaverOneMonitor)
    }
}

/// What a launcher can say about this one window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launch {
    /// Programs given the same number show the same things.
    pub seed: Option<u64>,
    /// Which monitor this is, for a different picture on each.
    pub monitor: usize,
    /// The window's name on Wayland, which Omarchy's window rules look for.
    pub app_id: Option<String>,
}

/// One open window and the surface we draw into.
struct Shown {
    window: Arc<Window>,
    target: WindowTarget<'static>,
    /// Which monitor's show it draws.
    monitor: usize,
    /// Wallpaper only: the monitor it fills, as left, top, right and bottom edges.
    #[cfg_attr(not(windows), allow(dead_code))]
    area: [i32; 4],
    /// Wallpaper only: something else fills this monitor, so skip drawing here.
    covered: bool,
}

/// Everything the running program keeps between events.
struct App {
    purpose: Purpose,
    launch: Launch,
    live: Live,
    gpu: Option<Gpu>,
    /// One painter per pixel format (normally just one).
    painters: HashMap<wgpu::TextureFormat, Painter>,
    windows: HashMap<WindowId, Shown>,
    started: Instant,
    mouse_origin: Option<PhysicalPosition<f64>>,
    /// Wallpaper only: when we last looked for full-screen programs.
    #[cfg_attr(not(windows), allow(dead_code))]
    last_cover_check: Instant,
    /// Frames per second to aim for; 0 = as fast as the screen refreshes.
    fps: u32,
    next_frame: Instant,
    error: Option<String>,
}

/// Open the windows for `purpose` and run until they close.
pub fn run(purpose: Purpose, launch: Launch) -> anyhow::Result<()> {
    let event_loop = EventLoop::new()?;
    let stop_file = if purpose == Purpose::Wallpaper { crate::live::control::stop_file() } else { None };
    let live = Live::new(launch.seed.unwrap_or_else(crate::live::new_seed), stop_file);
    let fps = match purpose {
        Purpose::Wallpaper => live.settings.wallpaper_fps,
        Purpose::Preview(_) => 30,
        _ => 0,
    };
    if purpose == Purpose::Wallpaper {
        #[cfg(windows)]
        {
            // One wallpaper is enough: leave a running one alone.
            if crate::live::control::wallpaper_running() {
                return Ok(());
            }
            if !crate::win32::wait_for_desktop() {
                anyhow::bail!("could not find the desktop, so the motion wallpaper did not start");
            }
        }
        crate::live::control::write_pid();
    }
    let mut app = App {
        purpose,
        launch,
        live,
        gpu: None,
        painters: HashMap::new(),
        windows: HashMap::new(),
        started: Instant::now(),
        mouse_origin: None,
        last_cover_check: Instant::now(),
        fps,
        next_frame: Instant::now(),
        error: None,
    };
    event_loop.run_app(&mut app)?;
    #[cfg(windows)]
    if purpose == Purpose::Wallpaper {
        crate::win32::refresh_desktop_wallpaper();
    }
    match app.error {
        Some(e) => Err(anyhow::anyhow!(e)),
        None => Ok(()),
    }
}

impl App {
    /// Create one window, its drawing surface and (the first time) the GPU.
    fn open(&mut self, event_loop: &ActiveEventLoop, attrs: winit::window::WindowAttributes) -> Result<WindowId, String> {
        let window = Arc::new(event_loop.create_window(attrs).map_err(|e| format!("could not open a window: {e}"))?);
        if self.purpose.quits_on_input() {
            window.set_cursor_visible(false);
        }
        let instance = match &self.gpu {
            Some(g) => g.instance.clone(),
            None => Gpu::instance(),
        };
        // `Arc<Window>` lets the surface keep the window alive as long as it needs.
        let surface = instance.create_surface(window.clone()).map_err(|e| format!("could not draw in the window: {e}"))?;
        if self.gpu.is_none() {
            self.gpu = Some(pollster::block_on(Gpu::new(instance, Some(&surface)))?);
        }
        let gpu = self.gpu.as_ref().expect("made just above");
        let size = window.inner_size();
        let target = WindowTarget::new(gpu, surface, size.width, size.height);
        self.painters.entry(target.config.format).or_insert_with(|| Painter::new(&gpu.device, target.config.format));

        window.request_redraw();
        let id = window.id();
        self.windows.insert(id, Shown { window, target, monitor: self.launch.monitor + self.windows.len(), area: [0; 4], covered: false });
        Ok(id)
    }

    fn open_all(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let base = Window::default_attributes().with_title("Rusty Media");
        let app_id = &self.launch.app_id.clone().unwrap_or_else(|| "rusty-media-screensaver".into());
        match self.purpose {
            Purpose::ScreensaverAllMonitors => {
                // `collect()` gathers the monitors into a list first, because we
                // need `self` (mutably) inside the loop.
                let monitors: Vec<_> = event_loop.available_monitors().collect();
                if monitors.is_empty() {
                    self.open(event_loop, screensaver_attrs(base.clone(), None, app_id))?;
                }
                for m in monitors {
                    self.open(event_loop, screensaver_attrs(base.clone(), Some(m), app_id))?;
                }
            }
            Purpose::ScreensaverOneMonitor => {
                // Size it like the current monitor too, in case full screen is ignored.
                let base = match event_loop.primary_monitor() {
                    Some(m) => base.with_inner_size(m.size()),
                    None => base,
                };
                self.open(event_loop, screensaver_attrs(base, None, app_id))?;
            }
            Purpose::Window => {
                self.open(event_loop, base.with_inner_size(PhysicalSize::new(1280, 720)))?;
            }
            Purpose::Preview(parent) => {
                #[cfg(windows)]
                {
                    let attrs = crate::win32::preview_attrs(base, parent)?;
                    self.open(event_loop, attrs)?;
                }
                #[cfg(not(windows))]
                {
                    let _ = parent;
                    return Err("the preview box only exists on Windows".into());
                }
            }
            Purpose::Wallpaper => {
                let monitors: Vec<_> = event_loop.available_monitors().collect();
                for m in monitors {
                    let attrs =
                        base.clone().with_decorations(false).with_position(m.position()).with_inner_size(m.size()).with_resizable(false);
                    let id = self.open(event_loop, attrs)?;
                    // Tuck the window behind the icons. If that fails, stop: it would
                    // otherwise sit on top of the desktop. The log says what happened.
                    #[cfg(windows)]
                    if let Some(shown) = self.windows.get_mut(&id) {
                        let (p, s) = (m.position(), m.size());
                        let (w, h) = (s.width as i32, s.height as i32);
                        shown.area = [p.x, p.y, p.x + w, p.y + h];
                        let done = crate::win32::attach_to_desktop(&shown.window, p.x, p.y, w, h)?;
                        crate::live::control::log("wallpaper.log", &done);
                    }
                    #[cfg(not(windows))]
                    let _ = id;
                }
            }
        }
        Ok(())
    }
}

/// Window settings for a screensaver window.
fn screensaver_attrs(
    base: winit::window::WindowAttributes,
    monitor: Option<winit::monitor::MonitorHandle>,
    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))] app_id: &str,
) -> winit::window::WindowAttributes {
    // Also place and size the window over the monitor, so it covers the screen
    // even on a system that ignores the full-screen request.
    let base = match &monitor {
        Some(m) => base.with_position(m.position()).with_inner_size(m.size()),
        None => base,
    };
    let attrs =
        base.with_decorations(false).with_fullscreen(Some(Fullscreen::Borderless(monitor))).with_window_level(WindowLevel::AlwaysOnTop);
    // On Wayland (Omarchy), give the window a name Hyprland window rules can match.
    #[cfg(target_os = "linux")]
    let attrs = {
        use winit::platform::wayland::WindowAttributesExtWayland;
        WindowAttributesExtWayland::with_name(attrs, app_id, "rusty-media")
    };
    attrs
}

impl ApplicationHandler for App {
    /// Called when the program is ready to open windows.
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.windows.is_empty() {
            return;
        }
        if let Err(e) = self.open_all(event_loop) {
            self.error = Some(e);
            event_loop.exit();
        }
    }

    /// Called for everything that happens to one of our windows.
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        // Ignore input for a moment after starting: Windows sends a stray mouse
        // movement, and the key or click that started the test may still be held.
        let settled = self.started.elapsed() > SETTLE;
        let quit_on_input = self.purpose.quits_on_input() && settled;
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => event_loop.exit(),
            WindowEvent::KeyboardInput { event, .. } if quit_on_input && event.state == ElementState::Pressed => event_loop.exit(),
            WindowEvent::MouseInput { state: ElementState::Pressed, .. } if quit_on_input => event_loop.exit(),
            WindowEvent::MouseWheel { .. } | WindowEvent::Touch(_) if quit_on_input => event_loop.exit(),
            // (On Windows, `about_to_wait` watches the pointer instead.)
            WindowEvent::CursorMoved { position, .. } if cfg!(not(windows)) && self.purpose.quits_on_input() => {
                // Only a *real* movement counts: more than 12 pixels from where the
                // pointer was first seen.
                // (Until things settle, only note where it is: moving the focus from
                // monitor to monitor at the start also moves the pointer.)
                match self.mouse_origin {
                    Some(o) if settled && ((position.x - o.x).powi(2) + (position.y - o.y).powi(2)).sqrt() > 12.0 => event_loop.exit(),
                    Some(_) if settled => {}
                    _ => self.mouse_origin = Some(position),
                }
            }
            WindowEvent::KeyboardInput { event, .. } if self.purpose == Purpose::Window && event.state == ElementState::Pressed => {
                use winit::keyboard::{Key, NamedKey};
                match event.logical_key {
                    Key::Named(NamedKey::Escape) => event_loop.exit(),
                    Key::Named(NamedKey::ArrowRight | NamedKey::Space) => self.live.show(0).skip(),
                    _ => {}
                }
            }
            WindowEvent::Resized(size) => {
                if let (Some(gpu), Some(shown)) = (&self.gpu, self.windows.get_mut(&id)) {
                    shown.target.resize(gpu, size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                let (Some(gpu), Some(shown)) = (&self.gpu, self.windows.get_mut(&id)) else { return };
                let Some(painter) = self.painters.get(&shown.target.config.format) else { return };
                shown.target.draw(gpu, painter, self.live.show(shown.monitor));
            }
            _ => {}
        }
    }

    /// Called when winit has handled every waiting event: time for a new frame.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(windows)]
        if let Purpose::Preview(parent) = self.purpose {
            // The preview box closed: stop.
            if !crate::win32::window_exists(parent) {
                event_loop.exit();
                return;
            }
        }
        // Windows sends pointer "movements" when a window opens under a pointer that
        // is not moving, so look at where the pointer really is.
        #[cfg(windows)]
        if self.purpose.quits_on_input() && self.started.elapsed() > SETTLE {
            if let Some((x, y)) = crate::win32::cursor_position() {
                let here = PhysicalPosition::new(x as f64, y as f64);
                let home = *self.mouse_origin.get_or_insert(here);
                if (here.x - home.x).hypot(here.y - home.y) > 12.0 {
                    event_loop.exit();
                    return;
                }
            }
        }
        // Twice a second: is a full-screen or maximised program hiding the wallpaper?
        #[cfg(windows)]
        if self.purpose == Purpose::Wallpaper && self.last_cover_check.elapsed() > Duration::from_millis(500) {
            self.last_cover_check = Instant::now();
            for shown in self.windows.values_mut() {
                shown.covered = crate::win32::covered_by_foreground(shown.area);
            }
        }
        if self.live.stop_requested {
            event_loop.exit();
            return;
        }
        let now = Instant::now();
        if self.fps > 0 && now < self.next_frame {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
            return;
        }
        self.live.tick();
        for shown in self.windows.values().filter(|s| !s.covered) {
            shown.window.request_redraw();
        }
        if self.fps > 0 {
            self.next_frame = now + Duration::from_secs_f64(1.0 / self.fps as f64);
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
        } else {
            // No limit: the screen's refresh ("vsync") paces us.
            event_loop.set_control_flow(ControlFlow::Poll);
        }
    }
}
