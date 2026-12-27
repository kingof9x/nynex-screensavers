//! Video: H.264 MP4 files, decoded on threads of their own and looped with a
//! crossfade, so the loop never jumps. Taken from Toast (`src/visuals/clip.rs`).
//!
//! An MP4 is a tree of "boxes", each a length, a four-letter name and its contents.
//! [`read`] looks in just enough of them to find the compressed pictures and when each
//! is shown; Cisco's OpenH264 library turns those into pixels.

use crate::media::Picture;
use std::collections::VecDeque;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::Arc;

/// A video at most (it is held in memory while it plays).
const FILE_MAX: u64 = 1 << 30;
/// The crossfade where the loop joins, in seconds (a quarter of the video at most).
const SEAM: f64 = 1.0;
/// Pictures wider or taller than this are halved.
const MAX_SIDE: usize = 1920;

fn be(d: &[u8], at: usize, n: usize) -> Option<u64> {
    d.get(at..at + n).map(|b| b.iter().fold(0u64, |a, &x| a << 8 | x as u64))
}

/// The boxes in d, each (kind, body).
fn boxes(d: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = vec![];
    let mut at = 0;
    while let (Some(size), Some(kind)) = (be(d, at, 4), d.get(at + 4..at + 8)) {
        let (head, size) = match size {
            1 => match be(d, at + 8, 8) {
                Some(s) => (16, s as usize),
                None => break,
            },
            0 => (8, d.len() - at),
            s => (8, s as usize),
        };
        if size < head || at + size > d.len() {
            break;
        }
        out.push(([kind[0], kind[1], kind[2], kind[3]], &d[at + head..at + size]));
        at += size;
    }
    out
}

fn child<'a>(d: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(d).into_iter().find(|b| &b.0 == kind).map(|b| b.1)
}

/// The picture's track: its parameter sets, its samples in decoding order (offset, size) and
/// their times on screen in order (seconds from the first), and how long it runs.
pub struct Track {
    nal_len: usize,
    sps: Vec<Vec<u8>>,
    pps: Vec<Vec<u8>>,
    samples: Vec<(usize, usize)>,
    pub times: Vec<f64>,
    pub duration: f64,
    /// Quarter turns clockwise to stand it upright (phones film on their side and leave a note).
    turns: usize,
}

/// The quarter turns in a track's header (its 3 by 3 matrix's first four numbers).
fn turns(tkhd: &[u8]) -> usize {
    let at = if tkhd.first() == Some(&1) { 52 } else { 40 };
    let n = |i: usize| be(tkhd, at + 4 * i, 4).map_or(0, |v| (v as u32 as i32).signum());
    match (n(0), n(1), n(3), n(4)) {
        (0, 1, -1, 0) => 1,
        (-1, 0, 0, -1) => 2,
        (0, -1, 1, 0) => 3,
        _ => 0,
    }
}

pub fn read(d: &[u8]) -> Result<Track, String> {
    read_track(d).ok_or_else(|| "it is not an H.264 MP4 video (many phones record HEVC; convert it to H.264 first)".into())
}

fn read_track(d: &[u8]) -> Option<Track> {
    let moov = child(d, b"moov")?;
    for (kind, trak) in boxes(moov) {
        if &kind != b"trak" {
            continue;
        }
        let mdia = child(trak, b"mdia")?;
        let turns = child(trak, b"tkhd").map_or(0, turns);
        if child(mdia, b"hdlr").and_then(|h| h.get(8..12)) != Some(b"vide") {
            continue;
        }
        let mdhd = child(mdia, b"mdhd")?;
        let scale = if mdhd[0] == 1 { be(mdhd, 20, 4)? } else { be(mdhd, 12, 4)? } as f64;
        let stbl = child(child(mdia, b"minf")?, b"stbl")?;
        // the sample entry: avc1 (or avc3), its size and its avcC
        let stsd = child(stbl, b"stsd")?;
        let entry = boxes(stsd.get(8..)?).into_iter().next()?;
        if &entry.0 != b"avc1" && &entry.0 != b"avc3" {
            return None;
        }
        let avcc = child(entry.1.get(78..)?, b"avcC")?;
        let nal_len = (avcc.get(4)? & 3) as usize + 1;
        let mut at = 5;
        let sets = |at: &mut usize, mask: u8| -> Option<Vec<Vec<u8>>> {
            let n = (avcc.get(*at)? & mask) as usize;
            *at += 1;
            let mut v = vec![];
            for _ in 0..n {
                let len = be(avcc, *at, 2)? as usize;
                v.push(avcc.get(*at + 2..*at + 2 + len)?.to_vec());
                *at += 2 + len;
            }
            Some(v)
        };
        let sps = sets(&mut at, 31)?;
        let pps = sets(&mut at, 255)?;
        // the samples' sizes, and where their chunks are
        let stsz = child(stbl, b"stsz")?;
        let (fixed, count) = (be(stsz, 4, 4)? as usize, be(stsz, 8, 4)? as usize);
        let sizes: Vec<usize> =
            (0..count).map(|i| if fixed > 0 { Some(fixed) } else { be(stsz, 12 + 4 * i, 4).map(|s| s as usize) }).collect::<Option<_>>()?;
        let chunks: Vec<usize> = if let Some(c) = child(stbl, b"stco") {
            (0..be(c, 4, 4)? as usize).map(|i| be(c, 8 + 4 * i, 4).map(|o| o as usize)).collect::<Option<_>>()?
        } else {
            let c = child(stbl, b"co64")?;
            (0..be(c, 4, 4)? as usize).map(|i| be(c, 8 + 8 * i, 8).map(|o| o as usize)).collect::<Option<_>>()?
        };
        let stsc = child(stbl, b"stsc")?;
        let runs: Vec<(usize, usize)> = (0..be(stsc, 4, 4)? as usize)
            .map(|i| Some((be(stsc, 8 + 12 * i, 4)? as usize, be(stsc, 12 + 12 * i, 4)? as usize)))
            .collect::<Option<_>>()?;
        let mut samples = Vec::with_capacity(count);
        for (ci, &off) in chunks.iter().enumerate() {
            let n = runs.iter().rev().find(|r| r.0 <= ci + 1).map_or(0, |r| r.1);
            let mut off = off;
            for _ in 0..n {
                let Some(&s) = sizes.get(samples.len()) else { break };
                if off + s > d.len() {
                    return None;
                }
                samples.push((off, s));
                off += s;
            }
        }
        // their times: decoding times (stts), each moved by its composition offset (ctts)
        let stts = child(stbl, b"stts")?;
        let mut dts = Vec::with_capacity(count);
        let mut t = 0i64;
        for i in 0..be(stts, 4, 4)? as usize {
            let (n, delta) = (be(stts, 8 + 8 * i, 4)?, be(stts, 12 + 8 * i, 4)? as i64);
            for _ in 0..n {
                dts.push(t);
                t += delta;
            }
        }
        let end = t;
        if let Some(ctts) = child(stbl, b"ctts") {
            let mut k = 0;
            for i in 0..be(ctts, 4, 4)? as usize {
                let n = be(ctts, 8 + 8 * i, 4)?;
                let off = be(ctts, 12 + 8 * i, 4)? as u32 as i32 as i64;
                for _ in 0..n {
                    if let Some(x) = dts.get_mut(k) {
                        *x += off;
                    }
                    k += 1;
                }
            }
        }
        dts.truncate(samples.len());
        dts.sort_unstable();
        let first = *dts.first()?;
        let times = dts.iter().map(|&x| (x - first) as f64 / scale).collect();
        let duration = (end as f64 / scale).max(1e-3);
        return Some(Track { nal_len, sps, pps, samples, times, duration, turns });
    }
    None
}

struct Pass<'a> {
    track: &'a Track,
    data: &'a [u8],
    dec: openh264::decoder::Decoder,
    next: usize,
    out: VecDeque<(u32, u32, Vec<u8>)>,
    shown: usize,
    done: bool,
}

impl<'a> Pass<'a> {
    fn new(track: &'a Track, data: &'a [u8]) -> Result<Pass<'a>, String> {
        use openh264::decoder::{Decoder, DecoderConfig, Flush};
        let cfg = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
        let mut dec = Decoder::with_api_config(openh264::OpenH264API::from_source(), cfg).map_err(|e| e.to_string())?;
        let mut head = vec![];
        for s in track.sps.iter().chain(&track.pps) {
            head.extend_from_slice(&[0, 0, 0, 1]);
            head.extend_from_slice(s);
        }
        let _ = dec.decode(&head);
        Ok(Pass { track, data, dec, next: 0, out: VecDeque::new(), shown: 0, done: false })
    }

    /// The next frame on screen: (its time in the clip, w, h, RGBA).
    fn next(&mut self) -> Option<(f64, u32, u32, Vec<u8>)> {
        while self.out.is_empty() && !self.done {
            if let Some(&(off, size)) = self.track.samples.get(self.next) {
                self.next += 1;
                // (the sample's NAL units, each behind its length, put behind start codes)
                let s = &self.data[off..off + size];
                let mut pkt = Vec::with_capacity(size + 16);
                let mut at = 0;
                while let Some(len) = be(s, at, self.track.nal_len) {
                    let Some(nal) = s.get(at + self.track.nal_len..at + self.track.nal_len + len as usize) else { break };
                    pkt.extend_from_slice(&[0, 0, 0, 1]);
                    pkt.extend_from_slice(nal);
                    at += self.track.nal_len + len as usize;
                }
                if let Ok(Some(y)) = self.dec.decode(&pkt) {
                    self.out.push_back(turned(rgba(&y), self.track.turns));
                }
            } else {
                for y in self.dec.flush_remaining().unwrap_or_default() {
                    self.out.push_back(turned(rgba(&y), self.track.turns));
                }
                self.done = true;
            }
        }
        let (w, h, px) = self.out.pop_front()?;
        let t = self.track.times.get(self.shown).copied().unwrap_or(self.track.duration);
        self.shown += 1;
        Some((t, w, h, px))
    }
}

/// A decoded picture as RGBA (BT.709 for HD, BT.601 below; video range), shrunk when very big.
fn rgba(y: &impl openh264::formats::YUVSource) -> (u32, u32, Vec<u8>) {
    let (w, h) = y.dimensions();
    let (ys, us, vs) = y.strides();
    let k = w.max(h).div_ceil(MAX_SIDE).max(1);
    let (ow, oh) = (w / k, h / k);
    let (rv, gu, gv, bu) = if h >= 720 { (1836, 218, 546, 2163) } else { (1634, 401, 833, 2066) };
    let (py, pu, pv) = (y.y(), y.u(), y.v());
    let mut px = vec![255u8; ow * oh * 4];
    bands(&mut px, ow * 4, |r0, band| {
        for (i, row) in band.chunks_exact_mut(ow * 4).enumerate() {
            let (sy, sc) = ((r0 + i) * k, (r0 + i) * k / 2);
            let (yr, ur, vr) = (&py[sy * ys..], &pu[sc * us..], &pv[sc * vs..]);
            for (c, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let sx = c * k;
                let l = 1192 * (yr[sx] as i32 - 16);
                let (u, v) = (ur[sx / 2] as i32 - 128, vr[sx / 2] as i32 - 128);
                p[0] = ((l + rv * v + 512) >> 10).clamp(0, 255) as u8;
                p[1] = ((l - gu * u - gv * v + 512) >> 10).clamp(0, 255) as u8;
                p[2] = ((l + bu * u + 512) >> 10).clamp(0, 255) as u8;
            }
        }
    });
    (ow as u32, oh as u32, px)
}

/// f over out in bands of rows (each row_len bytes), on a few threads at once: (first row, band).
fn bands(out: &mut [u8], row_len: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    let rows = out.len() / row_len.max(1);
    let n = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 4);
    let per = rows.div_ceil(n).max(1);
    if n == 1 || rows < 64 {
        return f(0, out);
    }
    std::thread::scope(|s| {
        for (i, band) in out.chunks_mut(per * row_len).enumerate() {
            let f = &f;
            s.spawn(move || f(i * per, band));
        }
    });
}

/// a ← a·(1-w) + b·w.
fn mix(a: &mut [u8], b: &[u8], w: f64) {
    let w = (w.clamp(0.0, 1.0) * 256.0) as u32;
    for (x, &y) in a.iter_mut().zip(b) {
        *x = ((*x as u32 * (256 - w) + y as u32 * w) >> 8) as u8;
    }
}

enum Msg {
    Frame(f64, Arc<Picture>),
    Failed(String),
}

/// A decoded frame: (its time in the clip, w, h, RGBA).
type Decoded = (f64, u32, u32, Vec<u8>);

/// A pass through the clip on a thread of its own (two run at once at the loop's seam): its
/// frames, a few ahead. It stops when no one takes them any more.
fn spawn_pass(track: Arc<Track>, data: Arc<Vec<u8>>) -> Receiver<Decoded> {
    let (tx, rx) = sync_channel(2);
    let _ = std::thread::Builder::new().name("clip pass".into()).spawn(move || {
        let Ok(mut p) = Pass::new(&track, &data) else { return };
        while let Some(f) = p.next() {
            if tx.send(f).is_err() {
                return;
            }
        }
    });
    rx
}

/// The clip played forever: each pass's last SEAM seconds crossfade into the next pass's first,
/// so the loop runs (duration - SEAM) and never jumps. Each frame goes out with its time on a
/// clock that keeps going across the loops. Returns when no one is watching any more.
fn play(track: Arc<Track>, data: Arc<Vec<u8>>, tx: &SyncSender<Msg>) -> Result<(), String> {
    let d = track.duration;
    let seam = SEAM.min(d * 0.25);
    // (a frame's length: the last frame of a pass is all the next pass's)
    let step = track.times.windows(2).map(|w| w[1] - w[0]).find(|&s| s > 0.0).unwrap_or(1.0 / 30.0);
    let mut pass = spawn_pass(track.clone(), data.clone());
    // the next pass (started a second early, so its first frames are ready), and where in this
    // one the fade began (the next pass's frame 0 is shown with this one's frame there)
    let mut head: Option<Receiver<Decoded>> = None;
    let mut from: Option<f64> = None;
    let mut base = 0.0;
    let mut frames = 0usize;
    loop {
        let Ok((t, w, h, mut px)) = pass.recv() else {
            if frames == 0 {
                return Err("no pictures in the clip".into());
            }
            frames = 0;
            match (head.take(), from.take()) {
                (Some(h), Some(from)) => {
                    pass = h;
                    base += from;
                }
                _ => {
                    pass = spawn_pass(track.clone(), data.clone());
                    base += d;
                }
            }
            continue;
        };
        frames += 1;
        if seam > 0.0 && head.is_none() && t >= d - seam - 1.0 {
            head = Some(spawn_pass(track.clone(), data.clone()));
        }
        if seam > 0.0 && t >= d - seam - 1e-6 {
            let from = *from.get_or_insert(t);
            if let Some(p) = &head {
                let wgt = (t - from + step) / (d - from);
                if let Ok((_, hw, hh, hp)) = p.recv() {
                    if (hw, hh) == (w, h) {
                        mix(&mut px, &hp, wgt);
                    }
                }
            }
        }
        let f = Picture::new(w, h, px);
        if tx.send(Msg::Frame(base + t, f)).is_err() {
            return Ok(());
        }
    }
}

/// Turn a picture clockwise by quarter turns.
fn turned((w, h, px): (u32, u32, Vec<u8>), turns: usize) -> (u32, u32, Vec<u8>) {
    let Some(img) = (turns > 0).then(|| image::RgbaImage::from_raw(w, h, px.clone())).flatten() else { return (w, h, px) };
    let img = match turns {
        1 => image::imageops::rotate90(&img),
        2 => image::imageops::rotate180(&img),
        _ => image::imageops::rotate270(&img),
    };
    (img.width(), img.height(), img.into_raw())
}

/// A video playing: its frames come from its own thread, each shown when its time comes.
pub struct Clip {
    rx: Receiver<Msg>,
    next: Option<(f64, Arc<Picture>)>,
    now: Option<Arc<Picture>>,
    /// The video's clock, and the time of the frame showing.
    played: f64,
    at: f64,
    started: bool,
    pub failed: Option<String>,
}

impl Clip {
    pub fn open(path: std::path::PathBuf) -> Clip {
        Clip::start(move || {
            let len = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
            if len > FILE_MAX {
                return Err(format!("the video is too big ({} MB at most)", FILE_MAX >> 20));
            }
            std::fs::read(&path).map_err(|e| e.to_string())
        })
    }

    fn start(get: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static) -> Clip {
        // (a few frames ahead at most: each is a picture's worth of memory)
        let (tx, rx) = sync_channel(3);
        std::thread::spawn(move || {
            let r = get().and_then(|data| read(&data).and_then(|t| play(Arc::new(t), Arc::new(data), &tx)));
            if let Err(e) = r {
                let _ = tx.send(Msg::Failed(e));
            }
        });
        Clip { rx, next: None, now: None, played: 0.0, at: 0.0, started: false, failed: None }
    }

    /// `dt` seconds on: the frame to show now, once there is one.
    pub fn tick(&mut self, dt: f64) -> Option<Arc<Picture>> {
        if self.started {
            self.played += dt.clamp(0.0, 0.1);
        }
        loop {
            if self.next.is_none() {
                match self.rx.try_recv() {
                    Ok(Msg::Frame(t, f)) => self.next = Some((t, f)),
                    Ok(Msg::Failed(e)) => self.failed = Some(e),
                    Err(TryRecvError::Disconnected) if self.now.is_none() && self.failed.is_none() => {
                        self.failed = Some("the video could not be decoded".into());
                    }
                    Err(_) => {}
                }
            }
            let Some((t, _)) = &self.next else { break };
            if !self.started {
                self.started = true;
                self.played = *t;
            }
            if *t > self.played + 1e-6 {
                break;
            }
            if let Some((t, f)) = self.next.take() {
                self.at = t;
                self.now = Some(f);
            }
        }
        // (a computer too slow for the video: its clock waits for the frames)
        if self.next.is_none() && self.played > self.at + 0.25 {
            self.played = self.at + 0.25;
        }
        self.now.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 30 small frames, each a little brighter than the one before.
    const RAMP: &[u8] = include_bytes!("../tests/data/ramp.mp4");

    fn grey(px: &[u8]) -> f64 {
        px.chunks(4).map(|p| p[1] as f64).sum::<f64>() / (px.len() / 4) as f64
    }

    #[test]
    fn every_frame_comes_out_in_order() {
        let t = read(RAMP).unwrap();
        let mut p = Pass::new(&t, RAMP).unwrap();
        let mut seen = vec![];
        while let Some((at, w, h, px)) = p.next() {
            assert_eq!((w, h), (64, 48));
            seen.push((at, grey(&px)));
        }
        assert_eq!(seen.len(), 30);
        assert!(seen.windows(2).all(|w| w[1].1 > w[0].1 + 3.0 && w[1].0 > w[0].0), "{seen:?}");
    }

    #[test]
    fn the_loop_crossfades_instead_of_jumping() {
        let t = read(RAMP).unwrap();
        let (tx, rx) = sync_channel(4);
        std::thread::spawn(move || play(Arc::new(t), Arc::new(RAMP.to_vec()), &tx));
        let frames: Vec<(f64, f64)> = rx
            .iter()
            .take(100)
            .map(|m| match m {
                Msg::Frame(at, f) => (at, grey(&f.rgba)),
                Msg::Failed(e) => panic!("{e}"),
            })
            .collect();
        assert!(frames.windows(2).all(|w| (w[1].0 - w[0].0 - 1.0 / 30.0).abs() < 1e-3), "{frames:?}");
        // The ramp is 7 a frame; a cut back to the start would be 200.
        let worst = frames.windows(2).map(|w| (w[1].1 - w[0].1).abs()).fold(0.0, f64::max);
        assert!(worst < 40.0, "{worst}");
    }

    #[test]
    fn a_file_that_is_not_a_video_says_so() {
        let mut c = Clip::start(|| Ok(b"nope".to_vec()));
        for _ in 0..200 {
            c.tick(0.016);
            if c.failed.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(c.failed.is_some());
    }

    #[test]
    fn a_phone_video_is_stood_upright() {
        // 2 wide, 1 high: red then blue. A clockwise quarter turn puts red on top.
        let px = vec![255, 0, 0, 255, 0, 0, 255, 255];
        let (w, h, out) = turned((2, 1, px), 1);
        assert_eq!((w, h, out[0], out[6]), (1, 2, 255, 255));
        let mut tkhd = vec![0u8; 84];
        for (i, v) in [(1usize, 0x10000i32), (3, -0x10000)] {
            tkhd[40 + 4 * i..44 + 4 * i].copy_from_slice(&v.to_be_bytes());
        }
        assert_eq!(turns(&tkhd), 1);
        assert_eq!(turns(&[0; 84]), 0);
    }
}
