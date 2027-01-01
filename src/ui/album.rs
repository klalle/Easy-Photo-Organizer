//! Albumläget: listan med album till vänster i enbildsläget och fönstret där
//! albumen namnges. Ett album är en undermapp i arbetsmappen; ➡ kopierar den
//! aktuella bilden dit och originalet ligger kvar.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, RichText, Stroke, Vec2};

use crate::app::{EpoApp, GOLD};
use crate::config::ALBUM_SLOTS;
use crate::ui::DIM;

/// Album att visa i listan: de namngivna, plus det aktiva även om det saknar namn.
fn visible_slots(app: &EpoApp) -> Vec<usize> {
    (0..ALBUM_SLOTS)
        .filter(|&i| app.album.name(i).is_some() || i == app.album.active)
        .collect()
}

/// Albumlistan uppe till vänster. Klick väljer album; den sista knappen öppnar
/// fönstret för att namnge album.
pub fn list(app: &mut EpoApp, ui: &mut egui::Ui, full: Rect) {
    let cur = app.current().map(|e| e.name.clone());
    let (w, h, gap) = (210.0, 24.0, 4.0);
    let mut pos = Pos2::new(full.left() + 10.0, full.top() + 30.0);
    let mut pick = None;
    for i in visible_slots(app) {
        let active = i == app.album.active;
        let name = app.album.name(i).unwrap_or("—").to_string();
        let has = cur.as_deref().is_some_and(|c| app.in_album(c, i));
        let count = app.album_count(i);
        let text = format!("{}  {}{}", i, name, if has { "  ✔" } else { "" });
        let rect = Rect::from_min_size(pos, Vec2::new(w, h));
        let mut b = egui::Button::new(RichText::new(text).size(13.0).color(if active {
            Color32::WHITE
        } else {
            Color32::from_gray(200)
        }))
        .right_text(RichText::new(count.to_string()).size(12.0).color(DIM))
        .corner_radius(4);
        b = if active {
            b.fill(GOLD.gamma_multiply(0.45))
                .stroke(Stroke::new(1.5, GOLD))
        } else {
            b.fill(Color32::from_black_alpha(170))
                .stroke(Stroke::new(1.0, Color32::from_gray(60)))
        };
        let r = ui.put(rect, b).on_hover_text(tr!(
            format!("Tangent {i}: kopiera hit med ➡"),
            format!("Key {i}: copy here with ➡")
        ));
        crate::ui::hover_highlight(ui, &r);
        if r.clicked() {
            pick = Some(i);
        }
        pos.y += h + gap;
    }
    let rect = Rect::from_min_size(pos, Vec2::new(w, h));
    let r = ui.put(
        rect,
        egui::Button::new(
            RichText::new(tr!("✏  Namnge album …", "✏  Name albums …"))
                .size(12.0)
                .color(DIM),
        )
        .fill(Color32::from_black_alpha(150))
        .corner_radius(4),
    );
    if r.clicked() {
        app.show_albums = !app.show_albums;
        app.album_auto_close = false;
    }
    if let Some(i) = pick {
        app.select_album(i);
    }
}

/// Fönstret där albumen (undermapparna) namnges.
pub fn window(app: &mut EpoApp, ctx: &egui::Context) {
    if !app.show_albums {
        return;
    }
    let mut open = true;
    let mut focus = app.album_focus.take();
    let mut committed: Vec<(usize, String)> = Vec::new();
    let mut activate = None;
    let mut open_dir = None;
    egui::Window::new(tr!("Album", "Albums"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(tr!(
                "Ett album är en undermapp i arbetsmappen. ➡ kopierar den aktuella \
                 bilden till det markerade albumet och originalet ligger kvar. \
                 Tangenterna 0–9 byter album.",
                "An album is a subfolder of the working folder. ➡ copies the current \
                 image into the selected album and the original stays where it is. \
                 Keys 0–9 switch album."
            ));
            ui.add_space(6.0);
            egui::Grid::new("albums")
                .num_columns(5)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    for i in 0..ALBUM_SLOTS {
                        let named = app.album.name(i).is_some();
                        if ui
                            .add_enabled(named, egui::RadioButton::new(app.album.active == i, ""))
                            .clicked()
                        {
                            activate = Some(i);
                        }
                        ui.label(RichText::new(i.to_string()).strong().color(Color32::WHITE));
                        let r = ui.add_sized(
                            [220.0, 20.0],
                            egui::TextEdit::singleline(&mut app.album.names[i])
                                .hint_text(tr!("(oanvänd)", "(unused)")),
                        );
                        if focus == Some(i) {
                            r.request_focus();
                            focus = None;
                        }
                        if r.gained_focus() {
                            app.album_rename_from = Some((i, app.album.names[i].clone()));
                        }
                        if r.lost_focus()
                            && let Some((j, old)) = app.album_rename_from.take()
                        {
                            if j == i {
                                committed.push((i, old));
                            } else {
                                app.album_rename_from = Some((j, old));
                            }
                        }
                        let bad = !app.album.names[i].trim().is_empty() && !named;
                        if bad {
                            ui.label(
                                RichText::new(tr!("ogiltigt namn", "invalid name"))
                                    .color(crate::app::RED),
                            );
                        } else {
                            ui.label(RichText::new(app.album_count(i).to_string()).color(DIM));
                        }
                        if named && app.album_dir(i).is_some_and(|d| d.is_dir()) {
                            if ui
                                .small_button("🗁")
                                .on_hover_text(tr!("Öppna albummappen", "Open the album folder"))
                                .clicked()
                            {
                                open_dir = app.album_dir(i);
                            }
                        } else {
                            ui.label("");
                        }
                        ui.end_row();
                    }
                });
            ui.add_space(6.0);
            if ui
                .checkbox(
                    &mut app.cfg.album_advance,
                    tr!(
                        "Gå till nästa bild efter kopiering",
                        "Go to the next image after copying"
                    ),
                )
                .changed()
            {
                app.cfg.save();
            }
            ui.label(
                RichText::new(tr!(
                    "Byter du namn på ett album byts namnet på mappen också.",
                    "Renaming an album renames its folder too."
                ))
                .small()
                .color(DIM),
            );
        });
    if let Some(focus) = focus {
        // Fönstret ritades inte den här bildrutan; försök igen nästa.
        app.album_focus = Some(focus);
    }
    for (i, old) in committed {
        let was_empty = old.trim().is_empty();
        app.rename_album(i, &old);
        // Ett nyss namngivet album blir det aktiva: man tryckte ju på dess siffra.
        // Öppnades fönstret just för det stängs det igen, så att man kan fortsätta.
        if was_empty && app.album.name(i).is_some() {
            app.select_album(i);
            if app.album_auto_close {
                app.show_albums = false;
            }
        }
    }
    if let Some(i) = activate {
        app.select_album(i);
    }
    if let Some(d) = open_dir
        && let Err(e) = crate::ui::open_in_file_manager(&d)
    {
        app.notify_err(tr!(
            format!("Kunde inte öppna filhanteraren: {e}"),
            format!("Could not open the file manager: {e}")
        ));
    }
    if !app.show_albums {
        app.album_auto_close = false;
    }
    if !open {
        app.show_albums = false;
        app.album_auto_close = false;
        // Stängs fönstret medan ett namn redigeras gäller namnet ändå.
        if let Some((i, old)) = app.album_rename_from.take() {
            app.rename_album(i, &old);
        }
    }
}
