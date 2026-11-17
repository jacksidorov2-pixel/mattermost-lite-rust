use std::{collections::HashMap, sync::{mpsc::{self, Receiver, Sender, RecvTimeoutError}, Arc, atomic::{AtomicBool, Ordering}}, thread, time::{Duration, Instant}};
use crate::{api::{Api, Authentication}, model::{Channel, Post}};

pub enum Command {
    Connect { server: String, auth: Authentication },
    SelectChannel(String),
    OpenThread(String),
    CloseThread,
    Send { channel_id: String, message: String, root_id: Option<String> },
    RefreshChannels,
    Disconnect,
}

pub enum Event {
    Connected { username: String, user_id: String },
    Channels { channels: Vec<Channel>, users: HashMap<String, String> },
    Posts { channel_id: String, posts: Vec<Post>, users: HashMap<String, String> },
    Thread { root_id: String, posts: Vec<Post>, users: HashMap<String, String> },
    Sent { in_thread: bool },
    Disconnected,
    Error(String),
}

pub struct Worker {
    pub commands: Sender<Command>,
    pub events: Receiver<Event>,
    shutdown: Arc<AtomicBool>,
}

impl Worker {
    pub fn start() -> Self {
        let (commands, input) = mpsc::channel();
        let (output, events) = mpsc::channel();
        let shutdown = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&shutdown);
        thread::spawn(move || run(input, output, stop));
        Self { commands, events, shutdown }
    }
}

impl Drop for Worker {
    fn drop(&mut self) { self.shutdown.store(true, Ordering::Relaxed); }
}

fn emit_posts(api: &mut Api, channel: &str, events: &Sender<Event>, prev: &mut Vec<Post>) -> anyhow::Result<()> {
    let posts = api.posts(channel)?;
    if *prev != posts {
        *prev = posts.clone();
        let _ = events.send(Event::Posts { channel_id: channel.to_owned(), posts, users: api.user_labels() });
    }
    Ok(())
}

fn emit_thread(api: &mut Api, root_id: &str, events: &Sender<Event>, prev: &mut Vec<Post>) -> anyhow::Result<()> {
    let posts = api.thread(root_id)?;
    if *prev != posts {
        *prev = posts.clone();
        let _ = events.send(Event::Thread { root_id: root_id.to_owned(), posts, users: api.user_labels() });
    }
    Ok(())
}

fn run(input: Receiver<Command>, events: Sender<Event>, stop: Arc<AtomicBool>) {
    let mut api: Option<Api> = None;
    let mut channel = String::new();
    let mut thread_root = String::new();
    let mut last_posts: Vec<Post> = vec![];
    let mut last_thread: Vec<Post> = vec![];
    let mut last_refresh = Instant::now();
    let mut last_error = String::new();

    while !stop.load(Ordering::Relaxed) {
        match input.recv_timeout(Duration::from_millis(250)) {
            Ok(Command::Connect { server, auth }) => {
                api = None;
                channel.clear();
                thread_root.clear();
                last_posts.clear();
                last_thread.clear();
                match Api::connect(&server, auth) {
                    Ok(mut connected) => {
                        let _ = events.send(Event::Connected { username: connected.me.label(), user_id: connected.me.id.clone() });
                        match connected.channels() {
                            Ok(channels) => { let _ = events.send(Event::Channels { channels, users: connected.user_labels() }); }
                            Err(err) => { let _ = events.send(Event::Error(format!("Каналы: {err}"))); }
                        }
                        api = Some(connected);
                    }
                    Err(err) => { let _ = events.send(Event::Error(format!("Авторизация: {err}"))); }
                }
            }
            Ok(Command::SelectChannel(id)) => {
                channel = id;
                thread_root.clear();
                last_posts.clear();
                last_thread.clear();
                if let Some(api) = api.as_mut() {
                    if let Err(err) = emit_posts(api, &channel, &events, &mut last_posts) {
                        let _ = events.send(Event::Error(format!("Сообщения: {err}")));
                    }
                }
                last_refresh = Instant::now();
            }
            Ok(Command::OpenThread(id)) => {
                thread_root = id;
                last_thread.clear();
                if let Some(api) = api.as_mut() {
                    if let Err(err) = emit_thread(api, &thread_root, &events, &mut last_thread) {
                        let _ = events.send(Event::Error(format!("Тред: {err}")));
                    }
                }
            }
            Ok(Command::CloseThread) => { thread_root.clear(); last_thread.clear(); }
            Ok(Command::Send { channel_id, message, root_id }) => {
                if let Some(api) = api.as_mut() {
                    match api.send_post(&channel_id, &message, root_id.as_deref()) {
                        Ok(()) => {
                            let _ = events.send(Event::Sent { in_thread: root_id.as_ref().is_some_and(|root| !root.is_empty()) });
                            if channel_id == channel {
                                last_posts.clear();
                                let _ = emit_posts(api, &channel, &events, &mut last_posts);
                            }
                            if let Some(root) = root_id {
                                if root == thread_root {
                                    last_thread.clear();
                                    let _ = emit_thread(api, &thread_root, &events, &mut last_thread);
                                }
                            }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Отправка: {err}"))); }
                    }
                }
            }
            Ok(Command::RefreshChannels) => {
                if let Some(api) = api.as_mut() {
                    match api.channels() {
                        Ok(channels) => { let _ = events.send(Event::Channels { channels, users: api.user_labels() }); }
                        Err(err) => { let _ = events.send(Event::Error(format!("Обновление каналов: {err}"))); }
                    }
                }
            }
            Ok(Command::Disconnect) => {
                if let Some(connected) = api.take() { connected.logout(); }
                channel.clear();
                thread_root.clear();
                last_posts.clear();
                last_thread.clear();
                let _ = events.send(Event::Disconnected);
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                if last_refresh.elapsed() >= Duration::from_secs(8) {
                    last_refresh = Instant::now();
                    if let Some(api) = api.as_mut() {
                        let result = if !channel.is_empty() {
                            emit_posts(api, &channel, &events, &mut last_posts)
                        } else { Ok(()) };
                        let result = result.and_then(|_| if !thread_root.is_empty() {
                            emit_thread(api, &thread_root, &events, &mut last_thread)
                        } else { Ok(()) });
                        match result {
                            Ok(()) => last_error.clear(),
                            Err(err) => {
                                let e = err.to_string();
                                if e != last_error { let _ = events.send(Event::Error(format!("Обновление: {e}"))); }
                                last_error = e;
                            }
                        }
                    }
                }
            }
        }
    }
}
