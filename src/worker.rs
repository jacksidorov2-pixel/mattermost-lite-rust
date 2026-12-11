use std::{collections::{HashMap, HashSet}, path::PathBuf, sync::{mpsc::{self, Receiver, Sender, RecvTimeoutError}, Arc, atomic::{AtomicBool, Ordering}}, thread, time::{Duration, Instant}};
use crate::post_priority::ComposePriority;
use crate::{emoji_media::{gif_preview, GifPreviewFrame}, api::{Api, Authentication}, model::{Channel, ChannelMember, Post, Team, User, SidebarCategory, FollowedThread, UserStatus, CustomEmoji, ChannelBookmark, ScheduledPost, FileInfo}, realtime::{self, Signal}};

pub enum Command {
    Connect { server: String, auth: Authentication },
    SelectChannel(String),
    JumpToPost { channel_id: String, post_id: String },
    JumpToReply { channel_id: String, root_id: String, post_id: String },
    LoadOlder,
    SearchUsers(String),
    SearchEmoji(String),
    LoadCustomEmojis(usize),
    PickerPage(usize),
    UploadCustomEmoji { name: String, path: PathBuf },
    DeleteCustomEmoji(String),
    LoadEmojiImage(String),
    ResolveInlineEmojis(Vec<String>),
    OpenDirect(Vec<String>),
    ExploreChannels { team_id: String, search: String },
    JoinChannel(String),
    CreateChannel { team_id: String, name: String, display_name: String, private: bool },
    InviteMember { channel_id: String, user_id: String },
    SearchInvite(String),
    LeaveChannel(String),
    ChannelMembers(String),
    RemoveMember { channel_id: String, user_id: String },
    PatchChannel { channel_id: String, title: String, purpose: String, header: String, kind: String },
    SetChannelNotify { channel_id: String, desktop: String, email: String,
        push: String, ignore_mentions: String },
    LoadUserProfile(String),
    LoadMyProfile,
    SaveMyProfile { nickname: String, position: String },
    SaveMyNotifications { desktop: String, email: String, push: String },
    SetMyStatus(String),
    SetCustomStatus { text: String, emoji: String, duration: String },
    ClearCustomStatus,
    LoadPinned(String),
    LoadBookmarks(String),
    CreateLinkBookmark { channel_id: String, name: String, link: String },
    UpdateLinkBookmark { channel_id: String, bookmark_id: String, name: String, link: String },
    DeleteBookmark { channel_id: String, bookmark_id: String },
    ReorderBookmark { channel_id: String, bookmark_id: String, order: i64 },
    SearchMentions { term: String, channel_id: String },
    LoadPostPeople { request_id: u64, ids: Vec<String> },
    ToggleFavorite { channel_id: String, enabled: bool },
    ToggleSaved { post_id: String, enabled: bool },
    LoadSaved,
    PinPost { post_id: String, pin: bool },
    OpenThread(String),
    LoadFollowedThreads { team_id: String, page: usize },
    MarkThreadUnread { team_id: String, root_id: String, post_id: String },
    SetThreadFollowing { team_id: String, root_id: String, follow: bool },
    CloseThread,
    LoadSlashCommands(String),
    ExecuteSlash { channel_id: String, team_id: String,
        root_id: String, command: String },
    Send { transfer_id: u64, cancelled: Arc<AtomicBool>, channel_id: String,
        message: String, root_id: Option<String>, paths: Vec<PathBuf>,
        priority: ComposePriority },
    CreateScheduledPost { channel_id: String, message: String, root_id: Option<String>, at: i64 },
    UpdateScheduledPost { post: ScheduledPost, message: String, at: i64 },
    LoadScheduledPosts(String),
    DeleteScheduledPost(String),
    Typing { channel_id: String, root_id: String },
    RefreshChannels,
    LoadSidebarCategories(String),
    SetSidebarCategoryCollapsed { team_id: String, category_id: String, collapsed: bool },
    CreateSidebarCategory { team_id: String, title: String },
    RenameSidebarCategory { team_id: String, category_id: String, title: String },
    DeleteSidebarCategory { team_id: String, category_id: String },
    MoveSidebarChannel { team_id: String, channel_id: String, category_id: String },
    ReorderSidebarCategory { team_id: String, category_id: String, direction: i8 },
    ReorderSidebarChannel { team_id: String, category_id: String,
        channel_id: String, direction: i8 },
    DropSidebarChannel { team_id: String, category_id: String,
        source_id: String, target_id: String, before: bool },
    CrossDropSidebarChannel { team_id: String,
        source_category: String, target_category: String,
        channel_id: String, anchor_id: Option<String>, before: bool },
    SetSidebarSorting { team_id: String, category_id: String, sorting: String },
    Search { request_id: u64, terms: String },
    SearchFiles { request_id: u64, team_id: Option<String>, terms: String },
    JumpToFilePost { file_id: String, post_id: String },
    EditPost { post_id: String, message: String },
    MarkPostUnread(String),
    SetPostReminder { post_id: String, at: i64 },
    SetPostAck { post_id: String, acknowledged: bool },
    ForwardPost { source_post_id: String, source_channel_id: String,
        target_channel_id: String, comment: String, confirmed: bool,
        selection: crate::message_forward::ForwardSelection },
    DeletePost(String),
    React { post_id: String, emoji: String },
    LoadStatuses(Vec<String>),
    LoadAvatar(String),
    LoadThumbnail(String),
    LoadImageViewer(String),
    LoadFileInfo(String),
    UploadFile { channel_id: String, path: PathBuf, root_id: Option<String> },
    FileName(String),
    DownloadFile { file_id: String, path: PathBuf },
    Disconnect,
}

pub enum Event {
    Connected { username: String, user_id: String, handle: String },
    MfaRequired,
    Channels { channels: Vec<Channel>, users: HashMap<String, String> },
    Teams(Vec<Team>),
    SidebarCategories { team_id: String, categories: Vec<SidebarCategory> },
    SidebarCategoryCollapseSaved { team_id: String, category_id: String, collapsed: bool },
    SidebarCategoryCollapseFailed { team_id: String, category_id: String, message: String },
    SidebarCategoryActionDone { team_id: String, action: String },
    SidebarCategoryActionFailed { team_id: String, message: String },
    SidebarChannelMoved { team_id: String },
    SidebarChannelMoveFailed { team_id: String, message: String },
    SidebarLayoutSaved { team_id: String, description: String },
    SidebarLayoutFailed { team_id: String, message: String },
    Favorites(Vec<String>),
    ThemePreferences(Vec<crate::model::Preference>),
    SavedIds(Vec<String>),
    UsersFound(Vec<User>),
    EmojiResults { query: String, results: Vec<CustomEmoji> },
    CustomEmojis { page: usize, emojis: Vec<CustomEmoji>, creators: HashMap<String, String> },
    CustomEmojiUploaded(CustomEmoji),
    CustomEmojiDeleted(String),
    EmojiImageBytes { emoji_id: String, bytes: Vec<u8> },
    EmojiImageMissing(String),
    EmojiGifFrames { emoji_id: String, frames: Vec<GifPreviewFrame> },
    InlineEmojiResolved { name: String, emoji: Option<CustomEmoji> },
    DirectOpened(Channel),
    Directory { team_id: String, channels: Vec<Channel> },
    ChannelJoined(String),
    ChannelCreated(String),
    MemberInvited(String),
    InviteMatches(Vec<User>),
    ChannelLeft(String),
    Members { channel_id: String, users: Vec<User> },
    MemberRemoved { channel_id: String, user_id: String },
    ChannelEdited(Channel),
    ChannelNotifyUpdated { channel_id: String, props: HashMap<String, String> },
    UserProfile { user: User, status: String },
    MyProfile(User),
    MyNotificationsSaved(User),
    MyProfileSaved(User),
    MySettingsError(String),
    MyStatus(String),
    CustomStatusChanged { text: String, emoji: String },
    PinnedPosts { channel_id: String, posts: Vec<Post>, users: HashMap<String, String> },
    ChannelBookmarks { channel_id: String, bookmarks: Vec<ChannelBookmark> },
    BookmarkError { channel_id: String, message: String },
    BookmarkChanged(String),
    Jumped { channel_id: String, post_id: String, posts: Vec<Post>, users: HashMap<String, String> },
    JumpedThread { channel_id: String, root_id: String, target_id: String,
        roots: Vec<Post>, replies: Vec<Post>, users: HashMap<String, String> },
    MentionsFound { term: String, channel_id: String, users: Vec<User> },
    PostPeopleLoaded { request_id: u64, users: Vec<User> },
    PostPeopleFailed { request_id: u64, message: String },
    SavedPosts { posts: Vec<Post>, users: HashMap<String, String> },
    Memberships(Vec<ChannelMember>),
    SearchResults { request_id: u64, posts: Vec<Post>, users: HashMap<String, String> },
    FileSearchResults { request_id: u64, hits: Vec<crate::model::FileSearchHit> },
    SearchFailed { request_id: u64, message: String },
    Viewed(String),
    ReactionChanged { post_id: String, emoji: String, added: bool },
    OperationDone(String),
    ReminderSaved(String),
    ReminderError { post_id: String, message: String },
    AckUpdated { post_id: String, acknowledged: bool },
    AckFailed { post_id: String, message: String },
    ForwardDone { source_post_id: String, target_channel_id: String },
    ForwardFailed { source_post_id: String, message: String },
    FileName { file_id: String, name: String },
    UserStatuses(Vec<UserStatus>),
    StatusProfiles(Vec<User>),
    PickerPage { page: usize, result: Result<Vec<CustomEmoji>, String> },
    AvatarBytes { user_id: String, bytes: Vec<u8> },
    AvatarMissing(String),
    ThumbnailReady { file_id: String, image: crate::local_preview::PreviewPixels },
    ThumbnailMissing(String),
    ImageViewerReady { file_id: String, image: crate::local_preview::PreviewPixels },
    ImageViewerUnavailable(String),
    FileInfoLoaded(FileInfo),
    FileInfoMissing(String),
    Posts { channel_id: String, posts: Vec<Post>, users: HashMap<String, String> },
    OlderHistoryDone { channel_id: String, has_more: bool },
    Thread { root_id: String, posts: Vec<Post>, users: HashMap<String, String> },
    FollowedThreads { team_id: String, page: usize, total: i64, threads: Vec<FollowedThread> },
    FollowedThreadsError { team_id: String, message: String },
    ThreadFollowingUpdated { team_id: String, root_id: String, following: bool },
    SlashCommands { team_id: String, commands: Vec<crate::slash_commands::SlashCommand> },
    SlashExecuted { channel_id: String, root_id: String, command: String,
        response: crate::slash_commands::SlashResponse },
    SlashFailed { channel_id: String, root_id: String, message: String },
    Sent { transfer_id: u64, channel_id: String, root_id: Option<String>,
        message: String, paths: Vec<PathBuf>, priority: ComposePriority },
    UploadProgress { transfer_id: u64, bytes: u64, total: u64 },
    UploadPublishing { transfer_id: u64 },
    UploadCancelled { transfer_id: u64 },
    SendFailed { transfer_id: u64, message: String },
    ScheduledCreated { channel_id: String, root_id: String, message: String },
    ScheduledUpdated(String),
    ScheduledPosts { team_id: String, posts: Vec<ScheduledPost> },
    ScheduledDeleted(String),
    ScheduledError { is_create: bool, message: String },
    Disconnected,
    BackgroundPost { channel_id: String, mentioned: bool, direct: bool,
        user_id: String, post_id: String, root_id: String, message: String },
    Typing { channel_id: String, user_id: String, root_id: String },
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

fn merge_history(new_posts: Vec<Post>, previous: &[Post]) -> Vec<Post> {
    let mut by_id: HashMap<String, Post> = previous.iter()
        .cloned().map(|post| (post.id.clone(), post)).collect();
    for post in new_posts { by_id.insert(post.id.clone(), post); }
    let mut merged: Vec<Post> = by_id.into_values().collect();
    merged.sort_by(|a, b| (a.create_at, &a.id).cmp(&(b.create_at, &b.id)));
    if merged.len() > 360 {
        merged.drain(..merged.len() - 360);
    }
    merged
}

/// Keep an old-history reading window bounded by discarding newer posts.
fn merge_older_history(new_posts: Vec<Post>, previous: &[Post]) -> Vec<Post> {
    let mut by_id: HashMap<String, Post> = previous.iter()
        .cloned().map(|post| (post.id.clone(), post)).collect();
    for post in new_posts { by_id.insert(post.id.clone(), post); }
    let mut merged: Vec<Post> = by_id.into_values().collect();
    merged.sort_by(|a,b| (a.create_at, &a.id).cmp(&(b.create_at, &b.id)));
    merged.truncate(360);
    merged
}

fn emit_posts(api: &mut Api, channel: &str, events: &Sender<Event>, prev: &mut Vec<Post>) -> anyhow::Result<()> {
    let posts = merge_history(api.posts(channel)?, prev);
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
    let mut older_page: usize = 0;
    let mut last_refresh = Instant::now();
    let mut last_membership_refresh = Instant::now();
    let mut last_error = String::new();
    let (ws_tx, ws_rx) = mpsc::channel::<Signal>();
    let mut socket_stop: Option<Arc<AtomicBool>> = None;
    let mut asset_stop: Option<Arc<AtomicBool>> = None;
    let mut asset_tx: Option<Sender<(u8, String)>> = None;
    let mut file_tx: Option<Sender<(u8, String)>> = None;

    while !stop.load(Ordering::Relaxed) {
        match input.recv_timeout(Duration::from_millis(250)) {
            Ok(Command::Connect { server, auth }) => {
                if let Some(flag) = socket_stop.take() {
                    flag.store(true, Ordering::Relaxed);
                }
                if let Some(flag) = asset_stop.take() {
                    flag.store(true, Ordering::Relaxed);
                }
                asset_tx = None;
                file_tx = None;
                api = None;
                channel.clear();
                thread_root.clear();
                last_posts.clear();
                last_thread.clear();
                older_page = 0;
                let was_token = matches!(&auth, Authentication::Token(_));
                match Api::connect(&server, auth) {
                    Ok(mut connected) => {
                        // Validated session token, encrypted with current Windows user's DPAPI.
                        // Never store password, TOTP or credentials in plaintext.
                        let (_, valid_token) = connected.websocket_credentials();
                        if let Err(err) = crate::session_store::save(&server, &valid_token) {
                            let _ = events.send(Event::Error(format!(
                                "Не удалось сохранить сессию в защищённом хранилище: {err}"
                            )));
                        }
                        let _ = events.send(Event::Connected { username: connected.me.label(), user_id: connected.me.id.clone(), handle: connected.me.username.clone() });
                        let _ = events.send(Event::MyProfile(connected.me.clone()));
                        match connected.channels() {
                            Ok(channels) => { let _ = events.send(Event::Channels { channels, users: connected.user_labels() }); }
                            Err(err) => { let _ = events.send(Event::Error(format!("Каналы: {err}"))); }
                        }
                        if let Ok(teams) = connected.teams() {
                            if let Some(team) = teams.first() {
                                if let Ok(categories) = connected.sidebar_categories(&team.id) {
                                    let _ = events.send(Event::SidebarCategories {
                                        team_id: team.id.clone(), categories
                                    });
                                }
                            }
                            let _ = events.send(Event::Teams(teams));
                        }
                        if let Ok(status) = connected.user_status(&connected.me.id) {
                            let _ = events.send(Event::MyStatus(status.status));
                        }
                        if let Ok(prefs) = connected.preferences("theme") {
                            let _ = events.send(Event::ThemePreferences(prefs));
                        }
                        if let Ok(prefs) = connected.preferences("favorite_channel") {
                            let ids = prefs.into_iter().filter(|p| p.value == "true")
                                .map(|p| p.name).collect();
                            let _ = events.send(Event::Favorites(ids));
                        }
                        if let Ok(prefs) = connected.preferences("flagged_post") {
                            let ids = prefs.into_iter().filter(|p| p.value == "true")
                                .map(|p| p.name).collect();
                            let _ = events.send(Event::SavedIds(ids));
                        }
                        if let Ok(members) = connected.memberships() {
                            let _ = events.send(Event::Memberships(members));
                        }
                        let (url, token) = connected.websocket_credentials();
                        let session_stop = Arc::new(AtomicBool::new(false));
                        realtime::start(url, token, ws_tx.clone(), Arc::clone(&session_stop));
                        socket_stop = Some(session_stop);
                        let asset_client = connected.clone();
                        let asset_events = events.clone();
                        let (images_tx, images_rx) = mpsc::channel::<(u8, String)>();
                        let asset_quit = Arc::new(AtomicBool::new(false));
                        let asset_quit_thread = Arc::clone(&asset_quit);
                        thread::spawn(move || {
                            while !asset_quit_thread.load(Ordering::Relaxed) {
                                match images_rx.recv_timeout(Duration::from_millis(250)) {
                                    Ok((kind, id)) => {
                                        match kind {
                                            1 => match asset_client.avatar_bytes(&id) {
                                                Ok(bytes) => {
                                                    let _ = asset_events.send(Event::AvatarBytes { user_id: id, bytes });
                                                },
                                                Err(_) => {
                                                    let _ = asset_events.send(Event::AvatarMissing(id));
                                                }
                                            },
                                            2 => match asset_client.custom_emoji_image(&id) {
                                                Ok(bytes) => {
                                                    if let Some(frames) = gif_preview(&bytes) {
                                                        let _ = asset_events.send(Event::EmojiGifFrames { emoji_id: id, frames });
                                                    } else {
                                                        let _ = asset_events.send(Event::EmojiImageBytes { emoji_id: id, bytes });
                                                    }
                                                }
                                                Err(_) => { let _ = asset_events.send(Event::EmojiImageMissing(id)); }
                                            },
                                            4 => match asset_client.file_info(&id) {
                                                Ok(info) => {
                                                    let _ = asset_events.send(Event::FileInfoLoaded(info));
                                                },
                                                Err(_) => {
                                                    let _ = asset_events.send(Event::FileInfoMissing(id));
                                                }
                                            },
                                            3 => {
                                                let found = asset_client.search_emoji(&id).ok()
                                                    .and_then(|items| items.into_iter()
                                                        .find(|emoji| emoji.name.eq_ignore_ascii_case(&id)));
                                                let _ = asset_events.send(Event::InlineEmojiResolved {
                                                    name: id, emoji: found
                                                });
                                            },
                                            _ => {
                                                let decoded = asset_client.thumbnail_bytes(&id).ok()
                                                    .and_then(|bytes|
                                                        crate::local_preview::decode_remote_thumbnail(&bytes));
                                                match decoded {
                                                    Some(image) => {
                                                        let _ = asset_events.send(Event::ThumbnailReady { file_id: id, image });
                                                    }
                                                    None => { let _ = asset_events.send(Event::ThumbnailMissing(id)); }
                                                }
                                            },
                                        }
                                    }
                                    Err(RecvTimeoutError::Timeout) => {}
                                    Err(RecvTimeoutError::Disconnected) => break,
                                }
                            }
                        });
                        // Files and previews have their own queue, so servers without
                        // user photographs cannot delay attachment metadata indefinitely.
                        let file_client = connected.clone();
                        let file_events = events.clone();
                        let (files_tx, files_rx) = mpsc::channel::<(u8, String)>();
                        let files_quit = Arc::clone(&asset_quit);
                        thread::spawn(move || {
                            while !files_quit.load(Ordering::Relaxed) {
                                match files_rx.recv_timeout(Duration::from_millis(250)) {
                                    Ok((4, id)) => match file_client.file_info(&id) {
                                        Ok(info) => { let _ = file_events.send(Event::FileInfoLoaded(info)); }
                                        Err(_) => { let _ = file_events.send(Event::FileInfoMissing(id)); }
                                    },
                                    Ok((5, id)) => {
                                        let result = file_client.full_image_bytes(&id).ok()
                                            .and_then(|bytes|
                                                crate::local_preview::decode_large_image(&bytes));
                                        match result {
                                            Some(image) => {
                                                let _ = file_events.send(Event::ImageViewerReady {
                                                    file_id: id, image
                                                });
                                            }
                                            None => {
                                                let _ = file_events.send(Event::ImageViewerUnavailable(id));
                                            }
                                        }
                                    }
                                    Ok((0, id)) => {
                                        let decoded = file_client.thumbnail_bytes(&id).ok()
                                            .and_then(|bytes|
                                                crate::local_preview::decode_remote_thumbnail(&bytes));
                                        match decoded {
                                            Some(image) => {
                                                let _ = file_events.send(Event::ThumbnailReady { file_id: id, image });
                                            }
                                            None => { let _ = file_events.send(Event::ThumbnailMissing(id)); }
                                        }
                                    },
                                    Ok(_) => {},
                                    Err(RecvTimeoutError::Timeout) => {},
                                    Err(RecvTimeoutError::Disconnected) => break,
                                }
                            }
                        });
                        file_tx = Some(files_tx);
                        asset_tx = Some(images_tx);
                        asset_stop = Some(asset_quit);
                        api = Some(connected);
                        last_membership_refresh = Instant::now();
                    }
                    Err(err) => {
                        if err.to_string() == "MFA_REQUIRED" {
                            let _ = events.send(Event::MfaRequired);
                        } else {
                            if was_token { let _ = crate::session_store::clear(); }
                            let _ = events.send(Event::Error(format!("Авторизация: {err}")));
                        }
                    }
                }
            }
            Ok(Command::SelectChannel(id)) => {
                let previous = channel.clone();
                channel = id;
                thread_root.clear();
                last_posts.clear();
                last_thread.clear();
                older_page = 0;
                if let Some(api) = api.as_mut() {
                    if api.mark_viewed(&channel, &previous).is_ok() {
                        let _ = events.send(Event::Viewed(channel.clone()));
                    }
                    if let Err(err) = emit_posts(api, &channel, &events, &mut last_posts) {
                        let _ = events.send(Event::Error(format!("Сообщения: {err}")));
                    }
                }
                last_refresh = Instant::now();
            }
            Ok(Command::JumpToPost { channel_id, post_id }) => {
                if let Some(api) = api.as_mut() {
                    match api.posts_around(&channel_id, &post_id) {
                        Ok(posts) => {
                            channel = channel_id.clone();
                            thread_root.clear();
                            older_page = 0;
                            last_posts = posts.clone();
                            last_thread.clear();
                            let _ = events.send(Event::Jumped {
                                channel_id, post_id, posts, users: api.user_labels()
                            });
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Переход к сообщению: {err}")));
                        }
                    }
                }
            }
            Ok(Command::JumpToReply { channel_id, root_id, post_id }) => {
                if let Some(api) = api.as_mut() {
                    let context = api.posts_around(&channel_id, &root_id);
                    let thread = api.thread(&root_id);
                    match (context, thread) {
                        (Ok(roots), Ok(replies)) => {
                            if !replies.iter().any(|p| p.id == post_id
                                && p.channel_id == channel_id && p.root_id == root_id) {
                                let _ = events.send(Event::Error(
                                    "Ответ отсутствует в загруженной части обсуждения".into()
                                ));
                            } else {
                                channel = channel_id.clone();
                                thread_root = root_id.clone();
                                older_page = 0;
                                last_posts = roots.clone();
                                last_thread = replies.clone();
                                let _ = events.send(Event::JumpedThread {
                                    channel_id, root_id, target_id: post_id,
                                    roots, replies, users: api.user_labels()
                                });
                            }
                        }
                        (Err(err), _) | (_, Err(err)) => {
                            let _ = events.send(Event::Error(format!("Переход в тред: {err}")));
                        }
                    }
                }
            }
            Ok(Command::LoadOlder) => {
                if let Some(api) = api.as_mut() {
                    if channel.is_empty() { continue; }
                    let mut has_more = older_page < 100;
                    let mut loaded = false;
                    // A page may contain only thread replies; advance past it.
                    for _ in 0..4 {
                        if !has_more || older_page >= 100 { has_more = false; break; }
                        match api.posts_page(&channel, older_page + 1) {
                            Ok((batch, more)) => {
                                older_page += 1;
                                has_more = more && older_page < 100;
                                if !batch.is_empty() {
                                    let updated = merge_older_history(batch, &last_posts);
                                    if updated != last_posts {
                                        last_posts = updated;
                                        let _ = events.send(Event::Posts {
                                            channel_id: channel.clone(),
                                            posts: last_posts.clone(), users: api.user_labels()
                                        });
                                        loaded = true;
                                    }
                                    break;
                                }
                            }
                            Err(err) => {
                                let _ = events.send(Event::Error(format!("История: {err}")));
                                break;
                            }
                        }
                    }
                    let _ = events.send(Event::OlderHistoryDone {
                        channel_id: channel.clone(), has_more
                    });
                    if !loaded && !has_more {
                        let _ = events.send(Event::OperationDone(
                            "Достигнуто начало доступной истории канала".into()));
                    }
                }
            }
            Ok(Command::PickerPage(page)) => {
                if let Some(api) = api.as_ref() {
                    let result = api.list_custom_emojis(page).map_err(|e| e.to_string());
                    let _ = events.send(Event::PickerPage { page, result });
                }
            }
            Ok(Command::LoadCustomEmojis(page)) => {
                if let Some(api) = api.as_ref() {
                    match api.list_custom_emojis(page) {
                        Ok(emojis) => {
                            let mut creators = HashMap::new();
                            let mut seen = HashSet::new();
                            for emoji in &emojis {
                                if !emoji.creator_id.is_empty()
                                    && seen.insert(emoji.creator_id.clone()) && seen.len() <= 20 {
                                    if let Ok(user) = api.user_profile(&emoji.creator_id) {
                                        creators.insert(emoji.creator_id.clone(),
                                            format!("{} (@{})", user.label(), user.username));
                                    }
                                }
                            }
                            let _ = events.send(Event::CustomEmojis { page, emojis, creators });
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Каталог эмодзи: {err}")));
                        }
                    }
                }
            }
            Ok(Command::UploadCustomEmoji { name, path }) => {
                if let Some(api) = api.as_ref() {
                    match api.upload_custom_emoji(&name, &path) {
                        Ok(emoji) => {
                            let _ = events.send(Event::CustomEmojiUploaded(emoji));
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Загрузка эмодзи: {err}")));
                        }
                    }
                }
            }
            Ok(Command::DeleteCustomEmoji(emoji_id)) => {
                if let Some(api) = api.as_ref() {
                    match api.delete_custom_emoji(&emoji_id) {
                        Ok(()) => { let _ = events.send(Event::CustomEmojiDeleted(emoji_id)); }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Удаление эмодзи: {err}")));
                        }
                    }
                }
            }
            Ok(Command::LoadEmojiImage(id)) => {
                if let Some(tx) = asset_tx.as_ref() { let _ = tx.send((2, id)); }
            }
            Ok(Command::ResolveInlineEmojis(names)) => {
                if let Some(tx) = asset_tx.as_ref() {
                    for name in names.into_iter().take(8) {
                        if name.len() <= 64 && !name.is_empty()
                            && name.bytes().all(|b| b.is_ascii_alphanumeric()
                                || matches!(b, b'_' | b'-' | b'+')) {
                            let _ = tx.send((3, name));
                        }
                    }
                }
            }
            Ok(Command::SearchEmoji(query)) => {
                if let Some(api) = api.as_mut() {
                    match api.search_emoji(&query) {
                        Ok(results) => { let _ = events.send(Event::EmojiResults { query, results }); }
                        Err(err) => { let _ = events.send(Event::Error(format!("Поиск эмодзи: {err}"))); }
                    }
                }
            }
            Ok(Command::SearchUsers(query)) => {
                if let Some(api) = api.as_mut() {
                    match api.search_users(&query) {
                        Ok(users) => { let _ = events.send(Event::UsersFound(users)); }
                        Err(err) => { let _ = events.send(Event::Error(format!("Поиск людей: {err}"))); }
                    }
                }
            }
            Ok(Command::OpenDirect(ids)) => {
                if let Some(api) = api.as_mut() {
                    match api.create_direct(&ids) {
                        Ok(opened) => {
                            let _ = events.send(Event::DirectOpened(opened));
                            if let Ok(channels) = api.channels() {
                                let _ = events.send(Event::Channels { channels, users: api.user_labels() });
                            }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Диалог: {err}"))); }
                    }
                }
            }
            Ok(Command::ExploreChannels { team_id, search }) => {
                if let Some(api) = api.as_mut() {
                    match api.channel_directory(&team_id, &search) {
                        Ok(channels) => {
                            let _ = events.send(Event::Directory { team_id, channels });
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Каталог каналов: {err}"))); }
                    }
                }
            }
            Ok(Command::JoinChannel(id)) => {
                if let Some(api) = api.as_mut() {
                    match api.join_channel(&id) {
                        Ok(()) => {
                            let _ = events.send(Event::ChannelJoined(id));
                            if let Ok(channels) = api.channels() {
                                let _ = events.send(Event::Channels { channels, users: api.user_labels() });
                            }
                            if let Ok(members) = api.memberships() {
                                let _ = events.send(Event::Memberships(members));
                            }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Присоединение: {err}"))); }
                    }
                }
            }
            Ok(Command::CreateChannel { team_id, name, display_name, private }) => {
                if let Some(api) = api.as_mut() {
                    match api.create_channel(&team_id, &name, &display_name, private) {
                        Ok(ch) => {
                            let _ = events.send(Event::ChannelCreated(ch.id));
                            if let Ok(channels) = api.channels() {
                                let _ = events.send(Event::Channels { channels, users: api.user_labels() });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Создание канала: {err}")));
                        }
                    }
                }
            }
            Ok(Command::InviteMember { channel_id, user_id }) => {
                if let Some(api) = api.as_mut() {
                    match api.invite_to_channel(&channel_id, &user_id) {
                        Ok(()) => {
                            let _ = events.send(Event::MemberInvited(channel_id.clone()));
                            if let Ok(users) = api.channel_users(&channel_id) {
                                let _ = events.send(Event::Members { channel_id, users });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Добавление участника: {err}")));
                        }
                    }
                }
            }
            Ok(Command::SearchInvite(query)) => {
                if let Some(api) = api.as_mut() {
                    match api.search_users(&query) {
                        Ok(users) => { let _ = events.send(Event::InviteMatches(users)); }
                        Err(err) => { let _ = events.send(Event::Error(format!("Поиск участников: {err}"))); }
                    }
                }
            }
            Ok(Command::LeaveChannel(id)) => {
                if let Some(api) = api.as_mut() {
                    match api.leave_channel(&id) {
                        Ok(()) => {
                            if channel == id {
                                channel.clear();
                                thread_root.clear();
                                last_posts.clear();
                                last_thread.clear();
                            }
                            let _ = events.send(Event::ChannelLeft(id));
                            if let Ok(channels) = api.channels() {
                                let _ = events.send(Event::Channels { channels, users: api.user_labels() });
                            }
                            if let Ok(members) = api.memberships() {
                                let _ = events.send(Event::Memberships(members));
                            }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Выход из канала: {err}"))); }
                    }
                }
            }
            Ok(Command::ChannelMembers(id)) => {
                if let Some(api) = api.as_mut() {
                    match api.channel_users(&id) {
                        Ok(users) => {
                            let _ = events.send(Event::Members { channel_id: id, users });
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Участники канала: {err}"))); }
                    }
                }
            }
            Ok(Command::RemoveMember { channel_id, user_id }) => {
                if let Some(api) = api.as_mut() {
                    match api.remove_channel_member(&channel_id, &user_id) {
                        Ok(()) => {
                            let _ = events.send(Event::MemberRemoved {
                                channel_id: channel_id.clone(), user_id
                            });
                            if let Ok(users) = api.channel_users(&channel_id) {
                                let _ = events.send(Event::Members { channel_id, users });
                            }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Удаление участника: {err}"))); }
                    }
                }
            }
            Ok(Command::PatchChannel { channel_id, title, purpose, header, kind }) => {
                if let Some(api) = api.as_mut() {
                    match api.patch_channel(&channel_id, &title, &purpose, &header, &kind) {
                        Ok(updated) => {
                            let _ = events.send(Event::ChannelEdited(updated));
                            if let Ok(channels) = api.channels() {
                                let _ = events.send(Event::Channels { channels, users: api.user_labels() });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Настройки канала: {err}")));
                        }
                    }
                }
            }
            Ok(Command::SetChannelNotify { channel_id, desktop, email, push, ignore_mentions }) => {
                if let Some(api) = api.as_mut() {
                    match api.set_channel_notifications(
                        &channel_id, &desktop, &email, &push, &ignore_mentions) {
                        Ok(props) => {
                            let _ = events.send(Event::ChannelNotifyUpdated { channel_id, props });
                            if let Ok(members) = api.memberships() {
                                let _ = events.send(Event::Memberships(members));
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Уведомления канала: {err}")));
                        }
                    }
                }
            }
            Ok(Command::LoadMyProfile) => {
                if let Some(api) = api.as_ref() {
                    match api.my_profile() {
                        Ok(user) => {
                            let _ = events.send(Event::MyProfile(user));
                        }
                        Err(err) => {
                            let _ = events.send(Event::MySettingsError(
                                format!("Не удалось получить настройки аккаунта: {err}")));
                        }
                    }
                }
            }
            Ok(Command::SaveMyNotifications { desktop, email, push }) => {
                if let Some(api) = api.as_mut() {
                    match api.set_my_notifications(&desktop, &email, &push) {
                        Ok(user) => {
                            api.me = user.clone();
                            let _ = events.send(Event::MyNotificationsSaved(user));
                        }
                        Err(err) => {
                            let _ = events.send(Event::MySettingsError(
                                format!("Сохранение уведомлений: {err}")));
                        }
                    }
                }
            }
            Ok(Command::SaveMyProfile { nickname, position }) => {
                if let Some(api) = api.as_mut() {
                    match api.patch_my_profile(&nickname, &position) {
                        Ok(user) => {
                            api.me = user.clone();
                            let _ = events.send(Event::MyProfileSaved(user));
                        }
                        Err(err) => {
                            let _ = events.send(Event::MySettingsError(
                                format!("Сохранение профиля: {err}")));
                        }
                    }
                }
            }
            Ok(Command::LoadPostPeople { request_id, ids }) => {
                if let Some(api) = api.as_ref() {
                    match api.post_people_profiles(&ids) {
                        Ok(users) => { let _ = events.send(Event::PostPeopleLoaded { request_id, users }); }
                        Err(err) => { let _ = events.send(Event::PostPeopleFailed {
                            request_id, message: format!("Список участников: {err}")
                        }); }
                    }
                } else {
                    let _ = events.send(Event::PostPeopleFailed {
                        request_id, message: "Сессия Mattermost недоступна".into()
                    });
                }
            }
            Ok(Command::LoadUserProfile(id)) => {
                if let Some(api) = api.as_mut() {
                    match api.user_profile(&id) {
                        Ok(user) => {
                            let status = api.user_status(&id)
                                .map(|s| s.status).unwrap_or_else(|_| "unknown".into());
                            let _ = events.send(Event::UserProfile { user, status });
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Профиль пользователя: {err}"))); }
                    }
                }
            }
            Ok(Command::SetMyStatus(status)) => {
                if let Some(api) = api.as_mut() {
                    match api.update_my_status(&status) {
                        Ok(()) => { let _ = events.send(Event::MyStatus(status)); }
                        Err(err) => { let _ = events.send(Event::Error(format!("Статус: {err}"))); }
                    }
                }
            }
            Ok(Command::SetCustomStatus { text, emoji, duration }) => {
                if let Some(api) = api.as_mut() {
                    match api.set_custom_status(&text, &emoji, &duration) {
                        Ok(()) => {
                            let _ = events.send(Event::CustomStatusChanged { text, emoji });
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Пользовательский статус: {err}")));
                        }
                    }
                }
            }
            Ok(Command::ClearCustomStatus) => {
                if let Some(api) = api.as_mut() {
                    match api.clear_custom_status() {
                        Ok(()) => {
                            let _ = events.send(Event::CustomStatusChanged {
                                text: String::new(), emoji: String::new()
                            });
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Сброс статуса: {err}")));
                        }
                    }
                }
            }
            Ok(Command::LoadBookmarks(channel_id)) => {
                if let Some(api) = api.as_ref() {
                    match api.channel_bookmarks(&channel_id) {
                        Ok(bookmarks) => {
                            let _ = events.send(Event::ChannelBookmarks { channel_id, bookmarks });
                        }
                        Err(err) => {
                            let _ = events.send(Event::BookmarkError {
                                channel_id, message: format!("Закладки канала недоступны: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::CreateLinkBookmark { channel_id, name, link }) => {
                if let Some(api) = api.as_ref() {
                    match api.create_link_bookmark(&channel_id, &name, &link) {
                        Ok(()) => {
                            let _ = events.send(Event::BookmarkChanged(channel_id.clone()));
                            if let Ok(bookmarks) = api.channel_bookmarks(&channel_id) {
                                let _ = events.send(Event::ChannelBookmarks { channel_id, bookmarks });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Создание закладки: {err}")));
                        }
                    }
                }
            }
            Ok(Command::UpdateLinkBookmark { channel_id, bookmark_id, name, link }) => {
                if let Some(api) = api.as_ref() {
                    match api.patch_link_bookmark(&channel_id, &bookmark_id, &name, &link) {
                        Ok(()) => {
                            let _ = events.send(Event::BookmarkChanged(channel_id.clone()));
                            if let Ok(bookmarks) = api.channel_bookmarks(&channel_id) {
                                let _ = events.send(Event::ChannelBookmarks { channel_id, bookmarks });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Изменение закладки: {err}")));
                        }
                    }
                }
            }
            Ok(Command::ReorderBookmark { channel_id, bookmark_id, order }) => {
                if let Some(api) = api.as_ref() {
                    match api.reorder_channel_bookmark(&channel_id, &bookmark_id, order) {
                        Ok(()) => {
                            if let Ok(bookmarks) = api.channel_bookmarks(&channel_id) {
                                let _ = events.send(Event::ChannelBookmarks { channel_id, bookmarks });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Порядок закладок: {err}")));
                        }
                    }
                }
            }
            Ok(Command::DeleteBookmark { channel_id, bookmark_id }) => {
                if let Some(api) = api.as_ref() {
                    match api.remove_channel_bookmark(&channel_id, &bookmark_id) {
                        Ok(()) => {
                            let _ = events.send(Event::BookmarkChanged(channel_id.clone()));
                            if let Ok(bookmarks) = api.channel_bookmarks(&channel_id) {
                                let _ = events.send(Event::ChannelBookmarks { channel_id, bookmarks });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Удаление закладки: {err}")));
                        }
                    }
                }
            }
            Ok(Command::LoadPinned(id)) => {
                if let Some(api) = api.as_mut() {
                    match api.channel_pinned(&id) {
                        Ok(posts) => {
                            let _ = events.send(Event::PinnedPosts {
                                channel_id: id, posts, users: api.user_labels()
                            });
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Закреплённые: {err}"))); }
                    }
                }
            }
            Ok(Command::SearchMentions { term, channel_id }) => {
                if let Some(api) = api.as_mut() {
                    let result = if term.is_empty() {
                        api.channel_users(&channel_id)
                    } else { api.search_users(&term) };
                    match result {
                        Ok(users) => {
                            let _ = events.send(Event::MentionsFound {
                                term, channel_id, users
                            });
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Упоминания: {err}")));
                        }
                    }
                }
            }
            Ok(Command::ToggleFavorite { channel_id, enabled }) => {
                if let Some(api) = api.as_mut() {
                    match api.set_preference("favorite_channel", &channel_id, enabled) {
                        Ok(()) => {
                            if let Ok(prefs) = api.preferences("favorite_channel") {
                                let ids = prefs.into_iter().filter(|p| p.value == "true")
                                    .map(|p| p.name).collect();
                                let _ = events.send(Event::Favorites(ids));
                            }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Избранное: {err}"))); }
                    }
                }
            }
            Ok(Command::ToggleSaved { post_id, enabled }) => {
                if let Some(api) = api.as_mut() {
                    match api.set_preference("flagged_post", &post_id, enabled) {
                        Ok(()) => {
                            if let Ok(prefs) = api.preferences("flagged_post") {
                                let ids = prefs.into_iter().filter(|p| p.value == "true")
                                    .map(|p| p.name).collect();
                                let _ = events.send(Event::SavedIds(ids));
                            }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Сохранённые: {err}"))); }
                    }
                }
            }
            Ok(Command::LoadSaved) => {
                if let Some(api) = api.as_mut() {
                    match api.flagged_posts() {
                        Ok(posts) => {
                            let _ = events.send(Event::SavedPosts { posts, users: api.user_labels() });
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Сохранённые сообщения: {err}"))); }
                    }
                }
            }
            Ok(Command::PinPost { post_id, pin }) => {
                if let Some(api) = api.as_mut() {
                    match api.pin_post(&post_id, pin) {
                        Ok(()) => {
                            let _ = events.send(Event::OperationDone(if pin {
                                "Сообщение закреплено".into()
                            } else { "Сообщение откреплено".into() }));
                            last_posts.clear();
                            if !channel.is_empty() {
                                let _ = emit_posts(api, &channel, &events, &mut last_posts);
                            }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Закрепление: {err}"))); }
                    }
                }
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
            Ok(Command::LoadFollowedThreads { team_id, page }) => {
                if let Some(api) = api.as_mut() {
                    match api.followed_threads(&team_id, page) {
                        Ok(result) => {
                            let _ = events.send(Event::FollowedThreads {
                                team_id, page, total: result.total, threads: result.threads
                            });
                        }
                        Err(err) => {
                            let _ = events.send(Event::FollowedThreadsError {
                                team_id, message: format!("Отслеживаемые обсуждения: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::MarkThreadUnread { team_id, root_id, post_id }) => {
                if let Some(api) = api.as_mut() {
                    match api.mark_thread_unread(&team_id, &root_id, &post_id) {
                        Ok(()) => {
                            let _ = events.send(Event::OperationDone(
                                "Обсуждение помечено непрочитанным".into()
                            ));
                            if let Ok(result) = api.followed_threads(&team_id, 0) {
                                let _ = events.send(Event::FollowedThreads {
                                    team_id, page: 0, total: result.total, threads: result.threads
                                });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Непрочитанный тред: {err}")));
                        }
                    }
                }
            }
            Ok(Command::SetThreadFollowing { team_id, root_id, follow }) => {
                if let Some(api) = api.as_mut() {
                    match api.set_thread_following(&team_id, &root_id, follow) {
                        Ok(()) => {
                            let _ = events.send(Event::ThreadFollowingUpdated {
                                team_id: team_id.clone(), root_id, following: follow
                            });
                            if let Ok(result) = api.followed_threads(&team_id, 0) {
                                let _ = events.send(Event::FollowedThreads {
                                    team_id, page: 0, total: result.total, threads: result.threads
                                });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Отслеживание треда: {err}")));
                        }
                    }
                }
            }
            Ok(Command::CloseThread) => { thread_root.clear(); last_thread.clear(); }
            Ok(Command::Typing { channel_id, root_id }) => {
                if channel == channel_id {
                    if let Some(api) = api.as_ref() {
                        // Best effort: older servers can disable typing.
                        let _ = api.publish_typing(&channel_id, &root_id);
                    }
                }
            }
            Ok(Command::LoadSlashCommands(team_id)) => {
                if let Some(api) = api.as_ref() {
                    // Failure leaves native compose usable for manually typed
                    // commands. No retry storm on servers without the endpoint.
                    let commands = api.autocomplete_slash_commands(&team_id)
                        .unwrap_or_default();
                    let _ = events.send(Event::SlashCommands { team_id, commands });
                }
            }
            Ok(Command::ExecuteSlash { channel_id, team_id, root_id, command }) => {
                if let Some(api) = api.as_mut() {
                    match api.execute_slash_command(&channel_id, &team_id,
                        &command, Some(&root_id)) {
                        Ok(response) => {
                            let _ = events.send(Event::SlashExecuted {
                                channel_id: channel_id.clone(), root_id: root_id.clone(),
                                command, response
                            });
                            // Most server-side commands publish posts or change
                            // status; refresh the visible conversation without
                            // assuming that an ephemeral response is a post.
                            if channel_id == channel {
                                last_posts.clear();
                                let _ = emit_posts(api, &channel, &events, &mut last_posts);
                                if root_id == thread_root && !thread_root.is_empty() {
                                    last_thread.clear();
                                    let _ = emit_thread(api, &thread_root,
                                        &events, &mut last_thread);
                                }
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::SlashFailed {
                                channel_id, root_id,
                                message: format!("Slash-команда не выполнена: {err}")
                            });
                        }
                    }
                } else {
                    let _ = events.send(Event::SlashFailed {
                        channel_id, root_id,
                        message: "Сессия Mattermost недоступна".into()
                    });
                }
            }
            Ok(Command::Send { transfer_id, cancelled, channel_id,
                message, root_id, paths, priority }) => {
                if let Some(api) = api.as_mut() {
                    let publishing = Arc::new(AtomicBool::new(false));
                    let published_flag = Arc::clone(&publishing);
                    let notify_publish = || {
                        published_flag.store(true, Ordering::Release);
                        let _ = events.send(Event::UploadPublishing { transfer_id });
                    };
                    let progress_events = events.clone();
                    let progress: crate::upload_stream::ProgressSink = Arc::new(
                        move |bytes, total| {
                            let _ = progress_events.send(Event::UploadProgress {
                                transfer_id, bytes, total,
                            });
                        });
                    let result = if paths.is_empty() {
                        api.send_post_with_priority(&channel_id, &message,
                            root_id.as_deref(), priority)
                    } else {
                        api.send_post_with_files_priority_reported(&channel_id, &message,
                            root_id.as_deref(), &paths, priority, Arc::clone(&cancelled),
                            progress, &notify_publish)
                    };
                    match result {
                        Ok(()) => {
                            let _ = events.send(Event::Sent {
                                transfer_id, channel_id: channel_id.clone(), root_id: root_id.clone(),
                                message, paths, priority
                            });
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
                        Err(_err) if cancelled.load(Ordering::Acquire)
                            && !publishing.load(Ordering::Acquire) => {
                            let _ = events.send(Event::UploadCancelled { transfer_id });
                        }
                        Err(err) => {
                            let suffix = if publishing.load(Ordering::Acquire) {
                                " Проверь, появилось ли сообщение на сервере, прежде чем повторять."
                            } else { "" };
                            let _ = events.send(Event::SendFailed {
                                transfer_id, message: format!("Отправка: {err}{suffix}"),
                            });
                        }
                    }
                } else {
                    let _ = events.send(Event::SendFailed {
                        transfer_id, message: "Сессия Mattermost недоступна".into()
                    });
                }
            }
            Ok(Command::CreateScheduledPost { channel_id, message, root_id, at }) => {
                if let Some(api) = api.as_mut() {
                    match api.create_scheduled_post(&channel_id, &message, root_id.as_deref(), at) {
                        Ok(()) => {
                            let _ = events.send(Event::ScheduledCreated {
                                channel_id, root_id: root_id.unwrap_or_default(), message
                            });
                        }
                        Err(err) => {
                            let _ = events.send(Event::ScheduledError {
                                is_create: true, message: format!("Отложенная отправка: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::UpdateScheduledPost { post, message, at }) => {
                if let Some(api) = api.as_ref() {
                    match api.update_scheduled_post(&post, &message, at) {
                        Ok(()) => {
                            let _ = events.send(Event::ScheduledUpdated(post.id.clone()));
                        }
                        Err(err) => {
                            let _ = events.send(Event::ScheduledError {
                                is_create: true, message: format!("Изменение отложенного сообщения: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::LoadScheduledPosts(team_id)) => {
                if let Some(api) = api.as_ref() {
                    match api.scheduled_posts(&team_id) {
                        Ok(posts) => {
                            let _ = events.send(Event::ScheduledPosts { team_id, posts });
                        }
                        Err(err) => {
                            let _ = events.send(Event::ScheduledError {
                                is_create: false,
                                message: format!("Отложенные сообщения недоступны (Mattermost 10.3+, права и настройки сервера): {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::DeleteScheduledPost(id)) => {
                if let Some(api) = api.as_ref() {
                    match api.delete_scheduled_post(&id) {
                        Ok(()) => { let _ = events.send(Event::ScheduledDeleted(id)); }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!(
                                "Отмена отложенного сообщения: {err}"
                            )));
                        }
                    }
                }
            }
            Ok(Command::RefreshChannels) => {
                if let Some(api) = api.as_mut() {
                    match api.channels() {
                        Ok(channels) => { let _ = events.send(Event::Channels { channels, users: api.user_labels() }); }
                        Err(err) => { let _ = events.send(Event::Error(format!("Обновление каналов: {err}"))); }
                    }
                    if let Ok(members) = api.memberships() {
                        let _ = events.send(Event::Memberships(members));
                    }
                }
            }
            Ok(Command::LoadSidebarCategories(team_id)) => {
                if let Some(api) = api.as_mut() {
                    // Older or restricted servers may not expose categories.
                    // The UI retains its built-in fallback grouping.
                    if let Ok(categories) = api.sidebar_categories(&team_id) {
                        let _ = events.send(Event::SidebarCategories { team_id, categories });
                    }
                }
            }
            Ok(Command::SetSidebarCategoryCollapsed { team_id, category_id, collapsed }) => {
                if let Some(api) = api.as_ref() {
                    match api.set_sidebar_collapsed(&team_id, &category_id, collapsed) {
                        Ok(()) => {
                            let _ = events.send(Event::SidebarCategoryCollapseSaved {
                                team_id, category_id, collapsed
                            });
                        }
                        Err(err) => {
                            let _ = events.send(Event::SidebarCategoryCollapseFailed {
                                team_id, category_id,
                                message: format!("Состояние раздела не сохранено на сервере: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::CreateSidebarCategory { team_id, title }) => {
                if let Some(api) = api.as_ref() {
                    match api.create_sidebar_category(&team_id, &title) {
                        Ok(()) => {
                            let _ = events.send(Event::SidebarCategoryActionDone {
                                team_id: team_id.clone(), action: "Категория создана".into()
                            });
                            if let Ok(categories) = api.sidebar_categories(&team_id) {
                                let _ = events.send(Event::SidebarCategories { team_id, categories });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::SidebarCategoryActionFailed {
                                team_id, message: format!("Создание категории: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::RenameSidebarCategory { team_id, category_id, title }) => {
                if let Some(api) = api.as_ref() {
                    match api.rename_sidebar_category(&team_id, &category_id, &title) {
                        Ok(()) => {
                            let _ = events.send(Event::SidebarCategoryActionDone {
                                team_id: team_id.clone(), action: "Категория переименована".into()
                            });
                            if let Ok(categories) = api.sidebar_categories(&team_id) {
                                let _ = events.send(Event::SidebarCategories { team_id, categories });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::SidebarCategoryActionFailed {
                                team_id, message: format!("Переименование категории: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::DeleteSidebarCategory { team_id, category_id }) => {
                if let Some(api) = api.as_ref() {
                    match api.delete_sidebar_category(&team_id, &category_id) {
                        Ok(()) => {
                            let _ = events.send(Event::SidebarCategoryActionDone {
                                team_id: team_id.clone(), action: "Категория удалена".into()
                            });
                            if let Ok(categories) = api.sidebar_categories(&team_id) {
                                let _ = events.send(Event::SidebarCategories { team_id, categories });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::SidebarCategoryActionFailed {
                                team_id, message: format!("Удаление категории: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::MoveSidebarChannel { team_id, channel_id, category_id }) => {
                if let Some(api) = api.as_ref() {
                    match api.move_sidebar_channel(&team_id, &channel_id, &category_id) {
                        Ok(()) => {
                            let _ = events.send(Event::SidebarChannelMoved {
                                team_id: team_id.clone()
                            });
                            if let Ok(categories) = api.sidebar_categories(&team_id) {
                                let _ = events.send(Event::SidebarCategories { team_id, categories });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::SidebarChannelMoveFailed {
                                team_id, message: format!("Перемещение канала: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::ReorderSidebarChannel { team_id, category_id, channel_id, direction }) => {
                if let Some(api) = api.as_ref() {
                    match api.reorder_sidebar_channel(&team_id, &category_id, &channel_id, direction) {
                        Ok(()) => {
                            let _ = events.send(Event::SidebarLayoutSaved {
                                team_id: team_id.clone(), description: "Порядок каналов сохранён".into()
                            });
                            if let Ok(categories) = api.sidebar_categories(&team_id) {
                                let _ = events.send(Event::SidebarCategories { team_id, categories });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::SidebarLayoutFailed {
                                team_id, message: format!("Порядок каналов: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::CrossDropSidebarChannel { team_id, source_category,
                target_category, channel_id, anchor_id, before }) => {
                if let Some(api) = api.as_ref() {
                    match api.cross_drop_sidebar_channel(&team_id, &source_category,
                        &target_category, &channel_id, anchor_id.as_deref(), before) {
                        Ok(()) => {
                            let _ = events.send(Event::SidebarLayoutSaved {
                                team_id: team_id.clone(),
                                description: "Канал перенесён в другую категорию".into()
                            });
                            if let Ok(categories) = api.sidebar_categories(&team_id) {
                                let _ = events.send(Event::SidebarCategories { team_id, categories });
                            }
                        }
                        Err(error) => {
                            let _ = events.send(Event::SidebarLayoutFailed {
                                team_id, message: format!("Перенос между категориями: {error}")
                            });
                        }
                    }
                }
            }
            Ok(Command::DropSidebarChannel { team_id, category_id,
                source_id, target_id, before }) => {
                if let Some(api) = api.as_ref() {
                    match api.drop_sidebar_channel(&team_id, &category_id,
                        &source_id, &target_id, before) {
                        Ok(()) => {
                            let _ = events.send(Event::SidebarLayoutSaved {
                                team_id: team_id.clone(),
                                description: "Перетаскивание канала сохранено".into()
                            });
                            if let Ok(categories) = api.sidebar_categories(&team_id) {
                                let _ = events.send(Event::SidebarCategories { team_id, categories });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::SidebarLayoutFailed {
                                team_id, message: format!("Перетаскивание канала: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::SetSidebarSorting { team_id, category_id, sorting }) => {
                if let Some(api) = api.as_ref() {
                    match api.set_sidebar_sorting(&team_id, &category_id, &sorting) {
                        Ok(()) => {
                            let _ = events.send(Event::SidebarLayoutSaved {
                                team_id: team_id.clone(), description: "Сортировка категории сохранена".into()
                            });
                            if let Ok(categories) = api.sidebar_categories(&team_id) {
                                let _ = events.send(Event::SidebarCategories { team_id, categories });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::SidebarLayoutFailed {
                                team_id, message: format!("Сортировка категории: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::ReorderSidebarCategory { team_id, category_id, direction }) => {
                if let Some(api) = api.as_ref() {
                    match api.reorder_sidebar_category(&team_id, &category_id, direction) {
                        Ok(()) => {
                            let _ = events.send(Event::SidebarCategoryActionDone {
                                team_id: team_id.clone(), action: "Порядок категорий сохранён".into()
                            });
                            if let Ok(categories) = api.sidebar_categories(&team_id) {
                                let _ = events.send(Event::SidebarCategories { team_id, categories });
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::SidebarCategoryActionFailed {
                                team_id, message: format!("Изменение порядка категорий: {err}")
                            });
                        }
                    }
                }
            }
            Ok(Command::Search { request_id, terms }) => {
                if let Some(api) = api.as_mut() {
                    match api.search_posts(&terms) {
                        Ok(posts) => { let _ = events.send(Event::SearchResults { request_id, posts, users: api.user_labels() }); }
                        Err(err) => { let _ = events.send(Event::SearchFailed { request_id, message: format!("Поиск: {err}") }); }
                    }
                } else {
                    let _ = events.send(Event::SearchFailed { request_id, message: "Нет активного подключения к серверу".into() });
                }
            }
            Ok(Command::SearchFiles { request_id, team_id, terms }) => {
                if let Some(api) = api.as_ref() {
                    match api.search_files(team_id.as_deref(), &terms) {
                        Ok(hits) => { let _ = events.send(Event::FileSearchResults { request_id, hits }); }
                        Err(err) => { let _ = events.send(Event::SearchFailed { request_id, message: format!("Поиск файлов: {err}") }); }
                    }
                } else {
                    let _ = events.send(Event::SearchFailed { request_id, message: "Нет активного подключения к серверу".into() });
                }
            }
            Ok(Command::JumpToFilePost { file_id, post_id }) => {
                if let Some(api) = api.as_mut() {
                    let result = (|| -> anyhow::Result<Event> {
                        let post = api.file_source_post(&file_id, &post_id)?;
                        let channel_id = post.channel_id;
                        let root_id = post.root_id;
                        if root_id.is_empty() {
                            let posts = api.posts_around(&channel_id, &post_id)?;
                            if !posts.iter().any(|p| p.id == post_id && p.channel_id == channel_id && p.delete_at == 0) {
                                anyhow::bail!("Исходное сообщение недоступно");
                            }
                            Ok(Event::Jumped { channel_id, post_id: post_id.clone(), posts, users: api.user_labels() })
                        } else {
                            let roots = api.posts_around(&channel_id, &root_id)?;
                            let replies = api.thread(&root_id)?;
                            if !replies.iter().any(|p| p.id == post_id && p.channel_id == channel_id
                                && p.root_id == root_id && p.delete_at == 0) {
                                anyhow::bail!("Ответ отсутствует в загруженной части обсуждения");
                            }
                            Ok(Event::JumpedThread { channel_id, root_id, target_id: post_id.clone(),
                                roots, replies, users: api.user_labels() })
                        }
                    })();
                    match result {
                        Ok(event) => {
                            match &event {
                                Event::Jumped { channel_id, posts, .. } => {
                                    channel = channel_id.clone();
                                    thread_root.clear();
                                    last_posts = posts.clone();
                                    last_thread.clear();
                                }
                                Event::JumpedThread { channel_id, root_id, roots, replies, .. } => {
                                    channel = channel_id.clone();
                                    thread_root = root_id.clone();
                                    last_posts = roots.clone();
                                    last_thread = replies.clone();
                                }
                                _ => unreachable!("file jump only returns post navigation events"),
                            }
                            older_page = 0;
                            let _ = events.send(event);
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Переход к файлу: {err}"))); }
                    }
                }
            }
            Ok(Command::SetPostAck { post_id, acknowledged }) => {
                if let Some(api) = api.as_ref() {
                    match api.set_post_acknowledgement(&post_id, acknowledged) {
                        Ok(()) => {
                            let _ = events.send(Event::AckUpdated {
                                post_id, acknowledged
                            });
                        }
                        Err(err) => {
                            let _ = events.send(Event::AckFailed {
                                post_id, message: format!("Подтверждение сообщения: {err}")
                            });
                        }
                    }
                } else {
                    let _ = events.send(Event::AckFailed {
                        post_id, message: "Сессия Mattermost недоступна".into()
                    });
                }
            }
            Ok(Command::SetPostReminder { post_id, at }) => {
                if let Some(api) = api.as_ref() {
                    match api.set_post_reminder(&post_id, at) {
                        Ok(()) => { let _ = events.send(Event::ReminderSaved(post_id)); }
                        Err(err) => {
                            let _ = events.send(Event::ReminderError {
                                post_id, message: format!("Напоминание не установлено: {err}")
                            });
                        }
                    }
                } else {
                    let _ = events.send(Event::ReminderError {
                        post_id, message: "Сессия Mattermost недоступна".into()
                    });
                }
            }
            Ok(Command::ForwardPost { source_post_id, source_channel_id,
                target_channel_id, comment, confirmed, selection }) => {
                if let Some(api) = api.as_mut() {
                    match api.forward_post_copy(&source_post_id, &source_channel_id,
                        &target_channel_id, &comment, confirmed, &selection) {
                        Ok(()) => {
                            let _ = events.send(Event::ForwardDone {
                                source_post_id, target_channel_id: target_channel_id.clone()
                            });
                            if channel == target_channel_id {
                                last_posts.clear();
                                let _ = emit_posts(api, &channel, &events, &mut last_posts);
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::ForwardFailed {
                                source_post_id, message: format!("Пересылка: {err}")
                            });
                        }
                    }
                } else {
                    let _ = events.send(Event::ForwardFailed {
                        source_post_id, message: "Сессия Mattermost недоступна".into()
                    });
                }
            }
            Ok(Command::EditPost { post_id, message }) => {
                if let Some(api) = api.as_mut() {
                    match api.edit_post(&post_id, &message) {
                        Ok(()) => {
                            let _ = events.send(Event::OperationDone("Сообщение изменено".into()));
                            last_posts.clear();
                            last_thread.clear();
                            if !channel.is_empty() { let _ = emit_posts(api, &channel, &events, &mut last_posts); }
                            if !thread_root.is_empty() { let _ = emit_thread(api, &thread_root, &events, &mut last_thread); }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Редактирование: {err}"))); }
                    }
                }
            }
            Ok(Command::MarkPostUnread(post_id)) => {
                if let Some(api) = api.as_mut() {
                    match api.mark_post_unread(&post_id) {
                        Ok(()) => {
                            let _ = events.send(Event::OperationDone(
                                "Сообщение помечено непрочитанным".into()
                            ));
                            if let Ok(members) = api.memberships() {
                                let _ = events.send(Event::Memberships(members));
                            }
                        }
                        Err(err) => {
                            let _ = events.send(Event::Error(format!("Непрочитанные: {err}")));
                        }
                    }
                }
            }
            Ok(Command::DeletePost(post_id)) => {
                if let Some(api) = api.as_mut() {
                    match api.delete_post(&post_id) {
                        Ok(()) => {
                            let _ = events.send(Event::OperationDone("Сообщение удалено".into()));
                            last_posts.clear();
                            last_thread.clear();
                            if !channel.is_empty() { let _ = emit_posts(api, &channel, &events, &mut last_posts); }
                            if !thread_root.is_empty() { let _ = emit_thread(api, &thread_root, &events, &mut last_thread); }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Удаление: {err}"))); }
                    }
                }
            }
            Ok(Command::React { post_id, emoji }) => {
                if let Some(api) = api.as_mut() {
                    let current = last_posts.iter().chain(last_thread.iter())
                        .find(|post| post.id == post_id);
                    let refresh_thread = !thread_root.is_empty() &&
                        last_thread.iter().any(|post| post.id == post_id);
                    let emoji = emoji.trim().trim_matches(':');
                    match api.toggle_reaction(&post_id, current, emoji) {
                        Ok(added) => {
                            for post in last_posts.iter_mut().chain(&mut last_thread).filter(|p| p.id == post_id) {
                                post.set_reaction(&api.me.id, emoji, added);
                            }
                            let _ = events.send(Event::ReactionChanged { post_id, emoji: emoji.to_owned(), added });
                            if !channel.is_empty() { let _ = emit_posts(api, &channel, &events, &mut last_posts); }
                            if refresh_thread { let _ = emit_thread(api, &thread_root, &events, &mut last_thread); }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Реакция: {err}"))); }
                    }
                }
            }

            Ok(Command::UploadFile { channel_id, path, root_id }) => {
                if let Some(api) = api.as_mut() {
                    match api.upload_file(&channel_id, &path, root_id.as_deref()) {
                        Ok(()) => {
                            let _ = events.send(Event::OperationDone("Вложение отправлено".into()));
                            if channel == channel_id {
                                let _ = emit_posts(api, &channel, &events, &mut last_posts);
                            }
                            if root_id.as_deref() == Some(thread_root.as_str()) {
                                let _ = emit_thread(api, &thread_root, &events, &mut last_thread);
                            }
                        }
                        Err(err) => { let _ = events.send(Event::Error(format!("Загрузка файла: {err}"))); }
                    }
                }
            }
            Ok(Command::FileName(file_id)) => {
                if let Some(api) = api.as_mut() {
                    match api.file_name(&file_id) {
                        Ok(name) => { let _ = events.send(Event::FileName { file_id, name }); }
                        Err(err) => { let _ = events.send(Event::Error(format!("Информация о файле: {err}"))); }
                    }
                }
            }
            Ok(Command::DownloadFile { file_id, path }) => {
                if let Some(api) = api.as_mut() {
                    match api.download_file(&file_id, &path) {
                        Ok(()) => { let _ = events.send(Event::OperationDone("Файл скачан".into())); }
                        Err(err) => { let _ = events.send(Event::Error(format!("Скачивание файла: {err}"))); }
                    }
                }
            }
            Ok(Command::LoadStatuses(ids)) => {
                if let Some(api) = api.as_ref() {
                    if let Ok(statuses) = api.user_statuses(&ids) {
                        let _ = events.send(Event::UserStatuses(statuses));
                    }
                    if let Ok(users) = api.post_people_profiles(&ids) {
                        let _ = events.send(Event::StatusProfiles(users));
                    }
                }
            }
            Ok(Command::LoadAvatar(id)) => {
                if let Some(tx) = asset_tx.as_ref() { let _ = tx.send((1, id)); }
            }
            Ok(Command::LoadImageViewer(id)) => {
                if let Some(tx) = file_tx.as_ref() { let _ = tx.send((5, id)); }
            }
            Ok(Command::LoadThumbnail(id)) => {
                if let Some(tx) = file_tx.as_ref() { let _ = tx.send((0, id)); }
            }
            Ok(Command::LoadFileInfo(id)) => {
                if let Some(tx) = file_tx.as_ref() { let _ = tx.send((4, id)); }
            }
            Ok(Command::Disconnect) => {
                let _ = crate::session_store::clear();
                if let Some(flag) = asset_stop.take() {
                    flag.store(true, Ordering::Relaxed);
                }
                asset_tx = None;
                file_tx = None;
                if let Some(flag) = socket_stop.take() {
                    flag.store(true, Ordering::Relaxed);
                }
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
                        // Preserve the old reading window instead of jumping
                        // to recent posts on an eight-second refresh.
                        let result = if !channel.is_empty() && older_page == 0 {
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
                if last_membership_refresh.elapsed() >= Duration::from_secs(45) {
                    last_membership_refresh = Instant::now();
                    if let Some(api) = api.as_mut() {
                        if let Ok(members) = api.memberships() {
                            let _ = events.send(Event::Memberships(members));
                        }
                    }
                }
            }
        }
        let mut refresh_posts = false;
        let mut refresh_sidebar = false;
        for _ in 0..50 {
            match ws_rx.try_recv() {
                Ok(Signal::ChangedChannel(ch)) => {
                    if ch == channel { refresh_posts = true; }
                }
                Ok(Signal::Typing { channel_id, user_id, parent_id }) => {
                    if channel_id == channel {
                        if let Some(api) = api.as_ref() {
                            if user_id != api.me.id {
                                let _ = events.send(Event::Typing {
                                    channel_id, user_id, root_id: parent_id
                                });
                            }
                        }
                    }
                }
                Ok(Signal::NewPost {
                    channel_id, user_id, mentions, direct, post_id, root_id, message
                }) => {
                    if channel_id == channel { refresh_posts = true; }
                    refresh_sidebar = true;
                    if let Some(current) = api.as_ref() {
                        if !user_id.is_empty() && current.me.id != user_id {
                            let mentioned = mentions.iter().any(|id| id == &current.me.id);
                            // The UI knows actual foreground/hidden state and open thread.
                            let _ = events.send(Event::BackgroundPost {
                                channel_id, mentioned, direct,
                                user_id, post_id, root_id, message
                            });
                        }
                    }
                }
                Ok(Signal::RefreshSidebar) => { refresh_sidebar = true; }
                Err(_) => break,
            }
        }
        if let Some(api) = api.as_mut() {
            if refresh_posts && !channel.is_empty() {
                if older_page == 0 {
                    let _ = emit_posts(api, &channel, &events, &mut last_posts);
                }
                if !thread_root.is_empty() {
                    let _ = emit_thread(api, &thread_root, &events, &mut last_thread);
                }
            }
            if refresh_sidebar {
                if let Ok(channels) = api.channels() {
                    let _ = events.send(Event::Channels { channels, users: api.user_labels() });
                }
                if let Ok(members) = api.memberships() {
                    let _ = events.send(Event::Memberships(members));
                }
            }
        }
    }
    if let Some(flag) = socket_stop.take() { flag.store(true, Ordering::Relaxed); }
    if let Some(flag) = asset_stop.take() { flag.store(true, Ordering::Relaxed); }
}

#[cfg(test)]
mod history_window_tests {
    use super::*;

    fn fixture(index: usize) -> Post {
        serde_json::from_value(serde_json::json!({
            "id": format!("post{index:04}"),
            "user_id": "u",
            "channel_id": "c",
            "create_at": index as i64 * 1000,
            "message": "test"
        })).unwrap()
    }

    #[test]
    fn reading_older_messages_preserves_oldest_and_bounded_memory() {
        let previous: Vec<Post> = (200..560).map(fixture).collect();
        let earlier: Vec<Post> = (100..200).map(fixture).collect();
        let merged = merge_older_history(earlier, &previous);
        assert_eq!(merged.len(), 360);
        assert_eq!(merged.first().unwrap().id, "post0100");
        assert_eq!(merged.last().unwrap().id, "post0459");
        assert!(merged.windows(2).all(|w| w[0].create_at <= w[1].create_at));
    }

    #[test]
    fn older_window_deduplicates_pages() {
        let last = vec![fixture(3), fixture(4)];
        let result = merge_older_history(vec![fixture(1), fixture(3)], &last);
        assert_eq!(result.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["post0001","post0003","post0004"]);
    }
}
