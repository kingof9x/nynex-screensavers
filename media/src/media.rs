//! The user's pictures, GIFs and videos: finding them, reading them on a thread of
//! their own, and giving out the picture to show at each moment. With nothing of the
//! user's, the starter paintings in `assets/pictures` stand in.

use crate::settings::{media_dir, Settings};
use crate::video::Clip;
use image::{metadata::Orientation, AnimationDecoder, DynamicImage, ImageDecoder, RgbaImage};
use std::io::{BufRead, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
const VIDEOS: [&str; 3] = ["mp4", "m4v", "mov"];
/// A picture's longest side at most (enough for a 4K screen), and a GIF frame's.
const STILL_MAX: u32 = 3840;
const GIF_MAX: u32 = 960;
/// A GIF is held in memory whole, so it stops after this many bytes of frames.
const GIF_BYTES: usize = 400 << 20;

/// File types for the "Add files" window.
pub const TYPES: [&str; 8] = ["png", "jpg", "jpeg", "webp", "gif", "mp4", "m4v", "mov"];

static STARTERS: [(&str, &[u8]); 12] = [
    ("Banana flower (Merian, 1705)", include_bytes!("../assets/pictures/01-merian-banana.webp")),
    ("Snakes (Seba, 1735)", include_bytes!("../assets/pictures/02-seba-serpents.webp")),
    ("Noah's Ark (Brueghel, 1613)", include_bytes!("../assets/pictures/03-brueghel-ark.webp")),
    ("Shells (Jakuchu, 1760s)", include_bytes!("../assets/pictures/04-jakuchu-shells.webp")),
    ("Source of the Loue (Courbet, 1864)", include_bytes!("../assets/pictures/05-courbet-loue.webp")),
    ("Hamzanama (India, 1570)", include_bytes!("../assets/pictures/06-hamzanama-grocer.webp")),
    ("Hydrangeas (Sekka, 1909)", include_bytes!("../assets/pictures/07-sekka-hydrangeas.webp")),
    ("Suzani (Uzbekistan, 1800s)", include_bytes!("../assets/pictures/08-suzani.webp")),
    ("Shahnama (Tabriz, 1525)", include_bytes!("../assets/pictures/09-shahnama-zal.webp")),
    ("Mandala (Tibet, 1300s)", include_bytes!("../assets/pictures/10-jnanadakini-mandala.webp")),
    ("Strawberry Thief (Morris, 1883)", include_bytes!("../assets/pictures/11-morris-strawberry-thief.webp")),
    ("April (Limbourg, 1410s)", include_bytes!("../assets/pictures/12-limbourg-april.webp")),
];

/// Something that can be shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    File(PathBuf),
    /// One of the starter paintings, by number.
    Starter(usize),
}

impl Item {
    pub fn name(&self) -> String {
        match self {
            Item::File(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            Item::Starter(i) => STARTERS[*i % STARTERS.len()].0.to_string(),
        }
    }
}

fn ext(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase()
}

pub fn usable(p: &Path) -> bool {
    let e = ext(p);
    PICTURES.contains(&e.as_str()) || VIDEOS.contains(&e.as_str())
}

/// Every file of the user's we could show, unticked ones too, by name.
pub fn files(s: &Settings) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = vec![];
    for dir in media_dir().iter().chain(&s.folders) {
        let Ok(list) = std::fs::read_dir(dir) else { continue };
        let mut here: Vec<_> = list.flatten().map(|e| e.path()).filter(|p| usable(p) && p.is_file()).collect();
        here.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        for p in here {
            if !all.contains(&p) {
                all.push(p);
            }
        }
    }
    all
}

/// What to show: the ticked files, or the starters if there are none.
pub fn items(s: &Settings) -> Vec<Item> {
    let v: Vec<Item> = files(s).into_iter().filter(|p| !s.hidden.contains(p)).map(Item::File).collect();
    if v.is_empty() {
        (0..STARTERS.len()).map(Item::Starter).collect()
    } else {
        v
    }
}

/// Copy files into the media folder. A different file with the same name is kept:
/// the new one gets a number. Returns how many were copied, and any problem.
pub fn add_files(paths: &[PathBuf]) -> (usize, Option<String>) {
    let Some(dir) = media_dir() else { return (0, Some("no config folder on this system".into())) };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return (0, Some(e.to_string()));
    }
    let (mut n, mut problem) = (0, None);
    for from in paths {
        if !usable(from) {
            problem = Some(format!("{} is not a picture or video this can show", from.display()));
            continue;
        }
        if from.parent() == Some(dir.as_path()) {
            continue;
        }
        let stem = from.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let mut to = dir.join(from.file_name().unwrap_or_default());
        let mut k = 2;
        let len = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
        while to.exists() && len(&to) != len(from) {
            to = dir.join(format!("{stem} ({k}).{}", ext(from)));
            k += 1;
        }
        if to.exists() {
            n += 1; // already here
            continue;
        }
        match std::fs::copy(from, &to) {
            Ok(_) => n += 1,
            Err(e) => problem = Some(format!("could not copy {}: {e}", from.display())),
        }
    }
    (n, problem)
}

static IDS: AtomicU64 = AtomicU64::new(1);

/// A picture ready for the graphics card. The id is different for every picture, so
/// the drawing code can tell when to send a new one.
pub struct Picture {
    pub id: u64,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn new(w: u32, h: u32, rgba: Vec<u8>) -> Arc<Picture> {
        Arc::new(Picture { id: IDS.fetch_add(1, Ordering::Relaxed), w, h, rgba })
    }
    fn of(img: RgbaImage) -> Arc<Picture> {
        Picture::new(img.width(), img.height(), img.into_raw())
    }
}

enum Loaded {
    Still(Arc<Picture>),
    /// Each frame and how many seconds it shows.
    Gif(Vec<(Arc<Picture>, f64)>),
}

enum Source {
    Loading(Receiver<Result<Loaded, String>>),
    Still(Arc<Picture>),
    Gif { frames: Vec<(Arc<Picture>, f64)>, total: f64, t: f64 },
    Video(Box<Clip>),
    Failed,
}

/// One thing being shown.
pub struct Media {
    pub item: Item,
    source: Source,
    now: Option<Arc<Picture>>,
    pub error: Option<String>,
}

impl Media {
    /// Start reading `item` in the background.
    pub fn open(item: Item) -> Media {
        let source = match &item {
            Item::File(p) if VIDEOS.contains(&ext(p).as_str()) => Source::Video(Box::new(Clip::open(p.clone()))),
            _ => {
                let (tx, rx) = channel();
                let what = item.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(match &what {
                        Item::File(p) => read(p),
                        Item::Starter(i) => still(image::ImageReader::new(std::io::Cursor::new(STARTERS[*i % STARTERS.len()].1))),
                    });
                });
                Source::Loading(rx)
            }
        };
        Media { item, source, now: None, error: None }
    }

    /// Move on by `dt` seconds.
    pub fn tick(&mut self, dt: f64) {
        if let Source::Loading(rx) = &self.source {
            self.source = match rx.try_recv() {
                Ok(Ok(Loaded::Still(p))) => Source::Still(p),
                Ok(Ok(Loaded::Gif(frames))) => Source::Gif { total: frames.iter().map(|f| f.1).sum(), frames, t: 0.0 },
                Ok(Err(e)) => {
                    self.error = Some(e);
                    Source::Failed
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("it could not be read".into());
                    Source::Failed
                }
                Err(_) => return,
            };
        }
        match &mut self.source {
            Source::Still(p) => self.now = Some(p.clone()),
            Source::Gif { frames, total, t } => {
                *t = (*t + dt) % total.max(0.01);
                let mut end = 0.0;
                let at = frames.iter().position(|f| {
                    end += f.1;
                    *t < end
                });
                self.now = Some(frames[at.unwrap_or(0)].0.clone());
            }
            Source::Video(c) => {
                if let Some(p) = c.tick(dt) {
                    self.now = Some(p);
                }
                if let Some(e) = &c.failed {
                    self.error = Some(e.clone());
                }
            }
            Source::Loading(_) | Source::Failed => {}
        }
    }

    /// The picture to show now, once there is one.
    pub fn picture(&self) -> Option<&Arc<Picture>> {
        self.now.as_ref()
    }
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn read(p: &Path) -> Result<Loaded, String> {
    // The file's first bytes say what it is, whatever its name says.
    let r = image::ImageReader::open(p).map_err(text)?.with_guessed_format().map_err(text)?;
    if r.format() == Some(image::ImageFormat::Gif) {
        gif(r.into_inner())
    } else {
        still(r)
    }
}

/// A picture, turned upright by the camera's note and no bigger than a screen needs.
fn still<R: BufRead + Seek>(r: image::ImageReader<R>) -> Result<Loaded, String> {
    let r = r.with_guessed_format().map_err(text)?;
    let mut dec = r.into_decoder().map_err(text)?;
    let turn = dec.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(dec).map_err(text)?;
    if img.width().max(img.height()) > STILL_MAX {
        img = img.resize(STILL_MAX, STILL_MAX, image::imageops::FilterType::Triangle);
    }
    img.apply_orientation(turn);
    Ok(Loaded::Still(Picture::of(on_black(img.into_rgba8()))))
}

/// See-through parts become black.
fn on_black(mut img: RgbaImage) -> RgbaImage {
    for p in img.pixels_mut().filter(|p| p[3] < 255) {
        let a = p[3] as u32;
        for c in 0..3 {
            p[c] = (p[c] as u32 * a / 255) as u8;
        }
        p[3] = 255;
    }
    img
}

fn gif<R: BufRead + Seek>(r: R) -> Result<Loaded, String> {
    let dec = image::codecs::gif::GifDecoder::new(r).map_err(text)?;
    let (mut out, mut bytes) = (vec![], 0);
    for f in dec.into_frames() {
        // (a GIF cut short still shows the frames it has)
        let Ok(f) = f else { break };
        let (n, d) = f.delay().numer_denom_ms();
        // As browsers do: a frame of under 20 ms shows for 100.
        let ms = n as f64 / d.max(1) as f64;
        let secs = if ms < 20.0 { 0.1 } else { ms / 1000.0 };
        let mut img = f.into_buffer();
        if img.width().max(img.height()) > GIF_MAX {
            img = DynamicImage::ImageRgba8(img).resize(GIF_MAX, GIF_MAX, image::imageops::FilterType::Triangle).into_rgba8();
        }
        bytes += img.len();
        out.push((Picture::of(on_black(img)), secs));
        if bytes > GIF_BYTES {
            break;
        }
    }
    if out.is_empty() {
        return Err("no frames in the GIF".into());
    }
    Ok(Loaded::Gif(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gif_plays_at_its_own_pace() {
        let mut bytes = vec![];
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut bytes);
            for v in [0u8, 255] {
                let img = RgbaImage::from_pixel(4, 4, image::Rgba([v, v, v, 255]));
                enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(50, 1))).unwrap();
            }
        }
        let Ok(Loaded::Gif(frames)) = gif(std::io::Cursor::new(&bytes)) else { panic!("not read") };
        let mut m = Media { item: Item::Starter(0), source: Source::Gif { total: 0.1, frames, t: 0.0 }, now: None, error: None };
        let mut seen = vec![];
        for _ in 0..4 {
            m.tick(0.04);
            seen.push(m.picture().unwrap().rgba[0] > 100);
        }
        assert_eq!(seen, [false, true, false, true]);
    }

    #[test]
    fn every_starter_reads_and_bad_files_say_so() {
        for (name, bytes) in STARTERS {
            let r = still(image::ImageReader::new(std::io::Cursor::new(bytes)));
            assert!(matches!(r, Ok(Loaded::Still(p)) if p.w == 512), "{name}");
        }
        assert!(still(image::ImageReader::new(std::io::Cursor::new(b"not a picture"))).is_err());
        assert!(usable(Path::new("a.JPG")) && usable(Path::new("b.mp4")) && !usable(Path::new("c.txt")));
    }
}
