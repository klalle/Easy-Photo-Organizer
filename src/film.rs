//! Filmläget: tillståndet för att gå igenom videorna i arbetsmappen.
//! (Storyboards och export kommer i nästa steg.)

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use eframe::egui::TextureHandle;

use crate::config::Leave;
use crate::video::player::Player;
use crate::video::thumbs::StripLoader;

/// Frågan som visas när man lämnar en video: vart ska den?
#[derive(Clone, Debug)]
pub struct LeavePrompt {
    pub path: PathBuf,
    /// Dit man ville gå.
    pub target: Target,
    /// Förvalt svar (Enter).
    pub default: Leave,
    /// "Fråga inte igen".
    pub remember: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Ett antal steg framåt (+) eller bakåt (−).
    Step(i64),
    /// En viss video (index i listan).
    Index(usize),
}

/// En filmremsa som textur.
pub struct StripTex {
    pub tex: TextureHandle,
    pub times: Vec<f64>,
    pub last_used: u64,
}

/// Högst så här många filmremsor hålls som texturer (~1 MB var).
pub const MAX_STRIPS: usize = 200;

#[derive(Default)]
pub struct FilmState {
    pub prompt: Option<LeavePrompt>,
    pub player: Option<Player>,
    /// Nästa video, startad och pausad så att bytet går direkt.
    pub preload: Option<Player>,
    /// Bilden som visas och vilken video den kommer från.
    pub frame: Option<(PathBuf, TextureHandle)>,
    pub strips: HashMap<PathBuf, StripTex>,
    pub strip_errors: HashMap<PathBuf, String>,
    pub loader: Option<StripLoader>,
    /// Pågående dragning i filmremsan: tiden man drar över.
    pub scrub: Option<f64>,
    pub last_seek: Option<Instant>,
    pub muted: bool,
    /// Rutnätet: markerad video.
    pub grid_focus: usize,
    pub grid_scroll_to_focus: bool,
    /// Videor som visas i rutnätet just nu (för att beställa remsor).
    pub grid_visible: Vec<usize>,
    pub grid_cols: usize,
}

impl FilmState {
    /// Stoppa uppspelningen av en video (innan den flyttas: på Windows går
    /// en fil som läses inte att flytta).
    pub fn release(&mut self, path: &std::path::Path) {
        if self.player.as_ref().is_some_and(|p| p.path == path) {
            self.player = None;
        }
        if self.preload.as_ref().is_some_and(|p| p.path == path) {
            self.preload = None;
        }
    }
}
