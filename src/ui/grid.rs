//! Rutnätsläget: många miniatyrer, flermarkering och sortering i klump.
//! Miniatyrernas storlek ändras med reglaget, +/− eller Ctrl+scroll.

use eframe::egui::{
    self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

use crate::app::{BLUE, Dest, EpoApp, GOLD, GREEN, RED};
use crate::config::{GRID_CELL_MAX, GRID_CELL_MIN};
use crate::loader::Kind;
use crate::ui::{DIM, fit_rect, uv};

const LABEL_H: f32 = 18.0;
const GAP: f32 = 6.0;

pub fn select_range(app: &mut EpoApp, a: usize, b: usize) {
    let (lo, hi) = (a.min(b), a.max(b));
    let hi = hi.min(app.files().len().saturating_sub(1));
    let paths: Vec<_> = app.files()[lo..=hi]
        .iter()
        .map(|e| e.path.clone())
        .collect();
    app.grid.selected.extend(paths);
}

pub fn resize_cells(app: &mut EpoApp, factor: f32) {
    app.cfg.grid_cell = (app.cfg.grid_cell * factor).clamp(GRID_CELL_MIN, GRID_CELL_MAX);
    app.grid.scroll_to_focus = true;
    app.cfg.save();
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
        app.notify(tr!(
            format!("{n} bilder ➡ {name}/"),
            format!("{n} images ➡ {name}/")
        ));
    }
}

enum Tool {
    Sort(Dest),
    All,
    None,
    /// Byt aktivt album (albumläget).
    Album(usize),
}

fn toolbar(app: &mut EpoApp, ui: &mut egui::Ui) -> Option<Tool> {
    let mut action = None;
    let sel = app.grid.selected.len();
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let label = if sel == 0 {
            tr!("Inget markerat".to_string(), "Nothing selected".to_string())
        } else {
            tr!(format!("{sel} markerade"), format!("{sel} selected"))
        };
        ui.label(RichText::new(label).strong().color(Color32::WHITE));
        ui.add_space(8.0);
        let colored = |text: &str, c: Color32| {
            egui::Button::new(RichText::new(text).color(Color32::WHITE))
                .fill(c.gamma_multiply(0.35))
                .stroke(Stroke::new(1.0, c))
        };
        let enabled = sel > 0;
        if app.album.enabled {
            let name = app.dest_name(Dest::Save);
            let r = ui.add_enabled(
                enabled,
                colored(
                    &tr!(
                        format!("📚 Kopiera markerade till {name} (S)"),
                        format!("📚 Copy selected to {name} (S)")
                    ),
                    GOLD,
                ),
            );
            crate::ui::hover_highlight(ui, &r);
            if r.clicked() {
                action = Some(Tool::Sort(Dest::Save));
            }
            // Byt album (samma som 0–9).
            let mut active = app.album.active;
            egui::ComboBox::from_id_salt("grid_album")
                .selected_text(format!("{active}  {name}"))
                .show_ui(ui, |ui| {
                    for i in 0..crate::config::ALBUM_SLOTS {
                        if let Some(n) = app.album.name(i) {
                            ui.selectable_value(&mut active, i, format!("{i}  {n}"));
                        }
                    }
                });
            if active != app.album.active {
                action = Some(Tool::Album(active));
            }
        } else {
            let r = ui.add_enabled(
                enabled,
                colored(tr!("💾 Save markerade (S)", "💾 Save selected (S)"), GREEN),
            );
            crate::ui::hover_highlight(ui, &r);
            if r.clicked() {
                action = Some(Tool::Sort(Dest::Save));
            }
            let r = ui.add_enabled(
                enabled,
                colored(tr!("🗑 Delete markerade (D)", "🗑 Delete selected (D)"), RED),
            );
            crate::ui::hover_highlight(ui, &r);
            if r.clicked() {
                action = Some(Tool::Sort(Dest::Delete));
            }
        }
        ui.separator();
        if ui
            .button(tr!("Markera alla (Ctrl+A)", "Select all (Ctrl+A)"))
            .clicked()
        {
            action = Some(Tool::All);
        }
        if ui
            .add_enabled(
                enabled,
                egui::Button::new(tr!("Avmarkera (Esc)", "Clear (Esc)")),
            )
            .clicked()
        {
            action = Some(Tool::None);
        }
        ui.separator();
        ui.label(RichText::new(tr!("Storlek", "Size")).color(DIM));
        if ui.small_button("➖").clicked() {
            resize_cells(app, 1.0 / 1.2);
        }
        let r = ui.add(
            egui::Slider::new(&mut app.cfg.grid_cell, GRID_CELL_MIN..=GRID_CELL_MAX)
                .show_value(false)
                .logarithmic(true),
        );
        if r.changed() {
            app.grid.scroll_to_focus = true;
        }
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            app.cfg.save();
        }
        if ui.small_button("➕").clicked() {
            resize_cells(app, 1.2);
        }
        ui.label(
            RichText::new(tr!(
                "  klick markerar · Shift-klick intervall · dubbelklick öppnar · G tillbaka",
                "  click selects · Shift-click range · double-click opens · G back"
            ))
            .color(DIM),
        );
    });
    action
}

pub fn show(app: &mut EpoApp, ui: &mut egui::Ui) {
    let n = app.files().len();
    if n == 0 {
        let r = ui.available_rect_before_wrap();
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            tr!("Inga bilder kvar", "No images left"),
            FontId::proportional(20.0),
            DIM,
        );
        return;
    }

    ui.add_space(4.0);
    match toolbar(app, ui) {
        Some(Tool::Sort(d)) => return sort_selection(app, d),
        Some(Tool::All) => {
            app.grid.selected = app.files().iter().map(|e| e.path.clone()).collect();
        }
        Some(Tool::None) => app.grid.selected.clear(),
        Some(Tool::Album(i)) => app.select_album(i),
        None => {}
    }
    ui.add_space(4.0);

    // Ctrl+scroll (eller nyp) ändrar storleken.
    let zoom = ui.input(|i| i.zoom_delta());
    if (zoom - 1.0).abs() > 1e-3 && ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
        app.cfg.grid_cell = (app.cfg.grid_cell * zoom).clamp(GRID_CELL_MIN, GRID_CELL_MAX);
        app.grid.scroll_to_focus = true;
    }

    let width = ui.available_width() - 12.0 - 6.0;
    let cols = (((width + GAP) / (app.cfg.grid_cell + GAP)).floor() as usize).max(1);
    // Fördela överbliven bredd på cellerna, så att raden fyller hela fönstret.
    let cell_w = ((width - GAP * (cols - 1) as f32) / cols as f32).max(GRID_CELL_MIN);
    app.grid.cols = cols;
    let rows = n.div_ceil(cols);
    let row_h = cell_w + LABEL_H;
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
                        ui.allocate_exact_size(Vec2::new(cell_w, row_h), Sense::click());
                    if ui.is_rect_visible(rect) {
                        cell(app, ui.painter(), rect, i, cell_w);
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
        let shift = ui.input(|i| i.modifiers.shift);
        let p = app.files()[i].path.clone();
        if shift {
            select_range(app, app.grid.anchor, i);
        } else {
            // Ett vanligt klick växlar markeringen, så att man kan plocka ihop
            // många bilder med bara musen.
            if !app.grid.selected.remove(&p) {
                app.grid.selected.insert(p);
            }
            app.grid.anchor = i;
        }
        app.grid.focus = i;
    }
}

fn cell(app: &EpoApp, painter: &egui::Painter, rect: Rect, i: usize, cell_w: f32) {
    let e = &app.files()[i];
    let img_box = Rect::from_min_size(rect.min, Vec2::splat(cell_w));
    painter.rect_filled(img_box, 4, Color32::from_gray(18));
    // Stora celler: använd skärmversionen om den redan finns (skarpare).
    let tex = if cell_w > 400.0 {
        app.tex(&e.path, Kind::Screen)
            .or_else(|| app.tex(&e.path, Kind::Thumb))
    } else {
        app.tex(&e.path, Kind::Thumb)
            .or_else(|| app.tex(&e.path, Kind::Screen))
    };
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
        painter.text(
            img_box.right_top() + Vec2::new(-8.0, 6.0),
            Align2::RIGHT_TOP,
            "✔",
            FontId::proportional(18.0),
            Color32::WHITE,
        );
    }
    if app.album.enabled && app.in_album(&e.name, app.album.active) {
        // Finns redan i det aktiva albumet.
        let r = Rect::from_min_size(
            img_box.left_top() + Vec2::new(6.0, 6.0),
            Vec2::new(26.0, 22.0),
        );
        painter.rect_filled(r, 4, GOLD.gamma_multiply(0.85));
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            "📚",
            FontId::proportional(14.0),
            Color32::BLACK,
        );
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
        cell_w,
    );
    let name_rect = Rect::from_min_size(
        img_box.left_bottom() + Vec2::new(2.0, 2.0),
        Vec2::new(cell_w - 4.0, LABEL_H),
    );
    painter
        .with_clip_rect(name_rect)
        .galley(name_rect.min, name, Color32::WHITE);
}
