//! Appens tillstånd och all logik som inte är ritning: öppna mapp, sortera,
//! ångra, navigera, förladdning och texturcache.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, TextureHandle, TextureOptions, Vec2};

use crate::cloud::Hydrator;
use crate::config::{self, ALBUM_SLOTS, AlbumState, Config, Session, Work};
use crate::library::{Entry, Library, Media};
use crate::loader::{Job, Key, Kind, Loader, fit};
use crate::meta::ExifInfo;
use crate::stats::Stats;
use crate::undo::{Action, History, Move};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Single,
    Compare,
    Grid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dest {
    Save,
    Delete,
    /// Filmläget: videor man är klar med.
    Done,
    Category(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    /// Behåll den tidigare sparade, radera den aktuella.
    Left,
    /// Spara den aktuella, flytta den tidigare sparade till delete.
    Right,
    /// Spara båda.
    Both,
}

pub struct Tex {
    pub handle: TextureHandle,
    pub size: [usize; 2],
    pub orig: [u32; 2],
    last_used: Cell<u64>,
}

/// Zoom (1.0 = anpassad till ytan) och panorering i punkter.
#[derive(Clone, Copy)]
pub struct View {
    pub zoom: f32,
    pub pan: Vec2,
    /// Bredden (fysiska pixlar) som bilden har vid zoom 1.0, från senaste ritningen.
    pub fit_width_px: f32,
}

impl Default for View {
    fn default() -> Self {
        View {
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_width_px: 0.0,
        }
    }
}

#[derive(Default)]
pub struct GridState {
    pub selected: HashSet<PathBuf>,
    pub focus: usize,
    pub anchor: usize,
    pub cols: usize,
    pub scroll_to_focus: bool,
    /// Index som var synliga förra bilden (för förladdning och scroll).
    pub visible: Range<usize>,
}

#[derive(Default)]
pub struct DebugInfo {
    pub decode_ms: VecDeque<f32>,
    pub last_upload_ms: f32,
    pub frame_ms: f32,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct EpoApp {
    pub cfg: Config,
    pub lib: Option<Library>,
    pub history: History,
    session_path: Option<PathBuf>,
    session_dirty: bool,
    session_saved_at: Instant,

    pub cursor: usize,
    /// Senaste bläddringsriktning (+1/-1), styr vad som förladdas först.
    pub direction: i64,
    pub mode: Mode,
    pub view: View,
    pub grid: GridState,

    pub loader: Loader,
    pub tex: HashMap<Key, Tex>,
    pub exif: HashMap<PathBuf, ExifInfo>,
    pub orig: HashMap<PathBuf, [u32; 2]>,
    pub errors: HashMap<PathBuf, String>,
    /// Sätts vid ritning när aktuell bild visas större än skärmversionen.
    pub want_full: Option<PathBuf>,
    /// Ytan bilder avkodas för, i fysiska pixlar.
    pub screen_target: [u32; 2],
    pending_target: Option<([u32; 2], Instant)>,
    pub max_texture_side: u32,
    /// Fysiska pixlar per punkt (HiDPI).
    pub ppp: f32,
    pub frame_no: u64,

    pub stats: Stats,
    pub last_saved: Option<PathBuf>,
    pub last_deleted: Option<PathBuf>,
    /// Antal bilder i save/ och delete/ just nu.
    pub save_count: i64,
    pub delete_count: i64,
    pub hydrator: Option<Hydrator>,
    pub cloud_banner: bool,

    /// Sortera, album eller film (sparas per mapp).
    pub work: Work,
    session_last_image: Option<String>,
    session_last_video: Option<String>,
    /// Albumen (albumläget: ➡ kopierar till det aktiva albumet).
    pub album: AlbumState,
    /// Filmläget.
    pub film: crate::film::FilmState,
    /// ffmpeg-programmet, om det finns.
    pub ffmpeg: Option<PathBuf>,
    pub ffmpeg_download: Option<crate::video::Download>,
    /// Antal videor i done/.
    pub done_count: i64,
    /// Filnamnen i varje albummapp just nu.
    pub album_members: [HashSet<String>; ALBUM_SLOTS],
    /// Namnet ett album hade när man började redigera det (för att byta namn på mappen).
    pub album_rename_from: Option<(usize, String)>,
    /// Senast kopierade bild i det aktiva albumet (visas nere till höger).
    pub last_copied: Option<PathBuf>,
    /// Albumfönstret är öppet; `Some(i)` = lägg markören i namnfältet för plats i.
    pub show_albums: bool,
    pub album_focus: Option<usize>,
    /// Albumfönstret öppnades av en siffra för en tom plats: stäng det när platsen fått namn.
    pub album_auto_close: bool,

    pub toast: Option<Toast>,
    pub path_input: String,
    pub show_help: bool,
    pub show_debug: bool,
    pub show_settings: bool,
    /// Helskärm: OS-helskärm och inget toppfält.
    pub fullscreen: bool,
    /// OS:et har bekräftat helskärmen (så att vi märker om den lämnas utifrån).
    pub fullscreen_confirmed: bool,
    pub debug: DebugInfo,
}

impl EpoApp {
    pub fn new(cc: &eframe::CreationContext<'_>, folder: Option<PathBuf>) -> EpoApp {
        let ctx = &cc.egui_ctx;
        crate::ui::setup_style(ctx);
        let cfg = Config::load();
        crate::i18n::apply(cfg.language);
        let mut app = EpoApp {
            lib: None,
            history: History::default(),
            session_path: None,
            session_dirty: false,
            session_saved_at: Instant::now(),
            cursor: 0,
            direction: 1,
            mode: Mode::Single,
            view: View::default(),
            grid: GridState::default(),
            loader: Loader::new(ctx.clone()),
            tex: HashMap::new(),
            exif: HashMap::new(),
            orig: HashMap::new(),
            errors: HashMap::new(),
            want_full: None,
            screen_target: [1920, 1080],
            pending_target: None,
            max_texture_side: 8192,
            ppp: 1.0,
            frame_no: 0,
            stats: Stats::default(),
            last_saved: None,
            last_deleted: None,
            save_count: 0,
            delete_count: 0,
            hydrator: None,
            cloud_banner: false,
            work: Work::Sort,
            session_last_image: None,
            session_last_video: None,
            album: AlbumState::default(),
            film: crate::film::FilmState::default(),
            ffmpeg: None,
            ffmpeg_download: None,
            done_count: 0,
            album_members: Default::default(),
            album_rename_from: None,
            last_copied: None,
            show_albums: false,
            album_focus: None,
            album_auto_close: false,
            toast: None,
            path_input: String::new(),
            show_help: false,
            show_debug: false,
            show_settings: false,
            fullscreen: false,
            fullscreen_confirmed: false,
            debug: DebugInfo::default(),
            cfg,
        };
        let start = folder.or_else(|| app.cfg.last_folder.clone().filter(|p| p.is_dir()));
        if let Some(f) = start {
            app.open_folder(&f, ctx);
        }
        app
    }

    // ------------------------------------------------------------------
    // Mapp och session

    pub fn open_folder(&mut self, path: &Path, ctx: &egui::Context) {
        self.save_session();
        let root = match path.canonicalize() {
            Ok(r) if r.is_dir() => r,
            Ok(_) => {
                return self.notify_err(tr!(
                    format!("{} är ingen mapp", path.display()),
                    format!("{} is not a folder", path.display())
                ));
            }
            Err(e) => {
                return self.notify_err(tr!(
                    format!("Kunde inte öppna {}: {e}", path.display()),
                    format!("Could not open {}: {e}", path.display())
                ));
            }
        };
        let (history, session) = match config::session_paths(&root) {
            Some((log, json)) => {
                let s = Session::load(&json);
                self.session_path = Some(json);
                (History::load(log), s)
            }
            None => {
                self.session_path = None;
                (History::default(), Session::default())
            }
        };
        self.history = history;
        self.work = session.work.unwrap_or(if session.album.enabled {
            Work::Album
        } else {
            Work::Sort
        });
        self.album = session.album;
        self.album.active = self.album.active.min(ALBUM_SLOTS - 1);
        self.session_last_image = session.last_name;
        self.session_last_video = session.last_video;
        self.load_library(root, ctx);
    }

    /// (Om)läs arbetsmappen för nuvarande arbetsläge (bilder eller videor).
    fn load_library(&mut self, root: PathBuf, ctx: &egui::Context) {
        if self.work == Work::Film && self.ffmpeg.is_none() {
            self.ffmpeg = crate::video::locate();
        }
        let lib = match Library::open(
            &root,
            self.work.media(),
            self.ffmpeg.as_deref(),
            self.cfg.show_live_photos,
        ) {
            Ok(l) => l,
            Err(e) => {
                return self.notify_err(tr!(
                    format!("Kunde inte öppna {}: {e}", root.display()),
                    format!("Could not open {}: {e}", root.display())
                ));
            }
        };
        self.tex.clear();
        self.exif.clear();
        self.orig.clear();
        self.errors.clear();
        self.grid = GridState::default();
        self.view = View::default();
        self.mode = Mode::Single;
        self.cursor = 0;
        self.film = crate::film::FilmState::default();
        if let Some(json) = &self.session_path {
            let p = json.with_extension("film.json");
            self.film.boards = crate::film::Boards::load(&p);
            self.film.boards_path = Some(p);
        }

        let last = match lib.media {
            Media::Images => self.session_last_image.clone(),
            Media::Videos => self.session_last_video.clone(),
        };
        if let Some(name) = last {
            // Fortsätt där du slutade (eller på filen som kommer efter den).
            self.cursor = lib
                .files
                .iter()
                .position(|e| e.name == name)
                .unwrap_or_else(|| {
                    if lib.media == Media::Images {
                        lib.files.partition_point(|e| {
                            crate::library::natural_cmp(&e.name, &name).is_lt()
                        })
                    } else {
                        0
                    }
                });
        }

        let mut dirs = vec![lib.save_dir(), lib.delete_dir(), lib.done_dir()];
        dirs.extend(
            (0..9)
                .filter_map(|i| self.cfg.category(i))
                .map(|c| lib.root.join(c)),
        );
        self.stats = Stats::new(lib.count_sorted(&dirs));
        self.album_members = album_members(&lib.root, &self.album);
        self.save_count = lib.count_sorted(&[lib.save_dir()]) as i64;
        self.delete_count = lib.count_sorted(&[lib.delete_dir()]) as i64;
        self.done_count = lib.count_sorted(&[lib.done_dir()]) as i64;

        let cloud = lib.files.iter().filter(|e| e.cloud).count();
        self.hydrator = (cloud > 0).then(|| {
            Hydrator::start(
                lib.files
                    .iter()
                    .map(|e| (e.path.clone(), e.cloud))
                    .collect(),
                ctx.clone(),
            )
        });
        self.cloud_banner = cloud > 0;

        self.path_input = config::pretty_path(&lib.root);
        self.cfg.last_folder = Some(lib.root.clone());
        self.cfg.save();
        let n = lib.files.len();
        let live = lib.hidden_live_photos;
        self.lib = Some(lib);
        self.set_cursor(self.cursor);
        self.refresh_last();
        match self.work {
            Work::Album => self.notify(tr!(
                format!("Albumläge: {n} bilder att gå igenom"),
                format!("Album mode: {n} images to go through")
            )),
            Work::Sort => self.notify(tr!(
                format!("{n} bilder att sortera"),
                format!("{n} images to sort")
            )),
            Work::Film if live > 0 => self.notify(tr!(
                format!("Filmläge: {n} videor ({live} Live Photo-klipp dolda)"),
                format!("Film mode: {n} videos ({live} Live Photo clips hidden)")
            )),
            Work::Film => self.notify(tr!(
                format!("Filmläge: {n} videor"),
                format!("Film mode: {n} videos")
            )),
        }
    }

    /// Läs om arbetsmappen (t.ex. när en inställning för listningen ändrats).
    pub fn reload(&mut self, ctx: &egui::Context) {
        self.save_session();
        if let Some(root) = self.lib.as_ref().map(|l| l.root.clone()) {
            self.load_library(root, ctx);
        }
    }

    /// Gör ändringar i storyboards som en enda ångringsbar åtgärd.
    pub fn board_edits(&mut self, edits: Vec<crate::film::Edit>) {
        if edits.is_empty() {
            return;
        }
        for e in &edits {
            self.film.boards.apply(e);
        }
        self.history.push(Action {
            boards: edits,
            ..Default::default()
        });
        self.save_boards();
    }

    pub fn save_boards(&self) {
        if let Some(p) = &self.film.boards_path {
            self.film.boards.save(p);
        }
    }

    /// Sökväg relativt arbetsmappen (som storyboards lagrar källorna).
    pub fn rel_path(&self, p: &Path) -> PathBuf {
        self.rel(p)
    }

    pub fn album_mode(&self) -> bool {
        self.work == Work::Album
    }

    pub fn film_mode(&self) -> bool {
        self.work == Work::Film
    }

    /// Byt arbetsläge. Mellan bilder och videor läses mappen om.
    pub fn set_work(&mut self, work: Work, ctx: &egui::Context) {
        if work == self.work {
            return;
        }
        let reload = work.media() != self.work.media();
        self.save_session();
        let old = self.work;
        self.work = work;
        self.session_dirty = true;
        if self.mode == Mode::Compare {
            self.mode = Mode::Single;
        }
        if reload {
            if let Some(root) = self.lib.as_ref().map(|l| l.root.clone()) {
                self.load_library(root, ctx);
            }
            self.save_session();
            return;
        }
        if work == Work::Album {
            self.recount_albums();
            let name = self.dest_name(Dest::Save);
            self.notify(tr!(
                format!("Albumläge: ➡ kopierar till {name}/, 0–9 byter album"),
                format!("Album mode: ➡ copies to {name}/, 0–9 switches album")
            ));
        } else if old == Work::Album {
            self.notify(tr!(
                "Sorteringsläge: ➡ save, ⬅ delete",
                "Sorting mode: ➡ save, ⬅ delete"
            ));
        }
    }

    fn save_session(&mut self) {
        let (Some(lib), Some(path)) = (&self.lib, &self.session_path) else {
            return;
        };
        let current = lib.files.get(self.cursor).map(|e| e.name.clone());
        match lib.media {
            Media::Images => self.session_last_image = current,
            Media::Videos => self.session_last_video = current,
        }
        let mut album = self.album.clone();
        album.enabled = self.work == Work::Album;
        let s = Session {
            root: lib.root.clone(),
            last_name: self.session_last_image.clone(),
            album,
            work: Some(self.work),
            last_video: self.session_last_video.clone(),
        };
        s.save(path);
        self.session_dirty = false;
        self.session_saved_at = Instant::now();
    }

    pub fn save_session_if_needed(&mut self) {
        if self.session_dirty && self.session_saved_at.elapsed() > Duration::from_secs(3) {
            self.save_session();
        }
    }

    pub fn on_exit(&mut self) {
        self.save_session();
        self.cfg.save();
    }

    // ------------------------------------------------------------------
    // Hjälpare

    pub fn files(&self) -> &[Entry] {
        self.lib.as_ref().map(|l| l.files.as_slice()).unwrap_or(&[])
    }

    pub fn current(&self) -> Option<&Entry> {
        self.files().get(self.cursor)
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            error: false,
            at: Instant::now(),
        });
    }

    pub fn notify_err(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            error: true,
            at: Instant::now(),
        });
    }

    pub fn dest_dir(&self, dest: Dest) -> Option<PathBuf> {
        let lib = self.lib.as_ref()?;
        match dest {
            Dest::Save => Some(lib.save_dir()),
            Dest::Delete => Some(lib.delete_dir()),
            Dest::Done => Some(lib.done_dir()),
            Dest::Category(i) => self.cfg.category(i).map(|c| lib.root.join(c)),
        }
    }

    pub fn dest_name(&self, dest: Dest) -> String {
        match dest {
            Dest::Save if self.album_mode() => {
                self.album.name(self.album.active).unwrap_or("?").into()
            }
            Dest::Save => "save".into(),
            Dest::Delete => "delete".into(),
            Dest::Done => "done".into(),
            Dest::Category(i) => self.cfg.category(i).unwrap_or("?").to_string(),
        }
    }

    fn rel(&self, p: &Path) -> PathBuf {
        let root = &self.lib.as_ref().unwrap().root;
        p.strip_prefix(root)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| p.to_path_buf())
    }

    /// En fil har bytt sökväg: flytta med allt vi vet om den, så att t.ex.
    /// hörnminiatyren kan visas direkt utan ny avkodning.
    fn rekey(&mut self, old: &Path, new: &Path) {
        // Bitar i storyboards följer med videon.
        if self.lib.is_some() {
            let (o, n) = (self.rel(old), self.rel(new));
            if self.film.boards.rekey(&o, &n) {
                self.save_boards();
            }
        }
        for kind in [Kind::Screen, Kind::Thumb, Kind::Full] {
            if let Some(t) = self.tex.remove(&(old.to_path_buf(), kind)) {
                self.tex.insert((new.to_path_buf(), kind), t);
            }
        }
        if let Some(e) = self.exif.remove(old) {
            self.exif.insert(new.to_path_buf(), e);
        }
        if let Some(o) = self.orig.remove(old) {
            self.orig.insert(new.to_path_buf(), o);
        }
        self.errors.remove(old);
        if self.grid.selected.remove(old) {
            self.grid.selected.insert(new.to_path_buf());
        }
    }

    fn refresh_last(&mut self) {
        let Some(lib) = &self.lib else {
            self.last_saved = None;
            self.last_deleted = None;
            return;
        };
        // Hörnen visar bara filer av samma sort som listan (bilder eller videor).
        let m = lib.media;
        self.last_saved = self
            .history
            .last_into_where(&lib.root, &lib.save_dir(), |p| m.matches(p));
        self.last_deleted = self
            .history
            .last_into_where(&lib.root, &lib.delete_dir(), |p| m.matches(p));
        self.last_copied = self
            .album
            .name(self.album.active)
            .and_then(|n| self.history.last_copy_into(&lib.root, &lib.root.join(n)));
    }

    pub fn set_cursor(&mut self, idx: usize) {
        let n = self.files().len();
        let idx = idx.min(n.saturating_sub(1));
        if idx != self.cursor {
            self.view = View::default();
        }
        self.cursor = idx;
        self.session_dirty = true;
        if let Some(h) = &self.hydrator {
            h.set_cursor(idx);
        }
    }

    pub fn navigate(&mut self, delta: i64) {
        if delta != 0 {
            self.direction = delta.signum();
        }
        let n = self.files().len() as i64;
        let idx = (self.cursor as i64 + delta).clamp(0, (n - 1).max(0));
        self.set_cursor(idx as usize);
    }

    // ------------------------------------------------------------------
    // Sortering och ångra

    pub fn sort_current(&mut self, dest: Dest) {
        let Some(p) = self.current().map(|e| e.path.clone()) else {
            return;
        };
        self.direction = 1;
        if self.album_mode() {
            // Bilden ligger kvar i listan, så vi går själva vidare till nästa.
            if dest == Dest::Save && self.copy_paths(vec![p]) > 0 && self.cfg.album_advance {
                self.navigate(1);
            } else if dest != Dest::Save {
                self.album_delete_hint();
            }
            return;
        }
        if self.sort_paths(vec![p], dest) > 0 {
            self.set_cursor(self.cursor);
            self.view = View::default();
        }
    }

    /// Flytta filerna till `dest` som en enda ångringsbar åtgärd. Returnerar antal flyttade.
    /// I albumläget kopieras de i stället till det aktiva albumet.
    pub fn sort_paths(&mut self, paths: Vec<PathBuf>, dest: Dest) -> usize {
        if self.album_mode() {
            if dest == Dest::Save {
                return self.copy_paths(paths);
            }
            self.album_delete_hint();
            return 0;
        }
        let Some(dir) = self.dest_dir(dest) else {
            self.notify_err(tr!(
                "Ingen mapp är kopplad till den tangenten, se ⚙ Inställningar",
                "No folder is assigned to that key, see ⚙ Settings"
            ));
            return 0;
        };
        let mut moves = Vec::new();
        let mut renamed = Vec::new();
        let mut errors = Vec::new();
        {
            let lib = self.lib.as_mut().unwrap();
            for p in paths {
                let Some(i) = lib.index_of(&p) else { continue };
                match lib.source.move_into(&p, &dir) {
                    Ok(new) => {
                        lib.files.remove(i);
                        renamed.push((p, new));
                    }
                    Err(e) => errors.push(format!("{}: {e}", p.display())),
                }
            }
        }
        for (old, new) in &renamed {
            moves.push(Move {
                from: self.rel(old),
                to: self.rel(new),
            });
            self.rekey(old, new);
        }
        if let Some(e) = errors.first() {
            self.notify_err(tr!(
                format!("Kunde inte flytta {e}"),
                format!("Could not move {e}")
            ));
        }
        let n = moves.len();
        if n == 0 {
            return 0;
        }
        self.count_moves(&moves, 1);
        self.history.push(Action {
            moves,
            sorted: n as u32,
            ..Default::default()
        });
        self.stats.record(n as i64);
        self.refresh_last();
        self.session_dirty = true;
        n
    }

    // ------------------------------------------------------------------
    // Albumläget

    pub fn album_dir(&self, i: usize) -> Option<PathBuf> {
        Some(self.lib.as_ref()?.root.join(self.album.name(i)?))
    }

    /// Finns bilden redan i album `i`?
    pub fn in_album(&self, name: &str, i: usize) -> bool {
        self.album_members[i].contains(name)
    }

    pub fn album_count(&self, i: usize) -> usize {
        self.album_members[i].len()
    }

    fn album_slot_of(&self, rel_dir: &Path) -> Option<usize> {
        (0..ALBUM_SLOTS).find(|&i| self.album.name(i).is_some_and(|n| Path::new(n) == rel_dir))
    }

    pub fn recount_albums(&mut self) {
        let Some(lib) = &self.lib else { return };
        self.album_members = album_members(&lib.root, &self.album);
        self.refresh_last();
    }

    /// Ett album har fått nytt namn. Fanns den gamla mappen, och den nya inte,
    /// byter vi namn på mappen också så att redan kopierade bilder följer med.
    pub fn rename_album(&mut self, i: usize, old: &str) {
        let (Some(lib), Some(new)) = (&self.lib, self.album.name(i)) else {
            self.recount_albums();
            return;
        };
        let old = old.trim();
        if !old.is_empty() && old != new && config::is_safe_dir_name(old) {
            let (from, to) = (lib.root.join(old), lib.root.join(new));
            if from.is_dir() && !to.exists() {
                if let Err(e) = std::fs::rename(&from, &to) {
                    self.notify_err(tr!(
                        format!("Kunde inte byta namn på {old}/: {e}"),
                        format!("Could not rename {old}/: {e}")
                    ));
                } else {
                    self.notify(tr!(
                        format!("{old}/ heter nu {new}/"),
                        format!("{old}/ is now {new}/")
                    ));
                }
            }
        }
        self.session_dirty = true;
        self.recount_albums();
    }

    /// Tangent 0–9 i albumläget: välj album (eller namnge en tom plats).
    pub fn select_album(&mut self, i: usize) {
        if i >= ALBUM_SLOTS {
            return;
        }
        if self.album.name(i).is_none() {
            self.album_auto_close = !self.show_albums;
            self.show_albums = true;
            self.album_focus = Some(i);
            return;
        }
        self.album.active = i;
        self.session_dirty = true;
        self.refresh_last();
        let name = self.dest_name(Dest::Save);
        self.notify(tr!(
            format!("➡ kopierar till {name}/"),
            format!("➡ copies to {name}/")
        ));
    }

    fn album_delete_hint(&mut self) {
        self.notify(tr!(
            "Albumläge: ⬅ gör ingenting. Bläddra med ⬆ ⬇, ➡ kopierar.",
            "Album mode: ⬅ does nothing. Browse with ⬆ ⬇, ➡ copies."
        ));
    }

    /// Kopiera filerna till det aktiva albumet som en enda ångringsbar åtgärd.
    /// Returnerar antal bilder som nu finns i albumet tack vare åtgärden, plus de
    /// som redan fanns där (så att "gå vidare" fungerar även för redan kopierade).
    pub fn copy_paths(&mut self, paths: Vec<PathBuf>) -> usize {
        let slot = self.album.active;
        let Some(dir) = self.album_dir(slot) else {
            self.show_albums = true;
            self.album_focus = Some(slot);
            self.notify_err(tr!(
                "Ge albumet ett namn först",
                "Give the album a name first"
            ));
            return 0;
        };
        let source = self.lib.as_ref().unwrap().source.clone();
        let mut copies = Vec::new();
        let mut existing = 0;
        let mut errors = Vec::new();
        for p in &paths {
            match source.copy_into(p, &dir) {
                Ok(new) => {
                    if let Some(n) = new.file_name() {
                        self.album_members[slot].insert(n.to_string_lossy().into_owned());
                    }
                    copies.push(self.rel(&new));
                    self.last_copied = Some(new);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => existing += 1,
                Err(e) => errors.push(format!("{}: {e}", p.display())),
            }
        }
        let name = self.dest_name(Dest::Save);
        let n = copies.len();
        if let Some(e) = errors.first() {
            self.notify_err(tr!(
                format!("Kunde inte kopiera {e}"),
                format!("Could not copy {e}")
            ));
        } else if existing > 0 && n == 0 {
            self.notify(tr!(
                format!("Finns redan i {name}/"),
                format!("Already in {name}/")
            ));
        } else if existing > 0 {
            self.notify(tr!(
                format!("{n} kopierade till {name}/, {existing} fanns redan"),
                format!("{n} copied to {name}/, {existing} were already there")
            ));
        }
        if n > 0 {
            self.history.push(Action {
                copies,
                ..Default::default()
            });
            self.session_dirty = true;
        }
        n + existing
    }

    pub fn compare_pick(&mut self, pick: Pick) {
        let Some(cur) = self.current().map(|e| e.path.clone()) else {
            return;
        };
        let Some(old) = self.last_saved.clone() else {
            self.notify_err(tr!(
                "Det finns ingen sparad bild att jämföra med ännu",
                "There is no saved image to compare with yet"
            ));
            return;
        };
        // Efter ett val går vi alltid tillbaka till enbildsläget.
        self.mode = Mode::Single;
        match pick {
            Pick::Left => {
                self.sort_current(Dest::Delete);
            }
            Pick::Both => {
                self.sort_current(Dest::Save);
            }
            Pick::Right => {
                let (Some(save), Some(del)) =
                    (self.dest_dir(Dest::Save), self.dest_dir(Dest::Delete))
                else {
                    return;
                };
                let lib = self.lib.as_mut().unwrap();
                let source = lib.source.clone();
                let new_cur = match source.move_into(&cur, &save) {
                    Ok(p) => p,
                    Err(e) => {
                        return self.notify_err(tr!(
                            format!("Kunde inte flytta: {e}"),
                            format!("Could not move: {e}")
                        ));
                    }
                };
                if let Some(i) = lib.index_of(&cur) {
                    lib.files.remove(i);
                }
                let mut moves = vec![Move {
                    from: self.rel(&cur),
                    to: self.rel(&new_cur),
                }];
                self.rekey(&cur, &new_cur);
                match source.move_into(&old, &del) {
                    Ok(new_old) => {
                        moves.push(Move {
                            from: self.rel(&old),
                            to: self.rel(&new_old),
                        });
                        self.rekey(&old, &new_old);
                    }
                    Err(e) => self.notify_err(tr!(
                        format!("Kunde inte flytta den gamla bilden: {e}"),
                        format!("Could not move the previous image: {e}")
                    )),
                }
                self.count_moves(&moves, 1);
                self.history.push(Action {
                    moves,
                    sorted: 1,
                    ..Default::default()
                });
                self.stats.record(1);
                self.refresh_last();
                self.session_dirty = true;
                self.set_cursor(self.cursor);
                self.view = View::default();
            }
        }
    }

    /// Uppdatera save/delete-räknarna för flyttarna (`sign` = -1 vid ångra).
    fn count_moves(&mut self, moves: &[Move], sign: i64) {
        let inside = |p: &Path, d: &str| p.parent() == Some(Path::new(d));
        for m in moves {
            let d = |dir| (inside(&m.to, dir) as i64 - inside(&m.from, dir) as i64) * sign;
            self.save_count += d(crate::library::SAVE_DIR);
            self.delete_count += d(crate::library::DELETE_DIR);
            self.done_count += d(crate::library::DONE_DIR);
        }
    }

    pub fn undo(&mut self) {
        let Some(action) = self.history.pop() else {
            self.notify(tr!("Inget att ångra", "Nothing to undo"));
            return;
        };
        let root = self.lib.as_ref().unwrap().root.clone();
        let source = self.lib.as_ref().unwrap().source.clone();
        let mut restored = None;
        let mut failed = None;
        for m in action.moves.iter().rev() {
            let (from, to) = (root.join(&m.from), root.join(&m.to));
            match source.move_to(&to, &from) {
                Ok(()) => {
                    self.rekey(&to, &from);
                    if from.parent() == Some(root.as_path())
                        && let Some(e) = Entry::from_path(from.clone())
                    {
                        let lib = self.lib.as_mut().unwrap();
                        if lib.index_of(&e.path).is_none() {
                            restored = lib.insert_sorted(e);
                        }
                    }
                }
                Err(e) => failed = Some(format!("{}: {e}", to.display())),
            }
        }
        // Storyboards (filmläget).
        if !action.boards.is_empty() {
            for e in action.boards.iter().rev() {
                self.film.boards.revert(e);
            }
            self.film.selected = None;
            self.save_boards();
        }
        // Kopior (albumläget): ta bort dem och visa originalet igen.
        for c in action.copies.iter().rev() {
            let path = root.join(c);
            match source.remove_copy(&path) {
                Ok(()) => {
                    if let (Some(slot), Some(n)) = (
                        c.parent().and_then(|d| self.album_slot_of(d)),
                        c.file_name(),
                    ) {
                        self.album_members[slot].remove(n.to_string_lossy().as_ref());
                    }
                    let orig = c.file_name().map(|n| root.join(n));
                    if let Some(i) = orig.and_then(|o| self.lib.as_ref().unwrap().index_of(&o)) {
                        restored = Some(i);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => failed = Some(format!("{}: {e}", path.display())),
            }
        }
        self.stats.record(-(action.sorted as i64));
        self.count_moves(&action.moves, -1);
        if let Some(i) = restored {
            self.cursor = i;
            self.grid.focus = i;
            self.grid.scroll_to_focus = true;
            self.set_cursor(i);
            self.view = View::default();
        }
        self.refresh_last();
        self.session_dirty = true;
        match failed {
            Some(f) => self.notify_err(tr!(
                format!("Kunde inte ångra {f}"),
                format!("Could not undo {f}")
            )),
            None => self.notify(tr!("Ångrat", "Undone")),
        }
    }

    // ------------------------------------------------------------------
    // Texturer och förladdning

    pub fn tex(&self, path: &Path, kind: Kind) -> Option<&Tex> {
        let t = self.tex.get(&(path.to_path_buf(), kind))?;
        t.last_used.set(self.frame_no);
        Some(t)
    }

    /// Bästa tillgängliga textur för huvudvyn.
    pub fn best_tex(&self, path: &Path, allow_full: bool) -> Option<&Tex> {
        (if allow_full {
            self.tex(path, Kind::Full)
        } else {
            None
        })
        .or_else(|| self.tex(path, Kind::Screen))
        .or_else(|| self.tex(path, Kind::Thumb))
    }

    pub fn orig_size(&self, path: &Path) -> Option<[u32; 2]> {
        self.orig.get(path).copied()
    }

    fn screen_ok(&self, t: &Tex) -> bool {
        let f = fit(t.orig[0], t.orig[1], self.screen_target);
        t.size[0] as f32 >= f[0] as f32 * 0.85
    }

    /// Uppdatera avkodningsstorleken när fönstret ändrat storlek och sedan
    /// stått still en stund (så att vi inte avkodar om under en dragning).
    pub fn update_screen_target(&mut self, ctx: &egui::Context) {
        let r = ctx.content_rect();
        let ppp = ctx.pixels_per_point();
        let t = [(r.width() * ppp) as u32, (r.height() * ppp) as u32];
        let diff = |a: u32, b: u32| (a as f32 - b as f32).abs() / b.max(1) as f32 > 0.1;
        if self.frame_no == 0 {
            self.screen_target = t;
            return;
        }
        if diff(t[0], self.screen_target[0]) || diff(t[1], self.screen_target[1]) {
            match self.pending_target {
                Some((p, at)) if p == t => {
                    if at.elapsed() > Duration::from_millis(300) {
                        self.screen_target = t;
                        self.pending_target = None;
                    } else {
                        ctx.request_repaint_after(Duration::from_millis(100));
                    }
                }
                _ => {
                    self.pending_target = Some((t, Instant::now()));
                    ctx.request_repaint_after(Duration::from_millis(350));
                }
            }
        } else {
            self.pending_target = None;
        }
        self.max_texture_side = ctx.input(|i| i.max_texture_side) as u32;
        self.ppp = ppp;
    }

    /// Ta emot färdigavkodade bilder och ladda upp dem till GPU:n, inom en tidsbudget.
    pub fn receive(&mut self, ctx: &egui::Context) {
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_millis(8) {
            let Some(d) = self.loader.try_recv() else {
                break;
            };
            self.debug.decode_ms.push_back(d.ms);
            if self.debug.decode_ms.len() > 50 {
                self.debug.decode_ms.pop_front();
            }
            match d.result {
                Ok(img) => {
                    let size = img.image.resolution();
                    let opts = match d.kind {
                        Kind::Full => TextureOptions {
                            magnification: egui::TextureFilter::Nearest,
                            ..TextureOptions::LINEAR
                        },
                        _ => TextureOptions::LINEAR
                            .with_mipmap_mode(Some(egui::TextureFilter::Linear)),
                    };
                    let name = d
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let handle = ctx.load_texture(name, img.image, opts);
                    self.orig.insert(d.path.clone(), img.orig);
                    // Tom post = "saknar EXIF" (i stället för "laddas").
                    self.exif
                        .insert(d.path.clone(), img.exif.unwrap_or_default());
                    self.tex.insert(
                        (d.path, d.kind),
                        Tex {
                            handle,
                            size,
                            orig: img.orig,
                            last_used: Cell::new(self.frame_no),
                        },
                    );
                }
                Err(e) => {
                    self.errors.insert(d.path, e);
                }
            }
        }
        self.debug.last_upload_ms = t0.elapsed().as_secs_f32() * 1000.0;
    }

    /// Filindex i den ordning de ska förladdas.
    fn prefetch_order(&self, center: usize) -> Vec<usize> {
        let n = self.files().len() as i64;
        let (c, d) = (center as i64, self.direction);
        let ahead = self.cfg.prefetch_ahead as i64;
        let behind = self.cfg.prefetch_behind as i64;
        let mut order = vec![c];
        for k in 1..=ahead.max(behind) {
            if k <= ahead {
                order.push(c + d * k);
            }
            if k <= behind {
                order.push(c - d * k);
            }
        }
        order
            .into_iter()
            .filter(|&i| i >= 0 && i < n)
            .map(|i| i as usize)
            .collect()
    }

    /// Bygg listan med jobb som behövs just nu, skicka den till trådpoolen
    /// och släpp texturer som inte längre behövs.
    pub fn schedule(&mut self) {
        let Some(lib) = &self.lib else { return };
        if lib.media != Media::Images {
            // Filmläget har egna remsor och en egen spelare.
            return;
        }
        let source = lib.source.clone();
        let st = self.screen_target;
        // Miniatyrerna avkodas i exakt den storlek rutnätet visar dem i.
        let thumb_px = ((self.cfg.grid_cell * self.ppp).ceil() as u32).max(64);
        let mut jobs: Vec<Job> = Vec::new();
        let mut keep_screen: HashSet<PathBuf> = HashSet::new();
        let mut keep_full: HashSet<PathBuf> = HashSet::new();

        let want = |path: &Path, kind: Kind, jobs: &mut Vec<Job>, app: &EpoApp| {
            if app.errors.contains_key(path) {
                return;
            }
            let ok = match app.tex.get(&(path.to_path_buf(), kind)) {
                None => false,
                Some(t) => match kind {
                    Kind::Screen => app.screen_ok(t),
                    // Räcker den här miniatyren för nuvarande cellstorlek?
                    Kind::Thumb => {
                        let f = fit(t.orig[0], t.orig[1], [thumb_px, thumb_px]);
                        t.size[0].max(t.size[1]) as f32 >= f[0].max(f[1]) as f32 * 0.8
                    }
                    Kind::Full => true,
                },
            };
            if !ok {
                let target = match kind {
                    Kind::Screen => st,
                    Kind::Thumb => [thumb_px, thumb_px],
                    Kind::Full => [app.max_texture_side, app.max_texture_side],
                };
                jobs.push(Job {
                    path: path.to_path_buf(),
                    kind,
                    target,
                    source: source.clone(),
                });
            }
        };

        let files = &lib.files;
        let center = if self.mode == Mode::Grid {
            self.grid.focus
        } else {
            self.cursor
        };
        let order = self.prefetch_order(center);
        let corners: Vec<PathBuf> = if self.album_mode() {
            vec![self.last_copied.clone()]
        } else {
            vec![self.last_saved.clone(), self.last_deleted.clone()]
        }
        .into_iter()
        .flatten()
        .collect();

        if self.mode == Mode::Grid {
            let vis = self.grid.visible.clone();
            let cols = self.grid.cols.max(1);
            let end = (vis.end + cols * 3).min(files.len());
            for e in &files[vis.start.min(end)..end] {
                want(&e.path, Kind::Thumb, &mut jobs, self);
            }
            for &i in order.iter().take(3) {
                keep_screen.insert(files[i].path.clone());
            }
        } else {
            for (n, &i) in order.iter().enumerate() {
                let p = &files[i].path;
                want(p, Kind::Screen, &mut jobs, self);
                keep_screen.insert(p.clone());
                if n == 0 {
                    if let Some(full) = self.want_full.as_ref().filter(|f| *f == p) {
                        want(full, Kind::Full, &mut jobs, self);
                        keep_full.insert(full.clone());
                    }
                    if self.mode == Mode::Compare
                        && let Some(s) = &self.last_saved
                    {
                        want(s, Kind::Screen, &mut jobs, self);
                    }
                }
                if n == 1 {
                    for c in &corners {
                        want(c, Kind::Screen, &mut jobs, self);
                    }
                }
            }
        }
        keep_screen.extend(corners);
        self.loader.request(jobs);

        // Släpp det som ligger utanför fönstret.
        self.tex.retain(|(p, kind), t| match kind {
            Kind::Screen => keep_screen.contains(p),
            Kind::Full => keep_full.contains(p),
            Kind::Thumb => t.last_used.get() + 600 > self.frame_no || self.mode == Mode::Grid,
        });
        // Rutnätet: begränsa miniatyrernas minne (de kan vara stora vid inzoomat rutnät).
        const THUMB_BUDGET: usize = 600 << 20;
        let bytes = |t: &Tex| t.size[0] * t.size[1] * 4;
        let total: usize = self
            .tex
            .iter()
            .filter(|((_, k), _)| *k == Kind::Thumb)
            .map(|(_, t)| bytes(t))
            .sum();
        if total > THUMB_BUDGET {
            let mut v: Vec<(u64, usize, Key)> = self
                .tex
                .iter()
                .filter(|((_, k), _)| *k == Kind::Thumb)
                .map(|(k, t)| (t.last_used.get(), bytes(t), k.clone()))
                .collect();
            v.sort_by_key(|(u, _, _)| *u);
            let mut over = total - THUMB_BUDGET * 3 / 4;
            for (used, b, k) in v {
                // Släpp aldrig det som visas just nu.
                if over == 0 || used >= self.frame_no {
                    break;
                }
                self.tex.remove(&k);
                over = over.saturating_sub(b);
            }
        }
        self.want_full = None;
    }

    pub fn tex_memory_mb(&self) -> f32 {
        self.tex
            .values()
            .map(|t| (t.size[0] * t.size[1] * 4) as f32)
            .sum::<f32>()
            / 1e6
    }
}

/// Bildfilerna i varje album (undermapp i arbetsmappen).
fn album_members(root: &Path, album: &AlbumState) -> [HashSet<String>; ALBUM_SLOTS] {
    std::array::from_fn(|i| {
        let Some(n) = album.name(i) else {
            return HashSet::new();
        };
        std::fs::read_dir(root.join(n))
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .filter(|d| crate::library::is_image(&d.path()))
                    .map(|d| d.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    })
}

pub const GREEN: Color32 = Color32::from_rgb(80, 200, 120);
pub const RED: Color32 = Color32::from_rgb(230, 80, 80);
pub const BLUE: Color32 = Color32::from_rgb(80, 150, 255);
/// Albumläget.
pub const GOLD: Color32 = Color32::from_rgb(240, 180, 60);
