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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Action {
    pub moves: Vec<Move>,
    /// Hur många bilder åtgärden sorterade ur arbetsmappen (för statistiken).
    pub sorted: u32,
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

    /// Senaste fil som flyttades in i `dir` och som fortfarande ligger kvar där.
    pub fn last_into(&self, root: &Path, dir: &Path) -> Option<PathBuf> {
        let rel = dir.strip_prefix(root).ok()?;
        self.actions
            .iter()
            .rev()
            .flat_map(|a| a.moves.iter().rev())
            .filter(|m| m.to.parent() == Some(rel))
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
        }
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
