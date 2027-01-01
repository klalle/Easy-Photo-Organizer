//! Fillista, naturlig sortering och flytt av filer.
//!
//! All filåtkomst går via [`Source`] så att andra källor (Dropbox-API, SFTP …)
//! kan läggas till senare. Just nu finns bara [`LocalSource`].

use std::cmp::Ordering;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::cloud;

pub const SAVE_DIR: &str = "save";
pub const DELETE_DIR: &str = "delete";

const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "webp", "gif", "bmp", "tif", "tiff",
];

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    /// Filen finns bara i molnet (platshållare) och måste laddas ner först.
    pub cloud: bool,
}

impl Entry {
    pub fn from_path(path: PathBuf) -> Option<Entry> {
        let meta = fs::metadata(&path).ok()?;
        Self::from_meta(path, &meta)
    }

    fn from_meta(path: PathBuf, meta: &fs::Metadata) -> Option<Entry> {
        if !meta.is_file() || !is_image(&path) {
            return None;
        }
        let name = path.file_name()?.to_string_lossy().into_owned();
        if name.starts_with('.') {
            return None;
        }
        Some(Entry {
            cloud: cloud::is_placeholder(meta),
            size: meta.len(),
            name,
            path,
        })
    }
}

/// En plats där bilder finns. Allt som inte är lokal disk implementeras senare.
pub trait Source: Send + Sync {
    /// Alla bilder direkt i arbetsmappen (inte undermappar), osorterade.
    fn list(&self, dir: &Path) -> io::Result<Vec<Entry>>;
    /// Läs hela filen.
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;
    /// Flytta `from` in i `dest_dir` (skapas vid behov). Returnerar den nya sökvägen.
    fn move_into(&self, from: &Path, dest_dir: &Path) -> io::Result<PathBuf>;
    /// Flytta tillbaka en fil till exakt sökväg (används av ångra).
    fn move_to(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Kopiera `from` in i `dest_dir` (skapas vid behov) med samma filnamn.
    /// Finns filen redan där blir det `AlreadyExists`: samma namn i arbetsmappen
    /// betyder samma bild, så den ska inte kopieras en gång till.
    fn copy_into(&self, from: &Path, dest_dir: &Path) -> io::Result<PathBuf>;
    /// Ta bort en kopia (används av ångra).
    fn remove_copy(&self, path: &Path) -> io::Result<()>;
}

pub struct LocalSource;

impl Source for LocalSource {
    fn list(&self, dir: &Path) -> io::Result<Vec<Entry>> {
        let mut out = Vec::new();
        for de in fs::read_dir(dir)? {
            let Ok(de) = de else { continue };
            let path = de.path();
            if !is_image(&path) {
                continue;
            }
            // På Windows kommer metadata gratis från katalogläsningen; den
            // triggar aldrig nedladdning av molnfiler.
            let Ok(meta) = de.metadata() else { continue };
            if let Some(e) = Entry::from_meta(path, &meta) {
                out.push(e);
            }
        }
        Ok(out)
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    fn move_into(&self, from: &Path, dest_dir: &Path) -> io::Result<PathBuf> {
        fs::create_dir_all(dest_dir)?;
        let name = from
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "saknar filnamn"))?;
        let dest = unique_dest(dest_dir, &name.to_string_lossy());
        rename_with_retry(from, &dest)?;
        Ok(dest)
    }

    fn move_to(&self, from: &Path, to: &Path) -> io::Result<()> {
        if to.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} finns redan", to.display()),
            ));
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        rename_with_retry(from, to)
    }

    fn copy_into(&self, from: &Path, dest_dir: &Path) -> io::Result<PathBuf> {
        fs::create_dir_all(dest_dir)?;
        let name = from
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "saknar filnamn"))?;
        let dest = dest_dir.join(name);
        if dest.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} finns redan", dest.display()),
            ));
        }
        // Kopiera till en tillfällig fil och byt namn, så att ett avbrott aldrig
        // lämnar en halv bild med rätt namn (som sedan skulle räknas som kopierad).
        let tmp = dest_dir.join(format!(".{}.epo-tmp", name.to_string_lossy()));
        if let Err(e) = fs::copy(from, &tmp) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        // Behåll ändringstiden, så att albummappen sorteras som originalen.
        if let Ok(m) = fs::metadata(from).and_then(|m| m.modified())
            && let Ok(f) = fs::File::options().write(true).open(&tmp)
        {
            let _ = f.set_modified(m);
        }
        if let Err(e) = rename_with_retry(&tmp, &dest) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        Ok(dest)
    }

    fn remove_copy(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }
}

/// `rename` är omedelbar på samma disk. På Windows kan en fil vara låst en
/// kort stund (t.ex. av en läsare eller antivirus), så vi försöker några gånger.
fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    let mut last = None;
    for attempt in 0..4 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
                fs::copy(from, to)?;
                return fs::remove_file(from);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(e),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(25 << attempt));
            }
        }
    }
    Err(last.unwrap())
}

/// `dir/namn.jpg`, eller `dir/namn_1.jpg`, `dir/namn_2.jpg` … om namnet är upptaget.
pub fn unique_dest(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (1..)
        .map(|i| dir.join(format!("{stem}_{i}{ext}")))
        .find(|c| !c.exists())
        .unwrap()
}

/// Naturlig sortering: `IMG_2` kommer före `IMG_10`, skiftläge ignoreras.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (a.first(), b.first()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na = a.iter().take_while(|c| c.is_ascii_digit()).count();
                let nb = b.iter().take_while(|c| c.is_ascii_digit()).count();
                let (da, db) = (&a[..na], &b[..nb]);
                let ta = trim_zeros(da);
                let tb = trim_zeros(db);
                let ord = ta
                    .len()
                    .cmp(&tb.len())
                    .then_with(|| ta.cmp(tb))
                    .then(na.cmp(&nb));
                if ord != Ordering::Equal {
                    return ord;
                }
                a = &a[na..];
                b = &b[nb..];
            }
            (Some(x), Some(y)) => {
                let ord = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a = &a[1..];
                b = &b[1..];
            }
        }
    }
}

fn trim_zeros(d: &[u8]) -> &[u8] {
    let n = d.iter().take_while(|c| **c == b'0').count();
    &d[n..]
}

/// Den öppna arbetsmappen och dess osorterade bilder.
pub struct Library {
    pub root: PathBuf,
    pub source: Arc<dyn Source>,
    pub files: Vec<Entry>,
}

impl Library {
    pub fn open(root: &Path) -> io::Result<Library> {
        let root = root.canonicalize()?;
        let source: Arc<dyn Source> = Arc::new(LocalSource);
        let mut files = source.list(&root)?;
        files.sort_by(|a, b| natural_cmp(&a.name, &b.name));
        Ok(Library {
            root,
            source,
            files,
        })
    }

    pub fn save_dir(&self) -> PathBuf {
        self.root.join(SAVE_DIR)
    }

    pub fn delete_dir(&self) -> PathBuf {
        self.root.join(DELETE_DIR)
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.files.iter().position(|e| e.path == path)
    }

    /// Lägg tillbaka en fil på rätt plats i sorteringen; returnerar index.
    pub fn insert_sorted(&mut self, entry: Entry) -> usize {
        let idx = self
            .files
            .partition_point(|e| natural_cmp(&e.name, &entry.name) == Ordering::Less);
        self.files.insert(idx, entry);
        idx
    }

    /// Antal bilder som redan ligger i de givna undermapparna.
    pub fn count_sorted(&self, dirs: &[PathBuf]) -> usize {
        dirs.iter()
            .filter_map(|d| fs::read_dir(d).ok())
            .map(|rd| rd.flatten().filter(|e| is_image(&e.path())).count())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_into_keeps_original_and_refuses_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let src = root.join("a.jpg");
        fs::write(&src, b"bild").unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000);
        fs::File::options()
            .write(true)
            .open(&src)
            .unwrap()
            .set_modified(old)
            .unwrap();

        let album = root.join("album");
        let dest = LocalSource.copy_into(&src, &album).unwrap();
        assert_eq!(dest, album.join("a.jpg"));
        assert!(src.exists(), "originalet ska ligga kvar");
        assert_eq!(fs::read(&dest).unwrap(), b"bild");
        assert_eq!(fs::metadata(&dest).unwrap().modified().unwrap(), old);

        let err = LocalSource.copy_into(&src, &album).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        // Inga tillfälliga filer blir kvar.
        let names: Vec<_> = fs::read_dir(&album)
            .unwrap()
            .map(|d| d.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("a.jpg")]);

        LocalSource.remove_copy(&dest).unwrap();
        assert!(!dest.exists() && src.exists());
    }

    #[test]
    fn natural_order() {
        let mut v = vec![
            "IMG_10.jpg",
            "img_2.jpg",
            "IMG_1.jpg",
            "a.jpg",
            "IMG_002.jpg",
        ];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            [
                "a.jpg",
                "IMG_1.jpg",
                "img_2.jpg",
                "IMG_002.jpg",
                "IMG_10.jpg"
            ]
        );
    }

    #[test]
    fn unique_names_and_moves() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("a.jpg"), b"1").unwrap();
        fs::write(root.join("b.txt"), b"x").unwrap();
        fs::create_dir(root.join("save")).unwrap();
        fs::write(root.join("save/a.jpg"), b"old").unwrap();

        let lib = Library::open(root).unwrap();
        assert_eq!(lib.files.len(), 1);
        let dest = lib
            .source
            .move_into(&lib.files[0].path, &lib.save_dir())
            .unwrap();
        assert_eq!(dest.file_name().unwrap(), "a_1.jpg");
        assert_eq!(fs::read(&dest).unwrap(), b"1");
        assert_eq!(fs::read(lib.save_dir().join("a.jpg")).unwrap(), b"old");

        // tillbaka
        lib.source.move_to(&dest, &lib.root.join("a.jpg")).unwrap();
        assert!(lib.root.join("a.jpg").exists());
        // ångra får aldrig skriva över
        assert!(
            lib.source
                .move_to(&lib.root.join("a.jpg"), &lib.save_dir().join("a.jpg"))
                .is_err()
        );
    }
}
