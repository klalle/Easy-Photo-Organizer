//! Ångra-historik. Varje åtgärd är en lista av filflyttar som ångras baklänges.
//! Historiken skrivs som JSON-rader (append-only) så att ångra fungerar även
//! efter omstart, och så att varje tangenttryck bara kostar en liten skrivning.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Sökvägar lagras relativt arbetsmappen.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Action {
    pub moves: Vec<Move>,
    /// Hur många bilder åtgärden sorterade ur arbetsmappen (för statistiken).
    pub sorted: u32,
    /// Kopior som åtgärden skapade (albumläget). Ångra tar bort dem.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copies: Vec<PathBuf>,
    /// Ändringar i storyboards (filmläget). Ångra gör dem baklänges.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boards: Vec<crate::film::Edit>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum LogLine {
    Do { action: Action },
    Undo,
}

#[derive(Default)]
pub struct History {
    pub actions: Vec<Action>,
    log: Option<PathBuf>,
}

impl History {
    /// Läs in historik från loggfilen (om den finns) och fortsätt skriva till den.
    pub fn load(log: PathBuf) -> History {
        let mut actions = Vec::new();
        if let Ok(f) = fs::File::open(&log) {
            for line in BufReader::new(f).lines().map_while(Result::ok) {
                match serde_json::from_str::<LogLine>(&line) {
                    Ok(LogLine::Do { action }) => actions.push(action),
                    Ok(LogLine::Undo) => {
                        actions.pop();
                    }
                    Err(_) => {}
                }
            }
        }
        let mut h = History {
            actions,
            log: Some(log),
        };
        h.compact_if_large();
        h
    }

    pub fn push(&mut self, action: Action) {
        self.append(&LogLine::Do {
            action: action.clone(),
        });
        self.actions.push(action);
    }

    pub fn pop(&mut self) -> Option<Action> {
        let a = self.actions.pop()?;
        self.append(&LogLine::Undo);
        Some(a)
    }

    fn append(&self, line: &LogLine) {
        let Some(log) = &self.log else { return };
        if let Some(parent) = log.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log) {
            let _ = writeln!(f, "{}", serde_json::to_string(line).unwrap());
        }
    }

    /// Skriv om loggen utan ångrade rader när den blivit stor.
    fn compact_if_large(&mut self) {
        let Some(log) = &self.log else { return };
        let big = fs::metadata(log)
            .map(|m| m.len() > 4 << 20)
            .unwrap_or(false);
        if !big {
            return;
        }
        let tmp = log.with_extension("tmp");
        let mut out = String::new();
        for a in &self.actions {
            out.push_str(&serde_json::to_string(&LogLine::Do { action: a.clone() }).unwrap());
            out.push('\n');
        }
        if fs::write(&tmp, out).is_ok() {
            let _ = fs::rename(&tmp, log);
        }
    }

    /// Senaste kopian i `dir` som fortfarande finns kvar.
    pub fn last_copy_into(&self, root: &Path, dir: &Path) -> Option<PathBuf> {
        let rel = dir.strip_prefix(root).ok()?;
        self.actions
            .iter()
            .rev()
            .flat_map(|a| a.copies.iter().rev())
            .filter(|c| c.parent() == Some(rel))
            .map(|c| root.join(c))
            .find(|p| p.exists())
    }

    /// Senaste fil som flyttades in i `dir` och som fortfarande ligger kvar där.
    #[cfg(test)]
    pub fn last_into(&self, root: &Path, dir: &Path) -> Option<PathBuf> {
        self.last_into_where(root, dir, |_| true)
    }

    /// Som `last_into`, men bara filer som `keep` godkänner (t.ex. bara bilder).
    pub fn last_into_where(
        &self,
        root: &Path,
        dir: &Path,
        keep: impl Fn(&Path) -> bool,
    ) -> Option<PathBuf> {
        let rel = dir.strip_prefix(root).ok()?;
        self.actions
            .iter()
            .rev()
            .flat_map(|a| a.moves.iter().rev())
            .filter(|m| m.to.parent() == Some(rel) && keep(&m.to))
            .map(|m| root.join(&m.to))
            .find(|p| p.exists())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mv(a: &str, b: &str) -> Action {
        Action {
            moves: vec![Move {
                from: a.into(),
                to: b.into(),
            }],
            sorted: 1,
            ..Default::default()
        }
    }

    #[test]
    fn copies_roundtrip_and_old_logs_still_load() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("s.log");
        // En rad från en äldre version, utan "copies".
        fs::write(
            &log,
            "{\"op\":\"do\",\"action\":{\"moves\":[{\"from\":\"a.jpg\",\"to\":\"save/a.jpg\"}],\"sorted\":1}}\n",
        )
        .unwrap();
        let copy = Action {
            copies: vec!["album/b.jpg".into()],
            ..Default::default()
        };
        {
            let mut h = History::load(log.clone());
            assert_eq!(h.actions, vec![mv("a.jpg", "save/a.jpg")]);
            h.push(copy.clone());
        }
        let h = History::load(log);
        assert_eq!(h.actions, vec![mv("a.jpg", "save/a.jpg"), copy]);

        let root = dir.path();
        fs::create_dir(root.join("album")).unwrap();
        assert_eq!(h.last_copy_into(root, &root.join("album")), None);
        fs::write(root.join("album/b.jpg"), b"").unwrap();
        assert_eq!(
            h.last_copy_into(root, &root.join("album")),
            Some(root.join("album/b.jpg"))
        );
    }

    #[test]
    fn log_replay() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("s.log");
        {
            let mut h = History::load(log.clone());
            h.push(mv("a.jpg", "save/a.jpg"));
            h.push(mv("b.jpg", "delete/b.jpg"));
            h.push(mv("c.jpg", "save/c.jpg"));
            assert_eq!(h.pop(), Some(mv("c.jpg", "save/c.jpg")));
        }
        let h = History::load(log);
        assert_eq!(
            h.actions,
            vec![mv("a.jpg", "save/a.jpg"), mv("b.jpg", "delete/b.jpg")]
        );
    }

    #[test]
    fn last_into_skips_missing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("save")).unwrap();
        fs::write(root.join("save/a.jpg"), b"").unwrap();
        let mut h = History::default();
        h.push(mv("a.jpg", "save/a.jpg"));
        h.push(mv("b.jpg", "save/b.jpg")); // finns inte längre
        assert_eq!(
            h.last_into(root, &root.join("save")),
            Some(root.join("save/a.jpg"))
        );
    }
}
