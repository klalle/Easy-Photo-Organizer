//! Filmläget: tillståndet för att gå igenom videorna i arbetsmappen, och
//! storyboards: bitar ur videorna som blir färdiga filmer.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use eframe::egui::{Color32, TextureHandle};
use serde::{Deserialize, Serialize};

use crate::config::Leave;
use crate::video::player::Player;
use crate::video::thumbs::StripLoader;

/// Antal storyboards (tangenterna 1–9).
pub const BOARDS: usize = 9;

/// En färg per storyboard, så att bitarna syns i filmremsan.
pub const COLORS: [Color32; BOARDS] = [
    Color32::from_rgb(235, 90, 90),
    Color32::from_rgb(80, 170, 240),
    Color32::from_rgb(110, 200, 100),
    Color32::from_rgb(240, 170, 60),
    Color32::from_rgb(190, 110, 230),
    Color32::from_rgb(60, 200, 190),
    Color32::from_rgb(240, 120, 190),
    Color32::from_rgb(170, 170, 90),
    Color32::from_rgb(150, 150, 240),
];

/// En bit ur en video.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Segment {
    /// Videon, relativt arbetsmappen (följer med när den flyttas till done/ eller delete/).
    pub source: PathBuf,
    pub start: f64,
    pub end: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
}

impl Segment {
    pub fn len(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Storyboard {
    pub name: String,
    pub segments: Vec<Segment>,
}

impl Storyboard {
    pub fn total(&self) -> f64 {
        self.segments.iter().map(Segment::len).sum()
    }
}

/// En ändring i en storyboard. Sparas i ångra-loggen, så att `Ctrl+Z` ångrar
/// storyboards och filflyttar i den ordning de gjordes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "e", rename_all = "lowercase")]
pub enum Edit {
    Create {
        board: usize,
        name: String,
    },
    Delete {
        board: usize,
        whole: Storyboard,
    },
    Rename {
        board: usize,
        old: String,
        new: String,
    },
    Insert {
        board: usize,
        index: usize,
        seg: Segment,
    },
    Remove {
        board: usize,
        index: usize,
        seg: Segment,
    },
    Title {
        board: usize,
        index: usize,
        old: String,
        new: String,
    },
}

/// Alla storyboards för en arbetsmapp (sparas som JSON bredvid sessionen).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Boards {
    pub slots: [Option<Storyboard>; BOARDS],
    /// Senast använda (Enter lägger markeringen där).
    pub last: usize,
}

impl Boards {
    pub fn load(path: &Path) -> Boards {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, serde_json::to_string_pretty(self).unwrap()).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }

    pub fn get(&self, board: usize) -> Option<&Storyboard> {
        self.slots.get(board)?.as_ref()
    }

    fn slot_mut(&mut self, board: usize) -> Option<&mut Storyboard> {
        self.slots.get_mut(board).and_then(Option::as_mut)
    }

    pub fn first_free(&self) -> Option<usize> {
        self.slots.iter().position(Option::is_none)
    }

    pub fn apply(&mut self, e: &Edit) {
        self.run(e, false);
    }

    /// Gör ändringen baklänges (ångra).
    pub fn revert(&mut self, e: &Edit) {
        self.run(e, true);
    }

    fn run(&mut self, e: &Edit, back: bool) {
        match (e, back) {
            (Edit::Create { board, name }, false) => {
                if let Some(s) = self.slots.get_mut(*board) {
                    *s = Some(Storyboard {
                        name: name.clone(),
                        segments: Vec::new(),
                    });
                }
            }
            (Edit::Delete { board, whole }, true) => {
                if let Some(s) = self.slots.get_mut(*board) {
                    *s = Some(whole.clone());
                }
            }
            (Edit::Create { board, .. }, true) | (Edit::Delete { board, .. }, false) => {
                if let Some(s) = self.slots.get_mut(*board) {
                    *s = None;
                }
            }
            (Edit::Rename { board, old, new }, back) => {
                if let Some(b) = self.slot_mut(*board) {
                    b.name = if back { old.clone() } else { new.clone() };
                }
            }
            (Edit::Insert { board, index, seg }, false)
            | (Edit::Remove { board, index, seg }, true) => {
                if let Some(b) = self.slot_mut(*board) {
                    let i = (*index).min(b.segments.len());
                    b.segments.insert(i, seg.clone());
                }
            }
            (Edit::Insert { board, index, .. }, true)
            | (Edit::Remove { board, index, .. }, false) => {
                if let Some(b) = self.slot_mut(*board)
                    && *index < b.segments.len()
                {
                    b.segments.remove(*index);
                }
            }
            (
                Edit::Title {
                    board,
                    index,
                    old,
                    new,
                },
                back,
            ) => {
                if let Some(s) = self
                    .slot_mut(*board)
                    .and_then(|b| b.segments.get_mut(*index))
                {
                    s.title = if back { old.clone() } else { new.clone() };
                }
            }
        }
    }

    /// En video har flyttats: bitarna ur den följer med. Returnerar om något ändrades.
    pub fn rekey(&mut self, old: &Path, new: &Path) -> bool {
        let mut changed = false;
        for s in self
            .slots
            .iter_mut()
            .flatten()
            .flat_map(|b| b.segments.iter_mut())
        {
            if s.source == old {
                s.source = new.to_path_buf();
                changed = true;
            }
        }
        changed
    }

    /// Används videon (relativ sökväg) i någon storyboard?
    pub fn uses(&self, source: &Path) -> bool {
        self.slots
            .iter()
            .flatten()
            .any(|b| b.segments.iter().any(|s| s.source == source))
    }
}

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
    /// Storyboards och var de sparas.
    pub boards: Boards,
    pub boards_path: Option<PathBuf>,
    /// Markering (I/O) i aktuell video: (video, början, slut).
    pub mark: Option<(PathBuf, Option<f64>, Option<f64>)>,
    /// Vald bit: (storyboard, index).
    pub selected: Option<(usize, usize)>,
    /// Bit som dras för att byta plats.
    pub drag: Option<(usize, usize)>,
    /// Namnge storyboard: (storyboard, text, ny).
    pub naming: Option<(usize, String, bool)>,
    /// Titel på bit: (storyboard, index, text).
    pub titling: Option<(usize, usize, String)>,
    /// Spola hit när videon har laddats: (video, tid).
    pub pending_seek: Option<(PathBuf, f64)>,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(src: &str, a: f64, b: f64) -> Segment {
        Segment {
            source: src.into(),
            start: a,
            end: b,
            title: String::new(),
        }
    }

    #[test]
    fn edits_revert_in_reverse_order() {
        let mut b = Boards::default();
        let edits = vec![
            Edit::Create {
                board: 2,
                name: "Sommar".into(),
            },
            Edit::Insert {
                board: 2,
                index: 0,
                seg: seg("a.mp4", 1.0, 3.0),
            },
            Edit::Insert {
                board: 2,
                index: 1,
                seg: seg("b.mp4", 0.0, 2.5),
            },
            Edit::Title {
                board: 2,
                index: 0,
                old: String::new(),
                new: "Badet".into(),
            },
            Edit::Rename {
                board: 2,
                old: "Sommar".into(),
                new: "Sommaren".into(),
            },
        ];
        let empty = b.clone();
        for e in &edits {
            b.apply(e);
        }
        let sb = b.get(2).unwrap();
        assert_eq!(sb.name, "Sommaren");
        assert_eq!(sb.segments.len(), 2);
        assert_eq!(sb.segments[0].title, "Badet");
        assert!((sb.total() - 4.5).abs() < 1e-9);
        // Flytta en bit (ta bort + sätt in) och radera hela storyboarden.
        let full = b.clone();
        let mv = [
            Edit::Remove {
                board: 2,
                index: 0,
                seg: sb.segments[0].clone(),
            },
            Edit::Insert {
                board: 2,
                index: 1,
                seg: sb.segments[0].clone(),
            },
        ];
        for e in &mv {
            b.apply(e);
        }
        assert_eq!(b.get(2).unwrap().segments[1].title, "Badet");
        let del = Edit::Delete {
            board: 2,
            whole: b.get(2).unwrap().clone(),
        };
        b.apply(&del);
        assert!(b.get(2).is_none());
        b.revert(&del);
        for e in mv.iter().rev() {
            b.revert(e);
        }
        assert_eq!(b, full);
        for e in edits.iter().rev() {
            b.revert(e);
        }
        assert_eq!(b, empty);
        // JSON fram och tillbaka.
        let mut b = full;
        b.last = 2;
        let back: Boards = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back, b);
    }

    #[test]
    fn segments_follow_moved_videos() {
        let mut b = Boards::default();
        b.apply(&Edit::Create {
            board: 0,
            name: "x".into(),
        });
        b.apply(&Edit::Insert {
            board: 0,
            index: 0,
            seg: seg("IMG_1.MOV", 0.0, 1.0),
        });
        assert!(b.uses(Path::new("IMG_1.MOV")));
        assert!(b.rekey(Path::new("IMG_1.MOV"), Path::new("done/IMG_1.MOV")));
        assert!(b.uses(Path::new("done/IMG_1.MOV")) && !b.uses(Path::new("IMG_1.MOV")));
        assert!(!b.rekey(Path::new("other.mp4"), Path::new("done/other.mp4")));
    }
}
