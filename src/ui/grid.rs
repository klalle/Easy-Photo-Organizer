//! Rutnätsläget: många miniatyrer, flermarkering och sortering i klump.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::app::{BLUE, Dest, EpoApp};
use crate::loader::Kind;
use crate::ui::{DIM, fit_rect, uv};

/// Cellens storlek i punkter.
pub const CELL: f32 = 190.0;
const LABEL_H: f32 = 18.0;
const GAP: f32 = 6.0;

pub fn select_range(app: &mut EpoApp, a: usize, b: usize) {
    let (lo, hi) = (a.min(b), a.max(b));
    let paths: Vec<_> = app.files()[lo..=hi.min(app.files().len() - 1)]
        .iter()
        .map(|e| e.path.clone())
        .collect();
    app.grid.selected.extend(paths);
}

/// Sortera markerade bilder, eller den fokuserade om inget är markerat.
pub fn sort_selection(app: &mut EpoApp, dest: Dest) {
    let files = app.files();
    let paths: Vec<_> = if app.grid.selected.is_empty() {
        files
            .get(app.grid.focus)
            .map(|e| vec![e.path.clone()])
            .unwrap_or_default()
    } else {
        files
            .iter()
            .filter(|e| app.grid.selected.contains(&e.path))
            .map(|e| e.path.clone())
            .collect()
    };
    let first = paths
        .first()
        .and_then(|p| files.iter().position(|e| &e.path == p));
    let n = app.sort_paths(paths, dest);
    if n > 0 {
        app.grid.selected.clear();
        let len = app.files().len();
        app.grid.focus = first.unwrap_or(app.grid.focus).min(len.saturating_sub(1));
        app.grid.anchor = app.grid.focus;
        let name = app.dest_name(dest);
        app.notify(format!("{n} bilder ➡ {name}/"));
    }
}

pub fn show(app: &mut EpoApp, ui: &mut egui::Ui) {
    let n = app.files().len();
    if n == 0 {
        let r = ui.available_rect_before_wrap();
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            "Inga bilder kvar",
            FontId::proportional(20.0),
            DIM,
        );
        return;
    }
    let width = ui.available_width() - 12.0;
    let cols = (((width + GAP) / (CELL + GAP)).floor() as usize).max(1);
    app.grid.cols = cols;
    let rows = n.div_ceil(cols);
    let row_h = CELL + LABEL_H;
    let view_h = ui.available_height();

    let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
    if app.grid.scroll_to_focus {
        app.grid.scroll_to_focus = false;
        let frow = app.grid.focus / cols;
        let vis_rows = (app.grid.visible.start / cols)..(app.grid.visible.end.div_ceil(cols));
        // Scrolla bara om fokus hamnat utanför det synliga (eller nästan).
        if frow <= vis_rows.start || frow + 1 >= vis_rows.end {
            let y = frow as f32 * (row_h + GAP) - (view_h - row_h) / 2.0;
            area = area.vertical_scroll_offset(y.max(0.0));
        }
    }

    let mut clicked: Option<(usize, bool)> = None;
    let header = format!(
        "{} markerade  ·  S/D/1–9 sorterar  ·  Shift/Ctrl-klick, Space, Ctrl+A  ·  Enter öppnar  ·  G tillbaka",
        app.grid.selected.len()
    );
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(egui::RichText::new(header).color(DIM));
    });

    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
    area.show_rows(ui, row_h, rows, |ui, range| {
        app.grid.visible = (range.start * cols)..(range.end * cols).min(n);
        for row in range {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                for c in 0..cols {
                    let i = row * cols + c;
                    if i >= n {
                        break;
                    }
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(CELL, row_h), Sense::click());
                    if ui.is_rect_visible(rect) {
                        cell(app, ui.painter(), rect, i);
                    }
                    if resp.double_clicked() {
                        clicked = Some((i, true));
                    } else if resp.clicked() {
                        clicked = Some((i, false));
                    }
                }
            });
        }
    });

    if let Some((i, double)) = clicked {
        if double {
            return super::leave_grid(app, Some(i));
        }
        let m = ui.input(|i| i.modifiers);
        let p = app.files()[i].path.clone();
        if m.shift {
            select_range(app, app.grid.anchor, i);
        } else if m.command {
            if !app.grid.selected.remove(&p) {
                app.grid.selected.insert(p);
            }
            app.grid.anchor = i;
        } else {
            app.grid.selected.clear();
            app.grid.selected.insert(p);
            app.grid.anchor = i;
        }
        app.grid.focus = i;
    }
}

fn cell(app: &EpoApp, painter: &egui::Painter, rect: Rect, i: usize) {
    let e = &app.files()[i];
    let img_box = Rect::from_min_size(rect.min, Vec2::splat(CELL));
    painter.rect_filled(img_box, 4, Color32::from_gray(18));
    let tex = app
        .tex(&e.path, Kind::Thumb)
        .or_else(|| app.tex(&e.path, Kind::Screen));
    match tex {
        Some(t) => {
            let r = fit_rect([t.size[0] as u32, t.size[1] as u32], img_box.shrink(4.0));
            painter.image(t.handle.id(), r, uv(), Color32::WHITE);
        }
        None => {
            let s = if app.errors.contains_key(&e.path) {
                "⚠"
            } else if e.cloud {
                "☁"
            } else {
                "…"
            };
            painter.text(
                img_box.center(),
                Align2::CENTER_CENTER,
                s,
                FontId::proportional(20.0),
                DIM,
            );
        }
    }
    let selected = app.grid.selected.contains(&e.path);
    if selected {
        painter.rect_filled(img_box, 4, BLUE.gamma_multiply(0.25));
        painter.rect_stroke(img_box, 4, Stroke::new(3.0, BLUE), StrokeKind::Inside);
    }
    if i == app.grid.focus {
        painter.rect_stroke(
            img_box,
            4,
            Stroke::new(2.0, Color32::WHITE),
            StrokeKind::Outside,
        );
    }
    let name = painter.layout(
        e.name.clone(),
        FontId::proportional(11.0),
        if selected { Color32::WHITE } else { DIM },
        CELL,
    );
    let name_rect = Rect::from_min_size(
        img_box.left_bottom() + Vec2::new(2.0, 2.0),
        Vec2::new(CELL - 4.0, LABEL_H),
    );
    painter
        .with_clip_rect(name_rect)
        .galley(name_rect.min, name, Color32::WHITE);
}
