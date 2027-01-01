//! Easy Photo Organizer (epo) – extremt snabb bildsorterare.
//!
//! Användning:
//!   epo_rust [MAPP]                     starta (valfritt direkt i en mapp)
//!   epo_rust --gen-test-images MAPP N   skapa N testbilder (4000×3000 JPEG)
//!   epo_rust --bench MAPP               mät avkodningstid för bilderna i MAPP

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod i18n;
mod app;
mod cloud;
mod config;
mod library;
mod loader;
mod meta;
mod stats;
mod ui;
mod undo;

use std::path::PathBuf;
use std::time::Instant;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--gen-test-images") => {
            let dir = PathBuf::from(args.get(1).expect("ange en mapp"));
            let n: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(200);
            gen_test_images(&dir, n);
            return Ok(());
        }
        Some("--bench") => {
            bench(&PathBuf::from(args.get(1).expect("ange en mapp")));
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!("epo_rust [MAPP] | --gen-test-images MAPP N | --bench MAPP");
            return Ok(());
        }
        _ => {}
    }
    let folder = args.first().map(PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Easy Photo Organizer")
            .with_inner_size([1600.0, 1000.0])
            .with_min_inner_size([640.0, 400.0])
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "epo_rust",
        options,
        Box::new(move |cc| Ok(Box::new(app::EpoApp::new(cc, folder)))),
    )
}

/// Ikonen i fönstrets namnlist och i aktivitetsfältet.
fn window_icon() -> eframe::egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/icon-window.png"))
        .expect("trasig fönsterikon")
        .into_rgba8();
    eframe::egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    }
}

fn gen_test_images(dir: &std::path::Path, n: usize) {
    std::fs::create_dir_all(dir).unwrap();
    let t = Instant::now();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    std::thread::scope(|s| {
        for k in 0..threads {
            s.spawn(move || {
                for i in (k..n).step_by(threads) {
                    let (w, h) = if i % 7 == 3 {
                        (3000, 4000)
                    } else {
                        (4000, 3000)
                    };
                    let hue = (i * 47 % 360) as f32;
                    let img = image::RgbImage::from_fn(w, h, |x, y| {
                        // Ett rutmönster som kodar bildens nummer, på en färgad gradient.
                        let cell = (x / 250 + (y / 250) * 16) as usize;
                        let bit = cell < 16 && (i >> (cell % 16)) & 1 == 1;
                        let v = if bit {
                            250.0
                        } else {
                            60.0 + 120.0 * y as f32 / h as f32
                        };
                        let (r, g, b) = hsv(hue + x as f32 / w as f32 * 60.0, 0.6, v / 255.0);
                        image::Rgb([r, g, b])
                    });
                    let path = dir.join(format!("IMG_{:05}.jpg", i + 1));
                    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
                    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 88)
                        .encode_image(&img)
                        .unwrap();
                }
            });
        }
    });
    println!(
        "{n} bilder i {} på {:.1} s",
        dir.display(),
        t.elapsed().as_secs_f32()
    );
}

fn hsv(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let c = v * s;
    let hp = (h % 360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    (
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
    )
}

fn bench(dir: &std::path::Path) {
    let lib = library::Library::open(dir).expect("kunde inte öppna mappen");
    let files: Vec<_> = lib.files.iter().take(100).collect();
    println!("{} bilder, en tråd:", files.len());
    for (name, kind, target) in [
        ("skärm 2560×1440", loader::Kind::Screen, [2560, 1440]),
        ("skärm 1920×1080", loader::Kind::Screen, [1920, 1080]),
        ("miniatyr 285", loader::Kind::Thumb, [285, 285]),
        ("full upplösning", loader::Kind::Full, [16384, 16384]),
    ] {
        let mut times = Vec::new();
        for e in &files {
            let bytes = std::fs::read(&e.path).unwrap();
            let t = Instant::now();
            let r = loader::decode_bytes(&bytes, kind, target);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            if let Err(err) = r {
                println!("  fel i {}: {err}", e.name);
            }
        }
        times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let avg = times.iter().sum::<f64>() / times.len().max(1) as f64;
        println!(
            "  {name:18} snitt {avg:6.1} ms   median {:6.1} ms   max {:6.1} ms",
            times.get(times.len() / 2).unwrap_or(&0.0),
            times.last().unwrap_or(&0.0)
        );
    }
}
