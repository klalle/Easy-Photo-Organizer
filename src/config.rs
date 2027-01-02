//! Inställningar och per-mapp-session i OS:ets konfig-/datakatalog.

use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    /// Mappnamn för tangenterna 1–9 (tom sträng = oanvänd).
    pub categories: [String; 9],
    /// Antal bilder som förladdas framåt / bakåt.
    pub prefetch_ahead: usize,
    pub prefetch_behind: usize,
    /// Hörnminiatyrernas storlek som andel av fönstrets bredd.
    pub corner_size: f32,
    pub show_info: bool,
    pub show_corners: bool,
    /// Rutnätets cellstorlek i punkter.
    pub grid_cell: f32,
    pub language: crate::i18n::LangSetting,
    pub last_folder: Option<PathBuf>,
    /// Albumläget: gå till nästa bild efter att en bild kopierats.
    pub album_advance: bool,
    /// Filmläget: visa iPhones korta Live Photo-klipp.
    pub show_live_photos: bool,
    /// Filmläget: starta uppspelningen direkt när en video visas.
    pub video_autoplay: bool,
    /// Filmläget: "fråga inte igen" – gör alltid så här när man går vidare.
    pub video_leave: Option<Leave>,
}

pub const GRID_CELL_MIN: f32 = 100.0;
pub const GRID_CELL_MAX: f32 = 640.0;

impl Default for Config {
    fn default() -> Self {
        Config {
            categories: Default::default(),
            prefetch_ahead: 8,
            prefetch_behind: 2,
            corner_size: 0.22,
            show_info: true,
            show_corners: true,
            grid_cell: 190.0,
            language: Default::default(),
            last_folder: None,
            album_advance: true,
            show_live_photos: false,
            video_autoplay: true,
            video_leave: None,
        }
    }
}

fn dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("se", "epo", "epo_rust")
}

fn config_path() -> Option<PathBuf> {
    Some(dirs()?.config_dir().join("config.json"))
}

impl Config {
    pub fn load() -> Config {
        config_path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = config_path() {
            write_atomic(&p, &serde_json::to_string_pretty(self).unwrap());
        }
    }

    pub fn category(&self, i: usize) -> Option<&str> {
        let n = self.categories.get(i)?.trim();
        (!n.is_empty() && is_safe_dir_name(n)).then_some(n)
    }
}

/// Kategorinamn får inte peka ut ur arbetsmappen.
pub fn is_safe_dir_name(n: &str) -> bool {
    !n.contains(['/', '\\', ':']) && n != "." && n != ".."
}

/// Sessionsfiler för en arbetsmapp: (ångra-logg, position).
pub fn session_paths(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let d = dirs()?.data_dir().join("sessions");
    let h = fnv1a(root.to_string_lossy().as_bytes());
    Some((
        d.join(format!("{h:016x}.log")),
        d.join(format!("{h:016x}.json")),
    ))
}

#[derive(Serialize, Deserialize, Default)]
pub struct Session {
    pub root: PathBuf,
    pub last_name: Option<String>,
    #[serde(default)]
    pub album: AlbumState,
    /// Arbetsläge. Saknas i äldre sessioner: då gäller `album.enabled`.
    #[serde(default)]
    pub work: Option<Work>,
    /// Aktuell video i filmläget.
    #[serde(default)]
    pub last_video: Option<String>,
}

/// Vad man gör i mappen: sorterar bilder, plockar album eller klipper film.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Work {
    #[default]
    Sort,
    Album,
    Film,
}

impl Work {
    pub fn media(self) -> crate::library::Media {
        match self {
            Work::Film => crate::library::Media::Videos,
            _ => crate::library::Media::Images,
        }
    }
}

/// Vad som händer med en video när man går vidare till nästa i filmläget.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Leave {
    Done,
    Delete,
    Keep,
}

/// Antal albumplatser (tangenterna 0–9).
pub const ALBUM_SLOTS: usize = 10;

/// Albumläget sparas per arbetsmapp: olika mappar har olika projekt.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct AlbumState {
    /// Albumläge i stället för sorteringsläge.
    pub enabled: bool,
    /// Mappnamn för tangenterna 0–9 (tom sträng = oanvänd).
    pub names: [String; ALBUM_SLOTS],
    /// Album som ➡ kopierar till.
    pub active: usize,
}

impl Default for AlbumState {
    fn default() -> Self {
        let mut names: [String; ALBUM_SLOTS] = Default::default();
        names[0] = "album".into();
        AlbumState {
            enabled: false,
            names,
            active: 0,
        }
    }
}

impl AlbumState {
    pub fn name(&self, i: usize) -> Option<&str> {
        let n = self.names.get(i)?.trim();
        (!n.is_empty() && is_safe_dir_name(n)).then_some(n)
    }
}

impl Session {
    pub fn load(path: &Path) -> Session {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        write_atomic(path, &serde_json::to_string(self).unwrap());
    }
}

fn write_atomic(path: &Path, s: &str) {
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, s).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

/// Stabil hash (std:s hash kan ändras mellan Rust-versioner).
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)
    })
}

fn home() -> Option<PathBuf> {
    let h = directories::BaseDirs::new()?.home_dir().to_path_buf();
    Some(h.canonicalize().unwrap_or(h))
}

/// Visa sökvägar under hemkatalogen som `~/…` (inte på Windows).
pub fn pretty_path(p: &Path) -> String {
    if !cfg!(windows)
        && let Some(h) = home()
        && let Ok(rest) = p.strip_prefix(&h)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", rest.display())
        };
    }
    p.display().to_string()
}

/// Tolka `~` och `~/…` som hemkatalogen.
pub fn expand_path(s: &str) -> PathBuf {
    let s = s.trim();
    if let Some(h) = home() {
        if s == "~" {
            return h;
        }
        if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
            return h.join(rest);
        }
    }
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_sessions_keep_album_mode() {
        // v0.3 sparade bara album.enabled; det ska tolkas som albumläget.
        let old = r#"{"root":"/x","last_name":"a.jpg","album":{"enabled":true,"names":["album","","","","","","","","",""],"active":0}}"#;
        let s: Session = serde_json::from_str(old).unwrap();
        assert!(s.work.is_none() && s.album.enabled);
        let new = serde_json::to_string(&Session {
            work: Some(Work::Film),
            last_video: Some("v.mp4".into()),
            ..s
        })
        .unwrap();
        assert!(new.contains(r#""work":"film""#), "{new}");
        let back: Session = serde_json::from_str(&new).unwrap();
        assert_eq!(back.work, Some(Work::Film));
        assert_eq!(back.last_video.as_deref(), Some("v.mp4"));
    }

    #[test]
    fn tilde_roundtrip() {
        let Some(h) = home() else { return };
        let p = h.join("Bilder").join("semester");
        if !cfg!(windows) {
            assert_eq!(pretty_path(&p), "~/Bilder/semester");
        }
        assert_eq!(expand_path("~/Bilder/semester"), p);
        assert_eq!(expand_path("/tmp/x"), PathBuf::from("/tmp/x"));
    }
}
