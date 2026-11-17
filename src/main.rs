#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod api;
mod model;
mod worker;

use std::{collections::HashMap, time::Duration};
use chrono::{DateTime, Local, Utc};
use eframe::egui;
use api::Authentication;
use model::{Channel, Post};
use worker::{Command, Event, Worker};

struct LiteApp {
    worker: Worker,
    server: String,
    username: String,
    password: String,
    otp: String,
    token: String,
    use_token: bool,
    connecting: bool,
    connected: bool,
    my_id: String,
    my_name: String,
    channel_search: String,
    channels: Vec<Channel>,
    users: HashMap<String, String>,
    selected_channel: String,
    posts: Vec<Post>,
    selected_thread: String,
    thread_posts: Vec<Post>,
    draft: String,
    thread_draft: String,
    pending_send: bool,
    pending_thread_send: bool,
    notice: String,
}

impl Default for LiteApp {
    fn default() -> Self {
        Self {
            worker: Worker::start(), server: String::new(), username: String::new(),
            password: String::new(), otp: String::new(), token: String::new(),
            use_token: false, connecting: false, connected: false,
            my_id: String::new(), my_name: String::new(), channel_search: String::new(),
            channels: vec![], users: HashMap::new(), selected_channel: String::new(),
            posts: vec![], selected_thread: String::new(), thread_posts: vec![],
            draft: String::new(), thread_draft: String::new(), pending_send: false,
            pending_thread_send: false, notice: String::new(),
        }
    }
}

impl LiteApp {
    fn process_events(&mut self) {
        while let Ok(event) = self.worker.events.try_recv() {
            match event {
                Event::Connected { username, user_id } => {
                    self.connected = true;
                    self.connecting = false;
                    self.my_name = username;
                    self.my_id = user_id;
                    self.notice.clear();
                }
                Event::Channels { channels, users } => {
                    self.channels = channels;
                    self.users.extend(users);
                }
                Event::Posts { channel_id, posts, users } => {
                    if channel_id == self.selected_channel { self.posts = posts; }
                    self.users.extend(users);
                }
                Event::Thread { root_id, posts, users } => {
                    if root_id == self.selected_thread { self.thread_posts = posts; }
                    self.users.extend(users);
                }
                Event::Sent { in_thread } => {
                    if in_thread {
                        self.thread_draft.clear();
                        self.pending_thread_send = false;
                    } else {
                        self.draft.clear();
                        self.pending_send = false;
                    }
                    self.notice.clear();
                }
                Event::Disconnected => {
                    self.connected = false;
                    self.connecting = false;
                    self.selected_channel.clear();
                    self.selected_thread.clear();
                    self.channels.clear(); self.posts.clear(); self.thread_posts.clear();
                    self.my_id.clear(); self.users.clear();
                }
                Event::Error(error) => {
                    self.connecting = false;
                    self.pending_send = false;
                    self.pending_thread_send = false;
                    self.notice = error;
                }
            }
        }
    }

    fn connect(&mut self) {
        self.notice.clear();
        let auth = if self.use_token {
            Authentication::Token(std::mem::take(&mut self.token))
        } else {
            Authentication::Password {
                login: self.username.clone(),
                password: std::mem::take(&mut self.password),
                otp: std::mem::take(&mut self.otp),
            }
        };
        self.connecting = true;
        let _ = self.worker.commands.send(Command::Connect { server: self.server.clone(), auth });
    }

    fn open_channel(&mut self, id: String) {
        self.selected_channel = id.clone();
        self.posts.clear();
        self.selected_thread.clear();
        self.thread_posts.clear();
        self.draft.clear();
        self.thread_draft.clear();
        let _ = self.worker.commands.send(Command::SelectChannel(id));
    }

    fn send(&mut self, is_thread: bool) {
        let message = if is_thread { &self.thread_draft } else { &self.draft };
        if message.trim().is_empty() || self.selected_channel.is_empty() { return; }
        let command = Command::Send {
            channel_id: self.selected_channel.clone(),
            message: message.trim().to_string(),
            root_id: if is_thread { Some(self.selected_thread.clone()) } else { None },
        };
        if self.worker.commands.send(command).is_ok() {
            if is_thread { self.pending_thread_send = true; } else { self.pending_send = true; }
        }
    }

    fn login_ui(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(65.0);
                ui.heading("Mattermost Lite — Rust");
                ui.label("Лёгкий нативный клиент. Без Electron и браузерного движка.");
                ui.add_space(16.0);
            });
            ui.add_space(8.0);
            egui::Grid::new("login_fields").num_columns(2).spacing([18.0, 12.0]).show(ui, |ui| {
                ui.label("Сервер HTTPS");
                ui.add(egui::TextEdit::singleline(&mut self.server).hint_text("https://chat.example.com").desired_width(320.0));
                ui.end_row();
                ui.label("Способ входа");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.use_token, false, "Логин/пароль");
                    ui.radio_value(&mut self.use_token, true, "API-токен");
                });
                ui.end_row();
                if self.use_token {
                    ui.label("Токен");
                    ui.add(egui::TextEdit::singleline(&mut self.token).password(true).desired_width(320.0));
                    ui.end_row();
                } else {
                    ui.label("Логин / email");
                    ui.add(egui::TextEdit::singleline(&mut self.username).desired_width(320.0));
                    ui.end_row();
                    ui.label("Пароль");
                    ui.add(egui::TextEdit::singleline(&mut self.password).password(true).desired_width(320.0));
                    ui.end_row();
                    ui.label("MFA-код (если есть)");
                    ui.add(egui::TextEdit::singleline(&mut self.otp).desired_width(320.0));
                    ui.end_row();
                }
            });
            ui.add_space(14.0);
            if ui.add_enabled(!self.connecting, egui::Button::new(if self.connecting { "Подключение…" } else { "Подключиться" })).clicked() {
                self.connect();
            }
            ui.add_space(8.0);
            ui.small("Пароль и токен не сохраняются на диск. Для SSO через Keycloak/SAML эта версия пока не подходит.");
        });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("channels").resizable(true).default_width(265.0).min_width(190.0).show(ctx, |ui| {
            ui.heading("Каналы и ЛС");
            ui.label(format!("Пользователь: {}", self.my_name));
            ui.horizontal(|ui| {
                if ui.small_button("Обновить").clicked() { let _ = self.worker.commands.send(Command::RefreshChannels); }
                if ui.small_button("Выход").clicked() { let _ = self.worker.commands.send(Command::Disconnect); }
            });
            ui.add(egui::TextEdit::singleline(&mut self.channel_search).hint_text("Поиск по каналам…"));
            ui.separator();
            let filter = self.channel_search.trim().to_lowercase();
            let mut open = None;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for channel in &self.channels {
                    let label = channel.label(&self.users, &self.my_id);
                    if !filter.is_empty() && !label.to_lowercase().contains(&filter) { continue; }
                    if ui.selectable_label(channel.id == self.selected_channel, label).clicked() {
                        open = Some(channel.id.clone());
                    }
                }
            });
            if let Some(id) = open { self.open_channel(id); }
        });
    }

    fn conversation(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.selected_channel.is_empty() {
                ui.centered_and_justified(|ui| { ui.label("Выбери канал слева"); });
                return;
            }
            let label = self.channels.iter().find(|c| c.id == self.selected_channel)
                .map(|c| c.label(&self.users, &self.my_id)).unwrap_or_else(|| "Канал".into());
            ui.heading(label);
            ui.separator();
            let show_thread = !self.selected_thread.is_empty();
            let posts = if show_thread { &self.thread_posts } else { &self.posts };
            let mut to_open_thread = None;
            let mut close_thread = false;
            if show_thread && ui.button("← К каналу").clicked() { close_thread = true; }
            if show_thread { ui.label("Ответы в треде"); }
            egui::ScrollArea::vertical().stick_to_bottom(true).max_height((ui.available_height() - 145.0).max(120.0)).auto_shrink([false, false]).show(ui, |ui| {
                for post in posts {
                    let sender = self.users.get(&post.user_id).cloned().unwrap_or_else(|| post.user_id.chars().take(10).collect());
                    let time = DateTime::<Utc>::from_timestamp_millis(post.create_at)
                        .map(|t| t.with_timezone(&Local).format("%d.%m %H:%M").to_string())
                        .unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.strong(sender);
                        ui.weak(time);
                        if !show_thread && ui.small_button("Ответить").clicked() {
                            to_open_thread = Some(if post.root_id.is_empty() { post.id.clone() } else { post.root_id.clone() });
                        }
                    });
                    if !post.root_id.is_empty() && !show_thread { ui.small("↳ Ответ в треде"); }
                    if !post.message.is_empty() { ui.label(&post.message); }
                    if !post.file_ids.is_empty() { ui.small(format!("📎 Вложения: {} (открытие ещё не реализовано)", post.file_ids.len())); }
                    ui.add_space(10.0);
                    ui.separator();
                }
            });
            if let Some(id) = to_open_thread {
                self.selected_thread = id.clone();
                self.thread_posts.clear();
                let _ = self.worker.commands.send(Command::OpenThread(id));
            }
            if close_thread {
                self.selected_thread.clear();
                self.thread_posts.clear();
                let _ = self.worker.commands.send(Command::CloseThread);
            }
            ui.separator();
            let pending = if show_thread { self.pending_thread_send } else { self.pending_send };
            let message = if show_thread { &mut self.thread_draft } else { &mut self.draft };
            ui.add_enabled(!pending, egui::TextEdit::multiline(message).desired_rows(3).hint_text("Напиши сообщение…"));
            let can_send = !pending && !message.trim().is_empty();
            if ui.add_enabled(can_send, egui::Button::new("Отправить")).clicked() { self.send(show_thread); }
        });
    }
}

impl eframe::App for LiteApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_events();
        if !self.notice.is_empty() {
            egui::TopBottomPanel::top("status").show(ctx, |ui| {
                ui.colored_label(egui::Color32::from_rgb(205, 95, 45), &self.notice);
            });
        }
        if self.connected { self.sidebar(ctx); self.conversation(ctx); }
        else { self.login_ui(ctx); }
        // No busy render loop; backend polls the selected channel every 8s.
        ctx.request_repaint_after(Duration::from_secs(1));
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1030.0, 720.0]).with_min_inner_size([730.0, 470.0]),
        ..Default::default()
    };
    eframe::run_native("Mattermost Lite (Rust)", options, Box::new(|_cc| Ok(Box::new(LiteApp::default()))))
}
