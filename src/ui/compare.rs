//! Jämförelseläget: senast sparade bild (vänster) bredvid aktuell (höger).
//! Klick eller ←/→ väljer vilken som sparas; den andra hamnar i delete.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::app::{EpoApp, GREEN, Mode, Pick};
use crate::loader::Kind;
use crate::ui::{DIM, caption, fit_rect, label, uv};

pub fn show(app: &mut EpoApp, ui: &mut egui::Ui) {
    let full = ui.available_rect_before_wrap();
    let (Some(old), Some(cur)) = (
        app.last_saved.clone(),
        app.current().map(|e| e.path.clone()),
    ) else {
        // Inget att jämföra med (eller mappen är tom): tillbaka till enbildsläget.
        app.mode = Mode::Single;
        return super::single::show(app, ui);
    };

    let gap = 10.0;
    let half = (full.width() - gap * 3.0) / 2.0;
    let top = full.top() + 34.0;
    let bottom = full.bottom() - 56.0;
    let lrect = Rect::from_min_max(
        Pos2::new(full.left() + gap, top),
        Pos2::new(full.left() + gap + half, bottom),
    );
    let rrect = Rect::from_min_max(
        Pos2::new(lrect.right() + gap, top),
        Pos2::new(full.right() - gap, bottom),
    );

    let lresp = ui.interact(lrect, ui.scope_id().with("cmp_l"), Sense::click());
    let rresp = ui.interact(rrect, ui.scope_id().with("cmp_r"), Sense::click());
    let painter = ui.painter_at(full);

    side(
        app,
        &painter,
        lrect,
        &old,
        tr!("SENAST SPARAD   ⬅ behåll denna", "LAST SAVED   ⬅ keep this"),
        lresp.hovered(),
    );
    side(
        app,
        &painter,
        rrect,
        &cur,
        tr!("AKTUELL   ➡ behåll denna", "CURRENT   ➡ keep this"),
        rresp.hovered(),
    );

    label(
        &painter,
        Pos2::new(full.center().x, full.bottom() - 8.0),
        Align2::CENTER_BOTTOM,
        tr!(
            "Klick / ⬅ ➡: spara den valda, den andra går till delete   ·   B: spara båda   ·   ⬆⬇ bläddra   ·   C / Esc: tillbaka",
            "Click / ⬅ ➡: save the chosen one, the other goes to delete   ·   B: save both   ·   ⬆⬇ browse   ·   C / Esc: back"
        ),
        13.0,
        DIM,
    );

    if lresp.clicked() {
        app.compare_pick(Pick::Left);
    } else if rresp.clicked() {
        app.compare_pick(Pick::Right);
    }
}

fn side(
    app: &EpoApp,
    painter: &egui::Painter,
    area: Rect,
    path: &std::path::Path,
    title: &str,
    hover: bool,
) {
    let img_area = area.shrink(4.0);
    let size = app.orig_size(path);
    let tex = app
        .tex(path, Kind::Screen)
        .or_else(|| app.tex(path, Kind::Thumb));
    let mut img_rect = img_area;
    match tex {
        Some(t) => {
            img_rect = fit_rect(
                size.unwrap_or([t.size[0] as u32, t.size[1] as u32]),
                img_area,
            );
            painter.image(t.handle.id(), img_rect, uv(), Color32::WHITE);
        }
        None => {
            painter.text(
                img_area.center(),
                Align2::CENTER_CENTER,
                "…",
                FontId::proportional(18.0),
                DIM,
            );
        }
    }
    if hover {
        painter.rect_stroke(img_rect, 2, Stroke::new(3.0, GREEN), StrokeKind::Outside);
    }
    label(
        painter,
        Pos2::new(area.center().x, area.top() - 8.0),
        Align2::CENTER_BOTTOM,
        title,
        14.0,
        if hover { GREEN } else { Color32::WHITE },
    );
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut text = caption(&name, size);
    if let Some(x) = app.exif.get(path) {
        let extra: Vec<&str> = [&x.date, &x.exposure, &x.aperture, &x.iso]
            .iter()
            .filter_map(|v| v.as_deref())
            .collect();
        if !extra.is_empty() {
            text += &format!("   {}", extra.join(" · "));
        }
    }
    label(
        painter,
        Pos2::new(area.center().x, area.bottom() + 8.0),
        Align2::CENTER_TOP,
        &text,
        15.0,
        Color32::WHITE,
    );
    let _ = Vec2::ZERO;
}
