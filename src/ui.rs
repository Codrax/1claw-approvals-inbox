use crate::api::DASHBOARD_URL;
use crate::app::{App, LinkForm, Msg, Tab};
use crate::filter::{self, Outcome};
use crate::inbox::{Item, Mode, Source, Status, short};
use crate::rules;
use crate::theme::{self, Role, Scheme, chip, dialog, field_label, segmented};
use crate::timing::{self, Urgency, countdown, remaining, urgency};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};
use std::time::Duration;

fn pane(sc: &Scheme) -> egui::Frame {
    egui::Frame::new().fill(sc.surface_container_low).inner_margin(Margin { left: 0, right: 12, top: 0, bottom: 12 })
}

fn sheet(ui: &mut egui::Ui, sc: &Scheme, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(sc.surface).corner_radius(CornerRadius::same(24)).inner_margin(Margin::same(24)).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, add);
    });
}

/// like sheet, with a footer that stays put while the body scrolls
fn sheet_with_footer(
    app: &mut App,
    ui: &mut egui::Ui,
    sc: &Scheme,
    id: &str,
    footer: impl FnOnce(&mut App, &mut egui::Ui),
    body: impl FnOnce(&mut App, &mut egui::Ui),
) {
    egui::Frame::new().fill(sc.surface).corner_radius(CornerRadius::same(24)).inner_margin(Margin::same(24)).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        egui::TopBottomPanel::bottom(id.to_string())
            .frame(egui::Frame::new().inner_margin(Margin { left: 0, right: 0, top: 12, bottom: 0 }))
            .show_separator_line(false)
            .show_inside(ui, |ui| footer(app, ui));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| body(app, ui));
    });
}

fn right_row(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 44.0), egui::Layout::right_to_left(egui::Align::Center), add);
}

fn cell<R>(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(egui::vec2(w, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(w);
        ui.set_max_width(w);
        add(ui)
    })
    .inner
}

fn code(ui: &mut egui::Ui, text: &str, rows: usize) {
    ui.add(egui::TextEdit::multiline(&mut &*text).font(egui::TextStyle::Monospace).desired_rows(rows).desired_width(f32::INFINITY));
}

fn section(ui: &mut egui::Ui, sc: &Scheme, title: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(title.to_uppercase()).small().strong().color(sc.on_surface_variant));
    ui.add_space(2.0);
}

fn card(ui: &mut egui::Ui, sc: &Scheme, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(sc.surface_container).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        // not justified: inside ui.columns() wrapped labels would get stretched word gaps
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), add);
    });
}

/// the app icon: an inbox tray with a little badge for the count
pub fn inbox_tile(ui: &mut egui::Ui, sc: &Scheme, size: f32, count: usize) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same((size * 0.3) as u8), sc.primary_container);
    let fg = sc.on_primary_container;
    let s = Stroke::new((size * 0.07).max(1.5), fg);
    let c = rect.center();
    let (w, h) = (size * 0.56, size * 0.4);
    let top = c.y - h * 0.35;
    let bot = c.y + h * 0.65;
    let l = c.x - w / 2.0;
    let r = c.x + w / 2.0;
    // tray outline with the notch in the bottom
    let pts = vec![
        egui::pos2(l + w * 0.15, top),
        egui::pos2(r - w * 0.15, top),
        egui::pos2(r, c.y + h * 0.15),
        egui::pos2(r, bot),
        egui::pos2(l, bot),
        egui::pos2(l, c.y + h * 0.15),
        egui::pos2(l + w * 0.15, top),
    ];
    p.add(egui::Shape::line(pts, s));
    let mid = c.y + h * 0.15;
    p.add(egui::Shape::line(
        vec![
            egui::pos2(l, mid),
            egui::pos2(l + w * 0.3, mid),
            egui::pos2(l + w * 0.36, mid + h * 0.2),
            egui::pos2(r - w * 0.36, mid + h * 0.2),
            egui::pos2(r - w * 0.3, mid),
            egui::pos2(r, mid),
        ],
        s,
    ));
    if count > 0 {
        let bc = egui::pos2(rect.right() - size * 0.12, rect.top() + size * 0.12);
        p.circle_filled(bc, size * 0.2, sc.error);
        let t = if count > 9 { "9+".to_string() } else { count.to_string() };
        p.text(bc, egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(size * 0.24), sc.on_error);
    }
}

fn kind_colors(sc: &Scheme, i: &Item) -> (Color32, Color32) {
    if i.kind.moves_money() {
        (sc.tertiary_container, sc.on_tertiary_container)
    } else if i.high_risk() {
        (sc.error_container, sc.on_error_container)
    } else {
        (sc.primary_container, sc.on_primary_container)
    }
}

fn kind_tile(ui: &mut egui::Ui, sc: &Scheme, i: &Item, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let (bg, fg) = kind_colors(sc, i);
    ui.painter().rect_filled(rect, CornerRadius::same((size * 0.3) as u8), bg);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, i.kind.icon(), egui::FontId::proportional(size * 0.48), fg);
}

fn risk_chip(ui: &mut egui::Ui, sc: &Scheme, i: &Item) {
    match i.risk {
        Some(3) => chip(ui, sc, "⚠ high risk", Role::Error),
        Some(2) => chip(ui, sc, "medium risk", Role::Tertiary),
        Some(1) => chip(ui, sc, "low risk", Role::Neutral),
        _ => {}
    }
}

fn status_chip(ui: &mut egui::Ui, sc: &Scheme, s: &Status) {
    let role = match s {
        Status::Pending => Role::Primary,
        Status::Approved | Status::Executed => Role::Success,
        Status::Rejected => Role::Error,
        _ => Role::Neutral,
    };
    let text = match s {
        Status::Approved => "✔ approved".to_string(),
        Status::Rejected => "✖ rejected".to_string(),
        o => o.label().to_string(),
    };
    chip(ui, sc, &text, role);
}

fn urgency_color(sc: &Scheme, u: Urgency) -> Color32 {
    match u {
        Urgency::Expired | Urgency::Urgent => sc.error,
        Urgency::Soon => sc.tertiary,
        _ => sc.on_surface_variant,
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let sc = theme::scheme(ctx);
    drawer(app, ctx, &sc);
    match app.tab {
        Tab::Inbox => inbox_view(app, ctx, &sc),
        Tab::History => history_view(app, ctx, &sc),
        Tab::Agents => agents_view(app, ctx, &sc),
        Tab::Targets => {
            egui::CentralPanel::default().frame(pane(&sc)).show(ctx, |ui| sheet(ui, &sc, |ui| targets_view(app, ui, &sc)));
        }
    }
    confirm_dialog(app, ctx, &sc);
    link_dialog(app, ctx, &sc);
    remove_dialog(app, ctx, &sc);
}

// --- drawer ---

fn nav(ui: &mut egui::Ui, sc: &Scheme, text: &str, count: Option<usize>, selected: bool) -> egui::Response {
    let r = theme::nav_item(ui, sc, text, selected, 44.0);
    if let Some(n) = count.filter(|n| *n > 0) {
        let c = egui::pos2(r.rect.right() - 24.0, r.rect.center().y);
        let (bg, fg) = if selected { (sc.primary, sc.on_primary) } else { (sc.primary_container, sc.on_primary_container) };
        ui.painter().rect_filled(egui::Rect::from_center_size(c, egui::vec2(30.0, 22.0)), CornerRadius::same(11), bg);
        ui.painter().text(c, egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(12.5), fg);
    }
    r
}

fn drawer(app: &mut App, ctx: &egui::Context, sc: &Scheme) {
    egui::SidePanel::left("nav")
        .resizable(false)
        .show_separator_line(false)
        .exact_width(232.0)
        .frame(sc.panel(sc.surface_container_low).inner_margin(Margin::symmetric(12, 12)))
        .show(ctx, |ui| {
            let n = app.inbox().len();
            let mut go = None;
            for (t, label, count) in [
                (Tab::Inbox, "📥   Inbox", Some(n)),
                (Tab::History, "📜   History", None),
                (Tab::Agents, "👤   Agents & rules", None),
                (Tab::Targets, "🔔   Notify targets", (app.targets_loaded).then_some(app.targets.len())),
            ] {
                if nav(ui, sc, label, count, app.tab == t).clicked() {
                    go = Some(t);
                }
            }
            if let Some(t) = go {
                app.set_tab(t);
            }
            ui.add_space(12.0);
            let b = sc.tonal("🔗  Open an approval link").min_size(egui::vec2(ui.available_width(), 40.0));
            if ui.add(b).clicked() {
                app.link_form = Some(LinkForm::default());
            }
            ui.add_space((ui.available_height() - 196.0).max(8.0));
            egui::Frame::new().fill(sc.surface_container).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                keys_help(ui, sc);
            });
            ui.add_space(8.0);
            let (status, color) = match (&app.poll_error, app.last_poll, app.client.is_some()) {
                (_, _, false) => ("not connected".to_string(), sc.on_surface_variant),
                (Some(e), _, _) => (format!("⚠ {e}"), sc.error),
                (None, Some(t), _) => (format!("⟳ checked {}s ago · every {}s", t.elapsed().as_secs(), app.settings.poll()), sc.on_surface_variant),
                (None, None, _) => ("⟳ checking...".to_string(), sc.on_surface_variant),
            };
            ui.add(egui::Label::new(RichText::new(status).small().color(color)).truncate());
        });
}

fn keys_help(ui: &mut egui::Ui, sc: &Scheme) {
                    ui.label(RichText::new("KEYBOARD").small().strong().color(sc.on_surface_variant));
                    for (k, what) in [("A", "approve"), ("R", "reject"), ("J / K", "next / previous")] {
                        ui.horizontal(|ui| {
                            key_cap(ui, sc, k);
                            ui.label(RichText::new(what).small().color(sc.on_surface_variant));
                        });
                    }
}

fn key_cap(ui: &mut egui::Ui, sc: &Scheme, k: &str) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0f32, sc.outline_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(7, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(k).small().monospace().color(sc.on_surface));
        });
}

// --- lists ---

pub fn inbox_rows(app: &App) -> Vec<Item> {
    let q = app.search.trim().to_lowercase();
    app.inbox()
        .into_iter()
        .filter(|i| q.is_empty() || [&i.title, &i.action, &i.target, &app.who(i)].iter().any(|f| f.to_lowercase().contains(&q)))
        .cloned()
        .collect()
}

pub fn history_rows(app: &App) -> Vec<Item> {
    let name = |id: &str| app.agent_name(id);
    app.history.iter().filter(|i| app.filter.matches(i, &name)).cloned().collect()
}

fn list_panel(ctx: &egui::Context, sc: &Scheme, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::SidePanel::left(id.to_string())
        .resizable(true)
        .show_separator_line(false)
        .default_width(420.0)
        .width_range(340.0..=560.0)
        .frame(sc.panel(sc.surface_container_low).inner_margin(Margin { left: 0, right: 12, top: 0, bottom: 12 }))
        .show(ctx, |ui| {
            egui::Frame::new().fill(sc.surface).corner_radius(CornerRadius::same(24)).inner_margin(Margin::same(14)).show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                add(ui)
            });
        });
}

/// one request in a list
fn row(app: &App, ui: &mut egui::Ui, sc: &Scheme, i: &Item, selected: bool, history: bool) -> egui::Response {
    let h = 78.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = ui.painter().clone();
    let bg = if selected {
        sc.secondary_container
    } else if resp.hovered() {
        theme::mix(sc.surface, sc.on_surface, 0.06)
    } else {
        sc.surface
    };
    p.rect_filled(rect, CornerRadius::same(16), bg);
    let fresh = app.fresh.get(&i.id).map(|t| t.elapsed()).filter(|e| *e < Duration::from_secs(12));
    if let Some(e) = fresh {
        let a = 1.0 - e.as_secs_f32() / 12.0;
        let bar = egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 14.0), egui::vec2(4.0, h - 28.0));
        p.rect_filled(bar, CornerRadius::same(2), sc.primary.gamma_multiply(a));
    }
    // icon
    let ic = egui::Rect::from_min_size(rect.min + egui::vec2(12.0, 17.0), egui::vec2(44.0, 44.0));
    let (ibg, ifg) = kind_colors(sc, i);
    p.rect_filled(ic, CornerRadius::same(13), ibg);
    p.text(ic.center(), egui::Align2::CENTER_CENTER, i.kind.icon(), egui::FontId::proportional(21.0), ifg);
    // right side: countdown or outcome
    let now = chrono::Utc::now();
    let right_x = rect.right() - 14.0;
    let (rtext, rcol) = if history {
        (i.status.label().to_string(), match i.status {
            Status::Approved | Status::Executed => sc.success,
            Status::Rejected => sc.error,
            _ => sc.on_surface_variant,
        })
    } else {
        let left = remaining(i.expires_at, now);
        (format!("⏳ {}", countdown(left)), urgency_color(sc, urgency(left)))
    };
    let rg = p.layout_no_wrap(rtext, egui::FontId::proportional(13.0), rcol);
    let rw = rg.size().x;
    p.galley(egui::pos2(right_x - rw, rect.top() + 16.0), rg, rcol);
    let when = if history { i.decided_at.or(i.created_at) } else { i.created_at };
    let sub_right = if when.is_some() { timing::ago(when, now) } else { String::new() };
    let sg = p.layout_no_wrap(sub_right, egui::FontId::proportional(11.5), sc.on_surface_variant);
    let sw = sg.size().x;
    p.galley(egui::pos2(right_x - sw, rect.top() + 42.0), sg, sc.on_surface_variant);
    // text
    let tx = ic.right() + 12.0;
    let text_w = (right_x - rw.max(sw) - 12.0 - tx).max(40.0);
    let clip = egui::Rect::from_min_max(egui::pos2(tx, rect.top()), egui::pos2(tx + text_w, rect.bottom()));
    let tp = p.with_clip_rect(clip);
    let fg = if selected { sc.on_secondary_container } else { sc.on_surface };
    let mut title = egui::text::LayoutJob::single_section(i.title.clone(), egui::TextFormat::simple(egui::FontId::proportional(15.0), fg));
    title.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
    tp.galley(egui::pos2(tx, rect.top() + 14.0), p.layout_job(title), fg);
    let mut sub = format!("{} · {}", app.who(i), i.kind.label());
    if i.kind.moves_money() && !history {
        sub.push_str(" · view only");
    }
    let mut job = egui::text::LayoutJob::single_section(sub, egui::TextFormat::simple(egui::FontId::proportional(12.5), sc.on_surface_variant));
    job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
    tp.galley(egui::pos2(tx, rect.top() + 38.0), p.layout_job(job), sc.on_surface_variant);
    // risk pill + life bar
    if let Some(r) = i.risk.filter(|r| *r >= 2) {
        let (pbg, pfg, t) = if r >= 3 { (sc.error, sc.on_error, "HIGH") } else { (sc.tertiary_container, sc.on_tertiary_container, "MED") };
        let pr = egui::Rect::from_min_size(egui::pos2(tx, rect.top() + 58.0), egui::vec2(38.0, 14.0));
        p.rect_filled(pr, CornerRadius::same(7), pbg);
        p.text(pr.center(), egui::Align2::CENTER_CENTER, t, egui::FontId::proportional(9.5), pfg);
    }
    if !history && let Some(f) = timing::life_left(i.created_at, i.expires_at, now) {
        let x0 = tx + 46.0;
        let w = (right_x - x0).max(10.0);
        let y = rect.top() + 65.0;
        p.rect_filled(egui::Rect::from_min_size(egui::pos2(x0, y - 1.5), egui::vec2(w, 3.0)), CornerRadius::same(2), sc.outline_variant);
        let col = urgency_color(sc, urgency(remaining(i.expires_at, now)));
        let col = if col == sc.on_surface_variant { sc.primary } else { col };
        p.rect_filled(egui::Rect::from_min_size(egui::pos2(x0, y - 1.5), egui::vec2(w * f, 3.0)), CornerRadius::same(2), col);
    }
    resp
}

// --- inbox ---

fn inbox_view(app: &mut App, ctx: &egui::Context, sc: &Scheme) {
    let rows = inbox_rows(app);
    if app.selected.as_ref().is_none_or(|s| !rows.iter().any(|r| &r.id == s)) && app.deciding.is_none() {
        app.selected = rows.first().map(|i| i.id.clone());
    }
    list_panel(ctx, sc, "inbox_list", |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Waiting on you").size(18.0).color(sc.on_surface));
            chip(ui, sc, &rows.len().to_string(), Role::Primary);
        });
        ui.add_space(4.0);
        theme::search_bar(ui, &mut app.search, "Filter by agent, secret, action");
        ui.add_space(6.0);
        let mut clicked = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if rows.is_empty() {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("✅").size(34.0).color(sc.primary));
                    ui.label(RichText::new("Nothing waiting").size(17.0).color(sc.on_surface));
                    ui.label(
                        RichText::new("When an agent asks 1Claw for permission, it shows up here within a few seconds.")
                            .small()
                            .color(sc.on_surface_variant),
                    );
                });
            }
            for i in &rows {
                if row(app, ui, sc, i, app.selected.as_deref() == Some(&i.id), false).clicked() {
                    clicked = Some(i.id.clone());
                }
            }
        });
        if let Some(c) = clicked {
            if app.selected.as_deref() != Some(&c) {
                app.note.clear();
            }
            app.selected = Some(c);
        }
    });
    egui::CentralPanel::default().frame(pane(sc)).show(ctx, |ui| match app.selected.clone().and_then(|s| app.find(&s).cloned()) {
        Some(i) => sheet_with_footer(app, ui, sc, "inbox_footer", |app, ui| decision_bar(app, ui, sc, &i), |app, ui| detail(app, ui, sc, &i)),
        None => sheet(ui, sc, |ui| empty(ui, sc, "📥", "Pick a request", "Its details, the agent's track record and the approve / reject buttons show up here.")),
    });
}

fn empty(ui: &mut egui::Ui, sc: &Scheme, icon: &str, title: &str, sub: &str) {
    ui.add_space(80.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(icon).size(40.0).color(sc.on_surface_variant));
        ui.label(RichText::new(title).size(20.0).color(sc.on_surface));
        ui.label(RichText::new(sub).color(sc.on_surface_variant));
    });
}

fn detail(app: &mut App, ui: &mut egui::Ui, sc: &Scheme, i: &Item) {
    let now = chrono::Utc::now();
    ui.horizontal(|ui| {
        kind_tile(ui, sc, i, 52.0);
        ui.vertical(|ui| {
            ui.add(egui::Label::new(RichText::new(&i.title).size(22.0).color(sc.on_surface)).wrap());
            ui.label(RichText::new(format!("{} · {}", i.kind.label(), i.action)).color(sc.on_surface_variant));
        });
    });
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        status_chip(ui, sc, &i.status);
        risk_chip(ui, sc, i);
        if i.below_floor {
            chip(ui, sc, &format!("agent declared tier {}, policy raised it", i.declared_risk.unwrap_or(1)), Role::Error);
        }
        if let Some((cur, req)) = i.signatures {
            chip(ui, sc, &format!("{cur} of {req} signatures"), Role::Tertiary);
        }
        if matches!(i.source, Source::Reveal | Source::Delegation) {
            chip(ui, sc, "🔗 from a link", Role::Secondary);
        }
    });

    // countdown
    if i.status.is_pending() {
        ui.add_space(12.0);
        let left = remaining(i.expires_at, now);
        let u = urgency(left);
        card(ui, sc, |ui| {
            ui.horizontal(|ui| {
                hourglass(ui, urgency_color(sc, u).gamma_multiply(if u == Urgency::Calm || u == Urgency::Open { 0.0 } else { 1.0 }), sc.primary, 26.0, now);
                let big = if left.is_some() { format!("{} left", countdown(left)) } else { "No expiry".into() };
                ui.label(RichText::new(big).size(24.0).strong().color(match u {
                    Urgency::Calm | Urgency::Open => sc.on_surface,
                    o => urgency_color(sc, o),
                }));
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 30.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut t = format!("expires {}", timing::local(i.expires_at));
                    if i.created_at.is_some() {
                        t = format!("asked {} · {t}", timing::ago(i.created_at, now));
                    }
                    ui.label(RichText::new(t).color(sc.on_surface_variant));
                });
            });
            if let Some(f) = timing::life_left(i.created_at, i.expires_at, now) {
                let col = match u {
                    Urgency::Calm | Urgency::Open => sc.primary,
                    o => urgency_color(sc, o),
                };
                ui.add(egui::ProgressBar::new(f).fill(col).desired_height(6.0));
            }
        });
    }

    ui.add_space(6.0);
    ui.columns(2, |cols| {
        // who
        section(&mut cols[0], sc, "Requested by");
        let who = app.who(i);
        let stats = i.agent_id.as_ref().and_then(|a| filter::stats(app.pending.iter().chain(app.history.iter())).get(a).copied());
        let agent = i.agent_id.as_ref().and_then(|a| app.agents.iter().find(|x| &x.id == a)).cloned();
        let mut go_agent = false;
        card(&mut cols[0], sc, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("👤").size(18.0).color(sc.primary));
                ui.label(RichText::new(&who).size(16.0).strong().color(sc.on_surface));
                if agent.as_ref().is_some_and(|a| !a.is_active) {
                    chip(ui, sc, "inactive", Role::Error);
                }
            });
            if let Some(a) = &agent
                && !a.description.is_empty()
            {
                ui.label(RichText::new(&a.description).small().color(sc.on_surface_variant));
            }
            if let Some(s) = stats {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("✔ {} approved", s.approved)).color(sc.success));
                    ui.label(RichText::new(format!("✖ {} rejected", s.rejected)).color(sc.error));
                });
                let mut more = vec![];
                if s.lapsed > 0 {
                    more.push(format!("{} expired or cancelled", s.lapsed));
                }
                if s.pending > 1 {
                    more.push(format!("{} waiting now", s.pending));
                }
                if !more.is_empty() {
                    ui.label(RichText::new(more.join(" · ")).small().color(sc.on_surface_variant));
                }
                if !app.history_loaded {
                    ui.label(RichText::new("open History for the full record").small().color(sc.on_surface_variant));
                }
            } else if i.agent_id.is_none() && !i.requester.is_empty() {
                ui.label(RichText::new("a connected platform, asking through a link").small().color(sc.on_surface_variant));
            }
            if agent.is_some() && ui.add(sc.text_button("Rules for this agent  ▶", sc.primary)).clicked() {
                go_agent = true;
            }
        });
        if go_agent {
            app.agent_selected = i.agent_id.clone();
            app.set_tab(Tab::Agents);
        }
        // reason
        section(&mut cols[1], sc, "Agent's reason");
        card(&mut cols[1], sc, |ui| {
            if i.reason.trim().is_empty() {
                ui.label(RichText::new("No reason given").color(sc.on_surface_variant));
            } else {
                ui.add(egui::Label::new(RichText::new(format!("\u{201c}{}\u{201d}", i.reason.trim())).size(15.0).color(sc.on_surface)).wrap());
            }
        });
    });

    section(ui, sc, "What it wants");
    card(ui, sc, |ui| {
        if !i.body.is_empty() {
            ui.add(egui::Label::new(RichText::new(&i.body).color(sc.on_surface)).wrap());
            ui.add_space(6.0);
        }
        egui::Grid::new(("fields", &i.id)).num_columns(2).spacing([18.0, 6.0]).show(ui, |ui| {
            let mut kv = |k: &str, v: &str| {
                ui.label(RichText::new(k).color(sc.on_surface_variant));
                ui.add(egui::Label::new(RichText::new(v).monospace().color(sc.on_surface)).wrap());
                ui.end_row();
            };
            kv("action", &i.action);
            if !i.target.is_empty() {
                kv("target", &i.target);
            }
            for (k, v) in &i.fields {
                kv(k, v);
            }
            kv("id", &i.id);
        });
    });
    if !i.payload.is_null() && i.payload.as_object().is_none_or(|o| !o.is_empty()) {
        section(ui, sc, "Payload · what actually happens if approved");
        code(ui, &serde_json::to_string_pretty(&i.payload).unwrap_or_default(), 3);
    }

    if !i.status.is_pending() {
        ui.add_space(16.0);
        decision_bar(app, ui, sc, i);
    }
}

/// a small painted hourglass; the sand drains over each minute
fn hourglass(ui: &mut egui::Ui, alert: Color32, base: Color32, size: f32, now: chrono::DateTime<chrono::Utc>) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter();
    let col = if alert.a() > 0 { alert } else { base };
    let c = rect.center();
    let (w, h) = (size * 0.5, size * 0.42);
    let s = Stroke::new(2.0f32, col);
    p.line_segment([egui::pos2(c.x - w / 2.0 - 2.0, c.y - h), egui::pos2(c.x + w / 2.0 + 2.0, c.y - h)], s);
    p.line_segment([egui::pos2(c.x - w / 2.0 - 2.0, c.y + h), egui::pos2(c.x + w / 2.0 + 2.0, c.y + h)], s);
    let glass = vec![
        egui::pos2(c.x - w / 2.0, c.y - h),
        egui::pos2(c.x + w / 2.0, c.y - h),
        egui::pos2(c.x + 1.5, c.y),
        egui::pos2(c.x + w / 2.0, c.y + h),
        egui::pos2(c.x - w / 2.0, c.y + h),
        egui::pos2(c.x - 1.5, c.y),
        egui::pos2(c.x - w / 2.0, c.y - h),
    ];
    p.add(egui::Shape::line(glass, s));
    let f = (now.timestamp() % 60) as f32 / 60.0;
    let top_h = h * 0.8 * (1.0 - f);
    let bot_h = h * 0.8 * f;
    let tw = w * 0.8 * (top_h / h);
    if top_h > 1.0 {
        p.add(egui::Shape::convex_polygon(
            vec![egui::pos2(c.x - tw / 2.0, c.y - top_h), egui::pos2(c.x + tw / 2.0, c.y - top_h), egui::pos2(c.x, c.y - 1.0)],
            col,
            Stroke::NONE,
        ));
    }
    if bot_h > 1.0 {
        p.add(egui::Shape::convex_polygon(
            vec![egui::pos2(c.x - w * 0.4, c.y + h - 1.0), egui::pos2(c.x + w * 0.4, c.y + h - 1.0), egui::pos2(c.x, c.y + h - bot_h)],
            col,
            Stroke::NONE,
        ));
    }
}

fn decision_bar(app: &mut App, ui: &mut egui::Ui, sc: &Scheme, i: &Item) {
    match i.mode() {
        Mode::Closed => {
            card(ui, sc, |ui| {
                ui.horizontal_wrapped(|ui| {
                    status_chip(ui, sc, &i.status);
                    let by: Vec<String> = i.decided_by.iter().map(|d| app.decider(d)).collect();
                    let mut t = String::new();
                    if !by.is_empty() {
                        t.push_str(&format!("by {} ", by.join(", ")));
                    }
                    if i.decided_at.is_some() {
                        t.push_str(&format!("on {}", timing::local(i.decided_at)));
                    }
                    ui.label(RichText::new(t).color(sc.on_surface_variant));
                });
                if !i.decision_reason.is_empty() {
                    ui.label(RichText::new(format!("Note: {}", i.decision_reason)).color(sc.on_surface));
                }
            });
        }
        Mode::ReadOnly => {
            egui::Frame::new().fill(sc.tertiary_container).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("💲").size(22.0).color(sc.on_tertiary_container));
                    ui.vertical(|ui| {
                        ui.label(RichText::new("This one moves money or signs for a wallet").strong().color(sc.on_tertiary_container));
                        ui.label(
                            RichText::new("Approvals Inbox shows it so you know it's waiting, but never decides it. Use 1claw.co, where the payment step-up happens.")
                                .color(sc.on_tertiary_container),
                        );
                    });
                });
                right_row(ui, |ui| {
                    if ui.add(sc.filled("🔗  Decide on 1claw.co")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("{DASHBOARD_URL}/{}", i.id)));
                    }
                });
            });
        }
        Mode::Decide | Mode::RejectOnly => {
            let busy = app.deciding.as_deref() == Some(&i.id);
            card(ui, sc, |ui| {
                if i.mode() == Mode::Decide {
                    ui.horizontal(|ui| {
                        field_label(ui, sc, "NOTE FOR THE RECORD (OPTIONAL)");
                        if i.needs_step_up() {
                            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 18.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let t = if i.high_risk() { "🔒 high risk: approving asks you to confirm + step-up" } else { "🔒 approving asks for a step-up" };
                                ui.label(RichText::new(t).small().color(sc.on_surface_variant));
                            });
                        }
                    });
                    ui.add(
                        egui::TextEdit::singleline(&mut app.note)
                            .hint_text("e.g. one read only, rotate after")
                            .margin(Margin::symmetric(12, 8))
                            .desired_width(f32::INFINITY),
                    );
                } else {
                    ui.label(
                        RichText::new("Approving a link request needs your passkey, so it opens in the browser. Denying works from here.")
                            .color(sc.on_surface_variant),
                    );
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 44.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let approve_label = if i.mode() == Mode::RejectOnly { "🔗  Approve in browser" } else { "✔  Approve   A" };
                        let a = egui::Button::new(RichText::new(approve_label).strong().color(sc.on_primary))
                            .fill(sc.primary)
                            .corner_radius(CornerRadius::same(20))
                            .min_size(egui::vec2(150.0, 42.0));
                        if ui.add_enabled(!busy, a).clicked() {
                            app.approve(&i.id);
                        }
                        let r = egui::Button::new(RichText::new(if i.mode() == Mode::RejectOnly { "✖  Deny   R" } else { "✖  Reject   R" }).strong().color(sc.error))
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::new(1.5f32, sc.error))
                            .corner_radius(CornerRadius::same(20))
                            .min_size(egui::vec2(130.0, 42.0));
                        if ui.add_enabled(!busy, r).clicked() {
                            app.reject(&i.id);
                        }
                        if busy {
                            ui.add(egui::Spinner::new().color(sc.primary));
                        }
                    });
                });
            });
        }
    }
}

// --- history ---

fn history_view(app: &mut App, ctx: &egui::Context, sc: &Scheme) {
    let rows = history_rows(app);
    if app.hist_selected.as_ref().is_none_or(|s| !rows.iter().any(|r| &r.id == s)) {
        app.hist_selected = rows.first().map(|i| i.id.clone());
    }
    list_panel(ctx, sc, "history_list", |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Decided").size(18.0).color(sc.on_surface));
            chip(ui, sc, &format!("{} of {}", rows.len(), app.history.len()), Role::Neutral);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 28.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(sc.text_button("⟳", sc.on_surface_variant)).on_hover_text("Reload").clicked() {
                    app.load_history();
                }
                if !app.filter.is_default() && ui.add(sc.text_button("Clear filters", sc.primary)).clicked() {
                    app.filter = Default::default();
                }
            });
        });
        ui.add_space(4.0);
        segmented(ui, sc, &mut app.filter.outcome, &[(Outcome::All, "All"), (Outcome::Approved, "Approved"), (Outcome::Rejected, "Rejected"), (Outcome::Lapsed, "Expired")]);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let names: Vec<(String, String)> = app.agents.iter().map(|a| (a.id.clone(), a.name.clone())).collect();
            let cur = app.filter.agent.as_ref().and_then(|a| app.agent_name(a)).unwrap_or_else(|| "Every agent".into());
            egui::ComboBox::from_id_salt("agent_filter").selected_text(format!("👤 {cur}")).width(170.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut app.filter.agent, None, "Every agent");
                for (id, n) in names {
                    ui.selectable_value(&mut app.filter.agent, Some(id), n);
                }
            });
            ui.add(egui::TextEdit::singleline(&mut app.filter.text).hint_text("🔍 search").margin(Margin::symmetric(10, 7)).desired_width(f32::INFINITY));
        });
        ui.add_space(6.0);
        let mut clicked = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if let Some(e) = &app.history_error {
                ui.label(RichText::new(format!("⚠ {e}")).color(sc.error));
            } else if rows.is_empty() {
                ui.label(RichText::new(if app.history.is_empty() { "Nothing decided yet." } else { "Nothing matches these filters." }).color(sc.on_surface_variant));
            }
            for i in &rows {
                if row(app, ui, sc, i, app.hist_selected.as_deref() == Some(&i.id), true).clicked() {
                    clicked = Some(i.id.clone());
                }
            }
        });
        if clicked.is_some() {
            app.hist_selected = clicked;
        }
    });
    egui::CentralPanel::default().frame(pane(sc)).show(ctx, |ui| {
        sheet(ui, sc, |ui| match app.hist_selected.clone().and_then(|s| app.history.iter().find(|i| i.id == s).cloned()) {
            Some(i) => detail(app, ui, sc, &i),
            None => empty(ui, sc, "📜", "History", "Approved, rejected and expired requests, with who decided and why."),
        });
    });
}

// --- agents ---

fn agents_view(app: &mut App, ctx: &egui::Context, sc: &Scheme) {
    if app.agent_selected.as_ref().is_none_or(|s| !app.agents.iter().any(|a| &a.id == s)) {
        app.agent_selected = app.agents.first().map(|a| a.id.clone());
    }
    let stats = filter::stats(app.pending.iter().chain(app.history.iter()));
    list_panel(ctx, sc, "agents_list", |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Agents").size(18.0).color(sc.on_surface));
            chip(ui, sc, &app.agents.len().to_string(), Role::Neutral);
        });
        ui.label(RichText::new("What each agent has to ask you about. Read-only: rules are edited on 1claw.co.").small().color(sc.on_surface_variant));
        ui.add_space(6.0);
        let mut clicked = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for a in &app.agents {
                let sel = app.agent_selected.as_deref() == Some(&a.id);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 60.0), egui::Sense::click());
                let p = ui.painter();
                let bg = if sel { sc.secondary_container } else if resp.hovered() { theme::mix(sc.surface, sc.on_surface, 0.06) } else { sc.surface };
                p.rect_filled(rect, CornerRadius::same(16), bg);
                let ic = egui::Rect::from_min_size(rect.min + egui::vec2(12.0, 12.0), egui::vec2(36.0, 36.0));
                p.circle_filled(ic.center(), 18.0, if a.is_active { sc.primary_container } else { sc.surface_container_highest });
                let initial: String = a.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                p.text(ic.center(), egui::Align2::CENTER_CENTER, initial, egui::FontId::proportional(16.0), sc.on_primary_container);
                let fg = if sel { sc.on_secondary_container } else { sc.on_surface };
                p.text(egui::pos2(ic.right() + 12.0, rect.top() + 20.0), egui::Align2::LEFT_CENTER, &a.name, egui::FontId::proportional(15.0), fg);
                let n_rules = rules::action_rules(a.action_approval_policy.as_ref()).len() + rules::other_gates(a).len();
                let s = stats.get(&a.id).copied().unwrap_or_default();
                let sub = format!(
                    "{} · {} rule{} · {} decided",
                    if a.is_active { "active" } else { "inactive" },
                    n_rules,
                    if n_rules == 1 { "" } else { "s" },
                    s.decided()
                );
                p.text(egui::pos2(ic.right() + 12.0, rect.top() + 41.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(12.0), sc.on_surface_variant);
                if s.pending > 0 {
                    let c = egui::pos2(rect.right() - 26.0, rect.center().y);
                    p.rect_filled(egui::Rect::from_center_size(c, egui::vec2(30.0, 22.0)), CornerRadius::same(11), sc.primary);
                    p.text(c, egui::Align2::CENTER_CENTER, s.pending.to_string(), egui::FontId::proportional(12.5), sc.on_primary);
                }
                if resp.clicked() {
                    clicked = Some(a.id.clone());
                }
            }
        });
        if clicked.is_some() {
            app.agent_selected = clicked;
        }
    });
    egui::CentralPanel::default().frame(pane(sc)).show(ctx, |ui| {
        sheet(ui, sc, |ui| {
            let Some(a) = app.agent_selected.clone().and_then(|s| app.agents.iter().find(|a| a.id == s).cloned()) else {
                return empty(ui, sc, "👤", "No agents", "Agents in your 1Claw org show up here with their approval rules.");
            };
            ui.horizontal(|ui| {
                theme::icon_tile(ui, sc, "👤", 52.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&a.name).size(22.0).color(sc.on_surface));
                    let mut sub = a.description.clone();
                    if sub.is_empty() {
                        sub = format!("agent {}", short(&a.id));
                    }
                    ui.label(RichText::new(sub).color(sc.on_surface_variant));
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                chip(ui, sc, if a.is_active { "active" } else { "inactive" }, if a.is_active { Role::Success } else { Role::Error });
                if a.agent_type == "child" {
                    chip(ui, sc, "child agent", Role::Neutral);
                }
                if a.intents_api_enabled {
                    chip(ui, sc, "intents api", Role::Tertiary);
                }
                if a.execution_intents_enabled {
                    chip(ui, sc, "execution intents", Role::Secondary);
                }
            });
            let s = stats.get(&a.id).copied().unwrap_or_default();
            section(ui, sc, "Track record");
            card(ui, sc, |ui| {
                ui.horizontal(|ui| {
                    for (n, label, col) in [
                        (s.pending, "waiting", sc.primary),
                        (s.approved, "approved", sc.success),
                        (s.rejected, "rejected", sc.error),
                        (s.lapsed, "expired / cancelled", sc.on_surface_variant),
                    ] {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(n.to_string()).size(24.0).strong().color(col));
                            ui.label(RichText::new(label).small().color(sc.on_surface_variant));
                        });
                        ui.add_space(26.0);
                    }
                });
                let kinds = filter::asks_by_kind(app.pending.iter().chain(app.history.iter()), &a.id);
                if !kinds.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("asks for").small().color(sc.on_surface_variant));
                        for (k, n) in kinds {
                            chip(ui, sc, &format!("{} {} × {n}", k.icon(), k.label()), if k.moves_money() { Role::Tertiary } else { Role::Neutral });
                        }
                    });
                }
            });
            section(ui, sc, "Scopes");
            if a.scopes.is_empty() {
                ui.label(RichText::new("No scopes: only what policies grant.").color(sc.on_surface_variant));
            } else {
                ui.horizontal_wrapped(|ui| {
                    for sc_ in &a.scopes {
                        chip(ui, sc, sc_, Role::Secondary);
                    }
                });
            }
            section(ui, sc, "Approval rules");
            let mut list = rules::action_rules(a.action_approval_policy.as_ref());
            list.extend(rules::other_gates(&a));
            if list.is_empty() {
                ui.label(RichText::new("No per-agent rules. Control-plane requests (secret access, policies, bindings) still come to you.").color(sc.on_surface_variant));
            } else {
                card(ui, sc, |ui| {
                    for r in &list {
                        ui.horizontal(|ui| {
                            cell(ui, 200.0, |ui| ui.add(egui::Label::new(RichText::new(&r.what).monospace().color(sc.on_surface)).truncate()));
                            let (t, role) = match r.mode.as_str() {
                                "approve" => ("asks you", Role::Primary),
                                "deny" => ("blocked", Role::Error),
                                "allow" => ("allowed", Role::Success),
                                "limit" => ("limited", Role::Tertiary),
                                m => (m, Role::Neutral),
                            };
                            cell(ui, 90.0, |ui| chip(ui, sc, t, role));
                            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 28.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.add(egui::Label::new(RichText::new(&r.when).color(sc.on_surface_variant)).wrap());
                            });
                        });
                    }
                });
            }
            section(ui, sc, "Recent requests");
            let mut recent: Vec<Item> = app.pending.iter().chain(app.history.iter()).filter(|i| i.agent_id.as_deref() == Some(&a.id)).cloned().collect();
            filter::sort_newest(&mut recent);
            if recent.is_empty() {
                ui.label(RichText::new("None in the last 200 requests.").color(sc.on_surface_variant));
            }
            let mut open = None;
            for i in recent.iter().take(6) {
                ui.horizontal(|ui| {
                    cell(ui, 110.0, |ui| status_chip(ui, sc, &i.status));
                    cell(ui, 90.0, |ui| ui.label(RichText::new(timing::ago(i.created_at, chrono::Utc::now())).small().color(sc.on_surface_variant)));
                    if ui.add(egui::Label::new(RichText::new(format!("{}  {}", i.kind.icon(), i.title)).color(sc.on_surface)).sense(egui::Sense::click()).truncate()).clicked() {
                        open = Some(i.clone());
                    }
                });
            }
            if let Some(i) = open {
                if i.status.is_pending() {
                    app.selected = Some(i.id.clone());
                    app.set_tab(Tab::Inbox);
                } else {
                    app.hist_selected = Some(i.id.clone());
                    app.filter = Default::default();
                    app.set_tab(Tab::History);
                }
            }
        });
    });
}

// --- notification targets ---

fn target_line(t: &crate::api::Target) -> (String, &'static str) {
    let c = &t.config;
    let get = |k: &str| c.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    match t.target_type.as_str() {
        "sms" => (get("phone_number"), "📱"),
        "email" => (get("email"), "✉"),
        "webhook" => (get("url"), "🌐"),
        "expo" => (get("push_token"), "📱"),
        _ => (c.to_string(), "🔔"),
    }
}

fn targets_view(app: &mut App, ui: &mut egui::Ui, sc: &Scheme) {
    ui.horizontal(|ui| {
        theme::icon_tile(ui, sc, "🔔", 48.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("Notification targets").size(22.0).color(sc.on_surface));
            ui.label(RichText::new("Where else your approval requests go. Add new ones on 1claw.co; remove stale ones here.").color(sc.on_surface_variant));
        });
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 48.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(sc.text_button("⟳ Reload", sc.primary)).clicked() {
                app.load_targets();
            }
        });
    });
    ui.add_space(14.0);
    if let Some(e) = &app.targets_error {
        ui.label(RichText::new(format!("⚠ {e}")).color(sc.error));
        return;
    }
    if app.targets.is_empty() {
        ui.label(RichText::new("No targets: approvals only reach you here, in the dashboard and by email.").color(sc.on_surface_variant));
        return;
    }
    ui.horizontal(|ui| {
        for (w, h) in [(36.0, ""), (80.0, "TYPE"), (310.0, "DESTINATION"), (200.0, "EVENTS"), (190.0, "STATE")] {
            cell(ui, w, |ui| ui.label(RichText::new(h).small().strong().color(sc.on_surface_variant)));
        }
    });
    ui.separator();
    let targets = app.targets.clone();
    for t in &targets {
        let (dest, icon) = target_line(t);
        ui.horizontal(|ui| {
            cell(ui, 36.0, |ui| ui.label(RichText::new(icon).size(18.0).color(sc.primary)));
            cell(ui, 80.0, |ui| ui.label(RichText::new(&t.target_type).color(sc.on_surface)));
            cell(ui, 310.0, |ui| {
                ui.add(egui::Label::new(RichText::new(&dest).monospace().color(sc.on_surface)).truncate());
            });
            cell(ui, 200.0, |ui| {
                let ev = if t.events.is_empty() { "every event".to_string() } else { t.events.join(", ") };
                ui.add(egui::Label::new(RichText::new(ev).small().color(sc.on_surface_variant)).truncate());
            });
            cell(ui, 190.0, |ui| {
                if t.verified {
                    chip(ui, sc, "✔ verified", Role::Success);
                } else if t.target_type == "sms" {
                    chip(ui, sc, "unverified", Role::Tertiary);
                } else {
                    chip(ui, sc, "unverified", Role::Neutral);
                }
                if !t.is_active {
                    chip(ui, sc, "paused", Role::Neutral);
                }
            });
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 28.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(sc.text_button("🗑", sc.error).min_size(egui::vec2(32.0, 28.0))).on_hover_text("Remove").clicked() {
                    app.remove_target = Some(t.id.clone());
                }
            });
        });
        if let Some(a) = t.agent_id.as_ref().and_then(|a| app.agent_name(a)) {
            ui.horizontal(|ui| {
                ui.add_space(126.0);
                ui.label(RichText::new(format!("sends {a}'s SMS approvals")).small().color(sc.on_surface_variant));
            });
        }
        ui.add_space(4.0);
    }
}

// --- dialogs ---

fn confirm_dialog(app: &mut App, ctx: &egui::Context, sc: &Scheme) {
    let Some(c) = &app.confirm else { return };
    let Some(i) = app.find(&c.id).cloned() else {
        app.confirm = None;
        return;
    };
    let mut close = ctx.input(|k| k.key_pressed(egui::Key::Escape));
    let mut go = false;
    let who = app.who(&i);
    let title = if i.high_risk() { "Approve a high-risk request?" } else { "Confirm approval" };
    dialog(ctx, title, |ui| {
        ui.set_width(480.0);
        let c = app.confirm.as_mut().unwrap();
        card(ui, sc, |ui| {
            ui.horizontal(|ui| {
                kind_tile(ui, sc, &i, 40.0);
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(RichText::new(&i.title).strong().color(sc.on_surface)).wrap());
                    ui.label(RichText::new(format!("{who} · {}", i.kind.label())).small().color(sc.on_surface_variant));
                });
            });
            if !i.target.is_empty() {
                ui.label(RichText::new(&i.target).monospace().color(sc.on_surface));
            }
            ui.horizontal(|ui| risk_chip(ui, sc, &i));
        });
        ui.add_space(8.0);
        if i.high_risk() {
            ui.checkbox(&mut c.checked, "I read the payload and the agent's reason");
        }
        if c.ask_step_up {
            ui.add_space(4.0);
            field_label(ui, sc, "STEP-UP · ACCOUNT PASSWORD OR rat_ RE-AUTH TOKEN");
            let r = ui.add(
                egui::TextEdit::singleline(&mut c.step_up)
                    .password(true)
                    .hint_text(if i.high_risk() { "rat_... (passkey or TOTP re-auth)" } else { "password or rat_..." })
                    .margin(Margin::symmetric(12, 9))
                    .desired_width(f32::INFINITY),
            );
            if r.lost_focus() && ui.input(|k| k.key_pressed(egui::Key::Enter)) {
                go = true;
            }
            ui.label(
                RichText::new(if i.high_risk() {
                    "Tier 3 takes only a passkey or TOTP re-auth token. Sent once as X-Auth-Confirm, never saved."
                } else {
                    "1Claw asks for this from risk tier 2 up. Sent once as X-Auth-Confirm, never saved."
                })
                .small()
                .color(sc.on_surface_variant),
            );
        }
        if let Some(e) = &c.error {
            ui.add_space(6.0);
            egui::Frame::new().fill(sc.error_container).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("⚠ {e}")).color(sc.on_error_container));
            });
        }
        ui.add_space(12.0);
        let ok = (!i.high_risk() || c.checked) && (!c.ask_step_up || !c.step_up.trim().is_empty()) && !c.busy;
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(ok, sc.filled(if c.busy { "Approving..." } else { "✔  Approve" })).clicked() {
                go = true;
            }
            if ui.add(sc.text_button("Cancel", sc.primary)).clicked() {
                close = true;
            }
        });
        if go && !ok {
            go = false;
        }
    });
    if go {
        let c = app.confirm.as_mut().unwrap();
        c.busy = true;
        c.error = None;
        let (id, s) = (c.id.clone(), c.step_up.trim().to_string());
        c.step_up.clear();
        app.send_decision(&id, true, Some(s).filter(|s| !s.is_empty()));
    } else if close {
        app.confirm = None;
    }
}

fn link_dialog(app: &mut App, ctx: &egui::Context, sc: &Scheme) {
    let Some(f) = &mut app.link_form else { return };
    let mut close = ctx.input(|k| k.key_pressed(egui::Key::Escape));
    let mut go = None;
    dialog(ctx, "Open an approval link", |ui| {
        ui.set_width(500.0);
        ui.label(
            RichText::new("Secret reveals and delegations for connected platforms (Claude, ChatGPT...) arrive as a link with a one-time token. Paste it to see the request here and deny it if it isn't yours.")
                .color(sc.on_surface_variant),
        );
        ui.add_space(8.0);
        let r = ui.add(
            egui::TextEdit::singleline(&mut f.url)
                .hint_text("https://1claw.co/.../reveal-approvals/<id>?t=...")
                .margin(Margin::symmetric(12, 9))
                .desired_width(f32::INFINITY),
        );
        if let Some(e) = &f.error {
            ui.label(RichText::new(format!("⚠ {e}")).color(sc.error));
        }
        ui.add_space(10.0);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let ok = !f.url.trim().is_empty() && !f.busy;
            let enter = r.lost_focus() && ui.input(|k| k.key_pressed(egui::Key::Enter));
            if (ui.add_enabled(ok, sc.filled(if f.busy { "Opening..." } else { "Open" })).clicked() || enter) && ok {
                go = Some(f.url.trim().to_string());
            }
            if ui.add(sc.text_button("Cancel", sc.primary)).clicked() {
                close = true;
            }
        });
    });
    if let Some(u) = go {
        app.open_link(u);
    } else if close {
        app.link_form = None;
    }
}

fn remove_dialog(app: &mut App, ctx: &egui::Context, sc: &Scheme) {
    let Some(id) = app.remove_target.clone() else { return };
    let Some(t) = app.targets.iter().find(|t| t.id == id).cloned() else {
        app.remove_target = None;
        return;
    };
    let mut close = ctx.input(|k| k.key_pressed(egui::Key::Escape));
    let mut go = false;
    dialog(ctx, "Remove notification target?", |ui| {
        ui.set_width(440.0);
        let (dest, icon) = target_line(&t);
        ui.label(RichText::new(format!("{icon}  {} · {dest}", t.target_type)).monospace().color(sc.on_surface));
        ui.add_space(6.0);
        ui.label(RichText::new("Approval requests stop going there. Adding it back (and verifying an SMS number again) happens on 1claw.co.").color(sc.on_surface_variant));
        ui.add_space(12.0);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(sc.danger("🗑  Remove")).clicked() {
                go = true;
            }
            if ui.add(sc.text_button("Cancel", sc.primary)).clicked() {
                close = true;
            }
        });
    });
    if go {
        app.remove_target = None;
        app.bg(move |c| vec![Msg::TargetRemoved(id.clone(), c.delete_target(&id))]);
    } else if close {
        app.remove_target = None;
    }
}

