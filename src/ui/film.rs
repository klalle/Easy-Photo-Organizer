//! Filmlägets skärm: spelaren, filmremsan, knapparna, frågan när man
//! lämnar en video, och rutnätet med alla videor.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, ColorImage, CursorIcon, FontId, Key, Modifiers, Pos2, Rect, RichText,
    Sense, Stroke, TextureOptions, Vec2,
};

use crate::app::{Dest, EpoApp, GOLD, Mode, RED};
use crate::config::Leave;
use crate::film::{LeavePrompt, MAX_STRIPS, StripTex, Target};
use crate::video::meta::VideoInfo;
use crate::video::player::{self, Player};
use crate::video::thumbs::StripLoader;

const GREEN: Color32 = Color32::from_rgb(60, 170, 90);
const BLUE: Color32 = Color32::from_rgb(80, 150, 230);
const STRIP_H: f32 = 64.0;
const BAR_H: f32 = 52.0;

pub fn show(app: &mut EpoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if app.ffmpeg.is_none() {
        return ffmpeg_missing(app, ui);
    }
    if app.film.loader.is_none() {
        app.film.loader = Some(StripLoader::new(app.ffmpeg.clone().unwrap(), ctx.clone()));
    }
    receive_strips(app, &ctx);
    if app.files().is_empty() {
        app.film.player = None;
        app.film.preload = None;
        player::detach_audio();
        return all_done(app, ui);
    }
    match app.mode {
        Mode::Grid => grid(app, ui),
        _ => single(app, ui),
    }
    request_strips(app);
    prompt_window(app, &ctx);
    super::boards::windows(app, &ctx);
}

// ----------------------------------------------------------------------
// ffmpeg

fn ffmpeg_missing(app: &mut EpoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if let Some(r) = app.ffmpeg_download.as_ref().and_then(|d| d.result()) {
        app.ffmpeg_download = None;
        match r {
            Ok(p) => {
                app.notify(tr!("ffmpeg är installerat", "ffmpeg is installed"));
                app.ffmpeg = Some(p);
                return;
            }
            Err(e) => app.notify_err(tr!(
                format!("Nedladdningen misslyckades: {e}"),
                format!("The download failed: {e}")
            )),
        }
    }
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.25);
        ui.label(RichText::new("🎬").size(48.0));
        ui.add_space(8.0);
        ui.label(
            RichText::new(tr!(
                "Filmläget behöver programmet ffmpeg",
                "Film mode needs the ffmpeg program"
            ))
            .size(20.0)
            .color(Color32::WHITE),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(tr!(
                "ffmpeg spelar upp, visar filmremsor och gör de färdiga filmerna.\n\
                 Det är gratis (öppen källkod) och läggs i epos egen mapp, inget annat ändras.",
                "ffmpeg plays the videos, shows filmstrips and makes the finished films.\n\
                 It is free (open source) and goes into epo's own folder, nothing else changes."
            ))
            .color(super::DIM),
        );
        ui.add_space(16.0);
        match &app.ffmpeg_download {
            Some(d) => {
                let done = d.downloaded.load(std::sync::atomic::Ordering::Relaxed);
                let total = d.total.load(std::sync::atomic::Ordering::Relaxed);
                let frac = if total > 0 {
                    done as f32 / total as f32
                } else {
                    0.0
                };
                ui.add(
                    egui::ProgressBar::new(frac)
                        .desired_width(320.0)
                        .text(format!("{:.0} / {:.0} MB", done as f64 / 1e6, total as f64 / 1e6)),
                );
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            None => {
                let b = egui::Button::new(
                    RichText::new(tr!("⬇  Ladda ner ffmpeg (~80 MB)", "⬇  Download ffmpeg (~80 MB)"))
                        .size(16.0),
                )
                .min_size(Vec2::new(280.0, 36.0));
                if ui.add(b).clicked() {
                    app.ffmpeg_download = Some(crate::video::Download::start(ctx.clone()));
                }
                ui.add_space(10.0);
                ui.label(
                    RichText::new(tr!(
                        "…eller installera ffmpeg själv (så att det finns i PATH) och starta om epo.",
                        "…or install ffmpeg yourself (so that it is on PATH) and restart epo."
                    ))
                    .small()
                    .color(super::DIM),
                );
                if ui.small_button(tr!("Leta igen", "Look again")).clicked() {
                    app.ffmpeg = crate::video::locate();
                }
            }
        }
    });
}

// ----------------------------------------------------------------------
// Filmremsor

fn receive_strips(app: &mut EpoApp, ctx: &egui::Context) {
    let Some(loader) = &app.film.loader else {
        return;
    };
    let mut got = Vec::new();
    while let Some(r) = loader.try_recv() {
        got.push(r);
    }
    for (path, r) in got {
        match r {
            Ok(s) => {
                let name = path.to_string_lossy().into_owned();
                let tex = ctx.load_texture(name, s.image, TextureOptions::LINEAR);
                app.film.strips.insert(
                    path,
                    StripTex {
                        tex,
                        times: s.times,
                        last_used: app.frame_no,
                    },
                );
            }
            Err(e) => {
                app.film.strip_errors.insert(path, e);
            }
        }
    }
    // Släpp de remsor som inte använts på längst tid.
    if app.film.strips.len() > MAX_STRIPS {
        let mut v: Vec<(u64, PathBuf)> = app
            .film
            .strips
            .iter()
            .map(|(p, s)| (s.last_used, p.clone()))
            .collect();
        v.sort();
        for (_, p) in v.into_iter().take(app.film.strips.len() - MAX_STRIPS) {
            app.film.strips.remove(&p);
        }
    }
}

/// Beställ remsor: det som syns först, sedan de närmaste videorna.
fn request_strips(app: &mut EpoApp) {
    let mut jobs = Vec::new();
    {
        let Some(lib) = &app.lib else { return };
        let n = lib.files.len();
        let mut order: Vec<usize> = Vec::new();
        if app.mode == Mode::Grid {
            order.extend(app.film.grid_visible.iter().copied());
        }
        let c = app.cursor as i64;
        for d in [0, 1, -1, 2, 3, -2, 4, 5] {
            let i = c + d;
            if i >= 0 && (i as usize) < n {
                order.push(i as usize);
            }
        }
        let mut seen = std::collections::HashSet::new();
        for i in order {
            let e = &lib.files[i];
            if e.cloud || !seen.insert(i) {
                continue;
            }
            if app.film.strips.contains_key(&e.path) || app.film.strip_errors.contains_key(&e.path)
            {
                continue;
            }
            let dur = lib
                .video_info
                .get(&e.path)
                .map(|v| v.duration)
                .unwrap_or(10.0);
            jobs.push((e.path.clone(), dur));
        }
    }
    // Sedan källvideorna till bitarna i storyboards.
    for j in super::boards::strip_jobs(app) {
        if !jobs.iter().any(|(p, _)| *p == j.0) {
            jobs.push(j);
        }
    }
    if let Some(l) = &app.film.loader {
        l.request(jobs);
    }
}

/// Del av en remsbild (uv) som visar bild nummer `i`, utan svarta kanter.
pub(super) fn strip_uv(s: &StripTex, i: usize, aspect: f32) -> Rect {
    let n = s.times.len().max(1) as f32;
    let (cw, ch) = if aspect >= 1.0 {
        (1.0, 1.0 / aspect)
    } else {
        (aspect, 1.0)
    };
    let x0 = (i as f32 + (1.0 - cw) / 2.0) / n;
    let x1 = (i as f32 + (1.0 + cw) / 2.0) / n;
    Rect::from_min_max(
        Pos2::new(x0, (1.0 - ch) / 2.0),
        Pos2::new(x1, (1.0 + ch) / 2.0),
    )
}

/// Den bild i remsan som ligger närmast tiden `t`.
pub(super) fn strip_index(s: &StripTex, t: f64) -> usize {
    s.times
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - t).abs().total_cmp(&(b.1 - t).abs()))
        .map(|(i, _)| i)
        .unwrap_or(0)
}

// ----------------------------------------------------------------------
// En video i taget

pub(super) fn info_of(app: &mut EpoApp, path: &Path) -> Option<VideoInfo> {
    let lib = app.lib.as_mut()?;
    if let Some(i) = lib.video_info.get(path) {
        return Some(i.clone());
    }
    let i = crate::video::meta::read(path, app.ffmpeg.as_deref())?;
    lib.video_info.insert(path.to_path_buf(), i.clone());
    Some(i)
}

/// Se till att spelaren visar aktuell video och att nästa är förladdad.
fn sync_player(app: &mut EpoApp, max: [u32; 2]) {
    let Some(cur) = app.current().map(|e| (e.path.clone(), e.cloud)) else {
        return;
    };
    let ff = app.ffmpeg.clone().unwrap();
    if app.film.player.as_ref().is_none_or(|p| p.path != cur.0) {
        let pre = app.film.preload.take();
        let start = match app.film.pending_seek.take() {
            Some((p, t)) if p == cur.0 => t,
            _ => 0.0,
        };
        let mut p = match pre {
            Some(p) if p.path == cur.0 => Some(p),
            _ => info_of(app, &cur.0).map(|i| Player::new(&ff, &cur.0, i, max, start)),
        };
        if let Some(p) = &mut p {
            if start > 0.0 && p.time() != start {
                p.seek(start);
            }
            p.activate();
            if app.cfg.video_autoplay {
                p.set_playing(true);
            }
        }
        app.film.player = p;
        app.film.scrub = None;
    }
    // Förladda nästa video i den riktning man går.
    let next = app.cursor as i64 + if app.direction < 0 { -1 } else { 1 };
    let next = app
        .files()
        .get(next.max(0) as usize)
        .filter(|e| !e.cloud)
        .map(|e| e.path.clone());
    match next {
        Some(n) if app.film.preload.as_ref().is_none_or(|p| p.path != n) && n != cur.0 => {
            app.film.preload = info_of(app, &n).map(|i| Player::new(&ff, &n, i, max, 0.0));
        }
        None => app.film.preload = None,
        _ => {}
    }
}

pub(super) fn fmt_time(t: f64) -> String {
    let s = t.max(0.0).floor() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Inspelningstid i videons egen tidszon om den är känd, annars datorns.
fn recorded_text(info: Option<&VideoInfo>, mtime: i64) -> String {
    use chrono::{DateTime, FixedOffset, Local};
    let (t, tz) = match info.and_then(|i| i.created) {
        Some(t) => (t, info.and_then(|i| i.tz_offset)),
        None => (mtime, None),
    };
    let Some(utc) = DateTime::from_timestamp(t, 0) else {
        return String::new();
    };
    match tz.and_then(FixedOffset::east_opt) {
        Some(o) => utc.with_timezone(&o).format("%Y-%m-%d %H:%M").to_string(),
        None => utc
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
    }
}

fn single(app: &mut EpoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let full = ui.max_rect();
    let ppp = ctx.pixels_per_point();
    let boards_h = super::boards::panel_height(app, full.height());
    let video_area = Rect::from_min_max(
        full.min,
        Pos2::new(full.max.x, full.max.y - STRIP_H - BAR_H - 26.0 - boards_h),
    );
    let max = [
        ((video_area.width() * ppp) as u32).clamp(320, 1920),
        ((video_area.height() * ppp) as u32).clamp(240, 1080),
    ];
    sync_player(app, max);
    let Some(entry) = app.current().cloned() else {
        return;
    };
    let info = app
        .lib
        .as_ref()
        .unwrap()
        .video_info
        .get(&entry.path)
        .cloned();

    // Ny bild från spelaren?
    if let Some(p) = &mut app.film.player {
        if let Some(f) = p.poll() {
            let img = ColorImage::from_rgba_unmultiplied(f.size, &f.rgba);
            match &mut app.film.frame {
                Some((path, tex)) if tex.resolution() == f.size => {
                    tex.set(img, TextureOptions::LINEAR);
                    *path = p.path.clone();
                }
                _ => {
                    let tex = ctx.load_texture("video", img, TextureOptions::LINEAR);
                    app.film.frame = Some((p.path.clone(), tex));
                }
            }
        }
        if p.is_playing() || p.waiting() {
            ctx.request_repaint();
        }
    }

    let painter = ui.painter_at(full);
    let aspect = info
        .as_ref()
        .map(|i| i.width.max(1) as f32 / i.height.max(1) as f32)
        .unwrap_or(16.0 / 9.0);
    let size = info
        .as_ref()
        .map(|i| [i.width.max(1), i.height.max(1)])
        .unwrap_or([16, 9]);
    let vrect = super::fit_rect(size, video_area.shrink(4.0));

    // Bild: spelarens bild om den hör till den här videon (och inte väntar
    // på en spolning), annars närmaste bild ur filmremsan.
    let playing_t = app.film.player.as_ref().map(|p| p.time()).unwrap_or(0.0);
    let shown_t = app.film.scrub.unwrap_or(playing_t);
    let own_frame = app
        .film
        .frame
        .as_ref()
        .filter(|(p, _)| *p == entry.path)
        .map(|(_, t)| t.id());
    let waiting = app.film.player.as_ref().is_some_and(|p| p.waiting());
    let strip = app.film.strips.get(&entry.path);
    if let (Some(s), true) = (
        strip,
        own_frame.is_none() || app.film.scrub.is_some() && waiting,
    ) {
        painter.image(
            s.tex.id(),
            vrect,
            strip_uv(s, strip_index(s, shown_t), aspect),
            Color32::WHITE,
        );
    } else if let Some(id) = own_frame {
        painter.image(id, vrect, super::uv(), Color32::WHITE);
    } else {
        painter.rect_filled(vrect, 0, Color32::from_gray(12));
        painter.text(
            vrect.center(),
            Align2::CENTER_CENTER,
            "⌛",
            FontId::proportional(32.0),
            super::DIM,
        );
    }
    if let Some(s) = app.film.strips.get_mut(&entry.path) {
        s.last_used = app.frame_no;
    }

    // Klick på bilden: spela/paus.
    let r = ui.interact(vrect, ui.scope_id().with("video"), Sense::click());
    if r.clicked() {
        toggle_play(app);
    }
    let paused = app.film.player.as_ref().is_some_and(|p| !p.is_playing());
    if paused && own_frame.is_some() {
        painter.text(
            vrect.center(),
            Align2::CENTER_CENTER,
            "⏸",
            FontId::proportional(44.0),
            Color32::from_white_alpha(120),
        );
    }

    // Överst: namn, storlek, position; datum och längd.
    let n = app.files().len();
    let mut cap = format!("{}   {} / {n}", entry.name, app.cursor + 1);
    if let Some(i) = &info {
        cap += &format!(
            "   [{}x{}{}]",
            i.width,
            i.height,
            if i.hdr { " HDR" } else { "" }
        );
    }
    super::label(
        &painter,
        full.min + Vec2::new(10.0, 8.0),
        Align2::LEFT_TOP,
        &cap,
        15.0,
        Color32::WHITE,
    );
    let when = recorded_text(info.as_ref(), entry.mtime);
    super::label(
        &painter,
        Pos2::new(full.max.x - 10.0, full.min.y + 8.0),
        Align2::RIGHT_TOP,
        &when,
        15.0,
        Color32::WHITE,
    );
    if let Some(e) = app.film.player.as_ref().and_then(|p| p.error.clone()) {
        super::label(
            &painter,
            vrect.center(),
            Align2::CENTER_CENTER,
            &e,
            14.0,
            RED,
        );
    } else if entry.cloud {
        super::label(
            &painter,
            vrect.center() + Vec2::new(0.0, 40.0),
            Align2::CENTER_CENTER,
            tr!("☁ Hämtas från molnet …", "☁ Downloading from the cloud …"),
            14.0,
            Color32::WHITE,
        );
    }

    // Filmremsan med tidslinje.
    let strip_rect = Rect::from_min_size(
        Pos2::new(full.min.x + 10.0, video_area.max.y + 4.0),
        Vec2::new(full.width() - 20.0, STRIP_H),
    );
    filmstrip(app, ui, strip_rect, &entry.path, aspect);

    // Storyboards.
    let boards_rect = Rect::from_min_max(
        Pos2::new(full.min.x + 10.0, strip_rect.max.y + 10.0),
        Pos2::new(full.max.x - 10.0, full.max.y - BAR_H),
    );
    super::boards::panel(app, ui, boards_rect);

    // Knapparna.
    let bar = Rect::from_min_max(Pos2::new(full.min.x, full.max.y - BAR_H), full.max);
    buttons(app, ui, bar);
}

fn filmstrip(app: &mut EpoApp, ui: &mut egui::Ui, rect: Rect, path: &Path, aspect: f32) {
    let painter = ui.painter_at(rect.expand(12.0));
    painter.rect_filled(rect, 3, Color32::from_gray(18));
    let dur = app
        .film
        .player
        .as_ref()
        .map(|p| p.duration())
        .unwrap_or(0.0);
    if let Some(s) = app.film.strips.get(path) {
        // Så många bilder som får plats, jämnt ur remsan.
        let cell_w = (rect.height() * aspect).max(8.0);
        let k = ((rect.width() / cell_w).ceil() as usize).max(1);
        let w = rect.width() / k as f32;
        for j in 0..k {
            let t = dur * (j as f64 + 0.5) / k as f64;
            let cell = Rect::from_min_size(
                Pos2::new(rect.min.x + j as f32 * w, rect.min.y),
                Vec2::new(w, rect.height()),
            );
            // Beskär så att bilden fyller rutan utan att förvrängas.
            let mut uv = strip_uv(s, strip_index(s, t), aspect);
            let want = w / rect.height();
            let have = aspect;
            if want < have {
                let c = uv.center().x;
                let hw = uv.width() * want / have / 2.0;
                uv = Rect::from_min_max(Pos2::new(c - hw, uv.min.y), Pos2::new(c + hw, uv.max.y));
            } else {
                let c = uv.center().y;
                let hh = uv.height() * have / want / 2.0;
                uv = Rect::from_min_max(Pos2::new(uv.min.x, c - hh), Pos2::new(uv.max.x, c + hh));
            }
            painter.image(s.tex.id(), cell, uv, Color32::from_gray(200));
        }
    } else if let Some(e) = app.film.strip_errors.get(path) {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            e,
            FontId::proportional(12.0),
            RED,
        );
    }
    super::boards::strip_overlay(app, &painter, rect, path, dur);
    if dur <= 0.0 {
        return;
    }
    // Dra eller klicka för att spola.
    let r = ui.interact(rect, ui.scope_id().with("strip"), Sense::click_and_drag());
    let r = r.on_hover_cursor(CursorIcon::PointingHand);
    let at = |x: f32| ((x - rect.min.x) / rect.width()).clamp(0.0, 1.0) as f64 * dur;
    if let Some(pos) = r.interact_pointer_pos()
        && (r.dragged() || r.clicked() || r.drag_started())
    {
        let t = at(pos.x);
        app.film.scrub = Some(t);
        let due = app
            .film
            .last_seek
            .is_none_or(|l| l.elapsed() > Duration::from_millis(120));
        if due || r.clicked() {
            seek(app, t);
        }
    }
    if (r.drag_stopped() || r.clicked())
        && let Some(t) = app.film.scrub.take()
    {
        seek(app, t);
    }
    if app.film.scrub.is_some() && !r.dragged() && !r.drag_started() && !r.clicked() {
        app.film.scrub = None;
    }
    // Spelhuvud och tider.
    let t = app
        .film
        .scrub
        .or_else(|| app.film.player.as_ref().map(|p| p.time()))
        .unwrap_or(0.0);
    let x = rect.min.x + (t / dur) as f32 * rect.width();
    painter.line_segment(
        [
            Pos2::new(x, rect.min.y - 4.0),
            Pos2::new(x, rect.max.y + 4.0),
        ],
        Stroke::new(2.0, Color32::WHITE),
    );
    if let Some(h) = r.hover_pos() {
        let ht = at(h.x);
        painter.line_segment(
            [Pos2::new(h.x, rect.min.y), Pos2::new(h.x, rect.max.y)],
            Stroke::new(1.0, Color32::from_white_alpha(90)),
        );
        super::label(
            ui.painter(),
            Pos2::new(h.x, rect.min.y - 4.0),
            Align2::CENTER_BOTTOM,
            &fmt_time(ht),
            12.0,
            Color32::WHITE,
        );
    }
}

#[derive(Clone, Copy)]
enum Btn {
    Delete,
    Prev,
    Play,
    Speed,
    Mute,
    Next,
    Done,
}

fn buttons(app: &mut EpoApp, ui: &mut egui::Ui, bar: Rect) {
    let (h, gap) = (32.0, 8.0);
    let p = app.film.player.as_ref();
    let playing = p.is_some_and(|p| p.is_playing());
    let speed = p.map(|p| p.speed()).unwrap_or(1.0);
    let time = match p {
        Some(p) => format!("{} / {}", fmt_time(p.time()), fmt_time(p.duration())),
        None => "–".into(),
    };
    let items: Vec<(Btn, String, Option<Color32>, f32, String)> = vec![
        (
            Btn::Delete,
            "🗑  Delete (D)".into(),
            Some(RED),
            130.0,
            tr!(
                "Flytta videon till delete/ och gå till nästa",
                "Move the video to delete/ and go to the next"
            )
            .into(),
        ),
        (
            Btn::Prev,
            tr!("⬆  Föregående", "⬆  Previous").into(),
            None,
            120.0,
            String::new(),
        ),
        (
            Btn::Play,
            if playing { "⏸".into() } else { "▶".into() },
            None,
            44.0,
            tr!("Spela/paus (mellanslag)", "Play/pause (space)").into(),
        ),
        (
            Btn::Speed,
            format!("{speed}×"),
            None,
            50.0,
            tr!("Hastighet (L)", "Speed (L)").into(),
        ),
        (
            Btn::Mute,
            if app.film.muted {
                "🔇".into()
            } else {
                "🔊".into()
            },
            None,
            40.0,
            tr!("Ljud av/på (M)", "Sound off/on (M)").into(),
        ),
        (
            Btn::Next,
            tr!("⬇  Nästa", "⬇  Next").into(),
            None,
            120.0,
            String::new(),
        ),
        (
            Btn::Done,
            tr!("✔  Färdig (F)", "✔  Done (F)").into(),
            Some(GREEN),
            130.0,
            tr!(
                "Flytta videon till done/ och gå till nästa",
                "Move the video to done/ and go to the next"
            )
            .into(),
        ),
    ];
    let time_w = 110.0;
    let total = items.iter().map(|i| i.3).sum::<f32>() + gap * items.len() as f32 + time_w;
    let y = bar.center().y - h / 2.0;
    let mut x = bar.center().x - total / 2.0;
    let mut clicked = None;
    for (i, (action, text, color, w, tip)) in items.into_iter().enumerate() {
        if i == 3 {
            // Tiden mitt bland knapparna.
            let r = Rect::from_min_size(Pos2::new(x, y), Vec2::new(time_w, h));
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                &time,
                FontId::monospace(14.0),
                Color32::WHITE,
            );
            x += time_w + gap;
        }
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
        x += w + gap;
        let mut b = egui::Button::new(RichText::new(text).size(15.0).color(Color32::WHITE))
            .corner_radius(5);
        b = match color {
            Some(c) => b.fill(c.gamma_multiply(0.35)).stroke(Stroke::new(1.0, c)),
            None => b.fill(Color32::from_gray(32)),
        };
        let mut r = ui.put(rect, b);
        if color.is_some() {
            super::hover_highlight(ui, &r);
        }
        if !tip.is_empty() {
            r = r.on_hover_text(tip);
        }
        if r.clicked() {
            clicked = Some(action);
        }
    }
    match clicked {
        Some(Btn::Delete) => move_current(app, Leave::Delete, Target::Step(1)),
        Some(Btn::Done) => move_current(app, Leave::Done, Target::Step(1)),
        Some(Btn::Prev) => go(app, Target::Step(-1)),
        Some(Btn::Next) => go(app, Target::Step(1)),
        Some(Btn::Play) => toggle_play(app),
        Some(Btn::Speed) => cycle_speed(app),
        Some(Btn::Mute) => toggle_mute(app),
        None => {}
    }
}

fn all_done(app: &EpoApp, ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.3);
        ui.label(RichText::new("🎬").size(48.0));
        ui.label(
            RichText::new(tr!(
                "Inga videor kvar i mappen",
                "No videos left in the folder"
            ))
            .size(20.0)
            .color(Color32::WHITE),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(tr!(
                format!(
                    "✔ {} i done/   ·   🗑 {} i delete/",
                    app.done_count, app.delete_count
                ),
                format!(
                    "✔ {} in done/   ·   🗑 {} in delete/",
                    app.done_count, app.delete_count
                )
            ))
            .color(super::DIM),
        );
    });
}

// ----------------------------------------------------------------------
// Rutnätet

fn grid(app: &mut EpoApp, ui: &mut egui::Ui) {
    let cell = app.cfg.grid_cell.clamp(120.0, 400.0);
    let gap = 6.0;
    let width = ui.available_width();
    let cols = (((width - gap) / (cell + gap)).floor() as usize).max(1);
    let cell = (width - gap) / cols as f32 - gap;
    let h = cell * 0.62 + 20.0;
    let n = app.files().len();
    let rows = n.div_ceil(cols);
    app.film.grid_focus = app.film.grid_focus.min(n.saturating_sub(1));
    let mut open = None;
    let mut visible = Vec::new();
    let scroll_to =
        std::mem::take(&mut app.film.grid_scroll_to_focus).then_some(app.film.grid_focus / cols);
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show_rows(ui, h + gap, rows, |ui, range| {
            for row in range {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h + gap), Sense::hover());
                if scroll_to == Some(row) {
                    ui.scroll_to_rect(rect, None);
                }
                for c in 0..cols {
                    let i = row * cols + c;
                    if i >= n {
                        break;
                    }
                    visible.push(i);
                    let r = Rect::from_min_size(
                        Pos2::new(rect.min.x + gap + c as f32 * (cell + gap), rect.min.y + gap),
                        Vec2::new(cell, h),
                    );
                    if grid_cell(app, ui, r, i) {
                        open = Some(i);
                    }
                }
            }
        });
    // Rullar man förbi fokus: håll det synligt ändå (fokus följer inte musen).
    if scroll_to.is_some() {
        ui.ctx().request_repaint();
    }
    app.film.grid_visible = visible;
    app.film.grid_cols = cols;
    if let Some(i) = open {
        app.film.grid_focus = i;
        app.set_cursor(i);
        app.mode = Mode::Single;
    }
}

/// Ritar en ruta; `true` om den klickades.
fn grid_cell(app: &mut EpoApp, ui: &mut egui::Ui, r: Rect, i: usize) -> bool {
    let e = app.files()[i].clone();
    let info = app.lib.as_ref().unwrap().video_info.get(&e.path).cloned();
    let resp = ui.interact(r, ui.scope_id().with(("vcell", i)), Sense::click());
    let painter = ui.painter_at(r);
    let img = Rect::from_min_size(r.min, Vec2::new(r.width(), r.height() - 20.0));
    painter.rect_filled(img, 3, Color32::from_gray(20));
    let aspect = info
        .as_ref()
        .map(|i| i.width.max(1) as f32 / i.height.max(1) as f32)
        .unwrap_or(16.0 / 9.0);
    if let Some(s) = app.film.strips.get_mut(&e.path) {
        s.last_used = app.frame_no;
        // Hovring skummar igenom videon; annars en bild en bit in.
        let k = match resp.hover_pos() {
            Some(p) => (((p.x - r.min.x) / r.width()) * s.times.len() as f32) as usize,
            None => s.times.len() / 3,
        }
        .min(s.times.len().saturating_sub(1));
        let size = [(aspect * 1000.0) as u32, 1000];
        let dst = super::fit_rect(size, img);
        painter.image(s.tex.id(), dst, strip_uv(s, k, aspect), Color32::WHITE);
        if resp.hovered() {
            let x = r.min.x + r.width() * (k as f32 + 0.5) / s.times.len() as f32;
            painter.line_segment(
                [Pos2::new(x, img.max.y - 4.0), Pos2::new(x, img.max.y)],
                Stroke::new(3.0, GOLD),
            );
        }
    } else {
        painter.text(
            img.center(),
            Align2::CENTER_CENTER,
            "🎬",
            FontId::proportional(22.0),
            super::DIM,
        );
    }
    if let Some(inf) = &info {
        super::label(
            &painter,
            img.max - Vec2::new(6.0, 5.0),
            Align2::RIGHT_BOTTOM,
            &fmt_time(inf.duration),
            12.0,
            Color32::WHITE,
        );
    }
    let name = egui::text::LayoutJob::simple_singleline(
        e.name.clone(),
        FontId::proportional(12.0),
        if i == app.cursor {
            Color32::WHITE
        } else {
            super::DIM
        },
    );
    let galley = ui.fonts_mut(|f| f.layout_job(name));
    painter.galley(
        Pos2::new(r.min.x + 2.0, img.max.y + 3.0),
        galley,
        Color32::WHITE,
    );
    if i == app.film.grid_focus {
        ui.painter().rect_stroke(
            r.expand(2.0),
            4,
            Stroke::new(2.0, BLUE),
            egui::StrokeKind::Outside,
        );
    } else if resp.hovered() {
        painter.rect_stroke(
            r.expand(1.0),
            4,
            Stroke::new(1.0, Color32::from_gray(120)),
            egui::StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

// ----------------------------------------------------------------------
// Att lämna en video

/// Gå till en annan video. Först frågas vart den nuvarande ska (om inte
/// "fråga inte igen" är valt).
pub fn go(app: &mut EpoApp, target: Target) {
    let Some(p) = app.current().map(|e| e.path.clone()) else {
        return;
    };
    if let Target::Step(d) = target {
        app.direction = d.signum();
        let n = app.files().len() as i64;
        let to = app.cursor as i64 + d;
        if to < 0 || to >= n {
            // Inget att gå till; men ⬇ på sista videon får ändå flytta den.
            if d > 0 && app.cfg.video_leave.is_none() {
                open_prompt(app, p, target);
            } else if d > 0
                && let Some(l) = app.cfg.video_leave
                && l != Leave::Keep
            {
                move_current(app, l, target);
            }
            return;
        }
    }
    match app.cfg.video_leave {
        Some(l) => apply(app, l, target),
        None => open_prompt(app, p, target),
    }
}

fn open_prompt(app: &mut EpoApp, path: PathBuf, target: Target) {
    if let Some(p) = &mut app.film.player {
        p.set_playing(false);
    }
    // Har man tagit bitar ur videon är man nog klar med den.
    let used = app.film.boards.uses(&app.rel_path(&path));
    app.film.prompt = Some(LeavePrompt {
        path,
        target,
        default: if used { Leave::Done } else { Leave::Keep },
        remember: false,
    });
}

fn apply(app: &mut EpoApp, leave: Leave, target: Target) {
    match leave {
        Leave::Keep => match target {
            Target::Step(d) => app.navigate(d),
            Target::Index(i) => app.set_cursor(i),
        },
        l => move_current(app, l, target),
    }
}

/// Flytta aktuell video till done/ eller delete/ och gå vidare.
pub fn move_current(app: &mut EpoApp, leave: Leave, target: Target) {
    let Some(p) = app.current().map(|e| e.path.clone()) else {
        return;
    };
    let dest = match leave {
        Leave::Done => Dest::Done,
        Leave::Delete => Dest::Delete,
        Leave::Keep => return apply(app, leave, target),
    };
    app.film.release(&p);
    let before = app.cursor;
    if app.sort_paths(vec![p], dest) == 0 {
        return;
    }
    // Videon är borta ur listan: index efter den har flyttats ett steg.
    let to = match target {
        Target::Step(d) if d > 0 => before as i64 + d - 1,
        Target::Step(d) => before as i64 + d,
        Target::Index(i) if i > before => i as i64 - 1,
        Target::Index(i) => i as i64,
    };
    app.set_cursor(to.max(0) as usize);
    let name = app.dest_name(dest);
    app.notify(tr!(
        format!("Flyttad till {name}/"),
        format!("Moved to {name}/")
    ));
}

fn prompt_window(app: &mut EpoApp, ctx: &egui::Context) {
    let Some(mut pr) = app.film.prompt.clone() else {
        return;
    };
    let name = pr
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut choice = None;
    egui::Modal::new(egui::Id::unique("leave")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.heading(tr!(
            format!("Vart ska {name}?"),
            format!("Where should {name} go?")
        ));
        ui.add_space(8.0);
        let big = |ui: &mut egui::Ui, text: String, c: Option<Color32>, default: bool| {
            let mut b = egui::Button::new(RichText::new(text).size(15.0).color(Color32::WHITE))
                .min_size(Vec2::new(360.0, 32.0));
            if let Some(c) = c {
                b = b.fill(c.gamma_multiply(0.35)).stroke(Stroke::new(1.0, c));
            }
            if default {
                b = b.stroke(Stroke::new(2.0, Color32::WHITE));
            }
            let r = ui.add(b);
            if c.is_some() {
                super::hover_highlight(ui, &r);
            }
            r.clicked()
        };
        if big(
            ui,
            tr!("✔  Färdig  ➡  done/   (F)", "✔  Done  ➡  done/   (F)").into(),
            Some(GREEN),
            pr.default == Leave::Done,
        ) {
            choice = Some(Leave::Done);
        }
        if big(
            ui,
            tr!("🗑  Delete  ➡  delete/   (D)", "🗑  Delete  ➡  delete/   (D)").into(),
            Some(RED),
            pr.default == Leave::Delete,
        ) {
            choice = Some(Leave::Delete);
        }
        if big(
            ui,
            tr!(
                "↩  Behåll i arbetsmappen   (B)",
                "↩  Keep in the working folder   (B)"
            )
            .into(),
            None,
            pr.default == Leave::Keep,
        ) {
            choice = Some(Leave::Keep);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut pr.remember,
                tr!(
                    "Fråga inte igen, gör alltid så här",
                    "Don't ask again, always do this"
                ),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr!("Avbryt (Esc)", "Cancel (Esc)")).clicked() {
                    app.film.prompt = None;
                }
            });
        });
        ui.label(
            RichText::new(tr!(
                "Enter = markerat val. Ändras i ⚙ Inställningar.",
                "Enter = highlighted choice. Change it in ⚙ Settings."
            ))
            .small()
            .color(super::DIM),
        );
    });
    if app.film.prompt.is_none() {
        return;
    }
    app.film.prompt = Some(pr.clone());
    if let Some(c) = choice {
        answer(app, c);
    }
}

fn answer(app: &mut EpoApp, leave: Leave) {
    let Some(pr) = app.film.prompt.take() else {
        return;
    };
    if pr.remember {
        app.cfg.video_leave = Some(leave);
        app.cfg.save();
    }
    if app.current().map(|e| &e.path) != Some(&pr.path) {
        return;
    }
    let n = app.files().len() as i64;
    let at_end = matches!(pr.target, Target::Step(d) if app.cursor as i64 + d >= n);
    if at_end && leave == Leave::Keep {
        return;
    }
    apply(app, leave, pr.target);
}

// ----------------------------------------------------------------------
// Uppspelning

fn toggle_play(app: &mut EpoApp) {
    if let Some(p) = &mut app.film.player {
        let on = !p.is_playing();
        p.set_playing(on);
    }
}

fn seek(app: &mut EpoApp, t: f64) {
    if let Some(p) = &mut app.film.player {
        p.seek(t);
        app.film.last_seek = Some(Instant::now());
    }
}

fn seek_by(app: &mut EpoApp, d: f64) {
    if let Some(p) = &app.film.player {
        let t = p.time() + d;
        seek(app, t);
    }
}

fn cycle_speed(app: &mut EpoApp) {
    if let Some(p) = &mut app.film.player {
        let s = match p.speed() {
            s if s < 1.25 => 1.5,
            s if s < 1.75 => 2.0,
            _ => 1.0,
        };
        p.set_speed(s);
    }
}

fn toggle_mute(app: &mut EpoApp) {
    app.film.muted = !app.film.muted;
    player::set_volume(if app.film.muted { 0.0 } else { 1.0 });
}

pub fn keys(app: &mut EpoApp, _ctx: &egui::Context, key: Key, m: Modifiers, repeat: bool) {
    if app.film.prompt.is_some() {
        let def = app.film.prompt.as_ref().map(|p| p.default).unwrap();
        match key {
            Key::F if !repeat => answer(app, Leave::Done),
            Key::D | Key::Delete if !repeat => answer(app, Leave::Delete),
            Key::B if !repeat => answer(app, Leave::Keep),
            Key::Enter if !repeat => answer(app, def),
            Key::Escape => app.film.prompt = None,
            _ => {}
        }
        return;
    }
    if app.ffmpeg.is_none() {
        return;
    }
    if app.mode == Mode::Grid {
        return grid_keys(app, key, repeat);
    }
    match key {
        Key::Space | Key::K if !repeat => toggle_play(app),
        Key::J => seek_by(app, -5.0),
        Key::L if !repeat => cycle_speed(app),
        Key::M if !repeat => toggle_mute(app),
        Key::ArrowLeft if m.shift => {
            if let Some(p) = &mut app.film.player {
                p.set_playing(false);
            }
            seek_by(app, -1.0 / player::FPS);
        }
        Key::ArrowRight if m.shift => {
            if let Some(p) = &mut app.film.player {
                p.set_playing(false);
            }
            seek_by(app, 1.0 / player::FPS);
        }
        Key::ArrowLeft => seek_by(app, -1.0),
        Key::ArrowRight => seek_by(app, 1.0),
        Key::ArrowDown | Key::PageDown if !repeat => go(app, Target::Step(1)),
        Key::ArrowUp | Key::PageUp if !repeat => go(app, Target::Step(-1)),
        Key::Home if !repeat => go(app, Target::Index(0)),
        Key::End if !repeat => go(app, Target::Index(app.files().len().saturating_sub(1))),
        Key::F if !repeat => move_current(app, Leave::Done, Target::Step(1)),
        Key::D if !repeat => move_current(app, Leave::Delete, Target::Step(1)),
        Key::Delete if !repeat => {
            super::boards::remove_selected(app);
        }
        Key::I if !repeat => super::boards::set_mark(app, true),
        Key::O if !repeat => super::boards::set_mark(app, false),
        Key::Enter if !repeat => super::boards::add_to_last(app),
        Key::T if !repeat => super::boards::title_selected(app),
        Key::Escape => {
            super::boards::clear_marks(app);
        }
        k if !repeat && super::digit(k).is_some() => {
            super::boards::add_selection(app, super::digit(k).unwrap());
        }
        Key::G if !repeat => {
            app.film.grid_focus = app.cursor;
            app.film.grid_scroll_to_focus = true;
            if let Some(p) = &mut app.film.player {
                p.set_playing(false);
            }
            app.mode = Mode::Grid;
        }
        _ => {}
    }
}

fn grid_keys(app: &mut EpoApp, key: Key, repeat: bool) {
    let n = app.files().len();
    if n == 0 {
        return;
    }
    let cols = app.film.grid_cols.max(1);
    let f = app.film.grid_focus as i64;
    let to = match key {
        Key::ArrowRight => f + 1,
        Key::ArrowLeft => f - 1,
        Key::ArrowDown => f + cols as i64,
        Key::ArrowUp => f - cols as i64,
        Key::Home => 0,
        Key::End => n as i64 - 1,
        Key::Enter | Key::Space if !repeat => {
            app.set_cursor(app.film.grid_focus);
            app.mode = Mode::Single;
            return;
        }
        Key::G | Key::Escape if !repeat => {
            app.mode = Mode::Single;
            return;
        }
        _ => return,
    };
    app.film.grid_focus = to.clamp(0, n as i64 - 1) as usize;
    app.film.grid_scroll_to_focus = true;
}

/// Toppfältet i filmläget: position och hur många som flyttats.
pub fn progress(app: &EpoApp, ui: &mut egui::Ui) {
    let n = app.files().len();
    let pos = if n == 0 { 0 } else { app.cursor + 1 };
    let frac = if n == 0 { 1.0 } else { pos as f32 / n as f32 };
    ui.add(
        egui::ProgressBar::new(frac)
            .desired_width(170.0)
            .fill(BLUE.gamma_multiply(0.6))
            .text(format!("🎬 {pos} / {n}")),
    );
    ui.label(
        RichText::new(format!("✔ {}  ·  🗑 {}", app.done_count, app.delete_count)).color(super::DIM),
    )
    .on_hover_text(tr!(
        "Videor i done/ och delete/",
        "Videos in done/ and delete/"
    ));
}
