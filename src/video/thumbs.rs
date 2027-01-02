//! Filmremsor: ~16 små bilder jämnt fördelade över en video, med sina tider.
//! Används som affischbild (rutnätet), för att skrubba direkt (filmremsan
//! under spelaren och hovring i rutnätet) och medan spelaren spolar.
//!
//! ffmpeg avkodar bara nyckelbildrutorna (`-skip_frame nokey`), vilket är
//! snabbt även för 4K HEVC. Korta klipp med för få nyckelbildrutor avkodas helt.
//! Resultatet cachas på disk (JPEG + tider), nyckel: sökväg, storlek och mtime.

use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Condvar, Mutex};

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{self, ColorImage};
use serde::{Deserialize, Serialize};

/// Varje bild i remsan ryms i en kvadrat med den här sidan (pixlar).
pub const CELL: u32 = 240;
/// Antal bilder i en remsa.
pub const FRAMES: usize = 16;

/// En färdig remsa: bilderna sida vid sida i en bild, och tiden för varje.
pub struct Strip {
    pub path: PathBuf,
    pub image: ColorImage,
    pub times: Vec<f64>,
}

#[derive(Serialize, Deserialize)]
struct CacheMeta {
    times: Vec<f64>,
}

fn cache_key(path: &Path) -> Option<PathBuf> {
    let m = std::fs::metadata(path).ok()?;
    let mtime = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let key = format!("{}|{}|{}|{CELL}|{FRAMES}", path.display(), m.len(), mtime);
    let dir = directories::ProjectDirs::from("se", "epo", "epo_rust")?
        .cache_dir()
        .join("strips");
    Some(dir.join(format!("{:016x}", crate::config::fnv1a(key.as_bytes()))))
}

fn load_cached(path: &Path) -> Option<Strip> {
    let base = cache_key(path)?;
    let meta: CacheMeta =
        serde_json::from_str(&std::fs::read_to_string(base.with_extension("json")).ok()?).ok()?;
    let img = image::open(base.with_extension("jpg")).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    if meta.times.is_empty() || w != CELL * meta.times.len() as u32 || h != CELL {
        return None;
    }
    Some(Strip {
        path: path.to_path_buf(),
        image: ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw()),
        times: meta.times,
    })
}

fn save_cached(s: &Strip) {
    let Some(base) = cache_key(&s.path) else {
        return;
    };
    if let Some(d) = base.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let [w, h] = s.image.resolution();
    let rgb: Vec<u8> = s
        .image
        .pixels()
        .iter()
        .flat_map(|c| [c.r(), c.g(), c.b()])
        .collect();
    if let Some(buf) = image::RgbImage::from_raw(w as u32, h as u32, rgb)
        && buf.save(base.with_extension("jpg")).is_ok()
    {
        let meta = CacheMeta {
            times: s.times.clone(),
        };
        let _ = std::fs::write(
            base.with_extension("json"),
            serde_json::to_string(&meta).unwrap(),
        );
    }
}

/// Kör ffmpeg och läs alla bilder det ger (CELL×CELL, rgba) med tider.
fn decode(
    ffmpeg: &Path,
    path: &Path,
    keyframes: bool,
    duration: f64,
) -> Result<Vec<(f64, Vec<u8>)>, String> {
    let cell = CELL;
    let mut filters = String::new();
    if !keyframes {
        // Hela klippet, men bara så många bilder som behövs.
        let rate = (FRAMES as f64 / duration.max(0.5)).max(0.5);
        filters.push_str(&format!("fps={rate:.4},"));
    }
    filters.push_str(&format!(
        "scale={cell}:{cell}:force_original_aspect_ratio=decrease,\
         pad={cell}:{cell}:(ow-iw)/2:(oh-ih)/2:color=black,format=rgba,showinfo"
    ));
    let mut cmd = super::command(ffmpeg);
    if keyframes {
        cmd.args(["-skip_frame", "nokey"]);
    }
    cmd.arg("-i")
        .arg(path)
        .args(["-an", "-sn", "-dn", "-vf", &filters])
        .args(["-fps_mode", "passthrough", "-f", "rawvideo", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // showinfo skriver "pts_time:1.234" för varje bild på stderr.
    let stderr = child.stderr.take().unwrap();
    let times = std::thread::spawn(move || {
        let mut t = Vec::new();
        let mut last = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if let Some(v) = line.split("pts_time:").nth(1) {
                t.push(
                    v.split_whitespace()
                        .next()
                        .and_then(|x| x.parse().ok())
                        .unwrap_or(0.0),
                );
            } else if !line.trim().is_empty() {
                last = line;
            }
        }
        (t, last)
    });
    let frame = (cell * cell * 4) as usize;
    let mut out = Vec::new();
    let mut stdout = child.stdout.take().unwrap();
    loop {
        let mut buf = vec![0u8; frame];
        if stdout.read_exact(&mut buf).is_err() {
            break;
        }
        out.push(buf);
        // Många nyckelbildrutor (lång video): begränsa minnet.
        if out.len() > 4000 {
            break;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    let (times, last) = times.join().unwrap_or_default();
    if out.is_empty() {
        return Err(if last.is_empty() {
            "ffmpeg gav inga bilder".into()
        } else {
            last
        });
    }
    Ok(out
        .into_iter()
        .enumerate()
        .map(|(i, b)| (times.get(i).copied().unwrap_or(i as f64), b))
        .collect())
}

/// Bygg remsan för en video (från cachen om den finns).
pub fn make(ffmpeg: &Path, path: &Path, duration: f64) -> Result<Strip, String> {
    if let Some(s) = load_cached(path) {
        return Ok(s);
    }
    let mut frames = decode(ffmpeg, path, true, duration)?;
    if frames.len() < FRAMES / 2 {
        // Korta klipp har ofta bara en eller ett par nyckelbildrutor.
        if let Ok(all) = decode(ffmpeg, path, false, duration)
            && all.len() > frames.len()
        {
            frames = all;
        }
    }
    // Välj FRAMES bilder jämnt fördelade.
    let n = frames.len().min(FRAMES);
    let picked: Vec<&(f64, Vec<u8>)> = (0..n)
        .map(|i| &frames[i * frames.len() / n + frames.len() / n / 2])
        .collect();
    let (w, h) = (CELL as usize * n, CELL as usize);
    let mut rgba = vec![0u8; w * h * 4];
    for (i, (_, f)) in picked.iter().enumerate() {
        for row in 0..h {
            let src = &f[row * CELL as usize * 4..(row + 1) * CELL as usize * 4];
            let dst = (row * w + i * CELL as usize) * 4;
            rgba[dst..dst + src.len()].copy_from_slice(src);
        }
    }
    let strip = Strip {
        path: path.to_path_buf(),
        image: ColorImage::from_rgba_unmultiplied([w, h], &rgba),
        times: picked.iter().map(|(t, _)| *t).collect(),
    };
    save_cached(&strip);
    Ok(strip)
}

struct Queue {
    jobs: VecDeque<(PathBuf, f64)>,
    in_flight: HashSet<PathBuf>,
}

/// Bakgrundstrådar som gör remsor. `request` ersätter kön: det som syns nu först.
pub struct StripLoader {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    rx: Receiver<(PathBuf, Result<Strip, String>)>,
}

impl StripLoader {
    pub fn new(ffmpeg: PathBuf, ctx: egui::Context) -> StripLoader {
        let queue = Arc::new((
            Mutex::new(Queue {
                jobs: VecDeque::new(),
                in_flight: HashSet::new(),
            }),
            Condvar::new(),
        ));
        let (tx, rx): (Sender<_>, _) = unbounded();
        for _ in 0..2 {
            let (q, tx, ctx, ffmpeg) = (queue.clone(), tx.clone(), ctx.clone(), ffmpeg.clone());
            std::thread::spawn(move || {
                loop {
                    let (path, dur) = {
                        let (m, cv) = &*q;
                        let mut g = m.lock().unwrap();
                        loop {
                            if let Some(j) = g.jobs.pop_front() {
                                g.in_flight.insert(j.0.clone());
                                break j;
                            }
                            g = cv.wait(g).unwrap();
                        }
                    };
                    let r = make(&ffmpeg, &path, dur);
                    q.0.lock().unwrap().in_flight.remove(&path);
                    if tx.send((path, r)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        StripLoader { queue, rx }
    }

    /// Ersätt kön med de här videorna (i prioritetsordning), utom de som redan pågår.
    pub fn request(&self, jobs: Vec<(PathBuf, f64)>) {
        let (m, cv) = &*self.queue;
        let mut g = m.lock().unwrap();
        g.jobs = jobs
            .into_iter()
            .filter(|(p, _)| !g.in_flight.contains(p))
            .collect();
        cv.notify_all();
    }

    pub fn try_recv(&self) -> Option<(PathBuf, Result<Strip, String>)> {
        self.rx.try_recv().ok()
    }
}
