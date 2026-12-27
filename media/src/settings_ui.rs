//! The settings window: a live preview, the looks with their sliders, the user's
//! pictures and videos, and the screensaver and wallpaper buttons.
//!
//! It is built with **egui**, which has no lasting button objects: many times a
//! second [`SettingsApp::ui`] runs from top to bottom and says what the window holds
//! right now. Every change is saved at once; a running wallpaper picks it up.

use crate::gpu::{off_screen, Canvas, Painter};
use crate::live::control;
use crate::looks::LOOKS;
use crate::media::{self, Item};
use crate::settings::{media_dir, Settings, SoundSource};
use crate::show::Show;
use crate::sound::Listener;
use eframe::egui::{self, Color32, RichText, Vec2};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const ACCENT: Color32 = Color32::from_rgb(0xf0, 0xa1, 0x3a);
const MUTED: Color32 = Color32::from_rgb(0xa5, 0x9b, 0x93);

pub fn run() -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rusty Media settings")
            .with_inner_size([1180.0, 860.0])
            .with_min_inner_size([760.0, 480.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native("Rusty Media", options, Box::new(|cc| Ok(Box::new(SettingsApp::new(cc)?))))
        .map_err(|e| anyhow::anyhow!("the settings window failed: {e}"))
}

/// The preview's picture on the card, and egui's name for it.
struct Preview {
    size: [u32; 2],
    view: wgpu::TextureView,
    id: egui::TextureId,
}

/// Files or a folder chosen in the system's window, which runs on its own thread.
enum Chosen {
    Files(usize, Option<String>),
    Folder(PathBuf),
    Nothing,
}

struct SettingsApp {
    settings: Settings,
    show: Show,
    sound: Listener,
    painter: Painter,
    canvas: Canvas,
    preview: Option<Preview>,
    full_screen: bool,
    files: Vec<PathBuf>,
    files_read: Instant,
    choosing: Option<Receiver<Chosen>>,
    status: String,
    wallpaper_running: bool,
    #[cfg(windows)]
    wallpaper_at_login: bool,
    #[cfg(windows)]
    is_screensaver: bool,
    #[cfg(windows)]
    screensaver_minutes: u32,
}

impl SettingsApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Result<SettingsApp, String> {
        // (say "dark" first: a PC set to light mode would otherwise ignore these colours)
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        let mut visuals = egui::Visuals::dark();
        visuals.selection.bg_fill = ACCENT.linear_multiply(0.6);
        visuals.hyperlink_color = ACCENT;
        visuals.panel_fill = Color32::from_rgb(0x13, 0x10, 0x16);
        cc.egui_ctx.set_visuals(visuals);

        let gpu = cc.wgpu_render_state.as_ref().ok_or("no graphics card found")?;
        let settings = Settings::load();
        #[cfg(windows)]
        let (is_screensaver, screensaver_minutes) = crate::install::status();
        Ok(SettingsApp {
            show: Show::new(settings.clone(), crate::live::new_seed()),
            sound: Listener::start(settings.sound),
            painter: Painter::new(&gpu.device, wgpu::TextureFormat::Rgba8Unorm),
            canvas: Canvas::new(&gpu.device),
            preview: None,
            full_screen: false,
            files: media::files(&settings),
            files_read: Instant::now(),
            choosing: None,
            status: String::new(),
            wallpaper_running: control::wallpaper_running(),
            #[cfg(windows)]
            wallpaper_at_login: crate::win32::wallpaper_at_login(),
            #[cfg(windows)]
            is_screensaver,
            #[cfg(windows)]
            screensaver_minutes,
            settings,
        })
    }

    /// Save, and pass the change to the preview. Call after any change.
    fn changed(&mut self) {
        self.show.set_settings(&self.settings);
        if self.sound.source() != self.settings.sound {
            self.sound = Listener::start(self.settings.sound);
        }
        if let Err(e) = self.settings.save() {
            self.status = format!("Could not save the settings: {e}");
        }
    }

    fn reread(&mut self) {
        self.files = media::files(&self.settings);
        self.files_read = Instant::now();
    }

    /// Draw the show into a picture of `size` points and put it in the window.
    fn draw_preview(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame, size: Vec2) -> egui::Response {
        let ppp = ui.ctx().pixels_per_point();
        let px = [(size.x * ppp).round().max(16.0) as u32, (size.y * ppp).round().max(16.0) as u32];
        let Some(gpu) = frame.wgpu_render_state() else { return ui.label("No graphics card found.") };
        if self.preview.as_ref().is_none_or(|p| p.size != px) {
            let view = off_screen(&gpu.device, px[0], px[1]).create_view(&Default::default());
            let mut renderer = gpu.renderer.write();
            let id = match &self.preview {
                Some(p) => {
                    renderer.update_egui_texture_from_wgpu_texture(&gpu.device, &view, wgpu::FilterMode::Linear, p.id);
                    p.id
                }
                None => renderer.register_native_texture(&gpu.device, &view, wgpu::FilterMode::Linear),
            };
            self.preview = Some(Preview { size: px, view, id });
        }
        let Some(p) = &self.preview else { return ui.label("") };
        self.canvas.paint(&gpu.device, &gpu.queue, &self.painter, &self.show, &p.view, px);
        ui.add(egui::Image::new((p.id, size)).sense(egui::Sense::click()))
    }

    fn set_full_screen(&mut self, ctx: &egui::Context, on: bool) {
        self.full_screen = on;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    fn under_preview(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Next").on_hover_text("Change to the next picture and look now").clicked() {
                self.show.hold(None, None);
                self.show.skip();
            }
            if ui.button("Full screen").on_hover_text("Esc or a click brings the window back").clicked() {
                self.set_full_screen(&ui.ctx().clone(), true);
            }
            let holding = self.show.held_look().is_some() || self.show.held_item().is_some();
            if holding && ui.button("Play them all").on_hover_text("Stop holding this one in the preview").clicked() {
                self.show.hold(None, None);
            }
            if let Some(l) = self.show.current() {
                ui.label(RichText::new(format!("{} · {}", l.look.label, l.media.item.name())).color(MUTED));
            }
        });
        if !self.status.is_empty() {
            ui.colored_label(ACCENT, &self.status);
        }
    }

    fn looks(&mut self, ui: &mut egui::Ui) {
        ui.heading("Looks");
        ui.label(RichText::new("Tick the ones to show. Click a name to see it and its sliders.").color(MUTED));
        let shown = self.show.current().map(|l| l.look.key);
        for look in &LOOKS {
            let mut on = !self.settings.looks_off.iter().any(|k| k == look.key);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, "").changed() {
                    self.settings.set_look_on(look.key, on);
                    self.changed();
                }
                if ui.selectable_label(shown == Some(look.key), look.label).on_hover_text(look.about).clicked() {
                    self.show.hold(self.show.held_item().cloned(), Some(look));
                }
            });
        }
        let Some(look) = self.show.current().map(|l| l.look) else { return };
        ui.add_space(6.0);
        ui.label(RichText::new(look.label).strong());
        let mut k = self.settings.knobs_of(look);
        let mut moved = false;
        for (x, knob) in k.iter_mut().zip(&look.knobs) {
            moved |= slider(ui, knob.name, x, knob.min..=knob.max, 100.0, "%");
        }
        if moved {
            // (touching a slider holds its look, so it doesn't change while you work on it)
            if self.show.held_look().is_none() {
                self.show.keep();
            }
            self.settings.knobs.insert(look.key.into(), k);
            self.changed();
        }
        if ui.button(format!("Put {} back as it was", look.label.to_lowercase())).clicked() {
            self.settings.knobs.remove(look.key);
            self.changed();
        }
    }

    fn timing(&mut self, ui: &mut egui::Ui) {
        ui.heading("Timing and movement");
        let s = &mut self.settings;
        let mut c = false;
        ui.horizontal(|ui| {
            ui.add_sized([130.0, 18.0], egui::Label::new("Each one stays"));
            c |= ui
                .add(egui::Slider::new(&mut s.seconds, 5.0..=1800.0).logarithmic(true).custom_formatter(|x, _| {
                    if x < 90.0 {
                        format!("{x:.0} s")
                    } else {
                        format!("{:.1} min", x / 60.0)
                    }
                }))
                .changed();
        });
        c |= slider(ui, "Crossfade", &mut s.fade, 0.0..=10.0, 1.0, " s");
        c |= slider(ui, "Speed", &mut s.speed, 0.0..=4.0, 100.0, "%");
        c |= slider(ui, "Liveliness", &mut s.lively, 0.0..=2.0, 100.0, "%");
        c |= ui.checkbox(&mut s.shuffle, "Shuffle").changed();
        c |= ui.checkbox(&mut s.different_monitors, "Something different on each monitor").changed();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_sized([130.0, 18.0], egui::Label::new("Move to sound"));
            let name = |x| match x {
                SoundSource::Off => "Off",
                SoundSource::Computer => "What's playing",
                SoundSource::Microphone => "Microphone",
            };
            egui::ComboBox::from_id_salt("sound").selected_text(name(s.sound)).show_ui(ui, |ui| {
                for x in [SoundSource::Off, SoundSource::Computer, SoundSource::Microphone] {
                    c |= ui.selectable_value(&mut s.sound, x, name(x)).changed();
                }
            });
        });
        if s.sound != SoundSource::Off {
            c |= slider(ui, "Sensitivity", &mut s.sensitivity, 0.0..=3.0, 100.0, "%");
            c |= slider(ui, "Reaction", &mut s.reaction, 0.0..=3.0, 100.0, "%");
            let level = self.show.motion().level;
            ui.add(egui::ProgressBar::new(level).desired_width(260.0).desired_height(6.0).fill(ACCENT));
            ui.label(RichText::new("Listening can keep the computer from going to sleep.").small().color(MUTED));
        }
        if let Some(e) = self.sound.error() {
            ui.colored_label(Color32::LIGHT_RED, format!("Sound: {e}"));
        }
        if c {
            self.changed();
        }
    }

    fn pictures(&mut self, ui: &mut egui::Ui) {
        ui.heading("Your pictures and videos");
        ui.horizontal_wrapped(|ui| {
            let free = self.choosing.is_none();
            if ui.add_enabled(free, egui::Button::new("Add files…")).clicked() {
                self.choose(ui.ctx(), |d| match d.add_filter("Pictures and videos", &media::TYPES).pick_files() {
                    Some(f) => {
                        let (n, e) = media::add_files(&f);
                        Chosen::Files(n, e)
                    }
                    None => Chosen::Nothing,
                });
            }
            if ui.add_enabled(free, egui::Button::new("Add a folder…")).on_hover_text("Its files stay where they are").clicked() {
                self.choose(ui.ctx(), |d| d.pick_folder().map_or(Chosen::Nothing, Chosen::Folder));
            }
            // Toast's own media folder, if Toast is here and it isn't added yet.
            let toast = dirs::config_dir().map(|d| d.join("Toast").join("your media")).filter(|d| d.is_dir());
            if let Some(d) = toast.filter(|d| !self.settings.folders.contains(d)) {
                if ui.button("Use Toast's media").clicked() {
                    self.settings.folders.push(d);
                    self.changed();
                    self.reread();
                }
            }
            if let (Some(d), true) = (media_dir(), ui.button("Open the media folder").clicked()) {
                let _ = std::fs::create_dir_all(&d);
                open_path(&d);
            }
        });
        ui.label(RichText::new("PNG, JPEG, WebP, GIF, and H.264 video (MP4, MOV). You can also drop files on this window.").color(MUTED));
        let mut drop_folder = None;
        for d in &self.settings.folders {
            ui.horizontal(|ui| {
                ui.label(format!("Folder: {}", d.display()));
                if ui.small_button("Stop using it").on_hover_text("Nothing in it is deleted").clicked() {
                    drop_folder = Some(d.clone());
                }
            });
        }
        if let Some(d) = drop_folder {
            self.settings.folders.retain(|x| *x != d);
            self.changed();
            self.reread();
        }
        if self.files.is_empty() {
            ui.label("Nothing added yet, so the starter paintings are showing.");
            return;
        }
        let held = self.show.held_item().cloned();
        let (mut tick, mut hold) = (None, None);
        egui::ScrollArea::vertical().id_salt("files").max_height(260.0).min_scrolled_height(260.0).auto_shrink([false, true]).show_rows(
            ui,
            ui.spacing().interact_size.y,
            self.files.len(),
            |ui, rows| {
                for f in &self.files[rows] {
                    ui.horizontal(|ui| {
                        let mut on = !self.settings.hidden.contains(f);
                        if ui.checkbox(&mut on, "").changed() {
                            tick = Some((f.clone(), on));
                        }
                        let item = Item::File(f.clone());
                        if ui.selectable_label(held.as_ref() == Some(&item), item.name()).clicked() {
                            hold = Some(item);
                        }
                    });
                }
            },
        );
        if let Some((f, on)) = tick {
            self.settings.hidden.retain(|x| *x != f);
            if !on {
                self.settings.hidden.push(f);
            }
            self.changed();
        }
        if let Some(item) = hold {
            self.show.hold(Some(item), self.show.held_look().or(self.show.current().map(|l| l.look)));
        }
    }

    /// Open the system's "choose" window on its own thread, so ours keeps moving.
    fn choose(&mut self, ctx: &egui::Context, f: impl FnOnce(rfd::FileDialog) -> Chosen + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f(rfd::FileDialog::new()));
            ctx.request_repaint();
        });
        self.choosing = Some(rx);
    }

    fn added(&mut self, n: usize, problem: Option<String>) {
        self.status = match (n, problem) {
            (_, Some(e)) => format!("Added {n}. {e}."),
            (0, None) => String::new(),
            (n, None) => format!("Added {n}."),
        };
        self.reread();
        if n > 0 {
            self.show.hold(None, None);
            self.show.skip();
        }
    }

    fn use_it(&mut self, ui: &mut egui::Ui) {
        ui.heading("Screensaver and wallpaper");
        #[cfg(target_os = "linux")]
        ui.label(RichText::new("On Omarchy, install.sh makes this your screensaver.").color(MUTED));
        #[cfg(windows)]
        ui.horizontal_wrapped(|ui| {
            ui.label("Start after");
            ui.add(egui::DragValue::new(&mut self.screensaver_minutes).range(1..=600).suffix(" min"));
            let label = if self.is_screensaver { "Update my screensaver" } else { "Use as my screensaver" };
            if ui.button(label).on_hover_text("Keeps a copy of this program for Windows to run, and sets the wait").clicked() {
                self.status = crate::install::set_as_screensaver(self.screensaver_minutes);
                self.is_screensaver = crate::install::status().0;
            }
            if self.is_screensaver && ui.button("Turn off").clicked() {
                self.status = crate::install::turn_off();
                self.is_screensaver = crate::install::status().0;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Test screensaver").on_hover_text("Every monitor; move the mouse or press a key to stop").clicked() {
                self.status = spawn_self("--screensaver");
            }
            if self.wallpaper_running {
                if ui.button("Stop the wallpaper").clicked() {
                    control::request_stop();
                    self.status = "Stopping the wallpaper; it takes a couple of seconds.".into();
                }
            } else if ui.button("Start as wallpaper").on_hover_text("Plays behind your desktop icons until you stop it").clicked() {
                self.status = spawn_self("--wallpaper");
            }
        });
        let mut fps = self.settings.wallpaper_fps as f32;
        if slider(ui, "Wallpaper frames/s", &mut fps, 5.0..=60.0, 1.0, "") {
            self.settings.wallpaper_fps = fps as u32;
            self.changed();
        }
        #[cfg(windows)]
        if ui.checkbox(&mut self.wallpaper_at_login, "Start the wallpaper when I sign in").changed() {
            if let Err(e) = crate::win32::set_wallpaper_at_login(self.wallpaper_at_login) {
                self.status = format!("Could not change that: {e}");
            }
        }
    }
}

impl eframe::App for SettingsApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let heard = self.sound.heard();
        self.show.advance(ctx.input(|i| i.stable_dt) as f64, heard.as_ref());

        if let Some(done) = self.choosing.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.choosing = None;
            match done {
                Chosen::Files(n, e) => self.added(n, e),
                Chosen::Folder(d) => {
                    if !self.settings.folders.contains(&d) {
                        self.settings.folders.push(d);
                        self.changed();
                    }
                    self.reread();
                    self.show.hold(None, None);
                    self.show.skip();
                }
                Chosen::Nothing => {}
            }
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            let (n, e) = media::add_files(&dropped);
            self.added(n, e);
        }
        if let Some(p) = self.show.take_problem() {
            self.status = format!("Couldn't show {p}.");
        }
        if self.files_read.elapsed() > Duration::from_secs(3) {
            self.reread();
            self.wallpaper_running = control::wallpaper_running();
        }

        if self.full_screen {
            let size = ui.max_rect().size();
            let clicked = self.draw_preview(ui, frame, size).clicked();
            if clicked || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.set_full_screen(&ctx, false);
            }
        } else {
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let left = (ui.available_width() - 380.0).max(360.0);
                        ui.allocate_ui_with_layout(Vec2::new(left, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(left);
                            self.draw_preview(ui, frame, Vec2::new(left, left * 9.0 / 16.0));
                            ui.add_space(4.0);
                            self.under_preview(ui);
                            ui.add_space(10.0);
                            self.pictures(ui);
                        });
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            self.looks(ui);
                            ui.add_space(12.0);
                            self.timing(ui);
                            ui.add_space(12.0);
                            self.use_it(ui);
                        });
                    });
                });
            });
        }
        ctx.request_repaint();
    }
}

/// A label, then its slider, shown `times` bigger with `unit` after it.
fn slider(ui: &mut egui::Ui, label: &str, x: &mut f32, range: std::ops::RangeInclusive<f32>, times: f32, unit: &str) -> bool {
    ui.horizontal(|ui| {
        ui.add_sized([130.0, 18.0], egui::Label::new(label));
        let digits = if times == 1.0 && *range.end() <= 10.0 { 1 } else { 0 };
        let show = |v: f64, _| format!("{:.digits$}{unit}", v * times as f64);
        let read = |t: &str| t.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<f64>().ok().map(|v| v / times as f64);
        ui.add(egui::Slider::new(x, range).custom_formatter(show).custom_parser(read)).changed()
    })
    .inner
}

/// Start another copy of this program.
fn spawn_self(arg: &str) -> String {
    match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(arg).spawn()) {
        Ok(_) => String::new(),
        Err(e) => format!("Could not start: {e}"),
    }
}

/// Open a folder in the system's file manager.
fn open_path(path: &std::path::Path) {
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    let _ = std::process::Command::new(program).arg(path).spawn();
}
