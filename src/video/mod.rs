//! Video: allt går via ett fristående ffmpeg-program (metadata för ovanliga
//! format, filmremsor, uppspelning och export). ffmpeg letas upp i appens
//! datamapp och i PATH; saknas det kan det laddas ner dit, men bara om
//! användaren godkänner det.

pub mod meta;
pub mod player;
pub mod thumbs;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const EXE: &str = if cfg!(windows) {
    "ffmpeg.exe"
} else {
    "ffmpeg"
};

/// Mappen där en nedladdad ffmpeg hamnar (aldrig bredvid programmet: på macOS
/// skulle det bryta signaturen på .app-paketet).
pub fn install_dir() -> Option<PathBuf> {
    Some(
        directories::ProjectDirs::from("se", "epo", "epo_rust")?
            .data_dir()
            .join("ffmpeg"),
    )
}

/// Hitta ffmpeg: `EPO_FFMPEG`, appens datamapp, sedan PATH.
pub fn locate() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("EPO_FFMPEG").map(PathBuf::from)
        && p.is_file()
    {
        return Some(p);
    }
    if let Some(p) = install_dir().map(|d| d.join(EXE))
        && p.is_file()
    {
        return Some(p);
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(EXE))
        .find(|p| p.is_file())
}

/// Ett ffmpeg-kommando utan konsolfönster (Windows) och utan stdin.
pub fn command(ffmpeg: &Path) -> Command {
    let mut c = Command::new(ffmpeg);
    c.arg("-hide_banner").arg("-nostdin").stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Nedladdning av ffmpeg i bakgrunden.
pub struct Download {
    pub downloaded: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
    result: Arc<Mutex<Option<Result<PathBuf, String>>>>,
}

impl Download {
    pub fn start(ctx: eframe::egui::Context) -> Download {
        let d = Download {
            downloaded: Arc::new(AtomicU64::new(0)),
            total: Arc::new(AtomicU64::new(0)),
            result: Arc::new(Mutex::new(None)),
        };
        let (done, total, result) = (d.downloaded.clone(), d.total.clone(), d.result.clone());
        std::thread::spawn(move || {
            let r = download(&done, &total, &ctx).map_err(|e| format!("{e:#}"));
            *result.lock().unwrap() = Some(r);
            ctx.request_repaint();
        });
        d
    }

    /// `Some` när nedladdningen är klar (eller misslyckades).
    pub fn result(&self) -> Option<Result<PathBuf, String>> {
        self.result.lock().unwrap().clone()
    }
}

/// Var ffmpeg hämtas, i tur och ordning. Adresserna pekar alltid på senaste
/// bygget (de byter inte namn vid nya versioner) och arkiven har den
/// uppställning som `unpack_ffmpeg` väntar sig.
fn download_urls() -> &'static [&'static str] {
    if cfg!(target_os = "windows") {
        &[
            "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
            "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
        ]
    } else if cfg!(target_os = "macos") && cfg!(target_arch = "aarch64") {
        &["https://ffmpeg.martin-riedl.de/redirect/latest/macos/arm64/release/ffmpeg.zip"]
    } else if cfg!(target_os = "macos") {
        &["https://ffmpeg.martin-riedl.de/redirect/latest/macos/amd64/release/ffmpeg.zip"]
    } else if cfg!(target_arch = "aarch64") {
        &[
            "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linuxarm64-gpl.tar.xz",
        ]
    } else {
        &[
            "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-linux64-gpl.tar.xz",
        ]
    }
}

fn download(
    done: &AtomicU64,
    total: &AtomicU64,
    ctx: &eframe::egui::Context,
) -> anyhow::Result<PathBuf> {
    use ffmpeg_sidecar::download::{
        FfmpegDownloadProgressEvent, download_ffmpeg_package_with_progress,
        unpack_ffmpeg_without_extras,
    };
    let dir = install_dir().ok_or_else(|| anyhow::anyhow!("hittar ingen datamapp"))?;
    std::fs::create_dir_all(&dir)?;
    let mut errors = Vec::new();
    let mut ok = false;
    for url in download_urls() {
        done.store(0, Ordering::Relaxed);
        total.store(0, Ordering::Relaxed);
        let r = download_ffmpeg_package_with_progress(url, &dir, |e| {
            if let FfmpegDownloadProgressEvent::Downloading {
                total_bytes,
                downloaded_bytes,
            } = e
            {
                total.store(total_bytes, Ordering::Relaxed);
                // Rita om ungefär var 512:e kB, inte för varje läsning.
                if downloaded_bytes >> 19 != done.swap(downloaded_bytes, Ordering::Relaxed) >> 19 {
                    ctx.request_repaint();
                }
            }
        })
        .and_then(|archive| {
            let r = unpack_ffmpeg_without_extras(&archive, &dir);
            let _ = std::fs::remove_file(&archive);
            r
        });
        match r {
            Ok(()) => {
                ok = true;
                break;
            }
            Err(e) => errors.push(format!("{url}: {e:#}")),
        }
    }
    anyhow::ensure!(ok, "{}", errors.join("; "));
    let exe = dir.join(EXE);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))?;
    }
    let ok = command(&exe)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success();
    anyhow::ensure!(ok, "den nedladdade ffmpeg startar inte");
    Ok(exe)
}
