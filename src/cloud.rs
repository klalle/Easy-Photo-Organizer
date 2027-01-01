//! Moln-platshållare (Dropbox/Google Drive/iCloud "online-only").
//!
//! Vi använder inga moln-API:er: när en app läser en platshållare laddar
//! molnklienten ner den. [`Hydrator`] läser därför molnfiler i bakgrunden, i
//! sorteringsordning och före användaren, så att förladdningen aldrig väntar
//! på nätet.

use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Är filen en platshållare vars innehåll bara finns i molnet?
#[allow(unused_variables)]
pub fn is_placeholder(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
        const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
        const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
        let a = meta.file_attributes();
        return a
            & (FILE_ATTRIBUTE_OFFLINE
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
            != 0;
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const SF_DATALESS: u32 = 0x4000_0000;
        return meta.st_flags() & SF_DATALESS != 0;
    }
    #[allow(unreachable_code)]
    false
}

/// Hur långt före användaren molnfiler väcks när allt inte ska laddas ner.
pub const LOOKAHEAD: usize = 40;

struct Shared {
    /// (sökväg, behöver fortfarande laddas ner)
    items: Mutex<Vec<(PathBuf, bool)>>,
    cursor: AtomicUsize,
    all: AtomicBool,
    done: AtomicUsize,
    stop: AtomicBool,
}

pub struct Hydrator {
    shared: Arc<Shared>,
    pub total: usize,
}

impl Hydrator {
    /// `paths` = alla filer i sorteringsordning; `cloud` markerar platshållare.
    pub fn start(files: Vec<(PathBuf, bool)>, ctx: eframe::egui::Context) -> Hydrator {
        let total = files.iter().filter(|(_, c)| *c).count();
        let shared = Arc::new(Shared {
            items: Mutex::new(files),
            cursor: AtomicUsize::new(0),
            all: AtomicBool::new(false),
            done: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
        });
        let s = shared.clone();
        std::thread::Builder::new()
            .name("hydrator".into())
            .spawn(move || run(s, ctx))
            .expect("kunde inte starta hydrator-tråd");
        Hydrator { shared, total }
    }

    pub fn set_cursor(&self, idx: usize) {
        self.shared.cursor.store(idx, Ordering::Relaxed);
    }

    pub fn download_all(&self) {
        self.shared.all.store(true, Ordering::Relaxed);
    }

    pub fn downloading_all(&self) -> bool {
        self.shared.all.load(Ordering::Relaxed)
    }

    pub fn done(&self) -> usize {
        self.shared.done.load(Ordering::Relaxed)
    }
}

impl Drop for Hydrator {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

fn next_job(s: &Shared) -> Option<(usize, PathBuf)> {
    let items = s.items.lock().unwrap();
    let n = items.len();
    let cur = s.cursor.load(Ordering::Relaxed).min(n);
    let all = s.all.load(Ordering::Relaxed);
    // Först framåt från markören, sedan (om "alla") resten.
    let ahead = (cur..n).take(if all { n } else { LOOKAHEAD });
    let rest = (0..cur).filter(move |_| all);
    ahead
        .chain(rest)
        .find(|&i| items[i].1)
        .map(|i| (i, items[i].0.clone()))
}

fn run(s: Arc<Shared>, ctx: eframe::egui::Context) {
    let mut buf = vec![0u8; 1 << 20];
    while !s.stop.load(Ordering::Relaxed) {
        let Some((i, path)) = next_job(&s) else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        // Att läsa filen får molnklienten att hämta den. Om filen har flyttats
        // (sorterats) under tiden spelar det ingen roll.
        let _ = read_through(&path, &mut buf);
        s.items.lock().unwrap()[i].1 = false;
        s.done.fetch_add(1, Ordering::Relaxed);
        ctx.request_repaint();
    }
}

fn read_through(path: &PathBuf, buf: &mut [u8]) -> io::Result<()> {
    let mut f = fs::File::open(path)?;
    while f.read(buf)? > 0 {}
    Ok(())
}
