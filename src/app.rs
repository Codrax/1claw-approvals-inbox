use crate::api::{Agent, Client, Credentials, LinkKind, Me, Target, parse_link};
use crate::config::{DEFAULT_SEED, Settings};
use crate::fetch;
use crate::filter::{self, Filter};
use crate::inbox::{Item, Mode};
use crate::theme::{self, Role, chip, dialog, field_label};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Inbox,
    History,
    Agents,
    Targets,
}

pub enum Msg {
    Connected(Result<(Client, Me, Vec<Agent>), String>),
    Polled(Result<Vec<Item>, String>),
    History(Result<Vec<Item>, String>),
    Agents(Vec<Agent>),
    Targets(Result<Vec<Target>, String>),
    Decided { id: String, approve: bool, result: Result<Item, String> },
    LinkOpened(Result<(Item, String), String>),
    LinkDenied(String, Result<(), String>),
    TargetRemoved(String, Result<(), String>),
    Done,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct Account {
    pub open: bool,
    pub key: String,
    pub error: Option<String>,
    pub busy: bool,
}

/// the approve dialog for risky requests
pub struct Confirm {
    pub id: String,
    pub step_up: String,
    pub checked: bool,
    pub error: Option<String>,
    pub busy: bool,
    /// show the step-up field even below tier 2 (the server asked for it)
    pub ask_step_up: bool,
}

#[derive(Default)]
pub struct LinkForm {
    pub url: String,
    pub error: Option<String>,
    pub busy: bool,
}

pub struct App {
    pub settings: Settings,
    pub client: Option<Arc<Mutex<Client>>>,
    pub account: Account,
    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub ctx: egui::Context,
    pub busy: usize,

    pub me: Option<Me>,
    pub agents: Vec<Agent>,
    /// the server's pending queue
    pub pending: Vec<Item>,
    /// reveal / delegation requests opened from a pasted link (memory only)
    pub links: Vec<Item>,
    pub link_urls: HashMap<String, String>,
    pub history: Vec<Item>,
    pub history_loaded: bool,
    pub history_error: Option<String>,
    pub targets: Vec<Target>,
    pub targets_loaded: bool,
    pub targets_error: Option<String>,

    seen: HashSet<String>,
    first_poll: bool,
    pub polling: bool,
    pub last_poll: Option<Instant>,
    pub poll_error: Option<String>,
    /// arrival time of requests that came in while the app was open
    pub fresh: HashMap<String, Instant>,

    pub tab: Tab,
    pub selected: Option<String>,
    pub hist_selected: Option<String>,
    pub agent_selected: Option<String>,
    pub note: String,
    pub search: String,
    pub filter: Filter,
    pub deciding: Option<String>,
    pub confirm: Option<Confirm>,
    pub link_form: Option<LinkForm>,
    pub remove_target: Option<String>,
    pub toast: Option<Toast>,
    title_count: Option<usize>,
    sized: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        let settings = Settings::load();
        theme::apply(&cc.egui_ctx, settings.seed, settings.dark);
        let (tx, rx) = channel();
        let mut app = Self {
            settings,
            client: None,
            account: Account { open: false, key: String::new(), error: None, busy: false },
            tx,
            rx,
            ctx: cc.egui_ctx.clone(),
            busy: 0,
            me: None,
            agents: vec![],
            pending: vec![],
            links: vec![],
            link_urls: HashMap::new(),
            history: vec![],
            history_loaded: false,
            history_error: None,
            targets: vec![],
            targets_loaded: false,
            targets_error: None,
            seen: HashSet::new(),
            first_poll: true,
            polling: false,
            last_poll: None,
            poll_error: None,
            fresh: HashMap::new(),
            tab: Tab::Inbox,
            selected: None,
            hist_selected: None,
            agent_selected: None,
            note: String::new(),
            search: String::new(),
            filter: Filter::default(),
            deciding: None,
            confirm: None,
            link_form: None,
            remove_target: None,
            toast: None,
            title_count: None,
            sized: false,
        };
        match app.settings.key() {
            Some(k) => app.connect(k, false),
            None => app.account.open = true,
        }
        app
    }

    pub fn info(&mut self, t: impl Into<String>) {
        self.toast = Some(Toast { text: t.into(), error: false, at: Instant::now() });
    }

    pub fn error(&mut self, t: impl Into<String>) {
        self.toast = Some(Toast { text: t.into(), error: true, at: Instant::now() });
    }

    pub fn agent_name(&self, id: &str) -> Option<String> {
        self.agents.iter().find(|a| a.id == id).map(|a| a.name.clone())
    }

    pub fn who(&self, i: &Item) -> String {
        i.who(|id| self.agent_name(id))
    }

    /// "you (alex@acme.dev)" or a short id
    pub fn decider(&self, id: &str) -> String {
        match &self.me {
            Some(m) if m.id == id => {
                if m.email.is_empty() { "you".into() } else { format!("you ({})", m.email) }
            }
            _ => format!("user {}", crate::inbox::short(id)),
        }
    }

    /// pending queue + pending link requests, newest first
    pub fn inbox(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self.pending.iter().chain(self.links.iter().filter(|l| l.status.is_pending())).collect();
        v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        // pasted links have no creation time: keep them on top, they were just opened
        v.sort_by_key(|i| i.created_at.is_some());
        v
    }

    pub fn find(&self, id: &str) -> Option<&Item> {
        self.pending.iter().chain(self.links.iter()).chain(self.history.iter()).find(|i| i.id == id)
    }

    pub fn connect(&mut self, key: String, from_form: bool) {
        if from_form {
            self.settings.api_key = if self.settings.remember { key.trim().to_string() } else { String::new() };
            self.settings.save();
        }
        self.account.busy = true;
        self.account.error = None;
        let creds = Credentials::new(&self.settings.base(), &key);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let mut c = Client::new(creds);
            let r = c.login().and_then(|_| {
                if c.kind() == crate::api::KeyKind::Agent {
                    return Err("that's an agent key (ocv_). Approvals are decided by a human: use your personal 1ck_ key.".into());
                }
                let me = c.me().unwrap_or_default();
                let agents = c.agents().unwrap_or_default();
                Ok((me, agents))
            });
            let _ = tx.send(Msg::Connected(r.map(|(me, a)| (c, me, a))));
            ctx.request_repaint();
        });
    }

    /// Run something against 1Claw on a worker thread.
    pub fn bg(&mut self, f: impl FnOnce(&mut Client) -> Vec<Msg> + Send + 'static) {
        let Some(c) = self.client.clone() else {
            self.account.open = true;
            return;
        };
        self.busy += 1;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let msgs = f(&mut c.lock().unwrap());
            for m in msgs {
                let _ = tx.send(m);
            }
            let _ = tx.send(Msg::Done);
            ctx.request_repaint();
        });
    }

    /// Polls quietly (no spinner), on its own thread.
    pub fn poll(&mut self) {
        let Some(c) = self.client.clone() else { return };
        if self.polling {
            return;
        }
        self.polling = true;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = fetch::pending(&mut c.lock().unwrap());
            let _ = tx.send(Msg::Polled(r));
            ctx.request_repaint();
        });
    }

    pub fn load_history(&mut self) {
        self.history_loaded = true;
        self.bg(|c| {
            let mut msgs = vec![Msg::History(fetch::history(c, 200))];
            if let Ok(a) = c.agents() {
                msgs.push(Msg::Agents(a));
            }
            msgs
        });
    }

    pub fn load_targets(&mut self) {
        self.targets_loaded = true;
        self.bg(|c| vec![Msg::Targets(c.targets())]);
    }

    pub fn set_tab(&mut self, t: Tab) {
        self.tab = t;
        match t {
            Tab::History | Tab::Agents if !self.history_loaded => self.load_history(),
            Tab::Targets if !self.targets_loaded => self.load_targets(),
            _ => {}
        }
    }

    // --- deciding ---

    /// A / the Approve button
    pub fn approve(&mut self, id: &str) {
        let Some(i) = self.find(id).cloned() else { return };
        match i.mode() {
            Mode::Decide if i.needs_step_up() || i.high_risk() => {
                self.confirm = Some(Confirm { id: i.id.clone(), step_up: String::new(), checked: false, error: None, busy: false, ask_step_up: i.needs_step_up() });
            }
            Mode::Decide => self.send_decision(&i.id, true, None),
            Mode::RejectOnly => {
                if let Some(u) = self.link_urls.get(&i.id) {
                    self.ctx.open_url(egui::OpenUrl::new_tab(u));
                    self.info("Opened the link: approving needs your passkey in the browser");
                }
            }
            Mode::ReadOnly => self.error("This one moves money or signs: decide it on 1claw.co"),
            Mode::Closed => {}
        }
    }

    /// R / the Reject button
    pub fn reject(&mut self, id: &str) {
        let Some(i) = self.find(id).cloned() else { return };
        match i.mode() {
            Mode::Decide => self.send_decision(&i.id, false, None),
            Mode::RejectOnly => {
                let (Some(token), kind) = (i.link.clone(), if i.source == crate::inbox::Source::Reveal { LinkKind::Reveal } else { LinkKind::Delegation }) else {
                    return;
                };
                let id = i.id.clone();
                self.deciding = Some(id.clone());
                self.bg(move |c| vec![Msg::LinkDenied(id.clone(), c.deny_link(kind, &id, &token))]);
            }
            Mode::ReadOnly => self.error("This one moves money or signs: decide it on 1claw.co"),
            Mode::Closed => {}
        }
    }

    pub fn send_decision(&mut self, id: &str, approve: bool, step_up: Option<String>) {
        if self.deciding.is_some() {
            return;
        }
        let (id, note) = (id.to_string(), self.note.clone());
        self.deciding = Some(id.clone());
        self.bg(move |c| {
            let r = c.decide(&id, if approve { "approve" } else { "reject" }, &note, step_up.as_deref()).map(|a| Item::from_approval(&a));
            vec![Msg::Decided { id, approve, result: r }]
        });
    }

    pub fn open_link(&mut self, url: String) {
        let Some((kind, id, token)) = parse_link(&url) else {
            if let Some(f) = &mut self.link_form {
                f.error = Some("that doesn't look like a reveal or delegation approval link (it needs the id and ?t=...)".into());
            }
            return;
        };
        if let Some(f) = &mut self.link_form {
            f.busy = true;
            f.error = None;
        }
        self.bg(move |c| {
            let r = c.link_request(kind, &id, &token).map(|r| (Item::from_link(kind, &id, &token, &r), url));
            vec![Msg::LinkOpened(r)]
        });
    }

    /// next / previous in whatever list is showing
    pub fn step(&mut self, d: i32) {
        let ids: Vec<String> = match self.tab {
            Tab::Inbox => crate::ui::inbox_rows(self).iter().map(|i| i.id.clone()).collect(),
            Tab::History => crate::ui::history_rows(self).iter().map(|i| i.id.clone()).collect(),
            Tab::Agents => self.agents.iter().map(|a| a.id.clone()).collect(),
            Tab::Targets => return,
        };
        if ids.is_empty() {
            return;
        }
        let cur = match self.tab {
            Tab::Inbox => &mut self.selected,
            Tab::History => &mut self.hist_selected,
            _ => &mut self.agent_selected,
        };
        let pos = cur.as_ref().and_then(|c| ids.iter().position(|i| i == c));
        let next = match pos {
            Some(p) => (p as i32 + d).clamp(0, ids.len() as i32 - 1) as usize,
            None => 0,
        };
        *cur = Some(ids[next].clone());
        self.note.clear();
    }

    fn after_decision(&mut self, mut item: Item) {
        self.pending.retain(|i| i.id != item.id);
        self.links.retain(|i| i.id != item.id);
        if self.selected.as_deref() == Some(&item.id) {
            self.selected = crate::ui::inbox_rows(self).first().map(|i| i.id.clone());
        }
        if item.decided_at.is_none() {
            item.decided_at = Some(chrono::Utc::now());
        }
        self.history.retain(|i| i.id != item.id);
        self.history.insert(0, item);
        self.note.clear();
    }

    fn notify(&self, title: &str, body: &str) {
        if !self.settings.desktop_notify {
            return;
        }
        let (title, body) = (title.to_string(), body.to_string());
        // can block on some desktops, keep it off the ui thread
        std::thread::spawn(move || {
            let _ = notify_rust::Notification::new().appname("Approvals Inbox").summary(&title).body(&body).show();
        });
    }

    fn handle(&mut self, m: Msg) {
        match m {
            Msg::Connected(Ok((client, me, agents))) => {
                self.client = Some(Arc::new(Mutex::new(client)));
                self.me = Some(me);
                self.agents = agents;
                self.account = Account { open: false, key: String::new(), error: None, busy: false };
                self.seen.clear();
                self.first_poll = true;
                self.poll();
                // the agents' track records come from here
                self.load_history();
            }
            Msg::Connected(Err(e)) => {
                self.account.busy = false;
                self.account.error = Some(e);
                self.account.open = true;
            }
            Msg::Polled(r) => {
                self.polling = false;
                self.last_poll = Some(Instant::now());
                match r {
                    Ok(items) => {
                        self.poll_error = None;
                        let first = self.first_poll;
                        self.first_poll = false;
                        let new: Vec<Item> = filter::arrivals(&mut self.seen, &items, first).into_iter().cloned().collect();
                        let gone = filter::departed(&self.pending, &items);
                        self.pending = items;
                        if !gone.is_empty() {
                            // decided somewhere else (email link, dashboard) or expired
                            self.history_loaded = false;
                            if self.tab == Tab::History || self.tab == Tab::Agents {
                                self.load_history();
                            }
                        }
                        if new.iter().any(|i| i.agent_id.as_ref().is_some_and(|a| self.agent_name(a).is_none())) {
                            self.bg(|c| c.agents().map(|a| vec![Msg::Agents(a)]).unwrap_or_default());
                        }
                        for i in &new {
                            self.fresh.insert(i.id.clone(), Instant::now());
                        }
                        match new.len() {
                            0 => {}
                            1 => {
                                let i = &new[0];
                                let who = self.who(i);
                                self.info(format!("🔔  {who}: {}", i.title));
                                self.notify(&format!("{who} is asking"), &i.title);
                            }
                            n => {
                                self.info(format!("🔔  {n} new requests"));
                                self.notify(&format!("{n} new approval requests"), &new.iter().map(|i| i.title.clone()).collect::<Vec<_>>().join("\n"));
                            }
                        }
                        if self.selected.as_ref().is_none_or(|s| self.find(s).is_none_or(|i| !i.status.is_pending())) {
                            self.selected = crate::ui::inbox_rows(self).first().map(|i| i.id.clone());
                        }
                    }
                    Err(e) => self.poll_error = Some(e),
                }
            }
            Msg::History(r) => match r {
                Ok(h) => {
                    self.history = h;
                    self.history_error = None;
                }
                Err(e) => self.history_error = Some(e),
            },
            Msg::Agents(a) => self.agents = a,
            Msg::Targets(r) => match r {
                Ok(t) => {
                    self.targets = t;
                    self.targets_error = None;
                }
                Err(e) => self.targets_error = Some(e),
            },
            Msg::Decided { id, approve, result } => {
                self.deciding = None;
                match result {
                    Ok(item) => {
                        self.confirm = None;
                        let verb = if approve { "✔  Approved" } else { "✖  Rejected" };
                        self.info(format!("{verb} · {}", item.title));
                        self.after_decision(item);
                        self.poll();
                    }
                    Err(e) => {
                        if let Some(c) = self.confirm.as_mut().filter(|c| c.id == id) {
                            c.busy = false;
                            c.error = Some(e);
                        } else if approve && (e.starts_with("401") || e.starts_with("403")) && self.find(&id).is_some_and(|i| i.mode() == Mode::Decide) {
                            // the server wants a step-up we didn't know about
                            self.confirm = Some(Confirm { id, step_up: String::new(), checked: true, error: Some(e), busy: false, ask_step_up: true });
                        } else {
                            self.error(format!("Couldn't decide: {e}"));
                        }
                    }
                }
            }
            Msg::LinkOpened(r) => match r {
                Ok((item, url)) => {
                    self.link_form = None;
                    self.links.retain(|l| l.id != item.id);
                    self.link_urls.insert(item.id.clone(), url);
                    self.selected = Some(item.id.clone());
                    self.tab = Tab::Inbox;
                    self.info(format!("Opened · {}", item.title));
                    self.links.push(item);
                }
                Err(e) => {
                    if let Some(f) = &mut self.link_form {
                        f.busy = false;
                        f.error = Some(e);
                    }
                }
            },
            Msg::LinkDenied(id, r) => {
                self.deciding = None;
                match r {
                    Ok(()) => {
                        if let Some(mut i) = self.links.iter().find(|l| l.id == id).cloned() {
                            i.status = crate::inbox::Status::Rejected;
                            self.info(format!("✖  Denied · {}", i.title));
                            self.after_decision(i);
                        }
                    }
                    Err(e) => self.error(format!("Couldn't deny: {e}")),
                }
            }
            Msg::TargetRemoved(id, r) => match r {
                Ok(()) => {
                    self.targets.retain(|t| t.id != id);
                    self.info("Notification target removed");
                }
                Err(e) => self.error(format!("Couldn't remove it: {e}")),
            },
            Msg::Done => self.busy = self.busy.saturating_sub(1),
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let modal = self.confirm.is_some() || self.link_form.is_some() || self.remove_target.is_some() || self.account.open;
        if modal || ctx.wants_keyboard_input() {
            return;
        }
        let (a, r, j, k) = ctx.input(|i| {
            let plain = !i.modifiers.ctrl && !i.modifiers.command && !i.modifiers.alt;
            (
                plain && i.key_pressed(egui::Key::A),
                plain && i.key_pressed(egui::Key::R),
                plain && (i.key_pressed(egui::Key::J) || i.key_pressed(egui::Key::ArrowDown)),
                plain && (i.key_pressed(egui::Key::K) || i.key_pressed(egui::Key::ArrowUp)),
            )
        });
        if j {
            self.step(1);
        }
        if k {
            self.step(-1);
        }
        if self.tab == Tab::Inbox
            && let Some(id) = self.selected.clone()
        {
            if a {
                self.approve(&id);
            } else if r {
                self.reject(&id);
            }
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let n = self.inbox().len();
        if self.title_count != Some(n) {
            self.title_count = Some(n);
            let t = if n > 0 { format!("({n}) Approvals Inbox") } else { "Approvals Inbox".into() };
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t));
        }
    }

    // --- chrome ---

    fn top_bar(&mut self, ctx: &egui::Context) {
        let sc = theme::scheme(ctx);
        egui::TopBottomPanel::top("top")
            .show_separator_line(false)
            .exact_height(60.0)
            .frame(sc.panel(sc.surface_container_low).inner_margin(Margin::symmetric(16, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    crate::ui::inbox_tile(ui, &sc, 36.0, self.inbox().len());
                    ui.label(RichText::new("Approvals Inbox").size(19.0).color(sc.on_surface));
                    ui.label(RichText::new("for 1Claw").color(sc.on_surface_variant));
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.menu_button(RichText::new("🎨").size(16.0).color(sc.on_surface_variant), |ui| self.palette_menu(ui, ctx));
                        if self.client.is_some() {
                            let label = match self.me.as_ref().map(|m| m.email.as_str()).filter(|e| !e.is_empty()) {
                                Some(e) => format!("✔  {e}"),
                                None => "✔  1Claw connected".into(),
                            };
                            let b = egui::Button::new(RichText::new(label).color(sc.on_success_container))
                                .fill(sc.success_container)
                                .corner_radius(CornerRadius::same(18))
                                .min_size(egui::vec2(0.0, 34.0));
                            if ui.add(b).clicked() {
                                self.account.open = true;
                            }
                        } else if ui.add(sc.filled("🔑  Connect 1Claw").min_size(egui::vec2(0.0, 36.0))).clicked() {
                            self.account.open = true;
                        }
                        if self.busy > 0 || self.account.busy {
                            ui.add(egui::Spinner::new().color(sc.primary));
                        }
                    });
                });
            });
    }

    fn palette_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let sc = theme::scheme(ctx);
        ui.label(RichText::new("Color").small().color(sc.on_surface_variant));
        ui.horizontal(|ui| {
            let own = (DEFAULT_SEED, "Inbox teal");
            for (seed, name) in std::iter::once(&own).chain(theme::SEEDS.iter()) {
                let c = Color32::from_rgb(seed[0], seed[1], seed[2]);
                if theme::swatch(ui, c, *seed == self.settings.seed, sc.on_surface).on_hover_text(*name).clicked() {
                    self.settings.seed = *seed;
                    theme::apply(ctx, self.settings.seed, self.settings.dark);
                    self.settings.save();
                }
            }
        });
        ui.horizontal(|ui| {
            for (dark, lab) in [(false, "☀ Light"), (true, "🌙 Dark")] {
                if ui.selectable_label(self.settings.dark == dark, lab).clicked() {
                    self.settings.dark = dark;
                    theme::apply(ctx, self.settings.seed, dark);
                    self.settings.save();
                }
            }
        });
        ui.separator();
        if ui.checkbox(&mut self.settings.desktop_notify, "Desktop notifications").changed() {
            self.settings.save();
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Check every").color(sc.on_surface_variant));
            if ui.add(egui::DragValue::new(&mut self.settings.poll_secs).range(2..=300).suffix(" s")).changed() {
                self.settings.save();
            }
        });
    }

    fn account_dialog(&mut self, ctx: &egui::Context) {
        if !self.account.open {
            return;
        }
        let sc = theme::scheme(ctx);
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut go = None;
        let mut disconnect = false;
        dialog(ctx, "1Claw account", |ui| {
            ui.set_width(430.0);
            if self.client.is_some() {
                ui.horizontal(|ui| {
                    chip(ui, &sc, "connected", Role::Success);
                    if let Some(m) = &self.me {
                        ui.label(RichText::new(&m.email).color(sc.on_surface_variant));
                    }
                });
                ui.add_space(14.0);
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(sc.filled("Done")).clicked() {
                        close = true;
                    }
                    if ui.add(sc.text_button("Disconnect", sc.error)).clicked() {
                        disconnect = true;
                    }
                });
                return;
            }
            ui.label(RichText::new("Use your personal key: approvals are answered by a human, not an agent.").color(sc.on_surface_variant));
            ui.add_space(10.0);
            field_label(ui, &sc, "API key");
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.account.key)
                    .password(true)
                    .hint_text("1ck_...")
                    .margin(Margin::symmetric(14, 10))
                    .desired_width(f32::INFINITY),
            );
            ui.checkbox(&mut self.settings.remember, "Remember me")
                .on_hover_text("Keeps the key in the settings file (plain text, readable only by you).");
            egui::CollapsingHeader::new(RichText::new("Advanced").color(sc.on_surface_variant)).show(ui, |ui| {
                field_label(ui, &sc, "API base URL");
                ui.add(egui::TextEdit::singleline(&mut self.settings.base_url).margin(Margin::symmetric(14, 10)).desired_width(f32::INFINITY));
            });
            if let Some(e) = &self.account.error {
                ui.add_space(6.0);
                egui::Frame::new().fill(sc.error_container).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("⚠ {e}")).color(sc.on_error_container));
                });
            }
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = !self.account.key.trim().is_empty() && !self.account.busy;
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add_enabled(ok, sc.filled(if self.account.busy { "Connecting..." } else { "Connect" })).clicked() || enter) && ok {
                    go = Some(self.account.key.clone());
                }
                if ui.add(sc.text_button("Not now", sc.primary)).clicked() {
                    close = true;
                }
            });
        });
        if let Some(k) = go {
            self.connect(k, true);
        }
        if disconnect {
            self.client = None;
            self.me = None;
            self.pending.clear();
            self.history.clear();
            self.history_loaded = false;
            self.targets.clear();
            self.targets_loaded = false;
            self.settings.api_key.clear();
            self.settings.save();
        }
        if close {
            self.account.open = false;
            self.settings.save();
        }
    }

    fn snackbar(&mut self, ctx: &egui::Context) {
        let Some(t) = &self.toast else { return };
        if t.at.elapsed() >= Duration::from_secs(if t.error { 8 } else { 5 }) {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let sc = theme::scheme(ctx);
        let (bg, fg) = if t.error { (sc.error_container, sc.on_error_container) } else { (sc.on_surface, sc.surface) };
        let mut dismiss = false;
        egui::Area::new(egui::Id::new("snackbar"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -20.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new().fill(bg).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(16, 12)).shadow(ctx.style().visuals.popup_shadow).show(ui, |ui| {
                    ui.set_max_width(620.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&t.text).color(fg));
                        ui.add_space(12.0);
                        if ui.add(sc.text_button("Dismiss", if t.error { sc.error } else { sc.primary_container })).clicked() {
                            dismiss = true;
                        }
                    });
                });
            });
        if dismiss {
            self.toast = None;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(m) = self.rx.try_recv() {
            self.handle(m);
        }
        if !self.sized {
            self.sized = true;
            let r = ctx.screen_rect();
            if r.width() < 800.0 || r.height() < 500.0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1240.0, 780.0)));
            }
        }
        if self.client.is_some() && !self.polling && self.last_poll.is_none_or(|t| t.elapsed() >= Duration::from_secs(self.settings.poll())) {
            self.poll();
        }
        // countdowns tick every second
        ctx.request_repaint_after(Duration::from_millis(1000));

        self.keys(ctx);
        self.update_title(ctx);
        self.top_bar(ctx);
        crate::ui::show(self, ctx);
        self.account_dialog(ctx);
        self.snackbar(ctx);
    }
}
