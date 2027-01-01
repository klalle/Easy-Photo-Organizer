//! Avkodning och förladdning i en trådpool.
//!
//! Bilder avkodas direkt till den storlek de visas i. JPEG skalas redan i
//! IDCT-steget (1/2, 1/4, 1/8) med `jpeg-decoder`, vilket gör en 24 MP-bild
//! till några få millisekunders arbete. Resten skalas exakt med SIMD
//! (`fast_image_resize`). Full upplösning avkodas bara när du zoomar in.

use std::collections::HashSet;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender};
use eframe::egui::{self, ColorImage};
use fast_image_resize as fr;
use image::metadata::Orientation;
use image::{DynamicImage, RgbaImage};

use crate::library::Source;
use crate::meta::{self, ExifInfo};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// Skärmstor bild för huvudvyn.
    Screen,
    /// Liten bild för rutnätet.
    Thumb,
    /// Full upplösning (vid zoom).
    Full,
}

pub type Key = (PathBuf, Kind);

#[derive(Clone)]
pub struct Job {
    pub path: PathBuf,
    pub kind: Kind,
    /// Största storlek (bredd, höjd) i pixlar efter orientering.
    pub target: [u32; 2],
    pub source: Arc<dyn Source>,
}

impl Job {
    pub fn key(&self) -> Key {
        (self.path.clone(), self.kind)
    }
}

pub struct Decoded {
    pub path: PathBuf,
    pub kind: Kind,
    pub result: Result<DecodedImage, String>,
    pub ms: f32,
}

pub struct DecodedImage {
    pub image: ColorImage,
    /// Originalets upplösning, efter EXIF-rotation.
    pub orig: [u32; 2],
    pub exif: Option<ExifInfo>,
}

/// Resultatet av [`decode_bytes`], innan konvertering till en egui-bild.
pub struct Raw {
    pub rgba: RgbaImage,
    pub orig: [u32; 2],
    pub exif: Option<ExifInfo>,
}

/// Största (b, h) med samma proportioner som (w, h) som ryms i `bx`. Skalar aldrig upp.
pub fn fit(w: u32, h: u32, bx: [u32; 2]) -> [u32; 2] {
    if w <= bx[0] && h <= bx[1] {
        return [w.max(1), h.max(1)];
    }
    let s = (bx[0] as f64 / w as f64).min(bx[1] as f64 / h as f64);
    [
        ((w as f64 * s).round() as u32).max(1),
        ((h as f64 * s).round() as u32).max(1),
    ]
}

fn is_jpeg(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8])
}

/// Originalets storlek (före rotation) från filhuvudet, utan att avkoda pixlar.
fn header_dims(bytes: &[u8]) -> Option<[u32; 2]> {
    if is_jpeg(bytes) {
        let mut d = jpeg_decoder::Decoder::new(Cursor::new(bytes));
        d.read_info().ok()?;
        let i = d.info()?;
        return Some([i.width as u32, i.height as u32]);
    }
    let (w, h) = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    Some([w, h])
}

/// Avkoda så att resultatet ryms i `bx` (orienterat som i filen, före rotation).
/// Returnerar (bild, originalstorlek).
fn decode_scaled(bytes: &[u8], bx: [u32; 2]) -> Result<(RgbaImage, [u32; 2]), String> {
    if is_jpeg(bytes)
        && let Some(r) = decode_jpeg_scaled(bytes, bx)
    {
        let (img, orig) = r?;
        return Ok((resize_to_fit(img, bx)?, orig));
    }
    let img = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let orig = [img.width(), img.height()];
    Ok((resize_to_fit(img, bx)?, orig))
}

/// `None` = använd den vanliga avkodaren i stället (ingen vinst med skalning,
/// eller ett pixelformat vi inte hanterar här).
fn decode_jpeg_scaled(bytes: &[u8], bx: [u32; 2]) -> Option<Result<(RgbaImage, [u32; 2]), String>> {
    if std::env::var_os("EPO_NO_IDCT_SCALE").is_some() {
        return None;
    }
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    d.read_info().ok()?;
    let info = d.info()?;
    let (w, h) = (info.width as u32, info.height as u32);
    let f = fit(w, h, bx);
    // Bara värt det om bilden kan halveras minst en gång.
    if f[0] * 2 > w || f[1] * 2 > h {
        return None;
    }
    if !matches!(
        info.pixel_format,
        jpeg_decoder::PixelFormat::RGB24 | jpeg_decoder::PixelFormat::L8
    ) {
        return None;
    }
    let (ow, oh) = match d.scale(f[0] as u16, f[1] as u16) {
        Ok(s) => s,
        Err(e) => return Some(Err(e.to_string())),
    };
    let px = match d.decode() {
        Ok(p) => p,
        Err(e) => return Some(Err(e.to_string())),
    };
    let (ow, oh) = (ow as u32, oh as u32);
    let n = (ow * oh) as usize;
    let mut rgba = Vec::with_capacity(n * 4);
    match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            for c in px.as_chunks::<3>().0.iter().take(n) {
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        _ => {
            for &l in px.iter().take(n) {
                rgba.extend_from_slice(&[l, l, l, 255]);
            }
        }
    }
    let img = RgbaImage::from_raw(ow, oh, rgba)?;
    Some(Ok((img, [w, h])))
}

fn resize_to_fit(img: RgbaImage, bx: [u32; 2]) -> Result<RgbaImage, String> {
    let (w, h) = (img.width(), img.height());
    let [fw, fh] = fit(w, h, bx);
    if fw == w && fh == h {
        return Ok(img);
    }
    let src = fr::images::Image::from_vec_u8(w, h, img.into_raw(), fr::PixelType::U8x4)
        .map_err(|e| e.to_string())?;
    let mut dst = fr::images::Image::new(fw, fh, fr::PixelType::U8x4);
    let opts =
        fr::ResizeOptions::new().resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::CatmullRom));
    fr::Resizer::new()
        .resize(&src, &mut dst, &opts)
        .map_err(|e| e.to_string())?;
    RgbaImage::from_raw(fw, fh, dst.into_vec()).ok_or_else(|| "resize".to_string())
}

fn orient(img: RgbaImage, o: u8) -> RgbaImage {
    match Orientation::from_exif(o) {
        Some(Orientation::NoTransforms) | None => img,
        Some(o) => {
            let mut d = DynamicImage::ImageRgba8(img);
            d.apply_orientation(o);
            d.into_rgba8()
        }
    }
}

/// Avkoda filinnehåll så att resultatet (efter EXIF-rotation) ryms i `target`.
pub fn decode_bytes(bytes: &[u8], kind: Kind, target: [u32; 2]) -> Result<Raw, String> {
    let parsed = meta::parse(bytes);
    let o = parsed.as_ref().map(|p| p.info.orientation).unwrap_or(1);
    let swap = o >= 5;
    let bx = if swap { [target[1], target[0]] } else { target };
    let rot = |d: [u32; 2]| if swap { [d[1], d[0]] } else { d };

    // Miniatyr: använd den inbäddade om den har samma proportioner (annars har
    // den ofta svarta kanter) och är tillräckligt stor.
    if kind == Kind::Thumb
        && let Some(p) = &parsed
        && let Some(tb) = &p.thumbnail
        && let Some(orig) = header_dims(bytes)
        && let Ok((t, _)) = decode_scaled(tb, bx)
    {
        let a = orig[0] as f32 / orig[1] as f32;
        let b = t.width() as f32 / t.height() as f32;
        let big_enough = t.width().max(t.height()) * 2 >= bx[0].max(bx[1]);
        if (a - b).abs() / a < 0.03 && big_enough {
            return Ok(Raw {
                rgba: orient(t, o),
                orig: rot(orig),
                exif: parsed.map(|p| p.info),
            });
        }
    }

    let (img, orig) = decode_scaled(bytes, bx)?;
    Ok(Raw {
        rgba: orient(img, o),
        orig: rot(orig),
        exif: parsed.map(|p| p.info),
    })
}

fn run_job(job: &Job) -> Result<DecodedImage, String> {
    let bytes = job.source.read(&job.path).map_err(|e| e.to_string())?;
    let raw = decode_bytes(&bytes, job.kind, job.target)?;
    let size = [raw.rgba.width() as usize, raw.rgba.height() as usize];
    // Konverteringen till egui-format görs här i arbetstråden, så att
    // GUI-tråden bara behöver ladda upp till GPU:n.
    let image = ColorImage::from_rgba_unmultiplied(size, raw.rgba.as_raw());
    Ok(DecodedImage {
        image,
        orig: raw.orig,
        exif: raw.exif,
    })
}

struct Shared {
    queue: Mutex<Vec<Job>>,
    cv: Condvar,
    in_flight: Mutex<HashSet<Key>>,
    stop: AtomicBool,
}

pub struct Loader {
    shared: Arc<Shared>,
    rx: Receiver<Decoded>,
    pub threads: usize,
}

impl Loader {
    pub fn new(ctx: egui::Context) -> Loader {
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().saturating_sub(1))
            .unwrap_or(2)
            .clamp(2, 12);
        let shared = Arc::new(Shared {
            queue: Mutex::new(Vec::new()),
            cv: Condvar::new(),
            in_flight: Mutex::new(HashSet::new()),
            stop: AtomicBool::new(false),
        });
        let (tx, rx) = crossbeam_channel::unbounded();
        for i in 0..threads {
            let (s, tx, ctx) = (shared.clone(), tx.clone(), ctx.clone());
            std::thread::Builder::new()
                .name(format!("decode-{i}"))
                .spawn(move || worker(s, tx, ctx))
                .expect("kunde inte starta avkodningstråd");
        }
        Loader {
            shared,
            rx,
            threads,
        }
    }

    /// Ersätt kön med de här jobben (i prioritetsordning). Jobb som inte längre
    /// efterfrågas försvinner alltså direkt när du hoppar vidare.
    pub fn request(&self, jobs: Vec<Job>) {
        let in_flight = self.shared.in_flight.lock().unwrap();
        let jobs: Vec<Job> = jobs
            .into_iter()
            .filter(|j| !in_flight.contains(&j.key()))
            .collect();
        drop(in_flight);
        let mut q = self.shared.queue.lock().unwrap();
        let same = q.len() == jobs.len()
            && q.iter()
                .zip(&jobs)
                .all(|(a, b)| a.path == b.path && a.kind == b.kind);
        if !same {
            *q = jobs;
            if !q.is_empty() {
                self.shared.cv.notify_all();
            }
        }
    }

    pub fn try_recv(&self) -> Option<Decoded> {
        self.rx.try_recv().ok()
    }

    pub fn queued(&self) -> usize {
        self.shared.queue.lock().unwrap().len()
    }

    pub fn in_flight(&self) -> usize {
        self.shared.in_flight.lock().unwrap().len()
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.cv.notify_all();
    }
}

fn worker(s: Arc<Shared>, tx: Sender<Decoded>, ctx: egui::Context) {
    loop {
        let job = {
            let mut q = s.queue.lock().unwrap();
            loop {
                if s.stop.load(Ordering::Relaxed) {
                    return;
                }
                if !q.is_empty() {
                    let job = q.remove(0);
                    // Markeras medan kön är låst, så att ingen annan tråd tar samma jobb.
                    s.in_flight.lock().unwrap().insert(job.key());
                    break job;
                }
                q = s.cv.wait(q).unwrap();
            }
        };
        let t = Instant::now();
        let result = run_job(&job);
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        let key = job.key();
        if tx
            .send(Decoded {
                path: job.path,
                kind: job.kind,
                result,
                ms,
            })
            .is_err()
        {
            return;
        }
        s.in_flight.lock().unwrap().remove(&key);
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 90])
        });
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
            .encode_image(&img)
            .unwrap();
        out
    }

    #[test]
    fn fit_keeps_aspect() {
        assert_eq!(fit(4000, 3000, [1920, 1080]), [1440, 1080]);
        assert_eq!(fit(100, 50, [1920, 1080]), [100, 50]);
    }

    #[test]
    fn scaled_jpeg_decode() {
        let b = jpeg(4000, 3000);
        let r = decode_bytes(&b, Kind::Screen, [1920, 1080]).unwrap();
        assert_eq!(r.orig, [4000, 3000]);
        assert_eq!((r.rgba.width(), r.rgba.height()), (1440, 1080));
        let t = decode_bytes(&b, Kind::Thumb, [256, 256]).unwrap();
        assert_eq!((t.rgba.width(), t.rgba.height()), (256, 192));
    }

    #[test]
    fn png_decode() {
        let img = image::RgbaImage::from_pixel(300, 600, image::Rgba([1, 2, 3, 255]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        let r = decode_bytes(out.get_ref(), Kind::Screen, [100, 100]).unwrap();
        assert_eq!((r.rgba.width(), r.rgba.height()), (50, 100));
    }
}
