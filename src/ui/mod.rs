//! Ritning och tangenter. `EpoApp::ui` körs varje bildruta.

pub mod compare;
pub mod grid;
pub mod info;
pub mod single;

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Key, Layout, Margin, Modifiers, Pos2, Rect,
    RichText, Vec2,
};

use crate::app::{Dest, EpoApp, Mode, Pick, RED, View};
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

        top_bar(self, ui);
        cloud_banner(self, ui);
        egui::CentralPanel::no_frame().show(ui, |ui| {
            if self.lib.is_none() {
                return welcome(self, ui);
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

fn digit(k: Key) -> Option<usize> {
    use Key::*;
    [Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9]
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
                let fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fs));
                continue;
            }
            Key::I => {
                app.cfg.show_info = !app.cfg.show_info;
                continue;
            }
            Key::T => {
                app.cfg.show_corners = !app.cfg.show_corners;
                continue;
            }
            Key::Backspace if !repeat && app.lib.is_some() => {
                app.undo();
                continue;
            }
            _ => {}
        }
        if app.lib.is_none() {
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
                app.notify_err("Spara en bild först, sedan kan du jämföra mot den");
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
        _ => {}
    }
}

// ----------------------------------------------------------------------
// Toppfält

fn open_dialog(app: &mut EpoApp, ctx: &egui::Context) {
    let mut d = rfd::FileDialog::new().set_title("Välj arbetsmapp");
    if let Some(l) = &app.lib {
        d = d.set_directory(&l.root);
    }
    match d.pick_folder() {
        Some(p) => app.open_folder(&p, ctx),
        None => {
            app.notify("Ingen mapp vald. Fungerar inte dialogen kan du skriva sökvägen i fältet.")
        }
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
                if ui.button("📂 Välj arbetsmapp").clicked() {
                    open_dialog(app, &ctx);
                }
                let r = ui.add(
                    egui::TextEdit::singleline(&mut app.path_input)
                        .desired_width(280.0)
                        .hint_text("…eller skriv en sökväg + Enter"),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    let p = std::path::PathBuf::from(app.path_input.trim());
                    app.open_folder(&p, &ctx);
                }
                if app.lib.is_some() {
                    ui.separator();
                    progress(app, ui);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("?").on_hover_text("Kortkommandon (H)").clicked() {
                        app.show_help = !app.show_help;
                    }
                    if ui.button("⚙").on_hover_text("Inställningar").clicked() {
                        app.show_settings = !app.show_settings;
                    }
                    if app.lib.is_some() {
                        ui.separator();
                        let mut mode = app.mode;
                        ui.selectable_value(&mut mode, Mode::Grid, "⊞ Rutnät (G)");
                        ui.selectable_value(&mut mode, Mode::Compare, "⬌ Jämför (C)");
                        ui.selectable_value(&mut mode, Mode::Single, "▣ Enkel");
                        if mode != app.mode {
                            match mode {
                                Mode::Grid => enter_grid(app),
                                Mode::Single if app.mode == Mode::Grid => leave_grid(app, None),
                                m => app.mode = m,
                            }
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
    let mut s = format!("{remaining} kvar");
    if let Some(r) = app.stats.rate() {
        s += &format!("  ·  {r:.0} bilder/min");
    }
    if let Some(eta) = app.stats.eta(remaining) {
        s += &format!("  ·  ~{} kvar", fmt_duration(eta));
    }
    ui.label(RichText::new(s).color(DIM));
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
                    ui.label(format!("☁ Alla {total} molnfiler är nedladdade."));
                } else if all {
                    ui.label(format!("☁ Laddar ner molnfiler: {done} / {total}"));
                    ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32).desired_width(200.0));
                } else {
                    ui.label(format!(
                        "☁ {total} bilder finns bara i molnet. De hämtas {} bilder före dig ({done} klara).",
                        crate::cloud::LOOKAHEAD
                    ));
                    if ui.button("Ladda ner alla nu").clicked() {
                        h.download_all();
                    }
                }
                ui.label(
                    RichText::new("Tips: markera mappen \"Tillgänglig offline\" i Dropbox/Drive.")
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
            RichText::new("epo – bildsorterare")
                .size(28.0)
                .color(Color32::WHITE),
        );
        ui.add_space(12.0);
        if ui
            .button(RichText::new("📂 Välj arbetsmapp").size(18.0))
            .clicked()
        {
            open_dialog(app, &ctx);
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new("➡ save   ⬅ delete   ⬆⬇ bläddra   C jämför   G rutnät   H hjälp")
                .color(DIM),
        );
    });
}

// ----------------------------------------------------------------------
// Fönster och overlays

const HELP: &[(&str, &str)] = &[
    ("➡  eller  S", "Spara (flytta till save/)"),
    ("⬅  eller  D", "Radera (flytta till delete/)"),
    ("1 – 9", "Flytta till kategorimapp (⚙ Inställningar)"),
    ("⬆ / ⬇", "Föregående / nästa utan att sortera"),
    (
        "PgUp / PgDn, Home / End",
        "Hoppa 10 / till början eller slutet",
    ),
    (
        "Ctrl+Z  eller  Backsteg",
        "Ångra (flera steg, även efter omstart)",
    ),
    ("Scroll, + / −, dra", "Zooma och panorera"),
    ("Z / dubbelklick", "Växla 100 % / anpassad"),
    ("0  eller  Esc", "Anpassa till fönstret"),
    ("C", "Jämför med senast sparade bild"),
    (
        "  ⬅ / klick vänster",
        "  Behåll den gamla, radera den aktuella",
    ),
    (
        "  ➡ / klick höger",
        "  Spara den aktuella, den gamla till delete",
    ),
    ("  B", "  Spara båda"),
    ("G", "Rutnät: klick, Shift/Ctrl-klick, Space, Ctrl+A …"),
    ("  S / D / 1–9", "  Sortera markerade (eller fokuserad)"),
    ("  Enter / dubbelklick", "  Öppna bilden"),
    ("I", "Visa/dölj EXIF-info"),
    ("T", "Visa/dölj hörnminiatyrer"),
    ("F11", "Helskärm"),
    ("F12", "Prestanda-overlay"),
    ("H  eller  F1", "Den här hjälpen"),
];

fn windows(app: &mut EpoApp, ctx: &egui::Context) {
    let mut open = app.show_help;
    egui::Window::new("Kortkommandon")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Grid::new("help")
                .num_columns(2)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    for (k, v) in HELP {
                        ui.label(RichText::new(*k).strong().color(Color32::WHITE));
                        ui.label(*v);
                        ui.end_row();
                    }
                });
        });
    app.show_help = open;

    let mut open = app.show_settings;
    let mut changed = false;
    egui::Window::new("Inställningar")
        .open(&mut open)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.label(RichText::new("Kategorimappar (skapas i arbetsmappen)").strong());
            egui::Grid::new("cats").num_columns(2).show(ui, |ui| {
                for (i, cat) in app.cfg.categories.iter_mut().enumerate() {
                    ui.label(format!("{}", i + 1));
                    let r = ui.add(
                        egui::TextEdit::singleline(cat)
                            .desired_width(200.0)
                            .hint_text("(oanvänd)"),
                    );
                    changed |= r.changed();
                    ui.end_row();
                }
            });
            ui.separator();
            ui.label(RichText::new("Förladdning").strong());
            changed |= ui
                .add(egui::Slider::new(&mut app.cfg.prefetch_ahead, 1..=30).text("bilder framåt"))
                .changed();
            changed |= ui
                .add(egui::Slider::new(&mut app.cfg.prefetch_behind, 0..=10).text("bilder bakåt"))
                .changed();
            ui.separator();
            changed |= ui
                .add(egui::Slider::new(&mut app.cfg.corner_size, 0.1..=0.35).text("hörnminiatyrer"))
                .changed();
            changed |= ui
                .checkbox(&mut app.cfg.show_corners, "Visa hörnminiatyrer (T)")
                .changed();
            changed |= ui
                .checkbox(&mut app.cfg.show_info, "Visa EXIF-info (I)")
                .changed();
            ui.separator();
            ui.label(RichText::new(format!("Avkodningstrådar: {}", app.loader.threads)).color(DIM));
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
                    ui.label(RichText::new(&t.text).color(Color32::WHITE));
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
