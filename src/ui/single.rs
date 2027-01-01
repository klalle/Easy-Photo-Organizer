//! Enbildsläget: stor bild i mitten, senast raderade nere till vänster och
//! senast sparade nere till höger.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::app::{Dest, EpoApp, GOLD, GREEN, RED};
use crate::loader::Kind;
use crate::ui::{DIM, caption, fit_rect, info, label, uv};

const CAPTION_H: f32 = 30.0;
/// Knappraden längst ner.
const BUTTONS_H: f32 = 40.0;

/// Växla mellan anpassad storlek och 100 % (en bildpixel = en skärmpixel).
pub fn toggle_100(app: &mut EpoApp) {
    let Some(e) = app.current() else { return };
    let Some([w, _]) = app.orig_size(&e.path) else {
        return;
    };
    if app.view.fit_width_px <= 0.0 {
        return;
    }
    let z100 = w as f32 / app.view.fit_width_px;
    if (app.view.zoom - 1.0).abs() < 0.01 && z100 > 1.01 {
        app.view.zoom = z100;
    } else {
        app.view.zoom = 1.0;
        app.view.pan = Vec2::ZERO;
    }
}

pub fn show(app: &mut EpoApp, ui: &mut egui::Ui) {
    let full = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(full, Sense::click_and_drag());
    let painter = ui.painter_at(full);
    let ppp = ui.ctx().pixels_per_point();

    let Some(entry) = app.current().cloned() else {
        done_screen(app, &painter, full);
        return;
    };
    let img_area = Rect::from_min_max(
        full.min + Vec2::splat(6.0),
        full.max - Vec2::new(6.0, CAPTION_H + BUTTONS_H + 4.0),
    );

    // --- zoom och panorering
    let size = app
        .orig_size(&entry.path)
        .or_else(|| app.best_tex(&entry.path, true).map(|t| t.orig));
    if let Some(size) = size {
        let fit = fit_rect(size, img_area);
        app.view.fit_width_px = fit.width() * ppp;
        if resp.hovered() {
            let (scroll, pinch, pointer) = ui.input(|i| {
                (
                    i.smooth_scroll_delta.y,
                    i.zoom_delta(),
                    i.pointer.hover_pos(),
                )
            });
            let factor = pinch * 1.0015f32.powf(scroll);
            if (factor - 1.0).abs() > 1e-4 {
                let old = app.view.zoom;
                let new = (old * factor).clamp(1.0, 64.0);
                // Zooma runt muspekaren.
                if let Some(p) = pointer {
                    let rel = p - img_area.center();
                    app.view.pan = rel - (rel - app.view.pan) * (new / old);
                }
                app.view.zoom = new;
            }
        }
        if resp.dragged() && app.view.zoom > 1.0 {
            app.view.pan += resp.drag_delta();
        }
        if resp.double_clicked() {
            toggle_100(app);
        }
        if app.view.zoom <= 1.0 {
            app.view.pan = Vec2::ZERO;
        }
    }

    // --- huvudbilden
    let mut img_rect = img_area;
    let tex = app.best_tex(&entry.path, true);
    match (tex, size) {
        (Some(t), Some(size)) => {
            let fit = fit_rect(size, img_area);
            let rect =
                Rect::from_center_size(fit.center() + app.view.pan, fit.size() * app.view.zoom);
            // Begränsa panoreringen så att bilden inte kan dras bort helt.
            img_rect = rect;
            painter
                .with_clip_rect(img_area)
                .image(t.handle.id(), rect, uv(), Color32::WHITE);
            // Visas bilden större än skärmversionen behövs full upplösning (och den
            // ska behållas så länge vi är inzoomade, även när den redan visas).
            if app.view.zoom > 1.01
                && rect.width() * ppp > app.view.fit_width_px * 1.05
                && (size[0] as f32) > app.view.fit_width_px * 1.05
            {
                app.want_full = Some(entry.path.clone());
            }
        }
        _ => {
            let msg = match app.errors.get(&entry.path) {
                Some(e) => tr!(
                    format!("Kunde inte läsa bilden:\n{e}"),
                    format!("Could not read the image:\n{e}")
                ),
                None if entry.cloud => tr!(
                    "☁ Laddas ner från molnet …",
                    "☁ Downloading from the cloud …"
                )
                .to_string(),
                None => "…".to_string(),
            };
            painter.text(
                img_area.center(),
                Align2::CENTER_CENTER,
                msg,
                egui::FontId::proportional(18.0),
                DIM,
            );
        }
    }

    // --- bildtext under bilden
    let n = app.files().len();
    let mut text = caption(&entry.name, app.orig_size(&entry.path));
    if app.album.enabled {
        let inside: Vec<&str> = (0..crate::config::ALBUM_SLOTS)
            .filter(|&i| app.in_album(&entry.name, i))
            .filter_map(|i| app.album.name(i))
            .collect();
        if !inside.is_empty() {
            text += &format!("   ✔ {}", inside.join(", "));
        }
    }
    let cap_y = (img_rect.bottom().min(img_area.bottom()) + 6.0)
        .min(full.bottom() - CAPTION_H - BUTTONS_H + 4.0);
    let cap_pos = Pos2::new(full.center().x, cap_y);
    label(
        &painter,
        cap_pos,
        Align2::CENTER_TOP,
        &text,
        17.0,
        Color32::WHITE,
    );
    text = format!("{} / {n}", app.cursor + 1);
    if app.view.zoom > 1.01 {
        let pct =
            app.view.zoom * app.view.fit_width_px / size.map(|s| s[0]).unwrap_or(1) as f32 * 100.0;
        text += &format!("   ·   {pct:.0} %");
    }
    label(
        &painter,
        Pos2::new(full.left() + 10.0, full.top() + 8.0),
        Align2::LEFT_TOP,
        &text,
        13.0,
        DIM,
    );

    // --- hörnminiatyrer
    if app.cfg.show_corners && app.album.enabled {
        let w = full.width() * app.cfg.corner_size;
        let h = full.height() * app.cfg.corner_size * 1.2;
        let right = Rect::from_min_size(
            Pos2::new(full.right() - w - 10.0, full.bottom() - h - 10.0),
            Vec2::new(w, h),
        );
        let title = format!(
            "📚 {} ➡  ({})",
            app.dest_name(Dest::Save),
            app.album_count(app.album.active)
        );
        corner(
            app,
            &painter,
            right,
            app.last_copied.as_deref(),
            &title,
            GOLD,
            Align2::RIGHT_BOTTOM,
        );
    } else if app.cfg.show_corners {
        let w = full.width() * app.cfg.corner_size;
        let h = full.height() * app.cfg.corner_size * 1.2;
        let left = Rect::from_min_size(
            Pos2::new(full.left() + 10.0, full.bottom() - h - 10.0),
            Vec2::new(w, h),
        );
        let right = Rect::from_min_size(
            Pos2::new(full.right() - w - 10.0, full.bottom() - h - 10.0),
            Vec2::new(w, h),
        );
        corner(
            app,
            &painter,
            left,
            app.last_deleted.as_deref(),
            &format!("⬅ DELETE  ({})", app.delete_count),
            RED,
            Align2::LEFT_BOTTOM,
        );
        corner(
            app,
            &painter,
            right,
            app.last_saved.as_deref(),
            &format!("SAVE ➡  ({})", app.save_count),
            GREEN,
            Align2::RIGHT_BOTTOM,
        );
    }

    if app.cfg.show_info {
        info::show(app, &painter, full);
    }
    if app.album.enabled {
        crate::ui::album::list(app, ui, full);
    }

    let copy = app.album.enabled.then(|| {
        let name = app.dest_name(Dest::Save);
        if app.in_album(&entry.name, app.album.active) {
            tr!(format!("✔  Finns i {name}"), format!("✔  In {name}"))
        } else {
            tr!(
                format!("Kopiera till {name}  ➡"),
                format!("Copy to {name}  ➡")
            )
        }
    });
    if let Some(action) = buttons(ui, full, copy) {
        match action {
            Btn::Delete => app.sort_current(Dest::Delete),
            Btn::Prev => app.navigate(-1),
            Btn::Next => app.navigate(1),
            Btn::Save => app.sort_current(Dest::Save),
        }
    }
}

enum Btn {
    Delete,
    Prev,
    Next,
    Save,
}

/// Knappraden centrerat längst ner: samma sak som ⬅ ⬆ ⬇ ➡. I albumläget
/// (`copy` = text på kopieringsknappen) finns ingen Delete-knapp.
fn buttons(ui: &mut egui::Ui, full: Rect, copy: Option<String>) -> Option<Btn> {
    let (w, h, gap) = (128.0, 32.0, 8.0);
    let mut items: Vec<(Btn, String, Option<Color32>, f32)> = Vec::new();
    if copy.is_none() {
        items.push((Btn::Delete, "⬅  Delete".into(), Some(RED), w));
    }
    items.push((
        Btn::Prev,
        tr!("⬆  Föregående", "⬆  Previous").into(),
        None,
        w,
    ));
    items.push((Btn::Next, tr!("⬇  Nästa", "⬇  Next").into(), None, w));
    match copy {
        Some(text) => items.push((Btn::Save, text, Some(GOLD), 240.0)),
        None => items.push((Btn::Save, "Save  ➡".into(), Some(GREEN), w)),
    }
    let total = items.iter().map(|i| i.3).sum::<f32>() + gap * (items.len() - 1) as f32;
    let y = full.bottom() - BUTTONS_H + (BUTTONS_H - h) / 2.0 - 2.0;
    let mut x = full.center().x - total / 2.0;
    let mut clicked = None;
    for (action, text, color, w) in items {
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h));
        x += w + gap;
        let mut b = egui::Button::new(egui::RichText::new(text).size(15.0).color(Color32::WHITE))
            .corner_radius(5);
        b = match color {
            Some(c) => b.fill(c.gamma_multiply(0.35)).stroke(Stroke::new(1.0, c)),
            None => b.fill(Color32::from_gray(32)),
        };
        let r = ui.put(rect, b);
        if color.is_some() {
            crate::ui::hover_highlight(ui, &r);
        }
        if r.clicked() {
            clicked = Some(action);
        }
    }
    clicked
}

fn corner(
    app: &EpoApp,
    painter: &egui::Painter,
    bx: Rect,
    path: Option<&std::path::Path>,
    title: &str,
    color: Color32,
    anchor: Align2,
) {
    let Some(path) = path else { return };
    let tex = app
        .tex(path, Kind::Screen)
        .or_else(|| app.tex(path, Kind::Thumb));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // Miniatyren hålls mot sitt hörn.
    let rect = match tex {
        Some(t) => {
            let r = fit_rect([t.size[0] as u32, t.size[1] as u32], bx);
            let r = anchor.anchor_size(anchor.pos_in_rect(&bx), r.size());
            painter.image(t.handle.id(), r, uv(), Color32::WHITE);
            r
        }
        None => {
            let r = anchor.anchor_size(
                anchor.pos_in_rect(&bx),
                Vec2::new(bx.width() * 0.6, bx.height() * 0.5),
            );
            painter.rect_filled(r, 4, Color32::from_gray(20));
            r
        }
    };
    painter.rect_stroke(rect, 3, Stroke::new(2.0, color), StrokeKind::Outside);
    let top = label(
        painter,
        rect.left_top() + Vec2::new(6.0, 6.0),
        Align2::LEFT_TOP,
        title,
        13.0,
        color,
    );
    let _ = top;
    label(
        painter,
        rect.center_bottom() - Vec2::new(0.0, 6.0),
        Align2::CENTER_BOTTOM,
        &name,
        11.0,
        Color32::from_gray(210),
    );
}

fn done_screen(app: &EpoApp, painter: &egui::Painter, area: Rect) {
    let c = area.center();
    painter.text(
        c - Vec2::new(0.0, 20.0),
        Align2::CENTER_CENTER,
        tr!(
            "✔ Klart! Alla bilder i mappen är sorterade.",
            "✔ Done! All images in the folder are sorted."
        ),
        egui::FontId::proportional(24.0),
        GREEN,
    );
    painter.text(
        c + Vec2::new(0.0, 16.0),
        Align2::CENTER_CENTER,
        {
            let n = app.stats.session_sorted;
            tr!(
                format!("{n} sorterade den här sessionen  ·  Ctrl+Z ångrar  ·  välj en ny mapp uppe till vänster"),
                format!("{n} sorted this session  ·  Ctrl+Z undoes  ·  choose a new folder top left")
            )
        },
        egui::FontId::proportional(14.0),
        DIM,
    );
}
