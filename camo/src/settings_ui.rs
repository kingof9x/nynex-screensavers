//! The settings window: every control from the web demo, a live preview, and
//! the screensaver / wallpaper / still-image tools.
//!
//! It is built with **egui**, an "immediate mode" GUI library. That means there
//! are no long-lived button objects: 60 times a second (or whenever something
//! changes) the [`SettingsApp::ui`] function runs from top to bottom and *says*
//! what the window contains right now:
//!
//! ```ignore
//! if ui.button("Pause").clicked() { self.playing = false; }
//! ```
//!
//! draws a button *and* tells us whether it was clicked since last time. The
//! window's state lives in our own struct ([`SettingsApp`]), not in the widgets.
//!
//! Every change is saved straight away to the settings file, which the
//! screensaver and the motion wallpaper read.

use crate::audio::AudioListener;
use crate::live::control;
use camo_core::draw::ImageKey;
use camo_core::palette::{Rgb, SHADES, SLOT_NAMES};
use camo_core::settings::Recolour;
use camo_core::{Assets, AudioSource, Hit, Scene, Settings};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The demo's accent colour (orange) and panel colours.
const ACCENT: Color32 = Color32::from_rgb(0xf0, 0xa1, 0x3a);
const MUTED: Color32 = Color32::from_rgb(0xa5, 0x9b, 0x93);

/// Open the settings window and run until it is closed.
pub fn run() -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rusty Camo settings")
            .with_inner_size([1180.0, 900.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };
    // `Box::new(|cc| ...)` hands eframe a function that builds our app once the
    // window exists. `Ok(Box::new(...))` wraps the app the way eframe expects.
    eframe::run_native("Rusty Camo", options, Box::new(|cc| Ok(Box::new(SettingsApp::new(cc)))))
        .map_err(|e| anyhow::anyhow!("the settings window failed: {e}"))
}

/// A picture uploaded to egui, with the scene revision it came from.
struct PreviewTexture {
    revision: u64,
    handle: egui::TextureHandle,
}

/// Where the user is in "Recolour an element".
struct Recolouring {
    /// Was the animation playing before recolour mode paused it?
    was_playing: bool,
    /// The chosen element, if one has been clicked.
    chosen: Option<Hit>,
}

/// The settings window's state.
pub struct SettingsApp {
    settings: Settings,
    scene: Scene,
    textures: HashMap<ImageKey, PreviewTexture>,
    playing: bool,
    /// Preview filling the whole window ("Full screen").
    full_screen: bool,
    recolouring: Option<Recolouring>,
    audio: AudioListener,
    /// A line of feedback under the tools ("Saved ...", errors).
    status: String,
    /// Results of still-image saves running in the background.
    save_results: Option<mpsc::Receiver<Result<std::path::PathBuf, String>>>,
    wallpaper_running: bool,
    last_wallpaper_check: Instant,
    #[cfg(windows)]
    wallpaper_at_login: bool,
    /// Is Rusty Camo the Windows screensaver, and after how many idle minutes?
    #[cfg(windows)]
    is_screensaver: bool,
    #[cfg(windows)]
    screensaver_minutes: u32,
}

impl SettingsApp {
    fn new(cc: &eframe::CreationContext<'_>) -> SettingsApp {
        // A dark look with the demo's orange accent.
        // (Say "dark" first: on a PC set to light mode, egui would otherwise use its
        // light look and ignore the colours below.)
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        let mut visuals = egui::Visuals::dark();
        visuals.selection.bg_fill = ACCENT.linear_multiply(0.6);
        visuals.hyperlink_color = ACCENT;
        visuals.panel_fill = Color32::from_rgb(0x13, 0x10, 0x16);
        cc.egui_ctx.set_visuals(visuals);

        let settings = Settings::load();
        let scene = Scene::new(Arc::new(Assets::load()), &settings);
        #[cfg(windows)]
        let (is_screensaver, screensaver_minutes) = crate::install::status();
        SettingsApp {
            audio: AudioListener::start(settings.audio),
            settings,
            scene,
            textures: HashMap::new(),
            playing: true,
            full_screen: false,
            recolouring: None,
            status: String::new(),
            save_results: None,
            wallpaper_running: control::wallpaper_running(),
            last_wallpaper_check: Instant::now(),
            #[cfg(windows)]
            wallpaper_at_login: crate::win32::wallpaper_at_login(),
            #[cfg(windows)]
            is_screensaver,
            #[cfg(windows)]
            screensaver_minutes,
        }
    }

    /// Save the settings and pass them to the preview. Call after any change.
    fn settings_changed(&mut self) {
        self.scene.apply_settings(&self.settings);
        if self.audio.source() != self.settings.audio {
            self.audio = AudioListener::start(self.settings.audio);
        }
        if let Err(e) = self.settings.save() {
            self.status = format!("Could not save settings: {e}");
        }
    }

    // ------------------------------------------------------------------ preview

    /// Make sure egui has an up-to-date copy of every picture the frame uses.
    fn sync_textures(&mut self, ctx: &egui::Context, list: &camo_core::DrawList) {
        for quad in &list.quads {
            let Some(shared) = self.scene.image(&quad.image) else { continue };
            if self.textures.get(&quad.image).map(|t| t.revision) == Some(shared.revision) {
                continue;
            }
            let img = &shared.image;
            let colour_image = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.pixels);
            let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
            let handle = ctx.load_texture(format!("{:?}", quad.image), colour_image, options);
            self.textures.insert(quad.image, PreviewTexture { revision: shared.revision, handle });
        }
    }

    /// Draw the live preview into `rect` and handle clicks for recolouring.
    fn preview(&mut self, ui: &mut egui::Ui, rect: Rect, response: &egui::Response) {
        let ppp = ui.ctx().pixels_per_point();
        let (w, h) = ((rect.width() * ppp).round().max(1.0) as u32, (rect.height() * ppp).round().max(1.0) as u32);

        // A click while recolouring picks the element under the pointer.
        if let (Some(rec), true) = (&mut self.recolouring, response.clicked()) {
            if let Some(pos) = response.interact_pointer_pos() {
                let local = (pos - rect.min) * ppp;
                rec.chosen = self.scene.hit_test(local.x as f64, local.y as f64, w, h);
            }
        }

        let list = self.scene.frame(w, h);
        self.sync_textures(ui.ctx(), &list);
        let painter = ui.painter_at(rect);
        let [r, g, b] = list.clear;
        painter.rect_filled(rect, 0.0, Color32::from_rgb(r, g, b));

        // Turn quads into egui "meshes" (lists of triangles), one per run of
        // quads that share a picture, keeping the drawing order.
        let mut mesh: Option<(ImageKey, egui::Mesh)> = None;
        let to_screen = |x: f64, y: f64| Pos2::new(rect.min.x + x as f32 / ppp, rect.min.y + y as f32 / ppp);
        for quad in &list.quads {
            let Some(tex) = self.textures.get(&quad.image) else { continue };
            if mesh.as_ref().map(|(k, _)| *k) != Some(quad.image) {
                if let Some((_, m)) = mesh.take() {
                    painter.add(egui::Shape::mesh(m));
                }
                mesh = Some((quad.image, egui::Mesh::with_texture(tex.handle.id())));
            }
            let m = &mut mesh.as_mut().expect("set just above").1;
            let [sx, sy, sw, sh] = quad.src;
            let size = tex.handle.size();
            let (tw, th) = (size[0] as f64, size[1] as f64);
            let base = m.vertices.len() as u32;
            for (u, v) in [(0.0, 0.0), (sw, 0.0), (sw, sh), (0.0, sh)] {
                let (x, y) = quad.transform.apply(u, v);
                m.vertices.push(egui::epaint::Vertex {
                    pos: to_screen(x, y),
                    uv: Pos2::new(((sx + u) / tw) as f32, ((sy + v) / th) as f32),
                    color: Color32::WHITE,
                });
            }
            m.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        if let Some((_, m)) = mesh {
            painter.add(egui::Shape::mesh(m));
        }

        // The chosen element: a dashed black-and-white box round it.
        if let Some(Recolouring { chosen: Some(hit), .. }) = &self.recolouring {
            let hit = hit.clone();
            for [x, y, bw, bh] in self.scene.selection_boxes(&hit, w) {
                let r = Rect::from_min_size(to_screen(x, y), Vec2::new(bw as f32 / ppp, bh as f32 / ppp));
                let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                painter.add(egui::Shape::dashed_line(&corners, Stroke::new(2.0, Color32::BLACK), 8.0, 5.0));
                painter.add(egui::Shape::dashed_line(&corners, Stroke::new(1.0, Color32::WHITE), 4.0, 9.0));
            }
        }
    }

    // ----------------------------------------------------------------- controls

    /// The "Recolour an element" bar under the preview.
    fn recolour_bar(&mut self, ui: &mut egui::Ui) {
        let palette = self.scene.palette();
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let label = if self.recolouring.is_some() { "Done recolouring" } else { "Recolour an element" };
                if ui.add(egui::Button::new(label).selected(self.recolouring.is_some())).clicked() {
                    match self.recolouring.take() {
                        Some(rec) => self.playing = rec.was_playing,
                        None => {
                            self.recolouring = Some(Recolouring { was_playing: self.playing, chosen: None });
                            self.playing = false; // the picture pauses while you pick
                        }
                    }
                }
                match &self.recolouring {
                    None => {
                        ui.label("Change the colour of any single cloud, tree, leaf or plant: press Recolour an element, then click the element in the picture.");
                    }
                    Some(Recolouring { chosen: None, .. }) => {
                        ui.label("The picture is paused. Click any cloud, tree, leaf or plant in it to choose it.");
                    }
                    Some(Recolouring { chosen: Some(hit), .. }) => {
                        let now = self.scene.current_colour(hit);
                        ui.label(format!("Chosen: {} (in the dashed box), now", hit.name));
                        swatch(ui, now, 18.0);
                        ui.label("Click its new colour below: darkest on the left, lightest on the right.");
                    }
                }
                if ui.button("Reset all colours").on_hover_text("Put every element back to its own colour (this palette)").clicked() {
                    self.settings.recolours.remove(&self.settings.palette);
                    self.settings_changed();
                }
            });

            // The 4 x 9 grid of shades, once an element is chosen.
            let chosen = self.recolouring.as_ref().and_then(|r| r.chosen.clone());
            if let Some(hit) = chosen {
                let current = self.settings.recolours.get(&self.settings.palette).and_then(|m| m.get(&hit.key)).copied();
                for (slot, colour) in palette.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_sized([92.0, 26.0], egui::Label::new(egui::RichText::new(SLOT_NAMES[slot]).color(MUTED)));
                        for shade in SHADES {
                            let c = colour.shade(shade);
                            let on = current.is_some_and(|r| r.slot == slot && r.shade == shade);
                            let tip = match shade {
                                s if s < 0.0 => format!("{} darker {}% {}", SLOT_NAMES[slot], (s.abs() * 100.0).round(), c.to_hex()),
                                s if s > 0.0 => format!("{} lighter {}% {}", SLOT_NAMES[slot], (s * 100.0).round(), c.to_hex()),
                                _ => format!("{} {}", SLOT_NAMES[slot], c.to_hex()),
                            };
                            if swatch_button(ui, c, on).on_hover_text(tip).clicked() {
                                let entry = self.settings.recolours.entry(self.settings.palette.clone()).or_default();
                                entry.insert(hit.key.clone(), Recolour { slot, shade });
                                self.settings_changed();
                            }
                        }
                    });
                }
                if current.is_some() && ui.button("Back to its own colour").clicked() {
                    if let Some(m) = self.settings.recolours.get_mut(&self.settings.palette) {
                        m.remove(&hit.key);
                    }
                    self.settings_changed();
                }
            }
        });
    }

    /// The row of demo controls: colours, speed, drift, leaves, plants, sound,
    /// pause and full screen.
    fn control_row(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(16.0, 8.0);
            ui.label("Colours");
            egui::ComboBox::from_id_salt("palette").selected_text(&self.settings.palette).height(500.0).show_ui(ui, |ui| {
                for group in &self.scene.assets.palettes.groups {
                    ui.label(egui::RichText::new(&group.group).strong().color(MUTED));
                    for p in &group.pals {
                        if ui.selectable_label(self.settings.palette == p.name, format!("   {}", p.name)).clicked() {
                            self.settings.palette = p.name.clone();
                            changed = true;
                        }
                    }
                }
            });
            changed |= labelled_slider(ui, "Speed", &mut self.settings.speed, 0.0..=400.0);
            changed |= labelled_slider(ui, "Drift", &mut self.settings.drift, 0.0..=300.0);
            changed |= ui.checkbox(&mut self.settings.leaves, "Leaves").changed();
            changed |= ui.checkbox(&mut self.settings.plants, "Plants").changed();
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(16.0, 8.0);
            // The demo's "Beat" switch, now listening to real sound.
            ui.label("Beat");
            egui::ComboBox::from_id_salt("audio")
                .selected_text(match self.settings.audio {
                    AudioSource::Off => "Off",
                    AudioSource::Computer => "Computer audio",
                    AudioSource::Microphone => "Microphone",
                })
                .show_ui(ui, |ui| {
                    changed |= ui.selectable_value(&mut self.settings.audio, AudioSource::Off, "Off").changed();
                    changed |= ui.selectable_value(&mut self.settings.audio, AudioSource::Computer, "Computer audio").changed();
                    changed |= ui.selectable_value(&mut self.settings.audio, AudioSource::Microphone, "Microphone").changed();
                });
            changed |= labelled_slider(ui, "Sensitivity", &mut self.settings.sensitivity, 0.0..=300.0);
            changed |= labelled_slider(ui, "Reaction", &mut self.settings.reaction, 0.0..=300.0);
            if self.settings.audio != AudioSource::Off {
                // A small level meter, so you can see the sound is arriving.
                let (r, _) = ui.allocate_exact_size(Vec2::new(60.0, 10.0), Sense::hover());
                ui.painter().rect_filled(r, 2.0, Color32::from_gray(40));
                let lit = Rect::from_min_size(r.min, Vec2::new(r.width() * self.scene.pulse() as f32, r.height()));
                ui.painter().rect_filled(lit, 2.0, ACCENT);
            }
            if ui.button(if self.playing { "Pause" } else { "Play" }).clicked() {
                self.playing = !self.playing;
            }
            if ui.button("Full screen").on_hover_text("Fill the screen with the preview. Esc or a click to come back.").clicked() {
                self.full_screen = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
        });
        if let Some(e) = self.audio.error() {
            ui.colored_label(Color32::LIGHT_RED, format!("Sound: {e}"));
        }
        if changed {
            self.settings_changed();
        }
    }

    /// Screensaver, motion wallpaper and still-image tools.
    fn tools(&mut self, ui: &mut egui::Ui) {
        ui.heading("Screensaver, wallpaper and still images");
        // Make this the Windows screensaver. (On Omarchy, install.sh does that.)
        #[cfg(windows)]
        ui.horizontal_wrapped(|ui| {
            ui.label("Start after");
            ui.add(egui::DragValue::new(&mut self.screensaver_minutes).range(1..=600).suffix(" min"));
            let label = if self.is_screensaver { "Update my screensaver" } else { "Use as my screensaver" };
            if ui.button(label).on_hover_text("Keeps a copy of this program for Windows to run, and sets the wait time.").clicked() {
                self.status = crate::install::set_as_screensaver(self.screensaver_minutes);
                self.is_screensaver = crate::install::status().0;
            }
            if self.is_screensaver && ui.button("Turn off").clicked() {
                self.status = crate::install::turn_off();
                self.is_screensaver = crate::install::status().0;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Test screensaver")
                .on_hover_text("Runs full screen on every monitor; move the mouse or press a key to stop.")
                .clicked()
            {
                self.status = spawn_self(&["--screensaver"]);
            }
            if self.wallpaper_running {
                if ui.button("Stop motion wallpaper").clicked() {
                    control::request_stop();
                    self.status = "Asked the motion wallpaper to stop (it checks every 2 seconds).".into();
                }
            } else if ui.button("Start motion wallpaper").on_hover_text("Animates behind the desktop icons until stopped.").clicked() {
                self.status = spawn_self(&["--wallpaper"]);
            }
            let mut fps = self.settings.wallpaper_fps as f64;
            if labelled_slider(ui, "Wallpaper frames per second", &mut fps, 5.0..=60.0) {
                self.settings.wallpaper_fps = fps as u32;
                self.settings_changed();
            }
            #[cfg(windows)]
            if ui.checkbox(&mut self.wallpaper_at_login, "Start motion wallpaper when I sign in").changed() {
                if let Err(e) = crate::win32::set_wallpaper_at_login(self.wallpaper_at_login) {
                    self.status = format!("Could not change sign-in start: {e}");
                }
            }
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Still image size");
            let monitor = ui.ctx().input(|i| i.viewport().monitor_size.map(|s| s * i.viewport().native_pixels_per_point.unwrap_or(1.0)));
            let presets: Vec<(String, u32, u32)> = {
                let mut v = vec![];
                if let Some(m) = monitor {
                    v.push((format!("This monitor ({}x{})", m.x as u32, m.y as u32), m.x as u32, m.y as u32));
                }
                for (w, h) in [(1920, 1080), (2560, 1440), (3440, 1440), (3840, 2160), (1080, 1920)] {
                    v.push((format!("{w}x{h}"), w, h));
                }
                v
            };
            let (mut w, mut h) = (self.settings.still_width, self.settings.still_height);
            if w == 0 || h == 0 {
                if let Some((_, mw, mh)) = presets.first() {
                    (w, h) = (*mw, *mh);
                }
            }
            egui::ComboBox::from_id_salt("still size").selected_text(format!("{w}x{h}")).show_ui(ui, |ui| {
                for (name, pw, ph) in &presets {
                    if ui.selectable_label((w, h) == (*pw, *ph), name).clicked() {
                        (w, h) = (*pw, *ph);
                    }
                }
            });
            ui.label("or");
            ui.add(egui::DragValue::new(&mut w).range(16..=16384).suffix(" wide"));
            ui.add(egui::DragValue::new(&mut h).range(16..=16384).suffix(" high"));
            if (w, h) != (self.settings.still_width, self.settings.still_height) {
                (self.settings.still_width, self.settings.still_height) = (w, h);
                self.settings_changed();
            }
            let saving = self.save_results.is_some();
            if ui.add_enabled(!saving, egui::Button::new(if saving { "Saving..." } else { "Save still image (PNG)" })).clicked() {
                self.start_save(w, h);
            }
            let folder = crate::export::default_folder(&self.settings);
            if ui.link(format!("Folder: {}", folder.display())).on_hover_text("Open the folder").clicked() {
                let _ = std::fs::create_dir_all(&folder);
                open_path(&folder);
            }
        });
        if !self.status.is_empty() {
            ui.label(egui::RichText::new(&self.status).color(MUTED));
        }
    }

    /// Render the current moment in the background and save it, so the window
    /// stays responsive while a large image is painted.
    fn start_save(&mut self, w: u32, h: u32) {
        let (tx, rx) = mpsc::channel();
        let settings = self.settings.clone();
        let t = self.scene.t;
        let assets = self.scene.assets.clone();
        std::thread::spawn(move || {
            let mut scene = Scene::new(assets, &settings);
            scene.t = t;
            let _ = tx.send(crate::export::save_scene_still(&mut scene, w, h, None));
        });
        self.save_results = Some(rx);
        self.status = "Painting the still image...".into();
    }

    /// The "Palettes" section: every palette as a clickable swatch.
    fn palette_swatches(&mut self, ui: &mut egui::Ui) {
        ui.heading("Palettes");
        ui.label(egui::RichText::new("Every colour set the app has, plus sets measured from the reference prints. Each swatch shows background, green, brown and dark, in that order. Click one to use it.").color(MUTED));
        let mut picked = None;
        for group in &self.scene.assets.palettes.groups {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(&group.group).strong());
                ui.label(egui::RichText::new(&group.note).small().color(MUTED));
            });
            ui.horizontal_wrapped(|ui| {
                for p in &group.pals {
                    let on = p.name == self.settings.palette;
                    if palette_button(ui, &p.name, &p.rgb(), on).on_hover_text(p.colors.join(" ")).clicked() {
                        picked = Some(p.name.clone());
                    }
                }
            });
        }
        if let Some(name) = picked {
            self.settings.palette = name;
            self.settings_changed();
        }
    }
}

// `impl eframe::App` is where eframe calls us each frame.
impl eframe::App for SettingsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Advance the clock and the music swell.
        let dt = ctx.input(|i| i.stable_dt) as f64;
        if self.playing {
            self.scene.advance(dt);
        }
        self.scene.feed_audio(self.audio.level(), dt);

        // Finished background saves.
        if let Some(rx) = &self.save_results {
            if let Ok(result) = rx.try_recv() {
                self.status = match result {
                    Ok(p) => format!("Saved {}", p.display()),
                    Err(e) => format!("Could not save: {e}"),
                };
                self.save_results = None;
            }
        }
        // Is the wallpaper running? (Checked once a second.)
        if self.last_wallpaper_check.elapsed() > Duration::from_secs(1) {
            self.last_wallpaper_check = Instant::now();
            self.wallpaper_running = control::wallpaper_running();
        }
        // Esc leaves recolour mode or full screen.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.full_screen {
                self.full_screen = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            } else if let Some(rec) = self.recolouring.take() {
                self.playing = rec.was_playing;
            }
        }

        if self.full_screen {
            // Only the picture, filling the window.
            let rect = ui.max_rect();
            let response = ui.allocate_rect(rect, Sense::click());
            if response.clicked() && self.recolouring.is_none() {
                self.full_screen = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            self.preview(ui, rect, &response);
        } else {
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.heading("Bonsai camo");
                    ui.label(egui::RichText::new("The woodland print scrolls slowly up the screen and each shape drifts on its own gentle current. These settings are shared by the screensaver, the motion wallpaper and still images.").color(MUTED));
                    ui.add_space(8.0);
                    // The preview box keeps the demo's 16:9 shape.
                    let width = ui.available_width();
                    let size = Vec2::new(width, (width * 9.0 / 16.0).min(560.0));
                    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                    if self.recolouring.is_some() {
                        response.clone().on_hover_cursor(egui::CursorIcon::Crosshair);
                    }
                    self.preview(ui, rect, &response);
                    ui.add_space(8.0);
                    self.recolour_bar(ui);
                    ui.add_space(8.0);
                    self.control_row(ui);
                    ui.separator();
                    self.tools(ui);
                    ui.separator();
                    self.palette_swatches(ui);
                });
            });
        }
        // Keep animating.
        ctx.request_repaint();
    }
}

// ------------------------------------------------------------------- helpers

/// A label followed by its slider (egui would otherwise put the text after the
/// slider, which reads as if it labels the next one). Returns true if moved.
fn labelled_slider(ui: &mut egui::Ui, label: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::Slider::new(value, range).integer()).changed()
    })
    .inner
}

/// A small square of colour.
fn swatch(ui: &mut egui::Ui, c: Rgb, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(r, 4.0, Color32::from_rgb(c.0[0], c.0[1], c.0[2]));
    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, Color32::from_white_alpha(60)), egui::StrokeKind::Inside);
}

/// A clickable colour square, outlined in orange when it is the current choice.
fn swatch_button(ui: &mut egui::Ui, c: Rgb, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    ui.painter().rect_filled(r.shrink(2.0), 6.0, Color32::from_rgb(c.0[0], c.0[1], c.0[2]));
    let stroke = if on {
        Stroke::new(3.0, ACCENT)
    } else if resp.hovered() {
        Stroke::new(2.0, Color32::from_white_alpha(140))
    } else {
        Stroke::new(1.0, Color32::from_white_alpha(50))
    };
    ui.painter().rect_stroke(r.shrink(1.0), 6.0, stroke, egui::StrokeKind::Inside);
    resp
}

/// One palette in the swatch grid: a bar of its four colours and its name.
fn palette_button(ui: &mut egui::Ui, name: &str, colours: &[Rgb; 4], on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(150.0, 52.0), Sense::click());
    let painter = ui.painter();
    let border = if on {
        ACCENT
    } else if resp.hovered() {
        Color32::from_gray(120)
    } else {
        Color32::from_rgb(0x32, 0x2b, 0x38)
    };
    painter.rect_filled(r, 6.0, Color32::from_rgb(0x1d, 0x19, 0x21));
    painter.rect_stroke(r, 6.0, Stroke::new(1.0, border), egui::StrokeKind::Inside);
    let bar = Rect::from_min_size(r.min + Vec2::new(7.0, 7.0), Vec2::new(r.width() - 14.0, 20.0));
    let w = bar.width() / 4.0;
    for (i, c) in colours.iter().enumerate() {
        let cell = Rect::from_min_size(bar.min + Vec2::new(w * i as f32, 0.0), Vec2::new(w, bar.height()));
        painter.rect_filled(cell, 0.0, Color32::from_rgb(c.0[0], c.0[1], c.0[2]));
    }
    painter.text(
        Pos2::new(r.min.x + 7.0, r.max.y - 8.0),
        egui::Align2::LEFT_BOTTOM,
        name,
        egui::FontId::proportional(13.0),
        if on { ACCENT } else { ui.visuals().text_color() },
    );
    resp
}

/// Start another copy of this program with `args` (for the screensaver test and
/// the wallpaper) and return a status line.
fn spawn_self(args: &[&str]) -> String {
    match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(args).spawn()) {
        Ok(_) => format!("Started {}.", args.join(" ")),
        Err(e) => format!("Could not start: {e}"),
    }
}

/// Open a folder in the system's file manager.
fn open_path(path: &std::path::Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}
