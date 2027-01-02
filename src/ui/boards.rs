//! Storyboards i filmläget: markera en bit (I/O), lägg den i storyboard 1–9,
//! ordna bitarna, ge dem titlar. Raderna ligger staplade under filmremsan.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

use crate::app::{EpoApp, GOLD};
use crate::film::{BOARDS, COLORS, Edit, Segment};

use super::film::{fmt_time, info_of, strip_index, strip_uv};

/// Längd på en bit: tiondelar under 10 s, annars m:ss.
pub fn fmt_len(t: f64) -> String {
    if t < 10.0 {
        if crate::i18n::is_sv() {
            format!("{:.1} s", t).replace('.', ",")
        } else {
            format!("{t:.1} s")
        }
    } else {
        fmt_time(t.round())
    }
}

const ROW_H: f32 = 62.0;
const TILE_W: f32 = 92.0;
const LABEL_W: f32 = 150.0;
const ADD_H: f32 = 26.0;

/// Höjd för raderna (högst en tredjedel av ytan; fler rader rullas).
pub fn panel_height(app: &EpoApp, full_h: f32) -> f32 {
    let n = app.film.boards.slots.iter().flatten().count() as f32;
    (n * (ROW_H + 4.0) + ADD_H + 6.0).min(full_h * 0.34)
}

// ----------------------------------------------------------------------
// Markering

/// Aktuell markering i videon som visas: (video, början, slut). Utan I/O
/// gäller hela videon.
pub fn selection(app: &EpoApp) -> Option<(PathBuf, f64, f64)> {
    let p = app.film.player.as_ref()?;
    let dur = p.duration();
    let (a, b) = match &app.film.mark {
        Some((path, a, b)) if *path == p.path => (a.unwrap_or(0.0), b.unwrap_or(dur)),
        _ => (0.0, dur),
    };
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    Some((p.path.clone(), a.max(0.0), b.min(dur)))
}

/// I (början) eller O (slut) på nuvarande tid.
pub fn set_mark(app: &mut EpoApp, start: bool) {
    let Some(p) = app.film.player.as_ref() else {
        return;
    };
    let (path, t) = (p.path.clone(), p.time());
    let m = match app.film.mark.take() {
        Some(m) if m.0 == path => m,
        _ => (path, None, None),
    };
    let (path, mut a, mut b) = m;
    if start {
        a = Some(t);
        if b.is_some_and(|b| b <= t) {
            b = None;
        }
    } else {
        b = Some(t);
        if a.is_some_and(|a| a >= t) {
            a = None;
        }
    }
    app.film.mark = Some((path, a, b));
}

pub fn clear_marks(app: &mut EpoApp) -> bool {
    app.film.selected = None;
    app.film.mark.take().is_some()
}

/// Lägg markeringen (eller hela videon) sist i storyboard `board` (0–8).
/// En storyboard som inte finns skapas och får ett namn.
pub fn add_selection(app: &mut EpoApp, board: usize) {
    if board >= BOARDS {
        return;
    }
    let Some((path, a, b)) = selection(app) else {
        return;
    };
    if b - a < 0.2 {
        return app.notify_err(tr!("Markeringen är för kort", "The selection is too short"));
    }
    let seg = Segment {
        source: app.rel_path(&path),
        start: a,
        end: b,
        title: String::new(),
    };
    let mut edits = Vec::new();
    let created = app.film.boards.get(board).is_none();
    let name = match app.film.boards.get(board) {
        Some(sb) => sb.name.clone(),
        None => {
            let name =
                tr!(format!("Film {}", board + 1), format!("Film {}", board + 1)).to_string();
            edits.push(Edit::Create {
                board,
                name: name.clone(),
            });
            name
        }
    };
    let index = app.film.boards.get(board).map_or(0, |s| s.segments.len());
    edits.push(Edit::Insert { board, index, seg });
    app.board_edits(edits);
    app.film.boards.last = board;
    app.film.selected = Some((board, index));
    if created {
        app.film.naming = Some((board, name.clone(), true));
    }
    app.notify(tr!(
        format!("{} lagd i {} ({})", fmt_len(b - a), name, board + 1),
        format!("{} added to {} ({})", fmt_len(b - a), name, board + 1)
    ));
}

/// Enter: lägg i senast använda storyboard.
pub fn add_to_last(app: &mut EpoApp) {
    let b = app.film.boards.last;
    if app.film.boards.get(b).is_some() {
        add_selection(app, b);
    } else {
        add_selection(app, app.film.boards.first_free().unwrap_or(0));
    }
}

pub fn new_board(app: &mut EpoApp) {
    let Some(board) = app.film.boards.first_free() else {
        return app.notify_err(tr!(
            "Alla nio storyboards används",
            "All nine storyboards are in use"
        ));
    };
    let name = tr!(format!("Film {}", board + 1), format!("Film {}", board + 1)).to_string();
    app.board_edits(vec![Edit::Create {
        board,
        name: name.clone(),
    }]);
    app.film.boards.last = board;
    app.film.naming = Some((board, name, true));
}

/// T: titel på vald (eller senast tillagd) bit.
pub fn title_selected(app: &mut EpoApp) {
    let Some((b, i)) = app.film.selected.or_else(|| {
        let b = app.film.boards.last;
        let n = app.film.boards.get(b)?.segments.len();
        (n > 0).then(|| (b, n - 1))
    }) else {
        return app.notify(tr!(
            "Lägg till en bit först (1–9), sedan kan den få en titel",
            "Add a piece first (1–9), then it can get a title"
        ));
    };
    let Some(seg) = app.film.boards.get(b).and_then(|s| s.segments.get(i)) else {
        return;
    };
    app.film.selected = Some((b, i));
    app.film.titling = Some((b, i, seg.title.clone()));
}

pub fn remove_selected(app: &mut EpoApp) -> bool {
    let Some((b, i)) = app.film.selected.take() else {
        return false;
    };
    let Some(seg) = app
        .film
        .boards
        .get(b)
        .and_then(|s| s.segments.get(i))
        .cloned()
    else {
        return false;
    };
    app.board_edits(vec![Edit::Remove {
        board: b,
        index: i,
        seg,
    }]);
    let n = app.film.boards.get(b).map_or(0, |s| s.segments.len());
    if n > 0 {
        app.film.selected = Some((b, i.min(n - 1)));
    }
    app.notify(tr!(
        "Biten borttagen (Ctrl+Z ångrar)",
        "Piece removed (Ctrl+Z undoes)"
    ));
    true
}

/// Visa biten i sin video, med markeringen satt till biten.
pub fn jump_to(app: &mut EpoApp, b: usize, i: usize) {
    let Some(seg) = app
        .film
        .boards
        .get(b)
        .and_then(|s| s.segments.get(i))
        .cloned()
    else {
        return;
    };
    let root = app.lib.as_ref().unwrap().root.clone();
    let path = root.join(&seg.source);
    let Some(idx) = app.lib.as_ref().unwrap().index_of(&path) else {
        let dir = seg
            .source
            .parent()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        return app.notify(tr!(
            format!("Videon ligger i {dir}/ och visas inte här"),
            format!("The video is in {dir}/ and is not shown here")
        ));
    };
    app.film.mark = Some((path.clone(), Some(seg.start), Some(seg.end)));
    app.film.selected = Some((b, i));
    if app.cursor == idx
        && let Some(p) = &mut app.film.player
    {
        p.seek(seg.start);
    } else {
        app.film.pending_seek = Some((path, seg.start));
        app.set_cursor(idx);
    }
    app.mode = crate::app::Mode::Single;
}

/// Remsor som raderna behöver (källvideorna till bitarna).
pub fn strip_jobs(app: &mut EpoApp) -> Vec<(PathBuf, f64)> {
    let root = match &app.lib {
        Some(l) => l.root.clone(),
        None => return Vec::new(),
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let segs: Vec<Segment> = app
        .film
        .boards
        .slots
        .iter()
        .flatten()
        .flat_map(|b| b.segments.iter().cloned())
        .collect();
    for s in segs {
        let p = root.join(&s.source);
        if out.len() >= 60 || !seen.insert(p.clone()) {
            continue;
        }
        if app.film.strips.contains_key(&p) || app.film.strip_errors.contains_key(&p) {
            continue;
        }
        let dur = info_of(app, &p).map(|i| i.duration).unwrap_or(s.end);
        if p.exists() {
            out.push((p, dur));
        }
    }
    out
}

// ----------------------------------------------------------------------
// Filmremsan: markeringen i guld och bitarna i storyboardens färg.

pub fn strip_overlay(app: &EpoApp, painter: &egui::Painter, rect: Rect, path: &Path, dur: f64) {
    if dur <= 0.0 {
        return;
    }
    let x = |t: f64| rect.min.x + (t / dur).clamp(0.0, 1.0) as f32 * rect.width();
    let rel = app.rel_path(path);
    for (b, sb) in app.film.boards.slots.iter().enumerate() {
        let Some(sb) = sb else { continue };
        for s in sb.segments.iter().filter(|s| s.source == rel) {
            let y = rect.max.y - 3.0 - 4.0 * b as f32;
            painter.line_segment(
                [Pos2::new(x(s.start), y), Pos2::new(x(s.end), y)],
                Stroke::new(3.0, COLORS[b]),
            );
        }
    }
    if let Some((p, a, b)) = &app.film.mark
        && p == path
        && (a.is_some() || b.is_some())
    {
        let (a, b) = (a.unwrap_or(0.0), b.unwrap_or(dur));
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let r = Rect::from_min_max(Pos2::new(x(a), rect.min.y), Pos2::new(x(b), rect.max.y));
        painter.rect_filled(r, 0, GOLD.gamma_multiply(0.18));
        painter.rect_stroke(r, 0, Stroke::new(2.0, GOLD), egui::StrokeKind::Inside);
        painter.text(
            Pos2::new(r.min.x + 3.0, rect.min.y + 2.0),
            Align2::LEFT_TOP,
            fmt_len(b - a),
            FontId::proportional(11.0),
            GOLD,
        );
    }
}

// ----------------------------------------------------------------------
// Raderna

pub fn panel(app: &mut EpoApp, ui: &mut egui::Ui, rect: Rect) {
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    let ui = &mut child;
    ui.set_clip_rect(rect);
    let mut tiles: Vec<(usize, usize, Rect)> = Vec::new();
    let mut rows: Vec<(usize, Rect)> = Vec::new();
    let mut action: Option<RowAction> = None;
    egui::ScrollArea::vertical()
        .id_salt("boards")
        .auto_shrink([false, true])
        .max_height(rect.height())
        .show(ui, |ui| {
            for b in 0..BOARDS {
                if app.film.boards.get(b).is_none() {
                    continue;
                }
                let (row, _) = ui.allocate_exact_size(Vec2::new(rect.width(), ROW_H), Sense::hover());
                rows.push((b, row));
                if let Some(a) = board_row(app, ui, b, row, &mut tiles) {
                    action = Some(a);
                }
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                if ui
                    .button(tr!("+ Ny storyboard", "+ New storyboard"))
                    .on_hover_text(tr!(
                        "Eller tryck 1–9: markeringen läggs i den storyboarden",
                        "Or press 1–9: the selection goes into that storyboard"
                    ))
                    .clicked()
                {
                    action = Some(RowAction::New);
                }
                let hint = if app.film.boards.slots.iter().all(Option::is_none) {
                    tr!(
                        "I / O markerar en bit, 1–9 lägger den (eller hela videon) i en storyboard",
                        "I / O mark a piece, 1–9 put it (or the whole video) into a storyboard"
                    )
                } else {
                    tr!(
                        "Enter = senaste · T = titel · dra för att flytta · dubbelklick = visa i videon",
                        "Enter = latest · T = title · drag to move · double-click = show in the video"
                    )
                };
                ui.label(RichText::new(hint).small().color(super::DIM));
            });
        });

    // Släpp en bit som dras: ny plats i samma eller en annan storyboard.
    if let Some((fb, fi)) = app.film.drag {
        let ctx = ui.ctx().clone();
        let pos = ctx.pointer_interact_pos();
        if let Some(p) = pos
            && let Some(seg) = app.film.boards.get(fb).and_then(|s| s.segments.get(fi))
        {
            // Spöke under muspekaren.
            let r = Rect::from_center_size(p, Vec2::new(TILE_W * 0.8, 20.0));
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("drag"),
            ))
            .rect_filled(r, 4, COLORS[fb].gamma_multiply(0.7));
            let _ = seg;
        }
        if ctx.input(|i| i.pointer.any_released()) {
            app.film.drag = None;
            if let Some(p) = pos
                && let Some((tb, row)) = rows.iter().find(|(_, r)| r.contains(p))
            {
                let mut ti = tiles
                    .iter()
                    .filter(|(b, _, r)| b == tb && r.center().x < p.x)
                    .count();
                if *tb == fb && ti > fi {
                    ti -= 1;
                }
                let _ = row;
                if (*tb, ti) != (fb, fi)
                    && let Some(seg) = app
                        .film
                        .boards
                        .get(fb)
                        .and_then(|s| s.segments.get(fi))
                        .cloned()
                {
                    app.board_edits(vec![
                        Edit::Remove {
                            board: fb,
                            index: fi,
                            seg: seg.clone(),
                        },
                        Edit::Insert {
                            board: *tb,
                            index: ti,
                            seg,
                        },
                    ]);
                    app.film.selected = Some((*tb, ti));
                    app.film.boards.last = *tb;
                }
            }
        }
    }

    match action {
        Some(RowAction::New) => new_board(app),
        Some(RowAction::Select(b, i)) => {
            app.film.selected = Some((b, i));
            app.film.boards.last = b;
        }
        Some(RowAction::Jump(b, i)) => jump_to(app, b, i),
        Some(RowAction::Title(b, i)) => {
            app.film.selected = Some((b, i));
            title_selected(app);
        }
        Some(RowAction::Remove(b, i)) => {
            app.film.selected = Some((b, i));
            remove_selected(app);
        }
        Some(RowAction::Rename(b)) => {
            let name = app
                .film
                .boards
                .get(b)
                .map(|s| s.name.clone())
                .unwrap_or_default();
            app.film.naming = Some((b, name, false));
        }
        Some(RowAction::DeleteBoard(b)) => {
            if let Some(whole) = app.film.boards.get(b).cloned() {
                let name = whole.name.clone();
                app.board_edits(vec![Edit::Delete { board: b, whole }]);
                app.film.selected = None;
                app.notify(tr!(
                    format!("{name} borttagen (Ctrl+Z ångrar)"),
                    format!("{name} removed (Ctrl+Z undoes)")
                ));
            }
        }
        Some(RowAction::Drag(b, i)) => app.film.drag = Some((b, i)),
        None => {}
    }
}

enum RowAction {
    New,
    Select(usize, usize),
    Jump(usize, usize),
    Title(usize, usize),
    Remove(usize, usize),
    Rename(usize),
    DeleteBoard(usize),
    Drag(usize, usize),
}

fn board_row(
    app: &mut EpoApp,
    ui: &mut egui::Ui,
    b: usize,
    row: Rect,
    tiles: &mut Vec<(usize, usize, Rect)>,
) -> Option<RowAction> {
    let sb = app.film.boards.get(b)?.clone();
    let color = COLORS[b];
    let mut action = None;
    let painter = ui.painter_at(row);
    let last = app.film.boards.last == b;
    painter.rect_filled(row, 4, Color32::from_gray(if last { 26 } else { 18 }));
    painter.rect_filled(
        Rect::from_min_size(row.min, Vec2::new(5.0, row.height())),
        2,
        color,
    );
    // Nummer, namn och total längd.
    let label = Rect::from_min_size(
        row.min + Vec2::new(10.0, 0.0),
        Vec2::new(LABEL_W - 14.0, row.height()),
    );
    let r = ui.interact(label, ui.scope_id().with(("sbname", b)), Sense::click());
    painter.text(
        label.left_top() + Vec2::new(0.0, 8.0),
        Align2::LEFT_TOP,
        format!("{}  {}", b + 1, sb.name),
        FontId::proportional(15.0),
        if r.hovered() { Color32::WHITE } else { color },
    );
    let n = sb.segments.len();
    painter.text(
        label.left_top() + Vec2::new(0.0, 32.0),
        Align2::LEFT_TOP,
        tr!(
            format!(
                "{} · {n} {}",
                fmt_len(sb.total()),
                if n == 1 { "bit" } else { "bitar" }
            ),
            format!(
                "{} · {n} {}",
                fmt_len(sb.total()),
                if n == 1 { "piece" } else { "pieces" }
            )
        ),
        FontId::proportional(12.0),
        super::DIM,
    );
    let r = r
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tr!("Klicka för att byta namn", "Click to rename"));
    if r.clicked() {
        action = Some(RowAction::Rename(b));
    }
    r.context_menu(|ui| {
        if ui.button(tr!("Byt namn …", "Rename …")).clicked() {
            action = Some(RowAction::Rename(b));
            ui.close();
        }
        if ui
            .button(tr!("Ta bort storyboarden", "Remove the storyboard"))
            .clicked()
        {
            action = Some(RowAction::DeleteBoard(b));
            ui.close();
        }
    });

    // Bitarna, rullbara i sidled.
    let area = Rect::from_min_max(
        Pos2::new(row.min.x + LABEL_W, row.min.y + 4.0),
        Pos2::new(row.max.x - 4.0, row.max.y - 4.0),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    egui::ScrollArea::horizontal()
        .id_salt(("sbrow", b))
        .auto_shrink([false, true])
        .show(&mut child, |ui| {
            ui.horizontal(|ui| {
                if sb.segments.is_empty() {
                    ui.label(
                        RichText::new(tr!(
                            format!("Tom – tryck {} för att lägga markeringen här", b + 1),
                            format!("Empty – press {} to put the selection here", b + 1)
                        ))
                        .color(super::DIM),
                    );
                }
                for (i, seg) in sb.segments.iter().enumerate() {
                    let (tile, resp) = ui.allocate_exact_size(
                        Vec2::new(TILE_W, area.height() - 10.0),
                        Sense::click_and_drag(),
                    );
                    tiles.push((b, i, tile));
                    draw_tile(app, ui, tile, seg, b, i, resp.hovered());
                    let resp = resp.on_hover_text(seg_tooltip(seg));
                    if resp.drag_started() {
                        action = Some(RowAction::Drag(b, i));
                    } else if resp.double_clicked() {
                        action = Some(RowAction::Jump(b, i));
                    } else if resp.clicked() {
                        action = Some(RowAction::Select(b, i));
                    }
                    resp.context_menu(|ui| {
                        if ui.button(tr!("Titel … (T)", "Title … (T)")).clicked() {
                            action = Some(RowAction::Title(b, i));
                            ui.close();
                        }
                        if ui
                            .button(tr!("Visa i videon", "Show in the video"))
                            .clicked()
                        {
                            action = Some(RowAction::Jump(b, i));
                            ui.close();
                        }
                        if ui
                            .button(tr!("Ta bort (Delete)", "Remove (Delete)"))
                            .clicked()
                        {
                            action = Some(RowAction::Remove(b, i));
                            ui.close();
                        }
                    });
                }
            });
        });
    action
}

fn seg_tooltip(seg: &Segment) -> String {
    let name = seg.source.display();
    let t = format!(
        "{name}\n{} – {}  ({})",
        fmt_time(seg.start),
        fmt_time(seg.end),
        fmt_len(seg.len())
    );
    if seg.title.is_empty() {
        t
    } else {
        format!("«{}»\n{t}", seg.title)
    }
}

fn draw_tile(
    app: &mut EpoApp,
    ui: &egui::Ui,
    r: Rect,
    seg: &Segment,
    b: usize,
    i: usize,
    hovered: bool,
) {
    let painter = ui.painter_at(r.expand(2.0));
    let root = app.lib.as_ref().unwrap().root.clone();
    let path = root.join(&seg.source);
    let info = info_of(app, &path);
    let aspect = info
        .as_ref()
        .map(|i| i.width.max(1) as f32 / i.height.max(1) as f32)
        .unwrap_or(16.0 / 9.0);
    painter.rect_filled(r, 3, Color32::from_gray(8));
    let frame_no = app.frame_no;
    if let Some(s) = app.film.strips.get_mut(&path) {
        s.last_used = frame_no;
        let k = strip_index(s, (seg.start + seg.end) / 2.0);
        let dst = super::fit_rect([(aspect * 1000.0) as u32, 1000], r.shrink(1.0));
        painter.image(s.tex.id(), dst, strip_uv(s, k, aspect), Color32::WHITE);
    }
    if app.film.drag == Some((b, i)) {
        painter.rect_filled(r, 3, Color32::from_black_alpha(160));
    }
    super::label(
        &painter,
        r.right_bottom() - Vec2::new(4.0, 3.0),
        Align2::RIGHT_BOTTOM,
        &fmt_len(seg.len()),
        11.0,
        Color32::WHITE,
    );
    if !seg.title.is_empty() {
        let mut t: String = seg.title.chars().take(14).collect();
        if seg.title.chars().count() > 14 {
            t.push('…');
        }
        super::label(
            &painter,
            r.left_top() + Vec2::new(4.0, 3.0),
            Align2::LEFT_TOP,
            &t,
            11.0,
            Color32::WHITE,
        );
    }
    let sel = app.film.selected == Some((b, i));
    if sel {
        painter.rect_stroke(
            r,
            3,
            Stroke::new(2.0, Color32::WHITE),
            egui::StrokeKind::Inside,
        );
    } else if hovered {
        painter.rect_stroke(r, 3, Stroke::new(1.0, COLORS[b]), egui::StrokeKind::Inside);
    }
}

// ----------------------------------------------------------------------
// Namn och titel

pub fn windows(app: &mut EpoApp, ctx: &egui::Context) {
    if let Some((b, mut text, new)) = app.film.naming.clone() {
        let mut done = None;
        egui::Modal::new(egui::Id::unique("sbname")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.heading(tr!(
                format!("Namn på storyboard {}", b + 1),
                format!("Name of storyboard {}", b + 1)
            ));
            ui.label(
                RichText::new(tr!(
                    "Blir filnamnet på den färdiga filmen.",
                    "Becomes the file name of the finished film."
                ))
                .small()
                .color(super::DIM),
            );
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(300.0));
            if !r.has_focus() && !r.lost_focus() {
                r.request_focus();
            }
            let enter = r.lost_focus()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() || enter {
                    done = Some(true);
                }
                if ui.button(tr!("Avbryt", "Cancel")).clicked()
                    || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
                {
                    done = Some(false);
                }
            });
        });
        match done {
            Some(ok) => {
                app.film.naming = None;
                let text = clean_name(&text);
                let old = app
                    .film
                    .boards
                    .get(b)
                    .map(|s| s.name.clone())
                    .unwrap_or_default();
                if ok && !text.is_empty() && text != old {
                    app.board_edits(vec![Edit::Rename {
                        board: b,
                        old,
                        new: text,
                    }]);
                }
                let _ = new;
            }
            None => app.film.naming = Some((b, text, new)),
        }
    }
    if let Some((b, i, mut text)) = app.film.titling.clone() {
        let mut done = None;
        egui::Modal::new(egui::Id::unique("segtitle")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(tr!("Titel på biten", "Title of the piece"));
            ui.label(
                RichText::new(tr!(
                    "Visas en stund i nederkanten när biten börjar. Tom = ingen titel.",
                    "Shown for a while at the bottom when the piece starts. Empty = no title."
                ))
                .small()
                .color(super::DIM),
            );
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(340.0));
            if !r.has_focus() && !r.lost_focus() {
                r.request_focus();
            }
            let enter = r.lost_focus()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            ui.horizontal(|ui| {
                if ui.button("OK").clicked() || enter {
                    done = Some(true);
                }
                if ui.button(tr!("Avbryt", "Cancel")).clicked()
                    || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
                {
                    done = Some(false);
                }
            });
        });
        match done {
            Some(ok) => {
                app.film.titling = None;
                let old = app
                    .film
                    .boards
                    .get(b)
                    .and_then(|s| s.segments.get(i))
                    .map(|s| s.title.clone());
                let new = text.trim().to_string();
                if ok
                    && let Some(old) = old
                    && old != new
                {
                    app.board_edits(vec![Edit::Title {
                        board: b,
                        index: i,
                        old,
                        new,
                    }]);
                }
            }
            None => app.film.titling = Some((b, i, text)),
        }
    }
}

/// Namn som duger som filnamn.
fn clean_name(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c })
        .collect()
}
