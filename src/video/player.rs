//! Videospelaren: två ffmpeg-processer per video, en för bild och en för ljud.
//!
//! - Bild: rå RGBA i exakt den storlek som visas, med fast 30 bilder/s
//!   (mobilernas varierande bildfrekvens jämnas ut). Läses av en tråd till
//!   en kort kö; när kön är full väntar ffmpeg (det är så paus fungerar).
//! - Ljud: f32 stereo i ljudkortets takt till en buffert som cpal läser ur.
//!   Ljudet styr klockan så att bild och ljud håller ihop. Utan ljud (eller
//!   utan ljudkort) går klockan på väggklockan.
//! - Spolning startar om processerna på ny tid (`-ss` före `-i` är snabbt).
//! - Hastighet (1×, 1,5×, 2×) med `setpts` för bilden och `atempo` för ljudet,
//!   som behåller tonhöjden.

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Instant;

use super::meta::VideoInfo;

/// Bildfrekvens för uppspelningen.
pub const FPS: f64 = 30.0;
/// Antal avkodade bilder som får ligga och vänta.
const QUEUE: usize = 6;
/// Sekunder ljud som får ligga och vänta.
const AUDIO_AHEAD: f64 = 0.4;

pub struct Frame {
    /// Tid i videon (sekunder).
    pub time: f64,
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

// ----------------------------------------------------------------------
// Ljudutgången: en enda cpal-ström för hela appen. Den spelar bufferten
// för den video som visas just nu (andra spelare väntar tyst).

struct Bus {
    buf: VecDeque<f32>,
    /// Antal stereobildrutor som spelats sedan start.
    played: u64,
    playing: bool,
    /// Ljudprocessen är klar (eller saknas).
    ended: bool,
    /// Spelaren finns kvar (annars slutar ljudtråden).
    alive: bool,
}

type BusRef = Arc<(Mutex<Bus>, Condvar)>;

struct AudioOut {
    rate: u32,
    current: Arc<Mutex<Option<BusRef>>>,
    volume: Arc<Mutex<f32>>,
    _stream: cpal::Stream,
}

impl AudioOut {
    /// Öppna standardutgången. `None` om det inte finns något ljudkort.
    fn open() -> Option<AudioOut> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use cpal::{SampleFormat, StreamConfig};
        let device = cpal::default_host().default_output_device()?;
        let sup = device.default_output_config().ok()?;
        let config: StreamConfig = sup.config();
        let current: Arc<Mutex<Option<BusRef>>> = Arc::new(Mutex::new(None));
        let volume = Arc::new(Mutex::new(1.0f32));
        let ch = config.channels as usize;
        macro_rules! build {
            ($t:ty) => {{
                let (cur, vol) = (current.clone(), volume.clone());
                device.build_output_stream::<$t, _, _>(
                    config.clone(),
                    move |out: &mut [$t], _| fill(out, ch, &cur, &vol),
                    |e| eprintln!("ljud: {e}"),
                    None,
                )
            }};
        }
        let stream = match sup.sample_format() {
            SampleFormat::F32 => build!(f32),
            SampleFormat::I16 => build!(i16),
            SampleFormat::U16 => build!(u16),
            SampleFormat::I32 => build!(i32),
            SampleFormat::F64 => build!(f64),
            _ => return None,
        }
        .ok()?;
        stream.play().ok()?;
        Some(AudioOut {
            rate: config.sample_rate,
            current,
            volume,
            _stream: stream,
        })
    }
}

fn fill<T: cpal::SizedSample + cpal::FromSample<f32>>(
    out: &mut [T],
    ch: usize,
    cur: &Mutex<Option<BusRef>>,
    vol: &Mutex<f32>,
) {
    let silence = T::from_sample(0.0f32);
    let bus = cur.lock().ok().and_then(|g| g.clone());
    let v = vol.lock().map(|g| *g).unwrap_or(1.0);
    let Some(bus) = bus else {
        out.fill(silence);
        return;
    };
    let (m, cv) = &*bus;
    let mut b = m.lock().unwrap();
    for frame in out.chunks_mut(ch.max(1)) {
        if !b.playing || b.buf.len() < 2 {
            frame.fill(silence);
            continue;
        }
        let l = b.buf.pop_front().unwrap() * v;
        let r = b.buf.pop_front().unwrap() * v;
        b.played += 1;
        match frame.len() {
            1 => frame[0] = T::from_sample((l + r) * 0.5),
            _ => {
                frame[0] = T::from_sample(l);
                frame[1] = T::from_sample(r);
                for x in &mut frame[2..] {
                    *x = silence;
                }
            }
        }
    }
    cv.notify_all();
}

// ----------------------------------------------------------------------

/// Finns filtret i den här ffmpeg-versionen? (Läses en gång.)
fn has_zscale(ffmpeg: &Path) -> bool {
    static CACHE: OnceLock<bool> = OnceLock::new();
    *CACHE.get_or_init(|| {
        super::command(ffmpeg)
            .arg("-filters")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .any(|l| l.split_whitespace().nth(1) == Some("zscale"))
            })
            .unwrap_or(false)
    })
}

/// Filterkedja som gör om HDR (HLG/PQ) till vanlig SDR, så att iPhone-klipp inte blir bleka.
pub fn tonemap_chain() -> &'static str {
    "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,\
     tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p"
}

/// Storlek (jämna tal) som videon ska avkodas i för att rymmas i `max`.
pub fn fit_size(info: &VideoInfo, max: [u32; 2]) -> [usize; 2] {
    let (w, h) = (info.width.max(2) as f64, info.height.max(2) as f64);
    let s = (max[0] as f64 / w).min(max[1] as f64 / h).min(1.0);
    let even = |x: f64| ((x.round() as usize) & !1).max(2);
    [even(w * s), even(h * s)]
}

struct Procs {
    video: Option<Child>,
    audio: Option<Child>,
}

impl Procs {
    fn stop(&mut self) {
        for c in [self.video.take(), self.audio.take()].into_iter().flatten() {
            let mut c = c;
            let _ = c.kill();
            // Vänta in processen: på Windows går filen inte att flytta förrän den är stängd.
            let _ = c.wait();
        }
    }
}

impl Drop for Procs {
    fn drop(&mut self) {
        self.stop();
    }
}

/// En video som spelas (eller står pausad).
pub struct Player {
    pub path: PathBuf,
    pub info: VideoInfo,
    ffmpeg: PathBuf,
    size: [usize; 2],
    speed: f64,
    playing: bool,
    /// Klockan: tid i videon vid `base_at`.
    base_t: f64,
    base_at: Instant,
    /// Tiden som processerna startades från.
    start_t: f64,
    procs: Procs,
    frames: Option<Receiver<Frame>>,
    next: Option<Frame>,
    video_done: bool,
    bus: Option<BusRef>,
    /// Senaste visade bildens tid.
    pub shown: Option<f64>,
    pub error: Option<String>,
    stderr_tail: Arc<Mutex<String>>,
}

impl Player {
    pub fn new(ffmpeg: &Path, path: &Path, info: VideoInfo, max: [u32; 2], start: f64) -> Player {
        let mut p = Player {
            path: path.to_path_buf(),
            // PQ tonemappas i lägre upplösning för att hinna med i realtid.
            size: fit_size(
                &info,
                if info.pq {
                    [max[0].min(640), max[1].min(640)]
                } else {
                    max
                },
            ),
            info,
            ffmpeg: ffmpeg.to_path_buf(),
            speed: 1.0,
            playing: false,
            base_t: start,
            base_at: Instant::now(),
            start_t: start,
            procs: Procs {
                video: None,
                audio: None,
            },
            frames: None,
            next: None,
            video_done: false,
            bus: None,
            shown: None,
            error: None,
            stderr_tail: Arc::new(Mutex::new(String::new())),
        };
        p.restart(start);
        p
    }

    pub fn duration(&self) -> f64 {
        self.info.duration
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Nuvarande tid i videon.
    pub fn time(&self) -> f64 {
        let t = if self.playing {
            self.base_t + self.base_at.elapsed().as_secs_f64() * self.speed
        } else {
            self.base_t
        };
        t.clamp(0.0, self.duration().max(0.0))
    }

    fn restart(&mut self, t: f64) {
        self.procs.stop();
        let t = t.clamp(0.0, (self.duration() - 0.05).max(0.0));
        self.start_t = t;
        self.base_t = t;
        self.base_at = Instant::now();
        self.next = None;
        self.video_done = false;
        self.error = None;
        self.shown = None;
        let [w, h] = self.size;

        // Bild
        let mut vf = format!("scale={w}:{h}:flags=bilinear");
        if self.info.pq && has_zscale(&self.ffmpeg) {
            vf.push(',');
            vf.push_str(tonemap_chain());
        } else if self.info.hdr {
            // HLG ser rimligt ut utan tonemappning; rätta bara färgmatrisen.
            vf.push_str(":in_color_matrix=bt2020:out_color_matrix=bt709");
        }
        vf.push(',');
        if (self.speed - 1.0).abs() > 0.01 {
            vf.push_str(&format!("setpts=PTS/{},", self.speed));
        }
        vf.push_str(&format!("fps={FPS},format=rgba"));
        let mut cmd = super::command(&self.ffmpeg);
        cmd.args(["-ss", &format!("{t:.3}")])
            .arg("-i")
            .arg(&self.path)
            .args(["-an", "-sn", "-dn", "-vf", &vf, "-f", "rawvideo", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (tx, rx) = sync_channel::<Frame>(QUEUE);
        match cmd.spawn() {
            Ok(mut child) => {
                let out = child.stdout.take().unwrap();
                let err = child.stderr.take().unwrap();
                let tail = self.stderr_tail.clone();
                std::thread::spawn(move || keep_tail(err, tail));
                let step = self.speed / FPS;
                std::thread::spawn(move || read_frames(out, [w, h], t, step, tx));
                self.procs.video = Some(child);
                self.frames = Some(rx);
            }
            Err(e) => {
                self.error = Some(e.to_string());
                self.frames = None;
                self.video_done = true;
            }
        }

        // Ljud
        self.release_bus();
        if self.info.has_audio
            && let Some(out) = audio_out()
        {
            let bus: BusRef = Arc::new((
                Mutex::new(Bus {
                    buf: VecDeque::new(),
                    played: 0,
                    playing: self.playing,
                    ended: false,
                    alive: true,
                }),
                Condvar::new(),
            ));
            let mut cmd = super::command(&self.ffmpeg);
            cmd.args(["-ss", &format!("{t:.3}")])
                .arg("-i")
                .arg(&self.path)
                .args(["-vn", "-sn", "-dn"]);
            if (self.speed - 1.0).abs() > 0.01 {
                cmd.args(["-af", &format!("atempo={}", self.speed)]);
            }
            cmd.args(["-ac", "2", "-ar", &out.rate.to_string(), "-f", "f32le", "-"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            if let Ok(mut child) = cmd.spawn() {
                let stdout = child.stdout.take().unwrap();
                let (b, rate) = (bus.clone(), out.rate);
                std::thread::spawn(move || feed_audio(stdout, b, rate));
                self.procs.audio = Some(child);
                self.bus = Some(bus);
            }
        }
    }

    /// Den här spelaren är den som syns/hörs.
    pub fn activate(&self) {
        if let Some(out) = audio_out() {
            out.attach(self.bus.clone());
        }
    }

    pub fn set_playing(&mut self, on: bool) {
        if on == self.playing {
            return;
        }
        if on && self.time() >= self.duration() - 0.05 {
            // Spela från början igen.
            self.playing = true;
            self.restart(0.0);
            self.activate();
            return;
        }
        self.base_t = self.time();
        self.base_at = Instant::now();
        self.playing = on;
        if let Some(b) = &self.bus {
            b.0.lock().unwrap().playing = on;
        }
    }

    pub fn seek(&mut self, t: f64) {
        self.restart(t);
        if let Some(b) = &self.bus {
            b.0.lock().unwrap().playing = self.playing;
        }
        self.activate();
    }

    pub fn set_speed(&mut self, speed: f64) {
        if (speed - self.speed).abs() < 0.01 {
            return;
        }
        let t = self.time();
        self.speed = speed;
        self.seek(t);
    }

    /// Bilden som ska visas nu, om den är ny sedan förra anropet.
    pub fn poll(&mut self) -> Option<Frame> {
        // Ljudet styr klockan.
        if self.playing
            && let Some(b) = &self.bus
        {
            let g = b.0.lock().unwrap();
            if !(g.ended && g.buf.is_empty()) {
                let rate = audio_out().map(|o| o.rate).unwrap_or(48_000) as f64;
                self.base_t = self.start_t + g.played as f64 / rate * self.speed;
                self.base_at = Instant::now();
            }
        }
        let now = self.time();
        let mut out = None;
        loop {
            if self.next.is_none() {
                let Some(rx) = &self.frames else { break };
                match rx.try_recv() {
                    Ok(f) => self.next = Some(f),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.video_done = true;
                        self.frames = None;
                        break;
                    }
                }
            }
            let due = self
                .next
                .as_ref()
                .is_some_and(|f| f.time <= now + 0.5 / FPS);
            // Första bilden efter start/spolning visas direkt, även i paus.
            if self.shown.is_none() && out.is_none() || self.playing && due {
                out = self.next.take();
                if let Some(f) = &out {
                    self.shown = Some(f.time);
                }
            } else {
                break;
            }
        }
        if self.video_done && self.next.is_none() && out.is_none() {
            if self.shown.is_none() && self.error.is_none() {
                let tail = self.stderr_tail.lock().unwrap().clone();
                self.error = Some(if tail.is_empty() {
                    "ffmpeg gav ingen bild".into()
                } else {
                    tail
                });
            }
            if self.playing && now >= self.duration() - 0.15 {
                self.set_playing(false);
                self.base_t = self.duration();
            }
        }
        out
    }

    /// Väntar spelaren på första bilden (efter start eller spolning)?
    pub fn waiting(&self) -> bool {
        self.error.is_none() && self.shown.is_none()
    }

    fn release_bus(&mut self) {
        if let Some(b) = self.bus.take() {
            let mut g = b.0.lock().unwrap();
            g.alive = false;
            g.playing = false;
            drop(g);
            b.1.notify_all();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.release_bus();
    }
}

fn keep_tail(mut err: impl Read, tail: Arc<Mutex<String>>) {
    let mut s = String::new();
    let _ = err.read_to_string(&mut s);
    if let Some(l) = s.lines().rev().find(|l| !l.trim().is_empty()) {
        *tail.lock().unwrap() = l.trim().to_string();
    }
}

fn read_frames(mut out: impl Read, size: [usize; 2], start: f64, step: f64, tx: SyncSender<Frame>) {
    let len = size[0] * size[1] * 4;
    for i in 0.. {
        let mut rgba = vec![0u8; len];
        if out.read_exact(&mut rgba).is_err() {
            return;
        }
        let f = Frame {
            time: start + i as f64 * step,
            size,
            rgba,
        };
        if tx.send(f).is_err() {
            return;
        }
    }
}

fn feed_audio(mut out: impl Read, bus: BusRef, rate: u32) {
    let (m, cv) = &*bus;
    let limit = (rate as f64 * AUDIO_AHEAD) as usize * 2;
    let mut chunk = vec![0u8; 4096];
    let mut rest: Vec<u8> = Vec::new();
    loop {
        let n = match out.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        rest.extend_from_slice(&chunk[..n]);
        let whole = rest.len() / 4 * 4;
        let samples: Vec<f32> = rest[..whole]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        rest.drain(..whole);
        let mut g = m.lock().unwrap();
        while g.buf.len() > limit && g.alive {
            g = cv.wait(g).unwrap();
        }
        if !g.alive {
            return;
        }
        g.buf.extend(samples);
    }
    m.lock().unwrap().ended = true;
}

static AUDIO: OnceLock<Option<AudioOutHandle>> = OnceLock::new();

/// cpal::Stream är inte Send på alla plattformar; strömmen hålls i en egen
/// tråd och här sparas bara det som behövs för att styra den.
struct AudioOutHandle {
    rate: u32,
    current: Arc<Mutex<Option<BusRef>>>,
    volume: Arc<Mutex<f32>>,
}

impl AudioOutHandle {
    fn attach(&self, bus: Option<BusRef>) {
        *self.current.lock().unwrap() = bus;
    }
}

fn audio_out() -> Option<&'static AudioOutHandle> {
    AUDIO
        .get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::Builder::new()
                .name("ljud".into())
                .spawn(move || {
                    let out = AudioOut::open();
                    let h = out.as_ref().map(|o| AudioOutHandle {
                        rate: o.rate,
                        current: o.current.clone(),
                        volume: o.volume.clone(),
                    });
                    let _ = tx.send(h);
                    if out.is_some() {
                        // Håll strömmen vid liv så länge appen kör.
                        loop {
                            std::thread::park();
                        }
                    }
                })
                .ok()?;
            rx.recv().ok().flatten()
        })
        .as_ref()
}

/// Finns det ett ljudkort? (Öppnar ljudutgången första gången.)
pub fn audio_available() -> bool {
    audio_out().is_some()
}

/// Ljudvolym 0–1 (0 = tyst).
pub fn set_volume(v: f32) {
    if let Some(o) = audio_out() {
        *o.volume.lock().unwrap() = v;
    }
}

/// Stäng av ljudet från alla spelare (t.ex. när man lämnar filmläget).
pub fn detach_audio() {
    if let Some(o) = audio_out() {
        o.attach(None);
    }
}
