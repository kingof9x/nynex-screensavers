//! Omarchy / Hyprland (Linux) specific parts.
//!
//! ## Screensaver on every monitor
//! Wayland does not let a program put its own windows on a chosen monitor; the
//! compositor (Hyprland) decides. Omarchy's own screensaver solves this by
//! focusing each monitor in turn and opening one full-screen window there. We do
//! the same: [`screensaver_all_monitors`] asks `hyprctl` for the monitors, then
//! for each one focuses it and starts a copy of this program with
//! `--screensaver-window`. When any copy quits (you moved the mouse or pressed a
//! key), the others are stopped too.
//!
//! ## Motion wallpaper
//! Wayland desktops draw their wallpaper on a "background layer" using the
//! `wlr-layer-shell` protocol (the same way `swaybg` and `hyprpaper` work).
//! [`run_wallpaper`] opens one background-layer surface per monitor and draws
//! the scene into each with the graphics card. The compositor stops asking for
//! frames when the wallpaper is hidden (a full-screen app on top), so it uses
//! no power then.

use std::process::{Child, Command};
use std::time::Duration;

/// Is this program running inside a Hyprland session?
pub fn in_hyprland() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

/// The names of the monitors, e.g. `["eDP-1", "HDMI-A-1"]`, and which one has focus.
fn monitors() -> Result<(Vec<String>, Option<String>), String> {
    let out = Command::new("hyprctl").args(["monitors", "-j"]).output().map_err(|e| format!("could not run hyprctl: {e}"))?;
    let list: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("hyprctl gave unexpected output: {e}"))?;
    let mut names = Vec::new();
    let mut focused = None;
    for m in list.as_array().into_iter().flatten() {
        if let Some(name) = m["name"].as_str() {
            names.push(name.to_string());
            if m["focused"].as_bool() == Some(true) {
                focused = Some(name.to_string());
            }
        }
    }
    Ok((names, focused))
}

/// Move the focus to a monitor, so the next window opens there. Newer Hyprland takes
/// its commands as Lua; older ones take words. A Hyprland that doesn't know one
/// answers with an error and changes nothing.
fn focus_monitor(name: &str) {
    let lua = Command::new("hyprctl").args(["dispatch", &format!("hl.dsp.focus({{ monitor = \"{name}\" }})")]).output();
    if !lua.is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "ok") {
        let _ = Command::new("hyprctl").args(["dispatch", "focusmonitor", name]).output();
    }
}

/// Start one screensaver window per monitor and wait until one of them quits.
pub fn screensaver_all_monitors(app_id: Option<&str>) -> anyhow::Result<()> {
    let (names, focused) = monitors().map_err(anyhow::Error::msg)?;
    let me = std::env::current_exe()?;
    let seed = crate::live::new_seed().to_string();
    let mut children: Vec<Child> = Vec::new();
    for (i, name) in names.iter().enumerate() {
        focus_monitor(name);
        let mut c = Command::new(&me);
        c.args(["--screensaver-window", "--seed", &seed, "--monitor", &i.to_string()]);
        if let Some(id) = app_id {
            c.args(["--app-id", id]);
        }
        children.push(c.spawn()?);
        // Give the window a moment to appear on this monitor before moving on.
        std::thread::sleep(Duration::from_millis(250));
    }
    if children.is_empty() {
        anyhow::bail!("hyprctl listed no monitors");
    }
    // Put the focus back where it was.
    if let Some(f) = focused {
        focus_monitor(&f);
    }
    // Wait until any child exits, then stop the rest.
    'wait: loop {
        for c in children.iter_mut() {
            if let Ok(Some(_)) = c.try_wait() {
                break 'wait;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    for mut c in children {
        let _ = c.kill();
        let _ = c.wait();
    }
    Ok(())
}

pub use wallpaper::run_wallpaper;

mod wallpaper {
    use crate::gpu::{Gpu, Painter, WindowTarget};
    use crate::live::{control, Live};
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};
    use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, FrameCallbackData};
    use smithay_client_toolkit::output::{OutputHandler, OutputState};
    use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
    use smithay_client_toolkit::shell::wlr_layer::{
        Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
    };
    use smithay_client_toolkit::shell::WaylandSurface;
    use smithay_client_toolkit::{delegate_registry, registry_handlers};
    use std::collections::HashMap;
    use std::ptr::NonNull;
    use std::time::{Duration, Instant};
    use wayland_client::globals::registry_queue_init;
    use wayland_client::protocol::{wl_output, wl_surface};
    use wayland_client::{Connection, Proxy, QueueHandle};

    /// One monitor's wallpaper.
    struct Output {
        layer: LayerSurface,
        /// Which monitor's show it draws.
        monitor: usize,
        /// Made after the compositor tells us the size (the first "configure").
        target: Option<WindowTarget<'static>>,
        width: u32,
        height: u32,
        /// The compositor asked for a new frame (or we have never drawn).
        wants_frame: bool,
        /// When we last drew.
        last_draw: Instant,
    }

    /// Everything the wallpaper keeps. SCTK calls the `...Handler` methods below
    /// as messages arrive from the compositor.
    struct Wallpaper {
        registry: RegistryState,
        output_state: OutputState,
        compositor: CompositorState,
        layer_shell: LayerShell,
        conn: Connection,
        outputs: HashMap<u32, Output>, // keyed by the wl_output's id number
        gpu: Option<Gpu>,
        painters: HashMap<wgpu::TextureFormat, Painter>,
        live: Live,
        error: Option<String>,
    }

    /// Run the motion wallpaper until asked to stop.
    pub fn run_wallpaper() -> anyhow::Result<()> {
        let conn = Connection::connect_to_env().map_err(|e| anyhow::anyhow!("not in a Wayland session: {e}"))?;
        let (globals, mut queue) = registry_queue_init(&conn)?;
        let qh = queue.handle();
        let compositor = CompositorState::bind(&globals, &qh).map_err(|_| anyhow::anyhow!("the compositor is missing wl_compositor"))?;
        let layer_shell = LayerShell::bind(&globals, &qh)
            .map_err(|_| anyhow::anyhow!("this desktop does not support wallpaper layers (wlr-layer-shell)"))?;
        control::write_pid();
        let live = Live::new(crate::live::new_seed(), control::stop_file());
        let fps = live.settings.wallpaper_fps.max(1);
        let mut state = Wallpaper {
            registry: RegistryState::new(&globals),
            output_state: OutputState::new(&globals, &qh),
            compositor,
            layer_shell,
            conn: conn.clone(),
            outputs: HashMap::new(),
            gpu: None,
            painters: HashMap::new(),
            live,
            error: None,
        };
        // Learn about the monitors (this calls `new_output` for each).
        queue.roundtrip(&mut state)?;

        let frame_time = Duration::from_secs_f64(1.0 / fps as f64);
        let mut next = Instant::now();
        loop {
            // Handle messages from the compositor, waiting at most until the next
            // frame is due.
            queue.flush()?;
            if let Some(guard) = queue.prepare_read() {
                let wait = next.saturating_duration_since(Instant::now());
                if wait_readable(&guard, wait) {
                    let _ = guard.read();
                }
            }
            queue.dispatch_pending(&mut state)?;
            if let Some(e) = state.error.take() {
                return Err(anyhow::anyhow!(e));
            }
            if state.live.stop_requested {
                break;
            }
            if Instant::now() >= next {
                next = Instant::now() + frame_time;
                state.live.tick();
                state.draw_ready(&qh);
            }
        }
        // Drop the drawing surfaces before the layers they draw on.
        for o in state.outputs.values_mut() {
            o.target = None;
        }
        Ok(())
    }

    /// Wait until the Wayland connection has something to read, or `timeout`.
    fn wait_readable(guard: &wayland_client::backend::ReadEventsGuard, timeout: Duration) -> bool {
        use std::os::fd::AsRawFd;
        let mut fds = [libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 }];
        let ms = timeout.as_millis().min(1000) as i32;
        // SAFETY: `fds` is a valid array of one pollfd for the whole call.
        unsafe { libc::poll(fds.as_mut_ptr(), 1, ms) > 0 }
    }

    impl Wallpaper {
        /// Draw every monitor that is ready for a new frame.
        fn draw_ready(&mut self, qh: &QueueHandle<Self>) {
            let Some(gpu) = &self.gpu else { return };
            for o in self.outputs.values_mut() {
                let Some(target) = &mut o.target else { continue };
                // Normally we wait for the compositor's "ready for a frame" message.
                // If none came for 2 seconds (a dropped frame), draw anyway so the
                // wallpaper can never freeze for good.
                if !o.wants_frame && o.last_draw.elapsed() < Duration::from_secs(2) {
                    continue;
                }
                o.wants_frame = false;
                // Ask to be told when the compositor wants the frame after this one.
                let surface = o.layer.wl_surface();
                surface.frame(qh, FrameCallbackData(surface.clone()));
                o.last_draw = Instant::now();
                let Some(painter) = self.painters.get(&target.config.format) else { continue };
                target.draw(gpu, painter, self.live.show(o.monitor));
            }
        }

        /// Make the wgpu drawing surface for a layer, once its size is known.
        fn make_target(&mut self, id: u32) -> Result<(), String> {
            let o = self.outputs.get(&id).ok_or("unknown monitor")?;
            let display = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(
                NonNull::new(self.conn.backend().display_ptr() as *mut _).ok_or("no Wayland display")?,
            ));
            let window = RawWindowHandle::Wayland(WaylandWindowHandle::new(
                NonNull::new(o.layer.wl_surface().id().as_ptr() as *mut _).ok_or("no Wayland surface")?,
            ));
            let instance = match &self.gpu {
                Some(g) => g.instance.clone(),
                None => Gpu::instance(),
            };
            // SAFETY: the display and surface outlive the wgpu surface: we drop all
            // targets before the layers and the connection (see `run_wallpaper`).
            let surface = unsafe {
                instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(display),
                    raw_window_handle: window,
                })
            }
            .map_err(|e| format!("could not draw on the wallpaper layer: {e}"))?;
            if self.gpu.is_none() {
                self.gpu = Some(pollster::block_on(Gpu::new(instance, Some(&surface)))?);
            }
            let gpu = self.gpu.as_ref().expect("made just above");
            let (w, h) = (o.width, o.height);
            let target = WindowTarget::new(gpu, surface, w, h);
            self.painters.entry(target.config.format).or_insert_with(|| Painter::new(&gpu.device, target.config.format));
            let o = self.outputs.get_mut(&id).expect("checked above");
            o.target = Some(target);
            o.wants_frame = true;
            Ok(())
        }
    }

    impl OutputHandler for Wallpaper {
        fn output_state(&mut self) -> &mut OutputState {
            &mut self.output_state
        }

        /// A monitor appeared: put a background layer on it covering the whole screen.
        fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
            let surface = self.compositor.create_surface(qh);
            let layer = self.layer_shell.create_layer_surface(qh, surface, Layer::Background, Some("rusty-media-wallpaper"), Some(&output));
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(-1); // stretch under bars too
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.set_size(0, 0); // 0 = "as big as the anchors allow"
            layer.commit();
            let monitor = (0..).find(|n| self.outputs.values().all(|o| o.monitor != *n)).unwrap_or(0);
            self.outputs.insert(
                output.id().protocol_id(),
                Output { layer, monitor, target: None, width: 0, height: 0, wants_frame: false, last_draw: Instant::now() },
            );
        }

        fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

        fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
            if let Some(mut o) = self.outputs.remove(&output.id().protocol_id()) {
                o.target = None; // drop the drawing surface before the layer
            }
        }
    }

    impl LayerShellHandler for Wallpaper {
        fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
            self.outputs.retain(|_, o| o.layer.wl_surface() != layer.wl_surface());
        }

        /// The compositor told a layer its size: (re)make its drawing surface.
        fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, cfg: LayerSurfaceConfigure, _: u32) {
            let Some((&id, o)) = self.outputs.iter_mut().find(|(_, o)| o.layer.wl_surface() == layer.wl_surface()) else { return };
            let (w, h) = (cfg.new_size.0.max(1), cfg.new_size.1.max(1));
            o.width = w;
            o.height = h;
            match (&mut o.target, &self.gpu) {
                (Some(t), Some(gpu)) => {
                    t.resize(gpu, w, h);
                    o.wants_frame = true;
                }
                _ => {
                    if let Err(e) = self.make_target(id) {
                        self.error = Some(e);
                    }
                }
            }
        }
    }

    impl CompositorHandler for Wallpaper {
        fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
        fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}

        /// The compositor is ready for this surface's next frame.
        fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, _: u32) {
            for o in self.outputs.values_mut() {
                if o.layer.wl_surface() == surface {
                    o.wants_frame = true;
                }
            }
        }

        fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
        fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    }

    impl ProvidesRegistryState for Wallpaper {
        fn registry(&mut self) -> &mut RegistryState {
            &mut self.registry
        }
        registry_handlers![OutputState];
    }

    // These macros write the glue that routes Wayland messages to the handlers.
    delegate_registry!(Wallpaper);
    smithay_client_toolkit::delegate_dispatch2!(Wallpaper);
}
