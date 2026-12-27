//! `--still`: one frame of one look, written to a PNG without opening a window.
//! Handy for a wallpaper picture, and how the automatic build checks that every look
//! draws.

use crate::gpu::{off_screen, read_back, Canvas, Gpu, Painter};
use crate::looks::{self, Look};
use crate::media::Item;
use crate::settings::Settings;
use crate::show::Show;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
pub struct Request {
    pub out: PathBuf,
    pub size: (u32, u32),
    /// Seconds after the picture appears.
    pub time: f64,
    pub look: String,
    pub picture: Option<PathBuf>,
}

impl Request {
    pub fn parse(args: &[String]) -> Result<Request, String> {
        let mut it = args.iter();
        let out = it.next().ok_or("--still needs a file name, such as still.png")?;
        let mut r = Request { out: out.into(), size: (1920, 1080), time: 4.0, look: "wet".into(), picture: None };
        while let Some(flag) = it.next() {
            let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
            match flag.as_str() {
                "--size" => {
                    let size = value.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                    r.size = size.filter(|(w, h)| (16..=8192).contains(w) && (16..=8192).contains(h)).ok_or("--size is like 1920x1080")?;
                }
                "--time" => r.time = value.parse::<f64>().ok().filter(|t| (0.0..=600.0).contains(t)).ok_or("--time is in seconds")?,
                "--look" => r.look = looks::find(value).ok_or_else(|| format!("no look called {value}"))?.key.into(),
                "--picture" => r.picture = Some(value.into()),
                _ => return Err(format!("unknown option: {flag}")),
            }
        }
        Ok(r)
    }
}

pub fn save(r: &Request) -> Result<(), String> {
    let gpu = pollster::block_on(Gpu::new(Gpu::instance(), None))?;
    let look = looks::find(&r.look).ok_or("no such look")?;
    let item = r.picture.clone().map_or(Item::Starter(10), Item::File);
    let img = render(&gpu, &Settings::load(), look, item, r.size, r.time)?;
    img.save(&r.out).map_err(|e| format!("could not save {}: {e}", r.out.display()))
}

/// Run the look for `time` seconds and give back its last frame.
pub fn render(gpu: &Gpu, s: &Settings, look: &'static Look, item: Item, (w, h): (u32, u32), time: f64) -> Result<image::RgbaImage, String> {
    let mut painter = Painter::new(&gpu.device, wgpu::TextureFormat::Rgba8Unorm);
    painter.wait()?;
    let mut show = Show::new(s.clone(), 1);
    show.hold(Some(item), Some(look));
    let began = Instant::now();
    while show.shots().is_empty() {
        show.advance(0.0, None);
        if let Some(e) = show.take_problem() {
            return Err(e);
        }
        if began.elapsed() > Duration::from_secs(60) {
            return Err("the picture took too long to read".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let target = off_screen(&gpu.device, w, h);
    let view = target.create_view(&Default::default());
    let mut canvas = Canvas::new(&gpu.device);
    let frames = (time * 30.0).round() as u32;
    for i in 0..=frames {
        if i > 0 {
            show.advance(1.0 / 30.0, None);
        }
        // Only the simulation needs the frames in between.
        if look.sim.is_some() || i == frames {
            canvas.paint(&gpu.device, &gpu.queue, &painter, &show, &view, [w, h]);
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
    }
    read_back(gpu, &target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::LOOKS;

    /// Red above blue, so a picture drawn upside down shows.
    fn flag() -> PathBuf {
        let p = std::env::temp_dir().join(format!("rusty-media-flag-{}.png", std::process::id()));
        image::RgbImage::from_fn(320, 180, |_, y| if y < 90 { image::Rgb([220, 30, 30]) } else { image::Rgb([30, 60, 220]) })
            .save(&p)
            .unwrap();
        p
    }

    #[test]
    fn every_look_draws_the_picture_the_right_way_up() {
        let Ok(gpu) = pollster::block_on(Gpu::new(Gpu::instance(), None)) else {
            eprintln!("no graphics card here: skipped");
            return;
        };
        let flag = flag();
        for look in &LOOKS {
            for size in [(640, 360), (360, 640)] {
                let img = render(&gpu, &Settings::default(), look, Item::File(flag.clone()), size, 0.5).unwrap();
                // Red minus blue, over the middle of the top and of the bottom.
                let warmth = |from: u32, to: u32| {
                    let mut sum = 0i64;
                    for y in size.1 * from / 100..size.1 * to / 100 {
                        for x in size.0 / 4..size.0 * 3 / 4 {
                            let p = img.get_pixel(x, y);
                            sum += p[0] as i64 - p[2] as i64;
                        }
                    }
                    sum
                };
                assert!(warmth(15, 40) > 0 && warmth(60, 85) < 0, "{} at {size:?}", look.key);
            }
        }
        std::fs::remove_file(flag).unwrap();
    }

    #[test]
    fn options_are_read() {
        let words = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let r = Request::parse(&words("a.png --size 640x360 --look oil --time 2")).unwrap();
        assert_eq!((r.size, r.look.as_str(), r.time), ((640, 360), "oil", 2.0));
        assert!(Request::parse(&words("a.png --look nope")).is_err());
        assert!(Request::parse(&words("a.png --size 0x5")).is_err());
    }
}
