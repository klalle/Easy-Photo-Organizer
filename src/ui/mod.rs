//! Ritning och tangenter. `EpoApp::ui` körs varje bildruta.

pub mod album;
pub mod boards;
pub mod compare;
pub mod film;
pub mod grid;
pub mod info;
pub mod single;

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Key, Layout, Margin, Modifiers, Pos2, Rect,
    RichText, Vec2,
};

use crate::app::{Dest, EpoApp, GOLD, Mode, Pick, RED, View};
use crate::config::Work;
use crate::stats::fmt_duration;

pub const BAR_BG: Color32 = Color32::from_rgb(14, 14, 14);
pub const DIM: Color32 = Color32::from_rgb(150, 150, 150);

pub fn setup_style(ctx: &egui::Context) {
    ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::Dark);
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::BLACK;
    v.window_fill = Color32::from_rgb(22, 22, 22);
    v.extreme_bg_color = Color32::from_rgb(28, 28, 28);
    ctx.set_visuals_of(egui::Theme::Dark, v);
}

impl eframe::App for EpoApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let t0 = Instant::now();
        let ctx = ui.ctx().clone();
        self.update_screen_target(&ctx);
        self.receive(&ctx);

        sync_fullscreen(self, &ctx);
        if self.fullscreen {
            fullscreen_exit_button(self, &ctx);
        } else {
            top_bar(self, ui);
            cloud_banner(self, ui);
        }
        egui::CentralPanel::no_frame().show(ui, |ui| {
            if self.lib.is_none() {
                return welcome(self, ui);
            }
            if self.film_mode() {
                return film::show(self, ui);
            }
            match self.mode {
                Mode::Single => single::show(self, ui),
                Mode::Compare => compare::show(self, ui),
                Mode::Grid => grid::show(self, ui),
            }
        });

        windows(self, &ctx);
        toast(self, &ctx);
        if self.show_debug {
            debug_overlay(self, &ctx);
        }
        if !ctx.egui_wants_keyboard_input() {
            handle_keys(self, &ctx);
        }
        self.schedule();
        self.save_session_if_needed();
        self.frame_no += 1;
        self.debug.frame_ms = t0.elapsed().as_secs_f32() * 1000.0;
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        EpoApp::on_exit(self);
    }
}

// ----------------------------------------------------------------------
// Tangenter

/// Tangenttryck den här bildrutan: (tangent, modifierare, är-upprepning).
fn key_events(ctx: &egui::Context) -> Vec<(Key, Modifiers, bool)> {
    ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } => Some((*key, *modifiers, *repeat)),
                _ => None,
            })
            .collect()
    })
}

pub(crate) fn digit(k: Key) -> Option<usize> {
    use Key::*;
    [Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9]
        .iter()
        .position(|d| *d == k)
}

/// 0–9 (albumplatserna).
fn album_digit(k: Key) -> Option<usize> {
    use Key::*;
    [Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9]
        .iter()
        .position(|d| *d == k)
}

fn handle_keys(app: &mut EpoApp, ctx: &egui::Context) {
    for (key, m, repeat) in key_events(ctx) {
        // Gemensamma kortkommandon
        if m.command && key == Key::Z {
            if !repeat && app.lib.is_some() {
                app.undo();
            }
            continue;
        }
        if m.command || m.alt {
            continue;
        }
        match key {
            Key::F1 | Key::H => {
                app.show_help = !app.show_help;
                continue;
            }
            Key::F12 => {
                app.show_debug = !app.show_debug;
                continue;
            }
            Key::F11 => {
                toggle_fullscreen(app, ctx);
                continue;
            }
            Key::Escape
                if app.fullscreen
                    && app.mode == Mode::Single
                    && app.view.zoom <= 1.0
                    && app.film.prompt.is_none() =>
            {
                toggle_fullscreen(app, ctx);
                continue;
            }
            Key::I if !app.film_mode() => {
                app.cfg.show_info = !app.cfg.show_info;
                continue;
            }
            Key::T if !app.film_mode() => {
                app.cfg.show_corners = !app.cfg.show_corners;
                continue;
            }
            Key::Backspace if !repeat && app.lib.is_some() => {
                app.undo();
                continue;
            }
            Key::K if !repeat && app.lib.is_some() && !app.film_mode() => {
                let w = if app.album_mode() {
                    Work::Sort
                } else {
                    Work::Album
                };
                app.set_work(w, ctx);
                continue;
            }
            Key::V if !repeat && app.lib.is_some() => {
                let w = if app.film_mode() {
                    Work::Sort
                } else {
                    Work::Film
                };
                app.set_work(w, ctx);
                continue;
            }
            _ => {}
        }
        if app.lib.is_none() {
            continue;
        }
        if app.film_mode() {
            film::keys(app, ctx, key, m, repeat);
            continue;
        }
        match app.mode {
            Mode::Single => single_keys(app, key, m, repeat),
            Mode::Compare => compare_keys(app, key, repeat),
            Mode::Grid => grid_keys(app, key, m, repeat),
        }
    }
}

fn nav_keys(app: &mut EpoApp, key: Key) -> bool {
    match key {
        Key::ArrowDown => app.navigate(1),
        Key::ArrowUp => app.navigate(-1),
        Key::PageDown => app.navigate(10),
        Key::PageUp => app.navigate(-10),
        Key::Home => app.navigate(-(app.files().len() as i64)),
        Key::End => app.navigate(app.files().len() as i64),
        _ => return false,
    }
    true
}

fn single_keys(app: &mut EpoApp, key: Key, _m: Modifiers, repeat: bool) {
    if nav_keys(app, key) {
        return;
    }
    if app.album_mode() {
        return album_keys(app, key, repeat);
    }
    // Sortering reagerar aldrig på upprepning: att hålla in en tangent ska inte
    // skicka iväg en hel rad bilder.
    if !repeat {
        let dest = match key {
            Key::ArrowRight | Key::S => Some(Dest::Save),
            Key::ArrowLeft | Key::D => Some(Dest::Delete),
            k => digit(k).map(Dest::Category),
        };
        if let Some(d) = dest {
            app.sort_current(d);
            return;
        }
    }
    match key {
        Key::C if !repeat => {
            if app.last_saved.is_some() {
                app.mode = Mode::Compare;
            } else {
                app.notify_err(tr!(
                    "Spara en bild först, sedan kan du jämföra mot den",
                    "Save an image first, then you can compare against it"
                ));
            }
        }
        Key::G if !repeat => enter_grid(app),
        Key::Z => single::toggle_100(app),
        Key::Num0 | Key::Escape => app.view = View::default(),
        Key::Plus | Key::Equals => app.view.zoom = (app.view.zoom * 1.25).min(64.0),
        Key::Minus => app.view.zoom = (app.view.zoom / 1.25).max(1.0),
        _ => {}
    }
}

/// Enbildsläget i albumläget: ➡ kopierar, 0–9 väljer album, ⬅ gör ingenting.
fn album_keys(app: &mut EpoApp, key: Key, repeat: bool) {
    if !repeat {
        if let Some(i) = album_digit(key) {
            return app.select_album(i);
        }
        match key {
            Key::ArrowRight | Key::S => return app.sort_current(Dest::Save),
            Key::ArrowLeft | Key::D => return app.sort_current(Dest::Delete),
            Key::C => {
                return app.notify(tr!(
                    "Jämför finns bara i sorteringsläget (K byter läge)",
                    "Compare is only available in sorting mode (K switches)"
                ));
            }
            Key::G => return enter_grid(app),
            _ => {}
        }
    }
    match key {
        Key::Z => single::toggle_100(app),
        Key::Escape => app.view = View::default(),
        Key::Plus | Key::Equals => app.view.zoom = (app.view.zoom * 1.25).min(64.0),
        Key::Minus => app.view.zoom = (app.view.zoom / 1.25).max(1.0),
        _ => {}
    }
}

fn compare_keys(app: &mut EpoApp, key: Key, repeat: bool) {
    if nav_keys(app, key) {
        return;
    }
    if repeat {
        return;
    }
    match key {
        Key::ArrowLeft => app.compare_pick(Pick::Left),
        Key::ArrowRight => app.compare_pick(Pick::Right),
        Key::B => app.compare_pick(Pick::Both),
        Key::C | Key::Escape => app.mode = Mode::Single,
        Key::G => enter_grid(app),
        _ => {}
    }
}

pub fn enter_grid(app: &mut EpoApp) {
    app.mode = Mode::Grid;
    app.grid.focus = app.cursor;
    app.grid.anchor = app.cursor;
    app.grid.scroll_to_focus = true;
}

pub fn leave_grid(app: &mut EpoApp, open: Option<usize>) {
    let i = open.unwrap_or(app.grid.focus);
    app.set_cursor(i);
    app.mode = Mode::Single;
}

fn grid_keys(app: &mut EpoApp, key: Key, m: Modifiers, repeat: bool) {
    let n = app.files().len();
    if n == 0 {
        if key == Key::G || key == Key::Escape {
            app.mode = Mode::Single;
        }
        return;
    }
    let cols = app.grid.cols.max(1) as i64;
    let delta = match key {
        Key::ArrowRight => Some(1),
        Key::ArrowLeft => Some(-1),
        Key::ArrowDown => Some(cols),
        Key::ArrowUp => Some(-cols),
        Key::PageDown => Some(cols * 5),
        Key::PageUp => Some(-cols * 5),
        Key::Home => Some(-(n as i64)),
        Key::End => Some(n as i64),
        _ => None,
    };
    if let Some(d) = delta {
        let f = (app.grid.focus as i64 + d).clamp(0, n as i64 - 1) as usize;
        app.grid.focus = f;
        app.grid.scroll_to_focus = true;
        if m.shift {
            grid::select_range(app, app.grid.anchor, f);
        } else {
            app.grid.anchor = f;
        }
        return;
    }
    if repeat {
        return;
    }
    if app.album_mode()
        && let Some(i) = album_digit(key)
    {
        return app.select_album(i);
    }
    let dest = match key {
        Key::S => Some(Dest::Save),
        Key::D | Key::Delete => Some(Dest::Delete),
        k => digit(k).map(Dest::Category),
    };
    if let Some(d) = dest {
        grid::sort_selection(app, d);
        return;
    }
    match key {
        Key::Space => {
            let p = app.files()[app.grid.focus].path.clone();
            if !app.grid.selected.remove(&p) {
                app.grid.selected.insert(p);
            }
            app.grid.anchor = app.grid.focus;
        }
        Key::A => {
            let all = app.files().iter().map(|e| e.path.clone()).collect();
            app.grid.selected = all;
        }
        Key::Enter => leave_grid(app, None),
        Key::Escape => {
            if app.grid.selected.is_empty() {
                leave_grid(app, None);
            } else {
                app.grid.selected.clear();
            }
        }
        Key::G => leave_grid(app, None),
        Key::Plus | Key::Equals => grid::resize_cells(app, 1.2),
        Key::Minus => grid::resize_cells(app, 1.0 / 1.2),
        _ => {}
    }
}

// ----------------------------------------------------------------------
// Helskärm

pub fn toggle_fullscreen(app: &mut EpoApp, ctx: &egui::Context) {
    app.fullscreen = !app.fullscreen;
    app.fullscreen_confirmed = false;
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(app.fullscreen));
}

/// Lämnas helskärmen utifrån (t.ex. med fönsterhanterarens tangent) visas toppfältet igen.
fn sync_fullscreen(app: &mut EpoApp, ctx: &egui::Context) {
    if !app.fullscreen {
        return;
    }
    match ctx.input(|i| i.viewport().fullscreen) {
        Some(true) => app.fullscreen_confirmed = true,
        Some(false) if app.fullscreen_confirmed => {
            app.fullscreen = false;
            app.fullscreen_confirmed = false;
        }
        _ => {}
    }
}

fn fullscreen_exit_button(app: &mut EpoApp, ctx: &egui::Context) {
    // Diskret tills musen närmar sig överkanten.
    let near_top = ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| p.y < 80.0));
    let alpha = if near_top { 230 } else { 70 };
    let mut clicked = false;
    egui::Area::new(egui::Id::unique("fs_exit"))
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 6.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let text = RichText::new(tr!("⛶  Avsluta helskärm (F11)", "⛶  Exit fullscreen (F11)"))
                .color(Color32::from_white_alpha(alpha));
            let b = egui::Button::new(text)
                .fill(Color32::from_black_alpha(alpha / 2 + 40))
                .stroke((1.0, Color32::from_white_alpha(alpha / 3)));
            let r = ui.add(b);
            hover_highlight(ui, &r);
            clicked = r.clicked();
        });
    if clicked {
        toggle_fullscreen(app, ctx);
    }
}

/// Egen hovereffekt för knappar med egen färg (egui:s egen syns inte då).
pub fn hover_highlight(ui: &egui::Ui, r: &egui::Response) {
    if r.hovered() && r.enabled() {
        ui.painter()
            .rect_filled(r.rect, 5, Color32::from_white_alpha(28));
        ui.painter().rect_stroke(
            r.rect,
            5,
            (1.5, Color32::from_white_alpha(120)),
            egui::StrokeKind::Inside,
        );
    }
}

// ----------------------------------------------------------------------
// Toppfält

fn open_dialog(app: &mut EpoApp, ctx: &egui::Context) {
    let mut d = rfd::FileDialog::new().set_title(tr!("Välj arbetsmapp", "Choose working folder"));
    if let Some(l) = &app.lib {
        d = d.set_directory(&l.root);
    }
    match d.pick_folder() {
        Some(p) => app.open_folder(&p, ctx),
        None => app.notify(tr!(
            "Ingen mapp vald. Fungerar inte dialogen kan du skriva sökvägen i fältet.",
            "No folder chosen. If the dialog doesn't work, type the path in the field."
        )),
    }
}

fn top_bar(app: &mut EpoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    egui::Panel::top("top")
        .frame(
            Frame::NONE
                .fill(BAR_BG)
                .inner_margin(Margin::symmetric(8, 5)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .button(tr!("📂 Välj arbetsmapp", "📂 Choose folder"))
                    .clicked()
                {
                    open_dialog(app, &ctx);
                }
                let r = ui.add(
                    egui::TextEdit::singleline(&mut app.path_input)
                        .desired_width(260.0)
                        .hint_text(tr!(
                            "…eller skriv en sökväg + Enter",
                            "…or type a path + Enter"
                        )),
                );
                if let Some(root) = app.lib.as_ref().map(|l| l.root.clone())
                    && ui
                        .button("🗁")
                        .on_hover_text(tr!(
                            "Öppna arbetsmappen i filhanteraren",
                            "Open the working folder in the file manager"
                        ))
                        .clicked()
                    && let Err(e) = open_in_file_manager(&root)
                {
                    app.notify_err(tr!(
                        format!("Kunde inte öppna filhanteraren: {e}"),
                        format!("Could not open the file manager: {e}")
                    ));
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    let p = crate::config::expand_path(&app.path_input);
                    app.open_folder(&p, &ctx);
                }
                if app.lib.is_some() {
                    ui.separator();
                    if app.film_mode() {
                        film::progress(app, ui);
                    } else if app.album_mode() {
                        album_progress(app, ui);
                    } else {
                        progress(app, ui);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button("?")
                        .on_hover_text(tr!("Hjälp (H)", "Help (H)"))
                        .clicked()
                    {
                        app.show_help = !app.show_help;
                    }
                    if ui
                        .button("⚙")
                        .on_hover_text(tr!("Inställningar", "Settings"))
                        .clicked()
                    {
                        app.show_settings = !app.show_settings;
                    }
                    if ui
                        .button("⛶")
                        .on_hover_text(tr!("Helskärm (F11)", "Fullscreen (F11)"))
                        .clicked()
                    {
                        toggle_fullscreen(app, &ctx);
                    }
                    if app.lib.is_some() {
                        ui.separator();
                        let mut mode = app.mode;
                        ui.selectable_value(
                            &mut mode,
                            Mode::Grid,
                            tr!("⊞ Rutnät (G)", "⊞ Grid (G)"),
                        );
                        if app.work == Work::Sort {
                            ui.selectable_value(
                                &mut mode,
                                Mode::Compare,
                                tr!("⬌ Jämför (C)", "⬌ Compare (C)"),
                            );
                        }
                        ui.selectable_value(&mut mode, Mode::Single, tr!("▣ Enkel", "▣ Single"));
                        if mode != app.mode {
                            match mode {
                                Mode::Grid => enter_grid(app),
                                Mode::Single if app.mode == Mode::Grid => leave_grid(app, None),
                                Mode::Compare if app.last_saved.is_none() => app.notify_err(tr!(
                                    "Spara en bild först, sedan kan du jämföra mot den",
                                    "Save an image first, then you can compare against it"
                                )),
                                m => app.mode = m,
                            }
                        }
                        ui.separator();
                        // Arbetsläge: sortera (flytta), album (kopiera) eller film (video).
                        let mut work = app.work;
                        ui.selectable_value(
                            &mut work,
                            Work::Film,
                            tr!("🎬 Film (V)", "🎬 Film (V)"),
                        )
                        .on_hover_text(tr!(
                            "Gå igenom videorna och klipp ihop filmer",
                            "Go through the videos and cut them into films"
                        ));
                        ui.selectable_value(
                            &mut work,
                            Work::Album,
                            tr!("📚 Album (K)", "📚 Album (K)"),
                        )
                        .on_hover_text(tr!(
                            "Kopiera bilder till album (undermappar) utan att flytta originalen",
                            "Copy images into albums (subfolders) without moving the originals"
                        ));
                        ui.selectable_value(&mut work, Work::Sort, tr!("🖼 Sortera", "🖼 Sort"))
                            .on_hover_text(tr!(
                                "Flytta bilder till save/ och delete/",
                                "Move images into save/ and delete/"
                            ));
                        if work != app.work {
                            app.set_work(work, &ctx);
                        }
                    }
                });
            });
        });
}

fn progress(app: &EpoApp, ui: &mut egui::Ui) {
    let remaining = app.files().len();
    let sorted = app.stats.sorted_total();
    let total = sorted + remaining;
    let frac = if total == 0 {
        1.0
    } else {
        sorted as f32 / total as f32
    };
    ui.add(
        egui::ProgressBar::new(frac)
            .desired_width(170.0)
            .text(format!("{sorted} / {total}  ({:.0} %)", frac * 100.0)),
    );
    let mut s = tr!(format!("{remaining} kvar"), format!("{remaining} left"));
    if let Some(r) = app.stats.rate() {
        s += &tr!(
            format!("  ·  {r:.0} bilder/min"),
            format!("  ·  {r:.0} images/min")
        );
    }
    if let Some(eta) = app.stats.eta(remaining) {
        let d = fmt_duration(eta);
        s += &tr!(format!("  ·  ~{d} kvar"), format!("  ·  ~{d} remaining"));
    }
    ui.label(RichText::new(s).color(DIM));
}

/// Albumläget: position i mappen och antal i det aktiva albumet.
fn album_progress(app: &EpoApp, ui: &mut egui::Ui) {
    let n = app.files().len();
    let pos = if n == 0 { 0 } else { app.cursor + 1 };
    let frac = if n == 0 { 1.0 } else { pos as f32 / n as f32 };
    ui.add(
        egui::ProgressBar::new(frac)
            .desired_width(170.0)
            .fill(GOLD.gamma_multiply(0.6))
            .text(format!("{pos} / {n}")),
    );
    let name = app.dest_name(Dest::Save);
    let c = app.album_count(app.album.active);
    ui.label(
        RichText::new(tr!(
            format!("📚 {c} bilder i {name}/"),
            format!("📚 {c} images in {name}/")
        ))
        .color(GOLD),
    );
}

fn cloud_banner(app: &mut EpoApp, ui: &mut egui::Ui) {
    if !app.cloud_banner {
        return;
    }
    let Some(h) = &app.hydrator else { return };
    let (done, total, all) = (h.done(), h.total, h.downloading_all());
    egui::Panel::top("cloud")
        .frame(Frame::NONE.fill(Color32::from_rgb(40, 32, 8)).inner_margin(Margin::symmetric(8, 5)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if done >= total {
                    ui.label(tr!(
                        format!("☁ Alla {total} molnfiler är nedladdade."),
                        format!("☁ All {total} cloud files are downloaded.")
                    ));
                } else if all {
                    ui.label(tr!(
                        format!("☁ Laddar ner molnfiler: {done} / {total}"),
                        format!("☁ Downloading cloud files: {done} / {total}")
                    ));
                    ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32).desired_width(200.0));
                } else {
                    let la = crate::cloud::LOOKAHEAD;
                    ui.label(tr!(
                        format!("☁ {total} bilder finns bara i molnet. De hämtas {la} bilder före dig ({done} klara)."),
                        format!("☁ {total} images are cloud-only. They are fetched {la} images ahead of you ({done} done).")
                    ));
                    if ui.button(tr!("Ladda ner alla nu", "Download all now")).clicked() {
                        h.download_all();
                    }
                }
                ui.label(
                    RichText::new(tr!(
                        "Tips: markera mappen \"Tillgänglig offline\" i Dropbox/Drive.",
                        "Tip: mark the folder \"Available offline\" in Dropbox/Drive."
                    ))
                        .color(DIM)
                        .small(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("✕").clicked() {
                        app.cloud_banner = false;
                    }
                });
            });
        });
}

fn welcome(app: &mut EpoApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.35);
        ui.label(
            RichText::new("Easy Photo Organizer")
                .size(28.0)
                .color(Color32::WHITE),
        );
        ui.add_space(12.0);
        if ui
            .button(RichText::new(tr!("📂 Välj arbetsmapp", "📂 Choose working folder")).size(18.0))
            .clicked()
        {
            open_dialog(app, &ctx);
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(tr!(
                "➡ save   ⬅ delete   ⬆⬇ bläddra   C jämför   G rutnät   H hjälp",
                "➡ save   ⬅ delete   ⬆⬇ browse   C compare   G grid   H help"
            ))
            .color(DIM),
        );
    });
}

// ----------------------------------------------------------------------
// Fönster och overlays

/// (tangent, svenska, engelska). Rader som börjar med blanksteg hör till raden ovanför.
const SHORTCUTS: &[(&str, &str, &str)] = &[
    (
        "➡  /  S",
        "Spara (flytta till save/)",
        "Save (move to save/)",
    ),
    (
        "⬅  /  D",
        "Radera (flytta till delete/)",
        "Delete (move to delete/)",
    ),
    (
        "1 – 9",
        "Flytta till kategorimapp (⚙)",
        "Move to category folder (⚙)",
    ),
    (
        "⬆ / ⬇",
        "Föregående / nästa utan att sortera",
        "Previous / next without sorting",
    ),
    (
        "PgUp / PgDn, Home / End",
        "Hoppa 10 / till början eller slutet",
        "Jump 10 / to start or end",
    ),
    (
        "Ctrl+Z  /  Backsteg",
        "Ångra (flera steg, även efter omstart)",
        "Undo (multiple steps, survives restart)",
    ),
    ("Scroll, + / −, dra", "Zooma och panorera", "Zoom and pan"),
    (
        "Z / dubbelklick",
        "Växla 100 % / anpassad",
        "Toggle 100 % / fit",
    ),
    ("0  /  Esc", "Anpassa till fönstret", "Fit to window"),
    (
        "C",
        "Jämför med senast sparade bild",
        "Compare with last saved image",
    ),
    (
        "  ⬅ / klick vänster",
        "  Behåll den gamla, radera den aktuella",
        "  Keep the old one, delete the current",
    ),
    (
        "  ➡ / klick höger",
        "  Spara den aktuella, den gamla till delete",
        "  Save the current, old one to delete",
    ),
    ("  B", "  Spara båda", "  Save both"),
    (
        "G",
        "Rutnät (knappar för Save/Delete av markerade)",
        "Grid (buttons to Save/Delete selected)",
    ),
    (
        "  klick, Shift-klick",
        "  Markera/avmarkera en / ett intervall",
        "  Toggle one / select a range",
    ),
    (
        "  Space, Ctrl+A, Esc",
        "  Växla, markera alla, avmarkera",
        "  Toggle, select all, clear",
    ),
    (
        "  S / D / 1–9",
        "  Sortera markerade (eller fokuserad)",
        "  Sort selected (or focused)",
    ),
    (
        "  + / −, Ctrl+scroll",
        "  Större / mindre miniatyrer",
        "  Larger / smaller thumbnails",
    ),
    (
        "  Enter / dubbelklick",
        "  Öppna bilden",
        "  Open the image",
    ),
    (
        "K",
        "Albumläge på/av (kopiera till album i stället för att sortera)",
        "Album mode on/off (copy into albums instead of sorting)",
    ),
    (
        "  0 – 9",
        "  Välj album (en tom plats får ett namn)",
        "  Choose album (an empty slot gets a name)",
    ),
    (
        "  ➡  /  S",
        "  Kopiera till det valda albumet",
        "  Copy into the chosen album",
    ),
    (
        "  ⬆ / ⬇",
        "  Bläddra (⬅ gör ingenting i albumläget)",
        "  Browse (⬅ does nothing in album mode)",
    ),
    (
        "  Ctrl+Z",
        "  Ångra kopieringen (kopian tas bort)",
        "  Undo the copy (the copy is removed)",
    ),
    (
        "V",
        "Filmläge på/av (gå igenom videorna i mappen)",
        "Film mode on/off (go through the videos in the folder)",
    ),
    ("  Mellanslag / K", "  Spela / paus", "  Play / pause"),
    (
        "  ⬅ / ➡, Shift",
        "  Spola 1 s (med Shift: en bildruta)",
        "  Seek 1 s (with Shift: one frame)",
    ),
    (
        "  J  /  L",
        "  5 s bakåt / snabbare (1×, 1,5×, 2×)",
        "  Back 5 s / faster (1×, 1.5×, 2×)",
    ),
    (
        "  ⬆ / ⬇",
        "  Föregående / nästa video (frågar vart den ska)",
        "  Previous / next video (asks where it goes)",
    ),
    (
        "  F  /  D",
        "  Flytta till done/ / delete/ och gå vidare",
        "  Move to done/ / delete/ and go on",
    ),
    ("  M", "  Ljud av/på", "  Sound off/on"),
    (
        "  I  /  O",
        "  Markera början / slut på en bit (Esc tar bort)",
        "  Mark the start / end of a piece (Esc clears)",
    ),
    (
        "  1 – 9",
        "  Lägg biten (eller hela videon) i storyboard 1–9",
        "  Put the piece (or the whole video) into storyboard 1–9",
    ),
    (
        "  Enter  /  T",
        "  Lägg i senaste storyboard / titel på biten",
        "  Put into the latest storyboard / title the piece",
    ),
    (
        "  Delete, dra, dubbelklick",
        "  Ta bort vald bit, flytta, visa i videon",
        "  Remove the chosen piece, move, show in the video",
    ),
    (
        "  G",
        "  Rutnät: alla videor, hovra för att skumma",
        "  Grid: all videos, hover to skim",
    ),
    ("I", "Visa/dölj EXIF-info", "Show/hide EXIF info"),
    (
        "T",
        "Visa/dölj hörnminiatyrer",
        "Show/hide corner thumbnails",
    ),
    (
        "F11  /  ⛶",
        "Helskärm utan toppfält (Esc lämnar)",
        "Fullscreen without the top bar (Esc leaves)",
    ),
    ("F12", "Prestanda-overlay", "Performance overlay"),
    ("H  /  F1", "Den här hjälpen", "This help"),
];

const ABOUT_SV: &str = "\
epo hjälper dig att snabbt gå igenom en mapp full med bilder och sortera dem.

• Välj en arbetsmapp. Bilderna visas en i taget, i namnordning.
• Tryck ➡ för att spara eller ⬅ för att radera. Bilden flyttas direkt till \
undermappen save/ eller delete/ i arbetsmappen, och nästa bild visas.
• Inget raderas på riktigt: delete/ är en vanlig mapp som du tömmer själv när du är klar.
• Allt kan ångras med Ctrl+Z, även efter att programmet startats om.
• Jämförelseläget (C) visar den senast sparade bilden bredvid den aktuella, \
perfekt för serietagningar: välj den bästa, den andra hamnar i delete/.
• Rutnätet (G) visar många bilder samtidigt, så att du kan markera och sortera flera på en gång.
• Siffertangenterna 1–9 flyttar till egna kategorimappar som du anger under ⚙.
• Albumläget (K) är till för när sorteringen är klar: öppna t.ex. save/ och \
plocka ihop bilder till fotoalbum eller projekt. ➡ kopierar bilden till det \
valda albumet (en undermapp), originalet ligger kvar och inget raderas. \
0–9 byter mellan upp till tio album.
• Filmläget (V) går igenom mappens videor på samma sätt, en i taget i \
inspelningsordning, med spelare och filmremsa. När du går vidare väljer du om \
videon ska till done/, delete/ eller ligga kvar. Markera bitar med I och O \
och lägg dem med 1–9 i upp till nio storyboards, som blir filmer. Samma bit \
kan ligga i flera. Kräver ffmpeg, som epo kan ladda ner åt dig.
• Bilderna förladdas och avkodas i skärmupplösning för att bläddringen ska gå \
omedelbart. Full upplösning laddas bara när du zoomar in.
• Molnmappar (Dropbox, Google Drive, iCloud) fungerar: filer som bara finns \
i molnet hämtas i förväg.";

const ABOUT_EN: &str = "\
epo helps you quickly go through a folder full of images and sort them.

• Choose a working folder. Images are shown one at a time, in name order.
• Press ➡ to save or ⬅ to delete. The image is moved straight into the \
save/ or delete/ subfolder of the working folder, and the next image appears.
• Nothing is ever really deleted: delete/ is an ordinary folder that you empty yourself when done.
• Everything can be undone with Ctrl+Z, even after restarting the program.
• Compare mode (C) shows the last saved image next to the current one, \
perfect for bursts: pick the best, the other goes to delete/.
• The grid (G) shows many images at once so you can select and sort several together.
• Number keys 1–9 move images to your own category folders, set up under ⚙.
• Album mode (K) is for when sorting is done: open e.g. save/ and gather \
images into photo albums or projects. ➡ copies the image into the chosen \
album (a subfolder), the original stays and nothing is deleted. 0–9 switch \
between up to ten albums.
• Film mode (V) goes through the folder's videos the same way, one at a time \
in recording order, with a player and a filmstrip. When you move on you choose \
whether the video goes to done/, delete/ or stays. Mark pieces with I and O \
and put them with 1–9 into up to nine storyboards, which become films. The same \
piece can go into several. Needs ffmpeg, which epo can download for you.
• Images are preloaded and decoded at screen resolution so browsing is \
instant. Full resolution is only loaded when you zoom in.
• Cloud folders (Dropbox, Google Drive, iCloud) work: cloud-only files are fetched ahead of time.";

fn windows(app: &mut EpoApp, ctx: &egui::Context) {
    album::window(app, ctx);
    let mut open = app.show_help;
    egui::Window::new(tr!("Hjälp", "Help"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .max_height(ctx.content_rect().height() - 80.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.set_max_width(620.0);
                ui.heading(tr!("Om programmet", "About"));
                ui.add_space(4.0);
                ui.label(tr!(ABOUT_SV, ABOUT_EN));
                ui.add_space(12.0);
                ui.separator();
                ui.heading(tr!("Kortkommandon", "Keyboard shortcuts"));
                ui.add_space(4.0);
                egui::Grid::new("help")
                    .num_columns(2)
                    .spacing([24.0, 6.0])
                    .show(ui, |ui| {
                        for (k, sv, en) in SHORTCUTS {
                            let k = if crate::i18n::is_sv() {
                                k.to_string()
                            } else {
                                k.replace("dubbelklick", "double-click")
                                    .replace("klick", "click")
                                    .replace("vänster", "left")
                                    .replace("höger", "right")
                                    .replace("Backsteg", "Backspace")
                                    .replace("dra", "drag")
                            };
                            ui.label(RichText::new(k).strong().color(Color32::WHITE));
                            ui.label(tr!(*sv, *en));
                            ui.end_row();
                        }
                    });
            });
        });
    app.show_help = open;

    let mut open = app.show_settings;
    let mut changed = false;
    egui::Window::new(tr!("Inställningar", "Settings"))
        .open(&mut open)
        .collapsible(false)
        .show(ctx, |ui| {
            use crate::i18n::LangSetting;
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Språk", "Language")).strong());
                let before = app.cfg.language;
                egui::ComboBox::from_id_salt("lang")
                    .selected_text(match app.cfg.language {
                        LangSetting::Auto => tr!(
                            "Automatiskt (systemets språk)",
                            "Automatic (system language)"
                        ),
                        LangSetting::Sv => "Svenska",
                        LangSetting::En => "English",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut app.cfg.language,
                            LangSetting::Auto,
                            tr!(
                                "Automatiskt (systemets språk)",
                                "Automatic (system language)"
                            ),
                        );
                        ui.selectable_value(&mut app.cfg.language, LangSetting::Sv, "Svenska");
                        ui.selectable_value(&mut app.cfg.language, LangSetting::En, "English");
                    });
                if app.cfg.language != before {
                    crate::i18n::apply(app.cfg.language);
                    changed = true;
                }
            });
            ui.separator();
            ui.label(
                RichText::new(tr!(
                    "Kategorimappar (skapas i arbetsmappen)",
                    "Category folders (created in the working folder)"
                ))
                .strong(),
            );
            egui::Grid::new("cats").num_columns(2).show(ui, |ui| {
                for (i, cat) in app.cfg.categories.iter_mut().enumerate() {
                    ui.label(format!("{}", i + 1));
                    let r = ui.add(
                        egui::TextEdit::singleline(cat)
                            .desired_width(200.0)
                            .hint_text(tr!("(oanvänd)", "(unused)")),
                    );
                    changed |= r.changed();
                    ui.end_row();
                }
            });
            ui.separator();
            ui.label(RichText::new(tr!("Förladdning", "Preloading")).strong());
            changed |= ui
                .add(
                    egui::Slider::new(&mut app.cfg.prefetch_ahead, 1..=30)
                        .text(tr!("bilder framåt", "images ahead")),
                )
                .changed();
            changed |= ui
                .add(
                    egui::Slider::new(&mut app.cfg.prefetch_behind, 0..=10)
                        .text(tr!("bilder bakåt", "images behind")),
                )
                .changed();
            ui.separator();
            changed |= ui
                .add(
                    egui::Slider::new(&mut app.cfg.corner_size, 0.1..=0.35)
                        .text(tr!("hörnminiatyrer", "corner thumbnails")),
                )
                .changed();
            changed |= ui
                .add(
                    egui::Slider::new(
                        &mut app.cfg.grid_cell,
                        crate::config::GRID_CELL_MIN..=crate::config::GRID_CELL_MAX,
                    )
                    .text(tr!("rutnätets miniatyrer (px)", "grid thumbnails (px)")),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut app.cfg.show_corners,
                    tr!("Visa hörnminiatyrer (T)", "Show corner thumbnails (T)"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut app.cfg.show_info,
                    tr!("Visa EXIF-info (I)", "Show EXIF info (I)"),
                )
                .changed();
            ui.separator();
            ui.label(RichText::new(tr!("Filmläget", "Film mode")).strong());
            changed |= ui
                .checkbox(
                    &mut app.cfg.video_autoplay,
                    tr!("Spela upp videon direkt", "Start playing right away"),
                )
                .changed();
            if ui
                .checkbox(
                    &mut app.cfg.show_live_photos,
                    tr!(
                        "Visa Live Photo-klipp (korta .MOV bredvid en bild)",
                        "Show Live Photo clips (short .MOV next to an image)"
                    ),
                )
                .changed()
            {
                changed = true;
                if app.film_mode() {
                    app.reload(ctx);
                }
            }
            ui.horizontal(|ui| {
                ui.label(tr!(
                    "När man går till nästa video:",
                    "When going to the next video:"
                ));
                let text = |l: Option<crate::config::Leave>| match l {
                    None => tr!("Fråga", "Ask"),
                    Some(crate::config::Leave::Done) => tr!("Flytta till done/", "Move to done/"),
                    Some(crate::config::Leave::Delete) => {
                        tr!("Flytta till delete/", "Move to delete/")
                    }
                    Some(crate::config::Leave::Keep) => tr!("Behåll", "Keep"),
                };
                let before = app.cfg.video_leave;
                egui::ComboBox::from_id_salt("leave")
                    .selected_text(text(app.cfg.video_leave))
                    .show_ui(ui, |ui| {
                        use crate::config::Leave::*;
                        for l in [None, Some(Done), Some(Delete), Some(Keep)] {
                            ui.selectable_value(&mut app.cfg.video_leave, l, text(l));
                        }
                    });
                changed |= app.cfg.video_leave != before;
            });
            ui.separator();
            let t = app.loader.threads;
            ui.label(
                RichText::new(tr!(
                    format!("Avkodningstrådar: {t}"),
                    format!("Decoding threads: {t}")
                ))
                .color(DIM),
            );
        });
    app.show_settings = open;
    if changed {
        app.cfg.save();
    }
}

fn toast(app: &mut EpoApp, ctx: &egui::Context) {
    let Some(t) = &app.toast else { return };
    let age = t.at.elapsed();
    let life = if t.error {
        Duration::from_secs(5)
    } else {
        Duration::from_millis(1800)
    };
    if age > life {
        app.toast = None;
        return;
    }
    ctx.request_repaint_after(life - age);
    egui::Area::new(egui::Id::unique("toast"))
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 48.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(Color32::from_black_alpha(220))
                .stroke((1.0, if t.error { RED } else { Color32::from_gray(80) }))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(&t.text).color(Color32::WHITE)).extend());
                });
        });
}

fn debug_overlay(app: &EpoApp, ctx: &egui::Context) {
    let d = &app.debug;
    let n = d.decode_ms.len().max(1) as f32;
    let avg = d.decode_ms.iter().sum::<f32>() / n;
    let max = d.decode_ms.iter().cloned().fold(0.0, f32::max);
    let count = |k| app.tex.keys().filter(|(_, kk)| *kk == k).count();
    use crate::loader::Kind::*;
    let text = format!(
        "bildruta {:.1} ms · uppladdning {:.1} ms\n\
         avkodning snitt {avg:.0} ms · max {max:.0} ms (senaste {})\n\
         kö {} · pågår {} · trådar {}\n\
         texturer: skärm {} · miniatyr {} · full {} · {:.0} MB\n\
         avkodningsyta {}×{}",
        d.frame_ms,
        d.last_upload_ms,
        d.decode_ms.len(),
        app.loader.queued(),
        app.loader.in_flight(),
        app.loader.threads,
        count(Screen),
        count(Thumb),
        count(Full),
        app.tex_memory_mb(),
        app.screen_target[0],
        app.screen_target[1],
    );
    let pos = ctx.content_rect().left_top() + Vec2::new(10.0, 44.0);
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("dbg"),
    ));
    let galley = painter.layout(
        text,
        FontId::monospace(12.0),
        Color32::from_rgb(120, 255, 120),
        600.0,
    );
    let rect = Rect::from_min_size(pos, galley.size()).expand(6.0);
    painter.rect_filled(rect, 4, Color32::from_black_alpha(200));
    painter.galley(pos, galley, Color32::WHITE);
}

// ----------------------------------------------------------------------
// Gemensamma ritverktyg

/// Rektangel med bildens proportioner, centrerad i `area`.
pub fn fit_rect(size: [u32; 2], area: Rect) -> Rect {
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let s = (area.width() / w).min(area.height() / h);
    Rect::from_center_size(area.center(), Vec2::new(w * s, h * s))
}

pub fn uv() -> Rect {
    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
}

pub fn caption(name: &str, size: Option<[u32; 2]>) -> String {
    match size {
        Some([w, h]) => format!("{name}  [{w}x{h}]"),
        None => format!("{name}  […]"),
    }
}

/// Text med mörk bakgrund, förankrad i `pos`.
pub fn label(
    painter: &egui::Painter,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    size: f32,
    color: Color32,
) -> Rect {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(size), color);
    let rect = anchor.anchor_size(pos, galley.size());
    painter.rect_filled(
        rect.expand2(Vec2::new(6.0, 2.0)),
        3,
        Color32::from_black_alpha(170),
    );
    painter.galley(rect.min, galley, color);
    rect
}

/// Öppna en mapp i systemets filhanterare (Utforskaren, Finder, eller xdg-open).
pub fn open_in_file_manager(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let cmd = "xdg-open";
    std::process::Command::new(cmd)
        .arg(path)
        .spawn()
        .map(|_| ())
}
