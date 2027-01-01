//! EXIF-inforutan uppe till höger.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Vec2};

use crate::app::EpoApp;

fn human_size(b: u64) -> String {
    if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / (1 << 20) as f64)
    } else {
        format!("{:.0} kB", b as f64 / 1024.0)
    }
}

pub fn show(app: &EpoApp, painter: &egui::Painter, area: Rect) {
    let Some(e) = app.current() else { return };
    let mut rows: Vec<(&str, String)> =
        vec![("Fil", e.name.clone()), ("Storlek", human_size(e.size))];
    if let Some([w, h]) = app.orig_size(&e.path) {
        rows.push((
            "Upplösning",
            format!("{w} × {h}  ({:.1} MP)", (w * h) as f64 / 1e6),
        ));
    }
    match app.exif.get(&e.path) {
        Some(x) if !x.is_empty() => {
            let fields = [
                ("Datum", &x.date),
                ("Kamera", &x.camera),
                ("Objektiv", &x.lens),
                ("Brännvidd", &x.focal),
                ("Bländare", &x.aperture),
                ("Slutartid", &x.exposure),
                ("ISO", &x.iso),
            ];
            rows.extend(
                fields
                    .into_iter()
                    .filter_map(|(k, v)| v.clone().map(|v| (k, v))),
            );
        }
        Some(_) => rows.push(("EXIF", "saknas".into())),
        None => rows.push(("EXIF", "…".into())),
    }
    if e.cloud {
        rows.push(("Moln", "online-only (laddas ner)".into()));
    }

    let font = FontId::proportional(13.0);
    let key_w = 78.0;
    let galleys: Vec<_> = rows
        .iter()
        .map(|(k, v)| {
            (
                painter.layout_no_wrap(k.to_string(), font.clone(), Color32::from_gray(140)),
                painter.layout_no_wrap(v.clone(), font.clone(), Color32::WHITE),
            )
        })
        .collect();
    let line_h = 18.0;
    let w = key_w + galleys.iter().map(|(_, v)| v.size().x).fold(0.0, f32::max);
    let h = line_h * galleys.len() as f32;
    let pad = 10.0;
    let min = Pos2::new(area.right() - w - pad * 2.0 - 10.0, area.top() + 10.0);
    let rect = Rect::from_min_size(min, Vec2::new(w + pad * 2.0, h + pad * 2.0 - 4.0));
    painter.rect_filled(rect, 6, Color32::from_black_alpha(180));
    for (i, (k, v)) in galleys.into_iter().enumerate() {
        let y = rect.top() + pad + i as f32 * line_h;
        painter.galley(Pos2::new(rect.left() + pad, y), k, Color32::WHITE);
        painter.galley(Pos2::new(rect.left() + pad + key_w, y), v, Color32::WHITE);
    }
}
