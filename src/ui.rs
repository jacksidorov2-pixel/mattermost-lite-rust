use std::{collections::{HashMap, HashSet}, time::{Duration, Instant},
    path::PathBuf, sync::{Arc, atomic::{AtomicBool, Ordering}}};
use chrono::{DateTime, Local, Utc, NaiveDate, NaiveTime, TimeZone};
use eframe::egui::{self, Color32, RichText};
use crate::post_priority::{ComposePriority, PriorityLevel};
use crate::theme_parity::{self, Palette};
use crate::post_people::{self, PeopleKind, PeopleSnapshot};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use crate::{clipboard_image::{ClipboardCapture, CaptureResult, CapturedImage}, color_emoji::{self, ColoredEmojiCache}, ui_preferences::{self, UiPreferences}, system_tray::{SystemTray, TrayAction}, draft_store::{DraftStore, Response as DraftResponse}, font_support, local_preview::{self, LocalPreviewer}, native_icons::{self, Icon as UiIcon}, emoji_media::shortcode_candidates, inline_rich::Part, api::{Authentication, FOLLOWED_THREADS_PAGE_SIZE, FOLLOWED_THREADS_MAX_PAGES}, model::{Channel, ChannelMember, Post, PostReaction, Team, User, SidebarCategory, FollowedThread, CustomEmoji, ChannelBookmark, ScheduledPost, FileInfo}, worker::{Command, Event, Worker}};

// Palette derived from an end-user screenshot of the original dark desktop client.
const TOP: Color32 = Color32::from_rgb(41, 62, 73);
const BLUE: Color32 = Color32::from_rgb(26, 45, 57);
const NAV: Color32 = Color32::from_rgb(31, 53, 65);
const RAIL: Color32 = Color32::from_rgb(26, 47, 57);
const ACTIVE: Color32 = Color32::from_rgb(174, 79, 39);
const SURFACE: Color32 = Color32::from_rgb(28, 51, 63);
const BORDER: Color32 = Color32::from_rgb(59, 82, 94);
const MUTED: Color32 = Color32::from_rgb(144, 166, 175);
const WHITE: Color32 = Color32::from_rgb(223, 232, 235);

struct EmojiAnimation {
    frames: Vec<(egui::TextureHandle, u64)>,
    start: Instant,
}
impl EmojiAnimation {
    fn current(&self) -> Option<(&egui::TextureHandle, Duration)> {
        let period: u64 = self.frames.iter().map(|(_, ms)| ms).sum();
        if period == 0 { return None; }
        let mut t = (self.start.elapsed().as_millis() as u64) % period;
        for (texture, delay) in &self.frames {
            if t < *delay { return Some((texture, Duration::from_millis(delay - t))); }
            t -= *delay;
        }
        self.frames.last().map(|(texture, _)| (texture, Duration::from_millis(100)))
    }
}

struct UploadView {
    id: u64,
    context: String,
    bytes: u64,
    total: u64,
    publishing: bool,
    cancelling: bool,
    cancel: Arc<AtomicBool>,
}

struct PostPeopleViewer {
    request_id: u64,
    snapshot: PeopleSnapshot,
    names: HashMap<String, String>,
    loading: bool,
    error: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BroadcastConfirmation {
    channel_id: String,
    root_id: String,
    text: String,
    mentions: Vec<&'static str>,
    thread: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SidebarDragChannel {
    team_id: String,
    category_id: String,
    channel_id: String,
}

/// Return a new insertion index only when the drop would change the order.
/// The target index is from the original list, before removal of the source.
fn sidebar_drop_index(from: usize, target: usize, before: bool) -> Option<usize> {
    if from == target { return None; }
    let target_after_removal = target - usize::from(from < target);
    let insert_at = target_after_removal + usize::from(!before);
    (insert_at != from).then_some(insert_at)
}


/// Mattermost stores the sort mode on the category, while channel_ids are
/// the persisted manual order. Alpha/recent need native client-side rendering.
fn sidebar_sort_mode(category: &SidebarCategory) -> &str {
    if category.sorting.is_empty() {
        match category.kind.as_str() {
            "channels" => "alpha",
            "direct_messages" => "recent",
            _ => "manual",
        }
    } else { &category.sorting }
}

fn sidebar_display_ids(category: &SidebarCategory, channels: &[Channel],
    users: &HashMap<String, String>, my_id: &str) -> Vec<String> {
    let mut ids = category.channel_ids.clone();
    if !matches!(sidebar_sort_mode(category), "alpha" | "recent") { return ids; }
    let by_id: HashMap<&str, &Channel> = channels.iter()
        .map(|channel| (channel.id.as_str(), channel)).collect();
    if sidebar_sort_mode(category) == "alpha" {
        ids.sort_by(|a, b| {
            let name = |id: &String| by_id.get(id.as_str())
                .map(|ch| ch.label(users, my_id).to_lowercase())
                .unwrap_or_else(|| id.to_lowercase());
            name(a).cmp(&name(b)).then_with(|| a.cmp(b))
        });
    } else {
        // Stable sorting preserves the stored order for equal timestamps.
        ids.sort_by_key(|id| std::cmp::Reverse(by_id.get(id.as_str())
            .map(|ch| ch.last_post_at).unwrap_or(0)));
    }
    ids
}


pub struct LiteApp {
    worker: Worker,
    zoom_factor: f32, font_status: String,
    last_preferences: UiPreferences, last_preferences_scan: Instant,
    theme_mode: String, theme_palette: Palette,
    server_theme_preferences: Vec<crate::model::Preference>,
    server: String, login: String, password: String, otp: String, token: String,
    token_mode: bool, mfa_phase: bool, connecting: bool, connected: bool,
    me: String, my_id: String, my_handle: String,
    teams: Vec<Team>, team_id: String,
    sidebar_team: String, sidebar_categories: Vec<SidebarCategory>,
    category_collapsed: HashMap<String, bool>,
    category_edit_open: bool, category_edit_team: String,
    category_edit_id: String, category_title_input: String,
    category_edit_busy: bool,
    category_delete_confirm: Option<(String, String, String)>,
    channels: Vec<Channel>, users: HashMap<String, String>,
    membership: HashMap<String, ChannelMember>, favorites: HashSet<String>,
    saved_ids: HashSet<String>, saved_view: bool, pinned_view: bool,
    directory_open: bool, directory_query: String, directory: Vec<Channel>,
    directory_team: String,
    create_open: bool, new_channel_slug: String, new_channel_title: String, new_channel_private: bool,
    members_open: bool, member_users: Vec<User>, invite_query: String, invite_users: Vec<User>,
    profile: Option<(User, String)>,
    my_status: String, leave_confirm: bool,
    remove_member_confirm: Option<(String, String)>,
    custom_open: bool, custom_text: String, custom_emoji: String,
    custom_duration: String, custom_label: String,
    followed_open: bool, followed_team: String, followed_threads: Vec<FollowedThread>,
    followed_roots: HashSet<String>,
    followed_page: usize, followed_total: i64, followed_has_more: bool,
    followed_loading: bool, followed_unread_only: bool,
    settings_open: bool, settings_id: String, settings_title: String,
    settings_purpose: String, settings_header: String, settings_kind: String,
    settings_desktop: String, settings_email: String,
    settings_push: String, settings_ignore_mentions: String,
    bookmarks: Vec<ChannelBookmark>, bookmarks_channel: String,
    bookmarks_open: bool, bookmarks_error: String,
    bookmark_name: String, bookmark_link: String,
    bookmark_edit_id: Option<String>, bookmark_delete_confirm: Option<(String, String)>,
    mention_users: Vec<User>, mention_query: String,
    mention_active: bool, mention_context: String,
    new_dm: bool, dm_query: String, dm_users: Vec<User>, dm_selected: HashSet<String>,
    channel_id: String, posts: Vec<Post>,
    history_loading: bool, history_exhausted: bool, history_browsing: bool,
    history_anchor_pending: Option<String>, history_anchor: Option<String>,
    history_scroll_latest: bool,
    new_messages_marker: Option<(String, i64)>,
    unread_scroll_pending: bool,
    recent_posts: HashMap<String, Vec<Post>>, dm_sidebar_limit: usize,
    nav_back: Vec<String>, nav_forward: Vec<String>, nav_skip_record: bool,
    thread_id: String, thread_posts: Vec<Post>,
    jump_target: Option<String>, jump_mode: bool,
    channel_filter: String, search_text: String,
    quick_switch_open: bool, quick_switch_query: String, quick_switch_selected: usize,
    search_open: bool, search_loading: bool, search_posts: Vec<Post>,
    search_filters_open: bool, search_only_me: bool, search_only_channel: bool,
    search_has_files: bool, active_search_query: String,
    search_mode_files: bool, search_result_files: bool, search_extension: String,
    file_search_hits: Vec<crate::model::FileSearchHit>, search_request_id: u64,
    search_result_scope: String, search_result_error: String, active_search_text: String,
    search_from_user: String, search_in_channel: String,
    search_after_date: String, search_before_date: String, search_on_date: String,
    search_filter_error: String,
    unread_only: bool, sections: [bool;3],
    draft: String, thread_draft: String, drafts: HashMap<String, String>,
    thread_drafts: HashMap<String, String>,
    pending_attachments: HashMap<String, Vec<PathBuf>>,
    clipboard_capture: ClipboardCapture,
    clipboard_pending: bool, clipboard_epoch: u64,
    clipboard_owned: HashMap<PathBuf, CapturedImage>,
    local_previewer: LocalPreviewer,
    local_preview_textures: HashMap<PathBuf, egui::TextureHandle>,
    local_preview_requested: HashSet<PathBuf>,
    local_preview_failed: HashSet<PathBuf>,
    draft_store: DraftStore,
    draft_scope: String, draft_restoring: bool, draft_ready: bool,
    last_draft_scan: Instant, last_draft_snapshot: HashMap<String, String>,
    draft_browser_open: bool, draft_delete_confirm: bool,
    shortcuts_open: bool,
    schedule_compose_open: bool, schedule_list_open: bool,
    schedule_channel: String, schedule_root: String, schedule_message: String,
    schedule_date: String, schedule_time: String, schedule_error: String,
    schedule_creating: bool, schedule_edit_post: Option<ScheduledPost>,
    scheduled_team: String, scheduled_loading: bool,
    scheduled_posts: Vec<ScheduledPost>, scheduled_delete_confirm: Option<(String, String)>,
    reminder_post_id: String, reminder_date: String, reminder_time: String,
    reminder_busy: bool, reminder_error: String,
    forward_source_id: String, forward_source_channel: String,
    forward_source_team: String, forward_excerpt: String,
    forward_target_id: String, forward_filter: String,
    forward_comment: String, forward_busy: bool, forward_error: String,
    forward_confirmed: bool,
    forward_selection: Option<crate::message_forward::ForwardSelection>,
    sending: bool, sending_thread: bool,
    broadcast_pending: Option<BroadcastConfirmation>,
    broadcast_approved: Option<BroadcastConfirmation>,
    composer_expanded: [bool; 2],
    compose_priority: ComposePriority, priority_channel: String,
    ack_pending: HashSet<String>,
    people_request_id: u64, post_people_viewer: Option<PostPeopleViewer>,
    slash_catalog_team: String,
    slash_catalog: Vec<crate::slash_commands::SlashCommand>,
    slash_ephemeral: Option<(String, String, String)>,
    next_transfer_id: u64, active_upload: Option<UploadView>,
    editing_id: String, editing_text: String, delete_id: String,
    editing_focus_pending: bool, enter_to_send: bool,
    compose_preview: bool, thread_preview: bool, editing_preview: bool,
    notice: String, displayed_notice: String, notice_at: Instant, dark: bool,
    user_settings_open: bool, user_settings_tab: usize,
    account_user: Option<crate::model::User>,
    account_loading: bool, account_saving: bool,
    account_error: String, account_notice: String,
    account_desktop: String, account_email: String, account_push: String,
    account_nickname: String, account_position: String,
    compact_messages: bool, compact_post_actions: bool,
    collapse_long_messages: bool, expanded_posts: crate::long_posts::ExpandedPosts,
    hovered_post_id: [String; 2],
    // Open menu belongs to an exact channel + panel/thread + post.
    open_post_menu: Option<(String, String, String, crate::message_actions::PopupKind)>,
    show_image_previews: bool,
    show_system_messages: bool, show_avatars: bool, clock_24h: bool,
    avatars: HashMap<String, egui::TextureHandle>,
    previews: HashMap<String, egui::TextureHandle>,
    image_view_id: String, image_view_zoom: f32, image_view_loading: bool,
    image_view_scope: Option<(String, String)>,
    image_view_texture: Option<(String, egui::TextureHandle)>, image_view_failed: bool,
    avatar_requests: HashSet<String>,
    avatar_failures: HashMap<String, Instant>,
    preview_requests: HashSet<String>,
    preview_failures: HashMap<String, Instant>,
    file_infos: HashMap<String, FileInfo>,
    file_requests: HashSet<String>,
    missing_files: HashMap<String, Instant>,
    markdown_cache: CommonMarkCache,
    color_emojis: ColoredEmojiCache,
    notifications_enabled: bool,
    notifications_show_previews: bool,
    notifications_sound: bool,
    notifications_badge: bool,
    notification_identity_ready: bool,
    notification_service: crate::notifications::Service,
    notification_recent: crate::notifications::Recent,
    notification_policy: (bool, bool, bool),
    tray: Option<SystemTray>,
    tray_attempted: bool,
    tray_hidden: bool,
    close_to_tray: bool,
    start_hidden: bool,
    start_in_tray: bool,
    autostart_enabled: bool,
    tray_activation: usize,
    tray_quitting: bool,
    last_alert: Option<crate::notifications::Target>,
    user_statuses: HashMap<String, String>,
    custom_statuses: HashMap<String, crate::model::CustomStatus>,
    last_presence_refresh: Instant,
    typing_users: HashMap<String, (String, String, Instant)>,
    last_typing_sent: Instant, last_typing_context: String,
    send_typing_enabled: bool,
    quick_reactions: crate::message_actions::QuickReactions,
    one_click_reactions: bool,
    reaction_input: String, emoji_picker_post: Option<String>,
    emoji_query: String, emoji_results: Vec<CustomEmoji>,
    picker_items: Vec<CustomEmoji>, picker_page: usize, picker_loading: bool,
    picker_done: bool, picker_error: Option<String>,
    emoji_tab: usize, emoji_category: usize, 
    custom_gallery_open: bool, custom_emoji_page: usize,
    custom_emojis: Vec<CustomEmoji>, emoji_creators: HashMap<String, String>,
    emoji_images: HashMap<String, egui::TextureHandle>, emoji_image_requested: HashSet<String>,
    emoji_image_failed: HashMap<String, Instant>,
    emoji_animations: HashMap<String, EmojiAnimation>,
    inline_emoji: HashMap<String, String>, inline_emoji_requested: HashSet<String>,
    inline_emoji_failed: HashMap<String, Instant>,
    emoji_upload_name: String, emoji_delete_confirm: Option<(String, String)>,
    branding_started: bool,
    branding_rx: Option<std::sync::mpsc::Receiver<(bool, Vec<u8>)>>,
    branding_robot: Option<egui::TextureHandle>,
    branding_logo: Option<egui::TextureHandle>,
}

impl Default for LiteApp {
    fn default() -> Self {
        let preferences = ui_preferences::load();
        let mut app = Self {
            worker: Worker::start(),
            zoom_factor: preferences.zoom_factor, font_status: String::new(),
            last_preferences: preferences.clone(),
            theme_mode: preferences.theme_mode.clone(),
            theme_palette: theme_parity::choose(&preferences.theme_mode, &[], "", preferences.dark),
            server_theme_preferences: Vec::new(),
            last_preferences_scan: Instant::now() - Duration::from_secs(5),
            server: String::new(), login: String::new(), password: String::new(),
            otp: String::new(), token: String::new(), token_mode: false,
            mfa_phase: false, connecting: false, connected: false, me: String::new(), my_id: String::new(),
            my_handle: String::new(),
            teams: vec![], team_id: String::new(),
            sidebar_team: String::new(), sidebar_categories: vec![],
            category_collapsed: HashMap::new(),
            category_edit_open: false, category_edit_team: String::new(),
            category_edit_id: String::new(), category_title_input: String::new(),
            category_edit_busy: false, category_delete_confirm: None,
            channels: vec![],
            users: HashMap::new(), membership: HashMap::new(), favorites: HashSet::new(),
            saved_ids: HashSet::new(), saved_view: false, pinned_view: false,
            directory_open: false, directory_query: String::new(), directory: vec![],
            directory_team: String::new(),
            create_open: false, new_channel_slug: String::new(),
            new_channel_title: String::new(), new_channel_private: false,
            members_open: false, member_users: vec![],
            invite_query: String::new(), invite_users: vec![], profile: None,
            my_status: "online".into(), leave_confirm: false,
            remove_member_confirm: None,
            custom_open: false, custom_text: String::new(),
            custom_emoji: "speech_balloon".into(), custom_duration: "today".into(),
            custom_label: String::new(),
            followed_open: false, followed_team: String::new(),
            followed_threads: vec![], followed_roots: HashSet::new(),
            followed_page: 0, followed_total: 0, followed_has_more: false,
            followed_loading: false, followed_unread_only: false,
            settings_open: false, settings_id: String::new(),
            settings_title: String::new(), settings_purpose: String::new(),
            settings_header: String::new(), settings_kind: String::new(),
            settings_desktop: "default".into(),
            settings_email: "default".into(),
            settings_push: "default".into(),
            settings_ignore_mentions: "default".into(),
            bookmarks: vec![], bookmarks_channel: String::new(),
            bookmarks_open: false, bookmarks_error: String::new(),
            bookmark_name: String::new(), bookmark_link: String::new(),
            bookmark_edit_id: None, bookmark_delete_confirm: None,
            mention_users: vec![], mention_query: String::new(),
            mention_active: false, mention_context: String::new(),
            new_dm: false, dm_query: String::new(), dm_users: vec![],
            dm_selected: HashSet::new(),
            channel_id: String::new(), posts: vec![],
            history_loading: false, history_exhausted: false, history_browsing: false,
            history_anchor_pending: None, history_anchor: None,
            history_scroll_latest: false,
            new_messages_marker: None, unread_scroll_pending: false,
            recent_posts: HashMap::new(), dm_sidebar_limit: preferences.dm_limit,
            nav_back: Vec::new(), nav_forward: Vec::new(), nav_skip_record: false,
            thread_id: String::new(), thread_posts: vec![],
            jump_target: None, jump_mode: false,
            channel_filter: String::new(), search_text: String::new(),
            quick_switch_open: false, quick_switch_query: String::new(), quick_switch_selected: 0,
            search_open: false, search_loading: false, search_posts: vec![],
            search_filters_open: false, search_only_me: false, search_only_channel: false,
            search_has_files: false, active_search_query: String::new(),
            search_mode_files: false, search_result_files: false, search_extension: String::new(),
            file_search_hits: Vec::new(), search_request_id: 0,
            search_result_scope: String::new(), search_result_error: String::new(),
            active_search_text: String::new(),
            search_from_user: String::new(), search_in_channel: String::new(),
            search_after_date: String::new(), search_before_date: String::new(),
            search_on_date: String::new(), search_filter_error: String::new(),
            unread_only: false, sections: [true, true, true],
            draft: String::new(), thread_draft: String::new(), drafts: HashMap::new(),
            thread_drafts: HashMap::new(), pending_attachments: HashMap::new(),
            clipboard_capture: ClipboardCapture::start(),
            clipboard_pending: false, clipboard_epoch: 0,
            clipboard_owned: HashMap::new(),
            local_previewer: LocalPreviewer::start(),
            local_preview_textures: HashMap::new(),
            local_preview_requested: HashSet::new(),
            local_preview_failed: HashSet::new(),
            draft_store: DraftStore::start(),
            draft_scope: String::new(), draft_restoring: false, draft_ready: false,
            last_draft_scan: Instant::now() - Duration::from_secs(5),
            last_draft_snapshot: HashMap::new(), draft_browser_open: false,
            draft_delete_confirm: false, shortcuts_open: false,
            schedule_compose_open: false, schedule_list_open: false,
            schedule_channel: String::new(), schedule_root: String::new(),
            schedule_message: String::new(), schedule_date: String::new(),
            schedule_time: String::new(), schedule_error: String::new(),
            schedule_creating: false, schedule_edit_post: None,
            scheduled_team: String::new(),
            scheduled_loading: false, scheduled_posts: Vec::new(),
            scheduled_delete_confirm: None,
            reminder_post_id: String::new(), reminder_date: String::new(),
            reminder_time: String::new(), reminder_busy: false,
            reminder_error: String::new(),
            forward_source_id: String::new(), forward_source_channel: String::new(),
            forward_source_team: String::new(), forward_excerpt: String::new(),
            forward_target_id: String::new(), forward_filter: String::new(),
            forward_comment: String::new(), forward_busy: false, forward_error: String::new(),
            forward_confirmed: false, forward_selection: None,
            sending: false, sending_thread: false,
            broadcast_pending: None, broadcast_approved: None,
            composer_expanded: [false; 2],
            compose_priority: ComposePriority::default(), priority_channel: String::new(),
            ack_pending: HashSet::new(),
            people_request_id: 0, post_people_viewer: None,
            slash_catalog_team: String::new(), slash_catalog: Vec::new(),
            slash_ephemeral: None,
            next_transfer_id: 0, active_upload: None,
            editing_id: String::new(), editing_text: String::new(), delete_id: String::new(),
            editing_focus_pending: false, enter_to_send: preferences.enter_to_send,
            compose_preview: false, thread_preview: false, editing_preview: false,
            notice: String::new(), displayed_notice: String::new(),
            notice_at: Instant::now(), dark: preferences.dark,
            user_settings_open: false, user_settings_tab: 0,
            account_user: None, account_loading: false,
            account_saving: false, account_error: String::new(), account_notice: String::new(),
            account_desktop: "all".into(), account_email: "true".into(),
            account_push: "mention".into(),
            account_nickname: String::new(), account_position: String::new(),
            compact_messages: preferences.compact_messages,
            compact_post_actions: preferences.compact_post_actions,
            collapse_long_messages: preferences.collapse_long_messages,
            expanded_posts: crate::long_posts::ExpandedPosts::default(),
            hovered_post_id: Default::default(),
            open_post_menu: None,
            show_image_previews: preferences.show_image_previews,
            show_system_messages: preferences.show_system_messages,
            show_avatars: preferences.show_avatars,
            clock_24h: preferences.clock_24h,
            avatars: HashMap::new(), previews: HashMap::new(),
            image_view_id: String::new(), image_view_zoom: 1.0, image_view_loading: false,
            image_view_scope: None,
            image_view_texture: None, image_view_failed: false,
            avatar_requests: HashSet::new(), avatar_failures: HashMap::new(),
            preview_requests: HashSet::new(), preview_failures: HashMap::new(),
            file_infos: HashMap::new(), file_requests: HashSet::new(),
            missing_files: HashMap::new(),
            markdown_cache: CommonMarkCache::default(),
            color_emojis: ColoredEmojiCache::default(),
            notifications_enabled: preferences.notifications_enabled,
            notifications_show_previews: preferences.notifications_show_previews,
            notifications_sound: preferences.notifications_sound,
            notifications_badge: preferences.notifications_badge,
            notification_identity_ready: false,
            notification_service: crate::notifications::Service::start(),
            notification_recent: Default::default(),
            notification_policy: (preferences.notifications_enabled,
                preferences.notifications_show_previews, false),
            tray: None, tray_attempted: false, tray_hidden: false,
            close_to_tray: preferences.close_to_tray, start_hidden: false,
            start_in_tray: preferences.start_in_tray,
            autostart_enabled: crate::windows_identity::autostart_enabled(),
            tray_activation: 0, tray_quitting: false,
            last_alert: None,
            user_statuses: HashMap::new(), custom_statuses: HashMap::new(),
            last_presence_refresh: Instant::now() - Duration::from_secs(120),
            typing_users: HashMap::new(),
            last_typing_sent: Instant::now() - Duration::from_secs(30),
            last_typing_context: String::new(),
            send_typing_enabled: preferences.send_typing_enabled,
            quick_reactions: Default::default(),
            one_click_reactions: preferences.one_click_reactions,
            reaction_input: String::new(), emoji_picker_post: None,
            emoji_query: String::new(), emoji_results: vec![],
            picker_items: Vec::new(), picker_page: 0, picker_loading: false, picker_done: false, picker_error: None,
            emoji_tab: 0, emoji_category: 0, 
            custom_gallery_open: false, custom_emoji_page: 0,
            custom_emojis: vec![], emoji_creators: HashMap::new(),
            emoji_images: HashMap::new(), emoji_image_requested: HashSet::new(),
            emoji_image_failed: HashMap::new(), emoji_animations: HashMap::new(),
            inline_emoji: HashMap::new(), inline_emoji_requested: HashSet::new(),
            inline_emoji_failed: HashMap::new(),
            emoji_upload_name: String::new(), emoji_delete_confirm: None,
            branding_started: false, branding_rx: None,
            branding_robot: None, branding_logo: None,
        };
        if let Ok(Some(session)) = crate::session_store::load() {
            app.server = session.server.clone();
            app.connecting = true;
            app.command(Command::Connect {
                server: session.server,
                auth: Authentication::Token(session.token),
            });
        }
        app
    }
}

fn toast_excerpt(message: &str) -> String {
    let line = message.split_whitespace().take(55)
        .collect::<Vec<_>>().join(" ");
    let excerpt = line.chars().take(180).collect::<String>();
    if excerpt.is_empty() { "Новое сообщение (без текста или с вложением)".into() }
    else { excerpt }
}

enum Action {
    Thread(String), React(String), Edit(String, String), Save(String),
    CancelEdit, Delete(String), ConfirmDelete(String), CancelDelete,
    Channel(String), File(String), OpenImage(String), ReactEmoji(String, String), EmojiPicker(String),
    Quote(String, bool),
    QuoteInThread { root_id: String, message: String },
    Saved(String, bool), Pin(String, bool), MarkUnread(String), Remind(String),
    Ack(String, bool),
    ShowPostPeople(PeopleSnapshot),
    Forward { post_id: String, source_channel: String, preview: String,
        selection: crate::message_forward::ForwardSelection },
    Profile(String),
    Jump(String, String),
    JumpThread { channel_id: String, root_id: String, post_id: String },
}

fn next_zoom(current: f32, change: i32) -> f32 {
    (((current + change as f32 * 0.1).clamp(0.8, 1.6)) * 10.0).round() / 10.0
}

fn readable_reaction(name: &str, ctx: &egui::Context) -> String {
    let raw = emoji_symbol(name);
    if raw.starts_with(':') || font_support::emoji_supported(ctx, &raw) {
        raw
    } else {
        format!(":{name}:")
    }
}

fn adjacent_index(len: usize, current: Option<usize>, reverse: bool) -> Option<usize> {
    if len == 0 { return None; }
    Some(match current {
        None if reverse => len - 1,
        None => 0,
        Some(0) if reverse => len - 1,
        Some(index) if reverse => index - 1,
        Some(index) => (index + 1) % len,
    })
}

fn next_unread_id(order: &[String], current: &str,
    unread: &HashSet<String>, reverse: bool) -> Option<String> {
    if order.is_empty() { return None; }
    let len = order.len();
    let start = order.iter().position(|id| id == current)
        .unwrap_or(if reverse { 0 } else { len - 1 });
    for step in 1..=len {
        let index = if reverse { (start + len - (step % len)) % len }
            else { (start + step) % len };
        if order[index] != current && unread.contains(&order[index]) {
            return Some(order[index].clone());
        }
    }
    None
}

/// Paths are per-context and contain no file data or credentials.
fn attachment_context(channel_id: &str, root_id: Option<&str>) -> String {
    match root_id.filter(|root| !root.is_empty()) {
        Some(root) => format!("t:{channel_id}:{root}"),
        None => format!("c:{channel_id}"),
    }
}

fn attachment_display_size(bytes: u64) -> String {
    if bytes >= 1_048_576 { format!("{:.1} МБ", bytes as f64 / 1_048_576.0) }
    else if bytes >= 1_024 { format!("{:.1} КБ", bytes as f64 / 1_024.0) }
    else { format!("{bytes} Б") }
}

/// Keep recent DMs; unread, pinned and selected conversations remain visible.
fn visible_dm_ids(channels: &[Channel], favorites: &HashSet<String>,
    assigned: &HashSet<String>, unread: &HashSet<String>,
    selected: &str, max_recent: usize, now_ms: i64)
    -> HashSet<String> {
    let mut dms: Vec<&Channel> = channels.iter()
        .filter(|ch| matches!(ch.kind.as_str(), "D" | "G"))
        .collect();
    dms.sort_by(|a, b| b.last_post_at.cmp(&a.last_post_at));
    let cutoff = now_ms.saturating_sub(30 * 86_400_000);
    let mut visible = HashSet::new();
    for ch in &dms {
        if favorites.contains(&ch.id) || assigned.contains(&ch.id)
            || unread.contains(&ch.id) || ch.id == selected {
            visible.insert(ch.id.clone());
        }
    }
    let mut count = 0;
    for ch in dms {
        if count >= max_recent { break; }
        // Assigned/favorite/unread/current chats are always shown, but do not
        // consume slots from the configured number of *recent* conversations.
        if visible.contains(&ch.id) { continue; }
        if ch.last_post_at >= cutoff || ch.last_post_at == 0 {
            visible.insert(ch.id.clone());
            count += 1;
        }
    }
    visible
}

fn remember_channel(history: &mut Vec<String>, channel: &str) {
    if channel.is_empty() || history.last().is_some_and(|id| id == channel) {
        return;
    }
    history.push(channel.to_owned());
    if history.len() > 32 { history.remove(0); }
}

fn initials(text: &str) -> String {
    text.trim_start_matches('@').trim().chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".to_owned())
}

/// Parse a user-entered local wall-clock time. Reject DST gaps and ambiguous hours
/// instead of silently scheduling on the wrong side of a clock change.
fn parse_schedule_local(date: &str, clock: &str, now_ms: i64) -> Result<i64, &'static str> {
    let day = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d")
        .map_err(|_| "Дата должна быть в формате ГГГГ-ММ-ДД")?;
    let time = NaiveTime::parse_from_str(clock.trim(), "%H:%M")
        .map_err(|_| "Время должно быть в формате ЧЧ:ММ")?;
    let local = Local.from_local_datetime(&day.and_time(time)).single()
        .ok_or("Неоднозначное или несуществующее местное время: выбери другой час")?;
    let at = local.timestamp_millis();
    if at < now_ms + 60_000 || at > now_ms + 365_i64 * 86_400_000 {
        return Err("Укажи время минимум через минуту и не более чем через год");
    }
    Ok(at)
}

fn time_label(timestamp: i64) -> String {
    format_time(timestamp, true)
}

fn format_time(timestamp: i64, use_24h: bool) -> String {
    DateTime::<Utc>::from_timestamp_millis(timestamp)
        .map(|date| date.with_timezone(&Local)
            .format(if use_24h { "%H:%M" } else { "%I:%M %p" }).to_string())
        .unwrap_or_default()
}

fn is_visible(ch: &Channel, team: &str, search: &str, unread_only: bool,
              unread: bool, users: &HashMap<String,String>, me: &str) -> bool {
    (team.is_empty() || ch.team_id == team || ch.kind == "D" || ch.kind == "G")
        && (search.is_empty() || ch.label(users, me).to_lowercase().contains(search))
        && (!unread_only || unread)
}

fn texture_from_bytes(ctx: &egui::Context, bytes: &[u8], max_px: u32, name: &str)
    -> Option<egui::TextureHandle> {
    // Prevent unusually large image dimensions from causing high allocations.
    let dimensions = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format().ok()?.into_dimensions().ok()?;
    if dimensions.0 > 4096 || dimensions.1 > 4096 { return None; }
    let decoded = image::load_from_memory(bytes).ok()?;
    let scaled = decoded.thumbnail(max_px, max_px).to_rgba8();
    let size = [scaled.width() as usize, scaled.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, scaled.as_raw());
    Some(ctx.load_texture(name, color, egui::TextureOptions::LINEAR))
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditorShortcut { Format(&'static str), Preview }

fn editor_binding(key: egui::Key, modifiers: egui::Modifiers) -> Option<EditorShortcut> {
    use egui::{Key, Modifiers};
    use EditorShortcut::{Format, Preview};
    let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
    let shift_alt = Modifiers::SHIFT | Modifiers::ALT;
    [
        (Modifiers::COMMAND, Key::B, Format("**жирный текст**")),
        (Modifiers::COMMAND, Key::I, Format("*курсив*")),
        (ctrl_alt, Key::K, Format("[ссылка](https://)")),
        (ctrl_alt, Key::C, Format("`код`")),
        (ctrl_alt, Key::P, Preview),
        (shift_alt, Key::X, Format("~~текст~~")),
        (shift_alt, Key::Num7, Format("\n1. пункт списка")),
        (shift_alt, Key::Num8, Format("\n- пункт списка")),
        (shift_alt, Key::Num9, Format("\n> цитата")),
    ].into_iter().find_map(|(required, bound, action)|
        (key == bound && modifiers.matches_exact(required)).then_some(action))
}

/// Dock below the history while laying the input, wrapped controls and Send top-to-bottom.
fn composer_dock(ui: &mut egui::Ui, thread: bool, contents: impl FnOnce(&mut egui::Ui)) {
    let limit = (ui.available_height() * 0.6).max(1.0);
    let dock_id = if thread { "thread_composer_dock" } else { "channel_composer_dock" };
    egui::TopBottomPanel::bottom(dock_id)
        .frame(egui::Frame::NONE).show_separator_line(false)
        .default_height(150.0).min_height(0.0).show_inside(ui, |ui| {
            // Measure up to the limit even when the previous frame had fewer rows.
            ui.set_max_height(limit);
            egui::ScrollArea::vertical().id_salt(dock_id).max_height(limit)
                .min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, contents);
        });
}

fn send_button(ui: &mut egui::Ui, enabled: bool, fill: Color32, enter_sends: bool) -> egui::Response {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(egui::vec2(width, 29.0),
        egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_enabled(enabled, egui::Button::new("Отправить")
                .min_size(egui::vec2(width.min(112.0), 29.0)).fill(fill))
                .on_hover_text(if enter_sends { "Отправить сообщение (Enter или Ctrl+Enter)" }
                    else { "Отправить сообщение (Ctrl+Enter)" })
        }).inner
}

fn editor_shortcut(ui: &egui::Ui, id: egui::Id) -> Option<EditorShortcut> {
    if !ui.memory(|memory| memory.has_focus(id)) { return None; }
    ui.input_mut(|input| {
        let mut action = None;
        let typing = input.events.iter().any(|e| matches!(e, egui::Event::Text(text) if !text.is_empty()));
        input.events.retain(|event| {
            if let egui::Event::Key { key, physical_key, pressed: true, modifiers, repeat, .. } = event {
                // Preserve printable AltGr input on international Windows layouts.
                if typing && modifiers.ctrl && modifiers.alt { return true; }
                let key = match physical_key {
                    Some(k @ (egui::Key::Num7 | egui::Key::Num8 | egui::Key::Num9))
                        if modifiers.alt && modifiers.shift => *k,
                    _ => *key,
                };
                if let Some(binding) = editor_binding(key, *modifiers) {
                    if !repeat { action = Some(binding); }
                    return false;
                }
            }
            true
        });
        action
    })
}

fn markdown_delimiter(snippet: &str) -> Option<&'static str> {
    match snippet {
        "**жирный текст**" => Some("**"),
        "*курсив*" => Some("*"),
        "~~текст~~" => Some("~~"),
        "`код`" => Some("`"),
        _ => None,
    }
}

/// Toggle Markdown around highlighted text using character offsets rather than bytes.
fn toggle_markdown_selection(draft: &mut String, range: &mut egui::text::CCursorRange,
    delimiter: &str) -> bool {
    let start = range.primary.index.min(range.secondary.index);
    let end = range.primary.index.max(range.secondary.index);
    let total = draft.chars().count();
    if start == end || end > total { return false; }
    let count = delimiter.chars().count();
    let offset = |text: &str, index: usize| -> usize {
        text.char_indices().nth(index).map(|(i, _)| i).unwrap_or(text.len())
    };
    let already_wrapped = start >= count && end + count <= total
        && draft.get(offset(draft, start - count)..offset(draft, start)) == Some(delimiter)
        && draft.get(offset(draft, end)..offset(draft, end + count)) == Some(delimiter);
    if already_wrapped {
        let suffix = offset(draft, end)..offset(draft, end + count);
        draft.replace_range(suffix, "");
        let prefix = offset(draft, start - count)..offset(draft, start);
        draft.replace_range(prefix, "");
        range.primary.index -= count;
        range.secondary.index -= count;
    } else {
        draft.insert_str(offset(draft, end), delimiter);
        draft.insert_str(offset(draft, start), delimiter);
        range.primary.index += count;
        range.secondary.index += count;
    }
    true
}


/// Insert the chosen Markdown formatting at the cursor instead of appending to
/// the end of the post. Character offsets keep Cyrillic text and emoji intact.
/// Selected text becomes the label/content of lists, quotes and hyperlinks.
fn insert_markdown_at_selection(draft: &mut String, start_char: usize, end_char: usize,
    snippet: &str) -> Option<std::ops::Range<usize>> {
    if start_char > end_char || end_char > draft.chars().count() { return None; }
    let byte = |n| draft.char_indices().nth(n).map_or(draft.len(), |(i, _)| i);
    let start = byte(start_char);
    let end = byte(end_char);
    let style = match snippet {
        "\n- пункт списка" => Some(LineStyle::Bullet),
        "\n1. пункт списка" => Some(LineStyle::Numbered),
        "\n> цитата" => Some(LineStyle::Quote),
        "### " => Some(LineStyle::Heading),
        _ => None,
    };
    if let Some(style) = style {
        return Some(format_line_selection(draft, start..end, style));
    }
    if snippet == "[ссылка](https://)" {
        let label = &draft[start..end];
        let replacement = format!("[{label}](https://)");
        let selection = if label.is_empty() {
            start_char + 1..start_char + 1
        } else {
            end_char + 3..end_char + 3 + "https://".len()
        };
        draft.replace_range(start..end, &replacement);
        return Some(selection);
    }
    if start == end {
        if let Some(marker) = markdown_delimiter(snippet) {
            let cursor = start_char + marker.len();
            draft.insert_str(start, &marker.repeat(2));
            return Some(cursor..cursor);
        }
    }
    let cursor = start_char + snippet.chars().count();
    draft.replace_range(start..end, snippet);
    Some(cursor..cursor)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LineStyle { Bullet, Numbered, Quote, Heading }

fn marker_len(line: &str, style: LineStyle) -> usize {
    match style {
        LineStyle::Bullet if line.starts_with("- ") || line.starts_with("* ") || line.starts_with("+ ") => 2,
        LineStyle::Quote if line.starts_with("> ") => 2,
        LineStyle::Heading if line.starts_with("### ") => 4,
        LineStyle::Numbered => {
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            if (1..=9).contains(&digits) && line[digits..].starts_with(". ") { digits + 2 } else { 0 }
        }
        _ => 0,
    }
}

/// The editor passes byte endpoints on character boundaries. Return egui character indices.
fn format_line_selection(draft: &mut String, selected: std::ops::Range<usize>,
    style: LineStyle) -> std::ops::Range<usize> {
    let first = draft[..selected.start].rfind('\n').map_or(0, |n| n + 1);
    let last = if !selected.is_empty() && draft[..selected.end].ends_with('\n') {
        selected.end - 1
    } else {
        draft[selected.end..].find('\n').map_or(draft.len(), |n| selected.end + n)
    };
    let block = &draft[first..last];
    let lines = || block.split('\n');
    let remove = lines().all(|line| marker_len(line.trim_start_matches([' ', '\t']), style) > 0);
    let mut replacement = String::new();
    let mut offset = first;
    let mut mapped = [selected.start, selected.end];
    for (index, line) in lines().enumerate() {
        if index > 0 { replacement.push('\n'); }
        let body = line.trim_start_matches([' ', '\t']);
        let indent = line.len() - body.len();
        let at = offset + indent;
        let old = match style {
            LineStyle::Quote | LineStyle::Heading => if remove { marker_len(body, style) } else { 0 },
            _ => marker_len(body, LineStyle::Bullet).max(marker_len(body, LineStyle::Numbered)),
        };
        let new = if remove { String::new() } else {
            match style {
                LineStyle::Bullet => "- ".into(),
                LineStyle::Numbered => format!("{}. ", index + 1),
                LineStyle::Heading => if marker_len(body, style) == 0 { "### ".into() } else { String::new() },
                LineStyle::Quote => if marker_len(body, style) == 0 { "> ".into() } else { String::new() },
            }
        };
        for (position, original) in mapped.iter_mut().zip([selected.start, selected.end]) {
            if original >= at {
                *position = *position - (original - at).min(old) + new.len();
            }
        }
        replacement.push_str(&line[..indent]);
        replacement.push_str(&new);
        replacement.push_str(&body[old..]);
        offset += line.len() + 1;
    }
    draft.replace_range(first..last, &replacement);
    draft[..mapped[0]].chars().count()..draft[..mapped[1]].chars().count()
}

/// Apply the same editing operation to the timeline, thread and edit-post fields.
fn format_editor_markdown(ctx: &egui::Context, id: egui::Id, draft: &mut String, snippet: &str) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let length = draft.chars().count();
    let mut range = state.cursor.char_range().filter(|r|
        r.primary.index <= length && r.secondary.index <= length)
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(length)));
    let a = range.primary.index;
    let b = range.secondary.index;
    let toggled = markdown_delimiter(snippet).is_some_and(|delimiter|
        toggle_markdown_selection(draft, &mut range, delimiter));
    if !toggled {
        if let Some(result) = insert_markdown_at_selection(draft, a.min(b), a.max(b), snippet) {
            range = CCursorRange::two(CCursor::new(result.start), CCursor::new(result.end));
        }
    }
    state.cursor.set_char_range(Some(range));
    state.store(ctx, id);
    ctx.memory_mut(|memory| memory.request_focus(id));
}

/// Compose-only picker targets cannot collide with Mattermost post IDs
/// (post IDs never contain the @ delimiter).
fn composer_emoji_target(channel_id: &str, thread_id: &str) -> String {
    format!("compose@{channel_id}@{thread_id}")
}

fn picker_target_thread(target: &str, current_channel: &str,
    current_thread: &str) -> Option<bool> {
    let rest = target.strip_prefix("compose@")?;
    let (channel, root) = rest.split_once('@')?;
    if channel.is_empty() || channel != current_channel ||
        (!root.is_empty() && root != current_thread) {
        return None;
    }
    Some(!root.is_empty())
}

fn emoji_search_term(query: &str) -> String {
    query.trim().trim_matches(':').to_ascii_lowercase()
}

fn picker_emoji_matches(emoji: &emojis::Emoji, category: Option<emojis::Group>, term: &str) -> bool {
    if emoji.shortcode().is_none() { return false; }
    if term.is_empty() { return category.is_none_or(|group| emoji.group() == group); }
    emoji.as_str() == term || emoji.shortcodes().any(|alias| alias.contains(term))
        || emoji.name().to_ascii_lowercase().contains(term)
}

fn emoji_for_message(name: &str) -> String {
    emojis::get_by_shortcode(name).map(|emoji| emoji.as_str().to_owned())
        .unwrap_or_else(|| format!(":{name}:"))
}

fn composer_editor_id(thread: bool) -> egui::Id {
    egui::Id::new(if thread { "thread_draft" } else { "channel_draft" })
}

/// A channel can override the user's default desktop notification level.
/// Local Windows toasts follow the same rule; the local master toggle and DND
/// are applied separately, without modifying Mattermost server preferences.
/// Minimal, user-shareable diagnostics without tokens, server URLs, user IDs,
/// file paths, message bodies, usernames or any account details. Never logged.
fn safe_diagnostic_report(connected: bool, channels: usize, channel_posts: usize,
    thread_posts: usize, preview_textures: usize, preview_inflight: usize,
    preview_failed: usize, history_loading: bool, history_browsing: bool) -> String {
    format!(concat!(
        "Mattermost Lite {}\n",
        "Session active: {}\n",
        "Channel count: {}\n",
        "Loaded channel posts: {}\n",
        "Loaded thread posts: {}\n",
        "Image previews cached: {}\n",
        "Image previews loading: {}\n",
        "Image preview retry cooldowns: {}\n",
        "History loading: {}\n",
        "Reading older history: {}\n",
        "No server address, user identity, post text, attachment paths or credentials."
    ),
        env!("CARGO_PKG_VERSION"), connected, channels, channel_posts,
        thread_posts, preview_textures, preview_inflight, preview_failed,
        history_loading, history_browsing)
}

fn may_notify(channel_mode: &str, account_mode: &str,
    mentioned: bool, direct: bool, dnd: bool) -> bool {
    if dnd { return false; }
    let mode = if matches!(channel_mode, "all" | "mention" | "none") {
        channel_mode
    } else { account_mode };
    match mode {
        "none" => false,
        "mention" => mentioned || direct,
        _ => true,
    }
}

fn highlighted_snippet(message: &str, query: &str) -> egui::text::LayoutJob {
    let snippet: String = message.chars().take(500).collect();
    let mut job = egui::text::LayoutJob::default();
    let plain = egui::TextFormat {
        color: WHITE, ..Default::default()
    };
    let marked = egui::TextFormat {
        color: WHITE,
        background: Color32::from_rgb(104, 86, 39),
        ..Default::default()
    };
    let term = query.split_whitespace()
        .find(|part| part.chars().count() >= 2 && !part.contains(':'))
        .unwrap_or("");
    if term.is_empty() {
        job.append(&snippet, 0.0, plain);
        return job;
    }
    let mut rest = snippet.as_str();
    while let Some(pos) = rest.find(term) {
        job.append(&rest[..pos], 0.0, plain.clone());
        job.append(term, 0.0, marked.clone());
        rest = &rest[pos + term.len()..];
    }
    job.append(rest, 0.0, plain);
    job
}

fn safe_bookmark_target(bookmark: &ChannelBookmark, server: &str) -> Option<String> {
    if bookmark.kind == "file" { return None; }
    let value = bookmark.link_url.trim();
    let url = if bookmark.kind == "board" && value.starts_with('/')
        && !value.starts_with("//") && !value.contains("://") {
        reqwest::Url::parse(server).ok()?.join(value).ok()?
    } else {
        reqwest::Url::parse(value).ok()?
    };
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none()
        || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    Some(url.to_string())
}

fn quote_message(input: &str) -> String {
    input.lines().take(40).map(|line| {
        format!("> {}", line.chars().take(240).collect::<String>())
    }).collect::<Vec<_>>().join("\n")
}

/// Append a bounded Markdown quote without overwriting any existing draft.
fn append_quoted_reply(draft: &mut String, message: &str) {
    if message.trim().is_empty() { return; }
    let quote = quote_message(message);
    if quote.is_empty() { return; }
    if !draft.is_empty() && !draft.ends_with('\n') { draft.push('\n'); }
    draft.push_str(&quote);
    draft.push_str("\n\n");
}

fn build_search_query(text: &str, from: Option<&str>, in_channel: Option<&str>, files: bool) -> String {
    let mut terms = vec![text.trim().to_owned()];
    let is_safe = |name: &str| !name.is_empty() && name.len() <= 64 &&
        name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.');
    if let Some(name) = from.filter(|v| is_safe(v)) {
        terms.push(format!("from:{name}"));
    }
    if let Some(name) = in_channel.filter(|v| is_safe(v)) {
        terms.push(format!("in:{name}"));
    }
    if files { terms.push("has:files".into()); }
    terms.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

fn should_request_older_history(offset: f32, wheel_y: f32,
    pointer_inside: bool, loading: bool, exhausted: bool) -> bool {
    pointer_inside && wheel_y > 0.0 && offset < 115.0 && !loading && !exhausted
}

fn active_mention(text: &str) -> Option<String> {
    // A single '@' must already show channel users; don't wait for a
    // second character. The prefix is read only from the last token.
    if text.chars().last().is_some_and(char::is_whitespace) { return None; }
    let word = text.rsplit(char::is_whitespace).next()?;
    let name = word.strip_prefix('@')?;
    if name.chars().count() <= 32
        && name.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '_' || c == '-') {
        Some(name.to_owned())
    } else {
        None
    }
}

/// Replace only the active mention token; do not truncate other draft text.
fn insert_mention(draft: &mut String, username: &str) -> bool {
    if username.is_empty() || username.chars().count() > 64
        || !username.chars().all(|c| c.is_ascii_alphanumeric()
            || c == '.' || c == '_' || c == '-') {
        return false;
    }
    if active_mention(draft).is_none() { return false; }
    if let Some(idx) = draft.rfind('@') {
        draft.replace_range(idx.., &format!("@{username} "));
        true
    } else { false }
}

fn emoji_symbol(name: &str) -> String {
    let fallback = match name {
        "thumbsup" | "+1" => Some("👍"),
        "thumbsdown" | "-1" => Some("👎"),
        "white_check_mark" => Some("✅"),
        "heart" => Some("❤️"),
        "tada" => Some("🎉"),
        _ => None,
    };
    fallback.or_else(|| emojis::get_by_shortcode(name).map(|item| item.as_str()))
        .map(str::to_owned).unwrap_or_else(|| format!(":{name}:"))
}

/// Display Unicode emoji shortcodes in the timeline, but preserve code spans
/// and unknown (including server-custom) names instead of corrupting content.
/// Make directly pasted emoji sequences readable when the active font cannot
/// draw them. Respect fenced and inline code, and preserve other Unicode text.
fn readable_literal_emojis(message: &str, mut supported: impl FnMut(&str) -> bool) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let mut output = String::with_capacity(message.len());
    let mut fenced = false;
    for line in message.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("~~~") || trimmed.starts_with("```") {
            fenced = !fenced;
            output.push_str(line);
            continue;
        }
        if fenced { output.push_str(line); continue; }
        let mut in_code = false;
        for grapheme in line.graphemes(true) {
            if grapheme == "`" { in_code = !in_code; }
            if !in_code {
                if let Some(emoji) = emojis::get(grapheme) {
                    if !supported(grapheme) {
                        if let Some(shortcode) = emoji.shortcode() {
                            output.push(':');
                            output.push_str(shortcode);
                            output.push(':');
                        } else {
                            output.push_str("[emoji]");
                        }
                        continue;
                    }
                }
            }
            output.push_str(grapheme);
        }
    }
    output
}

fn render_standard_emoji_shortcodes(message: &str) -> String {
    render_standard_emoji_shortcodes_with_fallback(message, |_| true)
}

/// Display Unicode only when the active font covers the sequence.
/// Unknown and unsupported emoji stay readable as :shortcode: instead of □.
fn render_standard_emoji_shortcodes_with_fallback(
    message: &str, mut supported: impl FnMut(&str) -> bool
) -> String {
    let mut output = String::with_capacity(message.len());
    let mut remaining = message;
    let mut inside_code = false;
    while !remaining.is_empty() {
        if remaining.starts_with('`') {
            inside_code = !inside_code;
            output.push('`');
            remaining = &remaining[1..];
            continue;
        }
        if !inside_code && remaining.starts_with(':') {
            if let Some(length) = remaining[1..].find(':') {
                let code = &remaining[1..length + 1];
                if !code.is_empty() && code.len() <= 64
                    && code.bytes().all(|c| c.is_ascii_alphanumeric()
                        || matches!(c, b'_' | b'+' | b'-')) {
                    if let Some(emoji) = emojis::get_by_shortcode(code) {
                        if supported(emoji.as_str()) {
                            output.push_str(emoji.as_str());
                        } else {
                            output.push(':');
                            output.push_str(code);
                            output.push(':');
                        }
                        remaining = &remaining[length + 2..];
                        continue;
                    }
                }
            }
        }
        let character = remaining.chars().next().unwrap_or_default();
        output.push(character);
        remaining = &remaining[character.len_utf8()..];
    }
    output
}


fn branding_hero(ui: &mut egui::Ui, robot: Option<&egui::TextureHandle>) {
    ui.vertical_centered(|ui| {
        ui.add_space(6.0);
        egui::Frame::default()
            .fill(Color32::from_rgb(24, 37, 61))
            .rounding(egui::Rounding::same(18))
            .inner_margin(egui::Margin::same(18))
            .show(ui, |ui| {
                ui.set_min_width(290.0);
                ui.vertical_centered(|ui| {
                    ui.add_space(18.0);
                    if let Some(texture) = robot {
                        ui.image((texture.id(), egui::vec2(250.0, 250.0)));
                    } else {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(230.0, 250.0), egui::Sense::hover());
                        let p = ui.painter();
                        p.circle_filled(rect.center(), 96.0, Color32::from_rgb(145, 90, 216));
                        p.rect_filled(rect.shrink2(egui::vec2(36.0, 63.0)), 30.0,
                            Color32::from_rgb(22, 26, 38));
                        for dx in [-38.0, 38.0] {
                            p.circle_filled(rect.center() + egui::vec2(dx, -8.0), 14.0,
                                Color32::from_rgb(223, 232, 240));
                        }
                    }
                    ui.add_space(8.0);
                    ui.heading(RichText::new("На связи с командой")
                        .color(Color32::WHITE).size(20.0));
                    ui.label(RichText::new(
                        "Все важные сообщения и обсуждения — в одном лёгком приложении")
                        .color(MUTED).size(12.0));
                    ui.add_space(16.0);
                });
            });
    });
}

/// Mattermost reactions arrive as an unsorted list. Aggregate and sort once
/// before painting so hash-map iteration cannot reshuffle icons each redraw.
fn grouped_reactions(reactions: &[PostReaction], my_id: &str) -> Vec<(String, usize, bool)> {
    let mut counts = std::collections::BTreeMap::<String, (usize, bool)>::new();
    for reaction in reactions {
        let entry = counts.entry(reaction.emoji_name.clone()).or_default();
        entry.0 += 1;
        entry.1 |= reaction.user_id == my_id;
    }
    counts.into_iter().map(|(name, (count, mine))| (name, count, mine)).collect()
}

/// Each reaction is one fixed-size hit target. GIF texture changes never alter
/// its layout, so 2+ reactions cannot jump or wrap in a different order.
fn paint_reaction_chip(
    ui: &mut egui::Ui, emoji: &str, count: usize, mine: bool,
    texture: Option<egui::TextureId>, dark: bool
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(69.0, 27.0), egui::Sense::click());
    let bg = if mine {
        if dark { Color32::from_rgb(61, 96, 116) } else { Color32::from_rgb(219, 237, 251) }
    } else if dark {
        Color32::from_rgb(47, 72, 85)
    } else {
        Color32::from_rgb(236, 242, 246)
    };
    let fg = if dark { WHITE } else { Color32::from_rgb(30, 53, 68) };
    let painter = ui.painter();
    painter.rect_filled(rect.shrink(1.0), 6.0, bg);
    if let Some(id) = texture {
        let image = egui::Rect::from_min_size(
            rect.left_top() + egui::vec2(8.0, 5.0), egui::vec2(18.0, 18.0));
        painter.image(id, image,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE);
    } else {
        let text = readable_reaction(emoji, ui.ctx());
        let label = if text.chars().count() > 5 {
            format!(":{}:", emoji.chars().take(2).collect::<String>())
        } else { text };
        painter.text(rect.left_center() + egui::vec2(9.0, 0.0),
            egui::Align2::LEFT_CENTER, label,
            egui::FontId::proportional(14.0), fg);
    }
    painter.text(rect.right_center() - egui::vec2(8.0, 0.0),
        egui::Align2::RIGHT_CENTER, count.to_string(),
        egui::FontId::proportional(12.0), fg);
    response.on_hover_text(format!(":{emoji}: — {count}"))
}

/// Map every element of the dark palette into an independent, readable
/// light palette. Merely toggling egui Visuals is insufficient because the
/// Mattermost clone uses explicit panel/background/text colors.
fn theme_color(dark: bool, color: Color32) -> Color32 {
    if dark { return color; }
    if color == TOP { Color32::from_rgb(237, 243, 247) }
    else if color == BLUE { Color32::from_rgb(245, 249, 251) }
    else if color == NAV { Color32::from_rgb(246, 249, 252) }
    else if color == RAIL { Color32::from_rgb(228, 237, 243) }
    else if color == ACTIVE { Color32::from_rgb(203, 227, 246) }
    else if color == SURFACE { Color32::from_rgb(255, 255, 255) }
    else if color == BORDER { Color32::from_rgb(209, 219, 226) }
    else if color == MUTED { Color32::from_rgb(98, 117, 128) }
    else if color == WHITE { Color32::from_rgb(33, 52, 65) }
    else { color }
}

/// Native per-panel widget styling. Denim/Sapphire have a LIGHT center and
/// DARK sidebar: body visuals alone would make buttons/text inputs unreadable.
fn configure_sidebar_widgets(ui: &mut egui::Ui, theme: Palette) {
    let v = ui.visuals_mut();
    v.override_text_color = Some(theme.sidebar_text);
    v.widgets.noninteractive.bg_fill = theme.nav;
    v.widgets.inactive.bg_fill = theme.nav;
    v.widgets.hovered.bg_fill = theme.selected;
    v.widgets.active.bg_fill = theme.selected;
    v.widgets.open.bg_fill = theme.selected;
    v.widgets.noninteractive.fg_stroke.color = theme.sidebar_muted;
    v.widgets.inactive.fg_stroke.color = theme.sidebar_text;
    v.widgets.hovered.fg_stroke.color = theme.sidebar_text;
    v.widgets.active.fg_stroke.color = theme.sidebar_text;
    v.widgets.open.fg_stroke.color = theme.sidebar_text;
}

/// Compact readable counters; red for mentions and neutral for unread posts.
fn paint_sidebar_counter(ui: &mut egui::Ui,
    badge: &crate::message_presentation::UnreadBadge) {
    let background = if badge.mentions { Color32::from_rgb(174, 65, 69) }
        else { Color32::from_rgb(87, 112, 128) };
    let label = if badge.mentions { "упоминаний" } else { "непрочитанных сообщений" };
    ui.label(RichText::new(&badge.text)
        .color(Color32::WHITE).background_color(background)
        .strong().size(11.0))
        .on_hover_text(format!("{} {}", badge.full_count, label));
}

fn reply_count_label(count: i64) -> String {
    let n = count.max(0);
    let mod10 = n % 10;
    let mod100 = n % 100;
    let suffix = if (11..=14).contains(&mod100) { "ответов" }
        else if mod10 == 1 { "ответ" }
        else if (2..=4).contains(&mod10) { "ответа" }
        else { "ответов" };
    format!("{n} {suffix}")
}

fn direct_peer_id<'a>(channel: &'a Channel, my_id: &str) -> Option<&'a str> {
    if channel.kind != "D" { return None; }
    channel.name.split("__").find(|id| !id.is_empty() && *id != my_id)
}

fn direct_peer_ids(channels: &[Channel], my_id: &str, cap: usize) -> Vec<String> {
    let mut ids: Vec<String> = channels.iter().filter_map(|ch|
        direct_peer_id(ch, my_id).map(str::to_owned)).collect();
    ids.sort();
    ids.dedup();
    ids.truncate(cap);
    ids
}

fn presence_label(status: &str) -> &'static str {
    match status {
        "online" => "В сети", "away" => "Отошёл", "dnd" => "Не беспокоить",
        "offline" => "Не в сети", _ => "Статус неизвестен",
    }
}

fn custom_status_label(status: &crate::model::CustomStatus) -> String {
    let icon = if status.emoji.is_empty() { String::new() } else { emoji_symbol(&status.emoji) };
    format!("{icon} {}", status.text).trim().to_owned()
}

fn presence_color(status: &str) -> Color32 {
    match status {
        "online" => Color32::from_rgb(49, 178, 105),
        "away" => Color32::from_rgb(228, 182, 57),
        "dnd" => Color32::from_rgb(226, 83, 82),
        _ => Color32::from_rgb(137, 155, 163),
    }
}

/// Render identities without Unicode symbols or extra images. DM photos reuse
/// the existing 48-user avatar cache and show server-backed presence.
fn paint_sidebar_identity(
    ui: &mut egui::Ui, ch: &Channel, my_id: &str,
    avatars: &HashMap<String, egui::TextureHandle>,
    users: &HashMap<String, String>,
    statuses: &HashMap<String, String>, custom: &HashMap<String, crate::model::CustomStatus>, dark: bool
) {
    let (rect, _response) = ui.allocate_exact_size(
        egui::vec2(21.0, 21.0), egui::Sense::hover());
    let p = ui.painter();
    let foreground = if dark { WHITE } else { Color32::from_rgb(35, 55, 68) };
    if let Some(peer) = direct_peer_id(ch, my_id) {
        let avatar_rect = egui::Rect::from_min_size(rect.min + egui::vec2(1.0, 1.0),
            egui::vec2(17.0, 17.0));
        if let Some(texture) = avatars.get(peer) {
            p.image(texture.id(), avatar_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE);
        } else {
            let hash = peer.bytes().fold(0usize, |v, x| v.wrapping_add(x as usize));
            let palette = [
                Color32::from_rgb(83, 131, 168),
                Color32::from_rgb(136, 104, 158),
                Color32::from_rgb(91, 154, 118)
            ];
            p.circle_filled(avatar_rect.center(), 8.2, palette[hash % palette.len()]);
            p.text(avatar_rect.center(), egui::Align2::CENTER_CENTER,
                users.get(peer).map(|name| initials(name)).unwrap_or_else(|| "?".into()),
                egui::FontId::proportional(11.0), Color32::WHITE);
        }
        let status = statuses.get(peer).map(String::as_str).unwrap_or("");
        let detail = custom.get(peer).filter(|s| s.active()).map(custom_status_label);
        _response.on_hover_text(match detail { Some(text) => format!("{} · {text}", presence_label(status)), None => presence_label(status).to_owned() });
        p.circle_filled(rect.right_bottom() - egui::vec2(4.0, 4.0), 4.0,
            if dark { NAV } else { Color32::WHITE });
        p.circle_filled(rect.right_bottom() - egui::vec2(4.0, 4.0), 2.8,
            presence_color(status));
    } else {
        let center = rect.center();
        let stroke = egui::Stroke::new(1.5, foreground);
        match ch.kind.as_str() {
            "P" => native_icons::paint(p, UiIcon::Lock, center, foreground),
            "G" => {
                // Two participant silhouettes for group direct messages.
                p.circle_stroke(center + egui::vec2(-3.5, -3.5), 3.0, stroke);
                p.circle_stroke(center + egui::vec2(4.0, -2.0), 2.5, stroke);
                p.line_segment([center + egui::vec2(-8.0, 6.0),
                    center + egui::vec2(1.0, 6.0)], stroke);
                p.line_segment([center + egui::vec2(2.0, 6.0),
                    center + egui::vec2(8.0, 6.0)], stroke);
            }
            _ => {
                p.text(center, egui::Align2::CENTER_CENTER,
                    "#", egui::FontId::proportional(15.0), foreground);
            }
        };
    }
}

fn draw_avatar(ui: &mut egui::Ui, name: &str, id: &str) {
    let colors = [
        Color32::from_rgb(99, 125, 151), Color32::from_rgb(133, 99, 155),
        Color32::from_rgb(92, 144, 112), Color32::from_rgb(155, 112, 88)
    ];
    let hash = id.bytes().fold(0usize, |a, b| a.wrapping_add(b as usize));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(31.0, 31.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 15.0, colors[hash % colors.len()]);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER,
        initials(name), egui::FontId::proportional(11.0), WHITE);
}

impl LiteApp {
    fn send_windows_notification(&mut self, ctx: &egui::Context, title: String, message: String,
        target: Option<crate::notifications::Target>, is_test: bool) {
        if !self.notification_identity_ready {
            if is_test { self.notice = "Не удалось зарегистрировать Mattermost Lite в Windows. Проверь ярлык в меню Пуск и перезапусти приложение.".into(); }
            return;
        }
        let wake = self.tray.as_ref().map(|tray| tray.notification_waker(ctx.clone()))
            .unwrap_or_else(|| {
                let ctx = ctx.clone();
                Arc::new(move || ctx.request_repaint())
            });
        if !self.notification_service.send(title, message, target, is_test,
            self.notifications_sound, wake) && is_test {
            self.notice = "Очередь уведомлений занята или недоступна".into();
        }
    }

    fn reset_notification_session(&mut self) {
        self.notification_service.reset();
        self.notification_recent = Default::default();
        self.last_alert = None;
    }

    fn sync_notification_policy(&mut self) {
        let policy = (self.notifications_enabled, self.notifications_show_previews,
            self.my_status == "dnd");
        if policy != self.notification_policy {
            self.notification_policy = policy;
            self.reset_notification_session();
        }
    }

    fn update_notification_badge(&self) {
        let Some(tray) = self.tray.as_ref() else { return; };
        let mut badge = crate::system_tray::Badge::default();
        if self.connected && self.notifications_badge {
            for ch in &self.channels {
                if let Some(member) = self.membership.get(&ch.id) {
                    if ch.total_msg_count > member.msg_count || member.mention_count > 0 {
                        badge.unread = badge.unread.saturating_add(1);
                    }
                    badge.mentions = badge.mentions.saturating_add(
                        member.mention_count.clamp(0, 999) as u32);
                }
            }
        }
        tray.set_badge(badge);
    }

    fn open_notification_target(&mut self, ctx: &egui::Context, target: crate::notifications::Target) {
        if !self.connected || !target.valid() { return; }
        self.restore_from_tray(ctx);
        if !target.root_id.is_empty() {
            self.command(Command::JumpToReply {
                channel_id: target.channel_id, root_id: target.root_id,
                post_id: target.post_id
            });
        } else {
            self.command(Command::JumpToPost {
                channel_id: target.channel_id, post_id: target.post_id
            });
        }
    }

    fn preferences_snapshot(&self) -> UiPreferences {
        UiPreferences {
            dark: self.dark,
            theme_mode: self.theme_mode.clone(),
            dm_limit: self.dm_sidebar_limit,
            notifications_enabled: self.notifications_enabled,
            notifications_show_previews: self.notifications_show_previews,
            notifications_sound: self.notifications_sound,
            notifications_badge: self.notifications_badge,
            close_to_tray: self.close_to_tray,
            start_in_tray: self.start_in_tray,
            send_typing_enabled: self.send_typing_enabled,
            zoom_factor: self.zoom_factor,
            compact_messages: self.compact_messages,
            compact_post_actions: self.compact_post_actions,
            one_click_reactions: self.one_click_reactions,
            collapse_long_messages: self.collapse_long_messages,
            enter_to_send: self.enter_to_send,
            enter_behavior_v052: true,
            show_image_previews: self.show_image_previews,
            show_system_messages: self.show_system_messages,
            show_avatars: self.show_avatars,
            clock_24h: self.clock_24h,
        }.normalized()
    }

    fn persist_preferences(&mut self, force: bool) {
        if !force && self.last_preferences_scan.elapsed() < Duration::from_secs(3) {
            return;
        }
        self.last_preferences_scan = Instant::now();
        let snapshot = self.preferences_snapshot();
        if snapshot == self.last_preferences { return; }
        if ui_preferences::save(&snapshot).is_ok() {
            self.last_preferences = snapshot;
        }
    }

    fn apply_account_user(&mut self, user: crate::model::User) {
        self.account_desktop = user.notify_props.get("desktop")
            .filter(|x| matches!(x.as_str(), "all" | "mention" | "none"))
            .cloned().unwrap_or_else(|| "all".into());
        self.account_email = user.notify_props.get("email")
            .filter(|x| matches!(x.as_str(), "true" | "false"))
            .cloned().unwrap_or_else(|| "true".into());
        self.account_push = user.notify_props.get("push")
            .filter(|x| matches!(x.as_str(), "all" | "mention" | "none"))
            .cloned().unwrap_or_else(|| "mention".into());
        self.account_nickname = user.nickname.clone();
        self.account_position = user.position.clone();
        self.account_user = Some(user);
        self.account_loading = false;
        self.account_saving = false;
        self.account_error.clear();
    }

    fn open_user_settings(&mut self) {
        self.user_settings_open = true;
        self.user_settings_tab = 0;
        self.account_loading = true;
        self.account_error.clear();
        self.account_notice.clear();
        self.command(Command::LoadMyProfile);
    }

    fn command(&self, cmd: Command) { let _ = self.worker.commands.send(cmd); }

    fn events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.worker.events.try_recv() {
            match event {
                Event::MyProfile(user) => {
                    if self.connected && user.id == self.my_id {
                        self.apply_account_user(user);
                    }
                }
                Event::MyNotificationsSaved(user) => {
                    if self.connected && user.id == self.my_id {
                        self.apply_account_user(user);
                        self.account_notice = "Настройки уведомлений сохранены на сервере".into();
                    }
                }
                Event::MyProfileSaved(user) => {
                    if self.connected && user.id == self.my_id {
                        self.me = user.label();
                        self.users.insert(user.id.clone(), user.label());
                        self.apply_account_user(user);
                        self.account_notice = "Профиль обновлён в Mattermost".into();
                    }
                }
                Event::MySettingsError(message) => {
                    self.account_error = message;
                    self.account_loading = false;
                    self.account_saving = false;
                }
                Event::ThemePreferences(preferences) => {
                    self.server_theme_preferences = preferences;
                }
                Event::Connected { username, user_id, handle } => {
                    self.reset_notification_session();
                    self.quick_reactions = Default::default();
                    self.server_theme_preferences.clear();
                    self.connected = true; self.connecting = false;
                    self.mfa_phase = false;
                    self.password.clear(); self.otp.clear(); self.token.clear();
                    self.me = username; self.my_id = user_id;
                    self.clipboard_epoch = self.clipboard_epoch.wrapping_add(1);
                    self.clipboard_pending = false;
                    self.clipboard_owned.clear();
                    self.my_handle = handle; self.notice.clear();
                    self.account_user = None; self.account_error.clear();
                    self.account_saving = false; self.account_loading = false;
                    self.account_notice.clear();
                    self.draft_scope = format!("{}|{}", self.server.trim_end_matches('/').to_lowercase(), self.my_id);
                    self.draft_ready = false;
                    self.draft_restoring = true;
                    self.last_draft_snapshot.clear();
                    self.draft_store.load(self.draft_scope.clone());
                }
                Event::MfaRequired => {
                    self.connecting = false;
                    self.mfa_phase = true;
                    self.otp.clear();
                    self.notice = "Требуется код подтверждения".into();
                }
                Event::Channels { channels, users } => {
                    self.channels = channels;
                    self.users.extend(users);
                    self.refresh_dm_identities(true);
                }
                Event::BackgroundPost {
                    channel_id, mentioned, direct, user_id, post_id, root_id, message
                } => {
                    self.sync_notification_policy();
                    let target = crate::notifications::Target { channel_id, post_id, root_id };
                    let direct = direct || self.channels.iter().any(|ch|
                        ch.id == target.channel_id && (ch.kind == "D" || ch.kind == "G"));
                    // Do not infer server settings before the membership/profile has loaded.
                    let mode = self.membership.get(&target.channel_id)
                        .map(|m| m.notify_props.get("desktop").map(String::as_str).unwrap_or("default"));
                    let account = self.account_user.as_ref().map(|u|
                        u.notify_props.get("desktop").map(String::as_str).unwrap_or("all"));
                    let allowed = mode.zip(account).is_some_and(|(mode, account)|
                        may_notify(mode, account, mentioned, direct, self.my_status == "dnd"));
                    if self.connected && self.notifications_enabled && allowed
                        && !user_id.is_empty() && user_id != self.my_id
                        && !crate::notifications::already_visible(ctx.input(|i| i.focused),
                            self.tray_hidden, &self.channel_id, &self.thread_id, &target)
                        && self.notification_recent.allow(&target, Instant::now()) {
                        let channel = self.channels.iter().find(|ch| ch.id == target.channel_id)
                            .map(|ch| ch.label(&self.users, &self.my_id))
                            .unwrap_or_else(|| "Новая переписка".into());
                        let author = self.users.get(&user_id).map(String::as_str).unwrap_or("Участник");
                        let (title, detail) = crate::notifications::content(
                            self.notifications_show_previews, mentioned || direct, &channel, author,
                            &toast_excerpt(&message));
                        self.send_windows_notification(ctx, title, detail, Some(target), false);
                    }
                }
                Event::PickerPage { page, result } => {
                    if self.connected && self.picker_loading && self.picker_page == page {
                        self.picker_loading = false;
                        match result {
                            Ok(items) => {
                                self.picker_done = items.len() < 72 || page >= 100;
                                let mut seen: HashSet<String> = self.picker_items.iter().map(|e| e.id.clone()).collect();
                                self.picker_items.extend(items.into_iter().filter(|e| seen.insert(e.id.clone())));
                                self.picker_page += 1;
                            }
                            Err(error) => self.picker_error = Some(error),
                        }
                    }
                }
                Event::CustomEmojis { page, emojis, creators } => {
                    if self.connected && page == self.custom_emoji_page {
                        self.custom_emojis = emojis;
                        self.emoji_creators = creators;
                        for emoji in &self.custom_emojis {
                            if self.inline_emoji.len() < 400 ||
                                self.inline_emoji.contains_key(&emoji.name) {
                                self.inline_emoji.insert(emoji.name.clone(), emoji.id.clone());
                            }
                        }
                        // Keep decoded images across gallery pages to avoid reload churn.
                    }
                }
                Event::CustomEmojiUploaded(emoji) => {
                    self.notice = format!("Эмодзи :{}: загружен", emoji.name);
                    self.emoji_upload_name.clear();
                    self.custom_emoji_page = 0;
                    self.command(Command::LoadCustomEmojis(0));
                }
                Event::CustomEmojiDeleted(emoji_id) => {
                    self.custom_emojis.retain(|emoji| emoji.id != emoji_id);
                    self.emoji_images.remove(&emoji_id);
                    self.emoji_animations.remove(&emoji_id);
                    self.emoji_image_failed.remove(&emoji_id);
                    self.emoji_image_requested.remove(&emoji_id);
                    self.inline_emoji.retain(|_, id| id != &emoji_id);
                    self.emoji_delete_confirm = None;
                    self.notice = "Корпоративный эмодзи удалён".into();
                }
                Event::InlineEmojiResolved { name, emoji } => {
                    self.inline_emoji_requested.remove(&name);
                    if self.connected {
                        if let Some(emoji) = emoji {
                            self.inline_emoji_failed.remove(&name);
                            if self.inline_emoji.len() >= 400
                                && !self.inline_emoji.contains_key(&name) {
                                if let Some(old) = self.inline_emoji.keys().next().cloned() {
                                    self.inline_emoji.remove(&old);
                                }
                            }
                            self.inline_emoji.insert(name, emoji.id.clone());
                            self.queue_emoji_asset(emoji.id);
                        } else {
                            if self.inline_emoji_failed.len() >= 120 {
                                self.inline_emoji_failed.clear();
                            }
                            self.inline_emoji_failed.insert(name, Instant::now());
                        }
                    }
                }
                Event::EmojiGifFrames { emoji_id, frames } => {
                    self.emoji_image_requested.remove(&emoji_id);
                    if self.connected && frames.len() <= 24 {
                        self.emoji_image_failed.remove(&emoji_id);
                        if self.emoji_animations.len() >= 10
                            && !self.emoji_animations.contains_key(&emoji_id) {
                            if let Some(old) = self.emoji_animations.keys().next().cloned() {
                                self.emoji_animations.remove(&old);
                            }
                        }
                        let textures = frames.into_iter().enumerate()
                            .filter_map(|(index, frame)| {
                                if frame.width == 0 || frame.height == 0
                                    || frame.width > 48 || frame.height > 48
                                    || frame.rgba.len() != frame.width * frame.height * 4 {
                                    return None;
                                }
                                let image = egui::ColorImage::from_rgba_unmultiplied(
                                    [frame.width, frame.height], &frame.rgba);
                                let texture = ctx.load_texture(
                                    format!("gif-{emoji_id}-{index}"), image,
                                    egui::TextureOptions::LINEAR);
                                Some((texture, frame.delay_ms))
                            }).collect::<Vec<_>>();
                        if textures.len() >= 2 {
                            self.emoji_animations.insert(emoji_id, EmojiAnimation {
                                frames: textures, start: Instant::now()
                            });
                        }
                    }
                }
                Event::EmojiImageBytes { emoji_id, bytes } => {
                    self.emoji_image_requested.remove(&emoji_id);
                    if self.connected {
                        let size_ok = image::ImageReader::new(std::io::Cursor::new(&bytes))
                            .with_guessed_format().ok()
                            .and_then(|reader| reader.into_dimensions().ok())
                            .is_some_and(|(w, h)| w > 0 && h > 0 &&
                                w <= 4096 && h <= 4096 &&
                                u64::from(w) * u64::from(h) <= 4_000_000);
                        let texture = if size_ok {
                            texture_from_bytes(ctx, &bytes, 96,
                                &format!("custom-emoji-{emoji_id}"))
                        } else { None };
                        if let Some(texture) = texture {
                            self.emoji_image_failed.remove(&emoji_id);
                            if self.emoji_images.len() >= 96
                                && !self.emoji_images.contains_key(&emoji_id) {
                                if let Some(old) = self.emoji_images.keys().next().cloned() {
                                    self.emoji_images.remove(&old);
                                }
                            }
                            self.emoji_images.insert(emoji_id, texture);
                        } else {
                            if self.emoji_image_failed.len() >= 120 {
                                self.emoji_image_failed.clear();
                            }
                            self.emoji_image_failed.insert(emoji_id, Instant::now());
                        }
                    }
                }
                Event::EmojiImageMissing(emoji_id) => {
                    self.emoji_image_requested.remove(&emoji_id);
                    if self.emoji_image_failed.len() >= 120 {
                        self.emoji_image_failed.clear();
                    }
                    self.emoji_image_failed.insert(emoji_id, Instant::now());
                }
                Event::EmojiResults { query, results } => {
                    if self.emoji_picker_post.is_some() && self.emoji_query == query {
                        self.emoji_results = results;
                    }
                }
                Event::Directory { team_id, channels } => {
                    if self.directory_team == team_id {
                        self.directory = channels;
                    }
                }
                Event::ChannelCreated(id) => {
                    self.create_open = false;
                    self.directory_open = false;
                    self.new_channel_slug.clear();
                    self.new_channel_title.clear();
                    self.open_channel(id);
                    if !self.team_id.is_empty() {
                        self.command(Command::LoadSidebarCategories(self.team_id.clone()));
                    }
                }
                Event::MemberInvited(id) => {
                    if id == self.channel_id {
                        self.invite_query.clear();
                        self.invite_users.clear();
                        self.notice = "Участник добавлен".into();
                    }
                }
                Event::InviteMatches(users) => {
                    self.invite_users = users;
                }
                Event::ChannelJoined(id) => {
                    self.directory_open = false;
                    self.open_channel(id);
                    if !self.team_id.is_empty() {
                        self.command(Command::LoadSidebarCategories(self.team_id.clone()));
                    }
                }
                Event::ChannelLeft(id) => {
                    if self.channel_id == id {
                        self.stash_thread_draft();
                        self.channel_id.clear();
                        self.posts.clear();
                        self.thread_id.clear();
                        self.thread_posts.clear();
                    }
                    self.leave_confirm = false;
                    self.members_open = false;
                    if !self.team_id.is_empty() {
                        self.command(Command::LoadSidebarCategories(self.team_id.clone()));
                    }
                }
                Event::Members { channel_id, users } => {
                    if channel_id == self.channel_id {
                        self.member_users = users;
                        self.members_open = true;
                    }
                }
                Event::ChannelEdited(updated) => {
                    if let Some(existing) = self.channels.iter_mut().find(|c| c.id == updated.id) {
                        *existing = updated;
                    }
                    self.settings_open = false;
                    self.notice = "Изменения канала сохранены".into();
                }
                Event::ChannelBookmarks { channel_id, bookmarks } => {
                    if channel_id == self.channel_id {
                        self.bookmarks_channel = channel_id;
                        self.bookmarks = bookmarks;
                        self.bookmarks_error.clear();
                    }
                }
                Event::BookmarkError { channel_id, message } => {
                    if channel_id == self.channel_id {
                        self.bookmarks_error = message.chars().take(250).collect();
                    }
                }
                Event::BookmarkChanged(channel_id) => {
                    if channel_id == self.channel_id {
                        self.bookmark_name.clear();
                        self.bookmark_link.clear();
                        self.bookmark_edit_id = None;
                        self.bookmark_delete_confirm = None;
                        self.bookmarks_error.clear();
                        self.notice = "Закладки обновлены".into();
                    }
                }
                Event::ChannelNotifyUpdated { channel_id, props } => {
                    if let Some(member) = self.membership.get_mut(&channel_id) {
                        member.notify_props = props;
                    }
                    self.notice = "Уведомления канала обновлены на сервере".into();
                }
                Event::UserProfile { user, status } => {
                    self.profile = Some((user, status));
                }
                Event::MyStatus(status) => { self.my_status = status; }
                Event::CustomStatusChanged { text, emoji } => {
                    self.custom_label = if text.is_empty() {
                        String::new()
                    } else { format!(":{}: {}", emoji, text) };
                    self.custom_open = false;
                    self.notice = if text.is_empty() {
                        "Пользовательский статус очищен".into()
                    } else { "Пользовательский статус сохранён".into() };
                }
                Event::MemberRemoved { channel_id, user_id } => {
                    if channel_id == self.channel_id {
                        self.member_users.retain(|u| u.id != user_id);
                    }
                    self.remove_member_confirm = None;
                    self.notice = "Участник удалён из канала".into();
                }
                Event::FollowedThreads { team_id, page, total, threads } => {
                    if team_id == self.followed_team {
                        let page_full = threads.len() == FOLLOWED_THREADS_PAGE_SIZE;
                        let accepted = if page == 0 {
                            self.followed_threads = threads;
                            self.followed_page = 1;
                            true
                        } else if page == self.followed_page
                            && page < FOLLOWED_THREADS_MAX_PAGES {
                            let mut seen: HashSet<String> = self.followed_threads
                                .iter().map(|thread| thread.id.clone()).collect();
                            self.followed_threads.extend(threads.into_iter()
                                .filter(|thread| seen.insert(thread.id.clone())));
                            self.followed_page += 1;
                            true
                        } else { false };
                        if accepted {
                            self.followed_total = total.max(0);
                            self.followed_has_more = page_full
                                && self.followed_page < FOLLOWED_THREADS_MAX_PAGES
                                && (total <= 0 || (self.followed_threads.len() as i64) < total);
                            self.followed_roots = self.followed_threads.iter()
                                .map(|thread| thread.id.clone()).collect();
                            self.followed_loading = false;
                        }
                    }
                }
                Event::FollowedThreadsError { team_id, message } => {
                    if team_id == self.followed_team {
                        self.followed_loading = false;
                        self.notice = message;
                    }
                }
                Event::ThreadFollowingUpdated { team_id, root_id, following } => {
                    if team_id == self.followed_team {
                        if following { self.followed_roots.insert(root_id); }
                        else { self.followed_roots.remove(&root_id); }
                    }
                    self.notice = if following {
                        "Обсуждение отслеживается".into()
                    } else { "Отслеживание прекращено".into() };
                }
                Event::MentionsFound { term, channel_id, users } => {
                    if self.mention_active && self.mention_query == term
                        && self.channel_id == channel_id {
                        self.mention_users = users;
                    }
                }
                Event::JumpedThread { channel_id, root_id, target_id, roots, replies, users } => {
                    self.reset_history_state();
                    if self.channel_id != channel_id {
                        if !self.channel_id.is_empty() && !self.draft.trim().is_empty() {
                            self.drafts.insert(self.channel_id.clone(), self.draft.clone());
                        }
                        self.channel_id = channel_id.clone();
                        self.draft = self.drafts.get(&channel_id).cloned().unwrap_or_default();
                    }
                    self.posts = roots;
                    self.switch_thread(root_id);
                    self.thread_posts = replies;
                    self.queue_visible_file_infos();
                    self.users.extend(users);
                    self.jump_target = Some(target_id);
                    self.jump_mode = true;
                    self.close_search_results();
                }
                Event::Jumped { channel_id, post_id, posts, users } => {
                    self.reset_history_state();
                    if self.channel_id != channel_id {
                        if !self.channel_id.is_empty() && !self.draft.is_empty() {
                            self.drafts.insert(self.channel_id.clone(), self.draft.clone());
                        }
                        self.channel_id = channel_id.clone();
                        self.draft = self.drafts.get(&channel_id).cloned().unwrap_or_default();
                    }
                    self.posts = posts;
                    self.queue_visible_file_infos();
                    self.users.extend(users);
                    self.jump_target = Some(post_id);
                    self.jump_mode = true;
                    self.switch_thread(String::new());
                    self.thread_posts.clear();
                    self.close_search_results();
                }
                Event::PinnedPosts { channel_id, posts, users } => {
                    if self.search_open && self.pinned_view && channel_id == self.channel_id {
                        self.pinned_view = true;
                        self.saved_view = false;
                        self.search_posts = posts;
                        self.users.extend(users);
                        self.search_loading = false;
                        self.search_open = true;
                    }
                }
                Event::Favorites(ids) => {
                    self.favorites = ids.into_iter().collect();
                    if !self.team_id.is_empty() {
                        self.command(Command::LoadSidebarCategories(self.team_id.clone()));
                    }
                }
                Event::SavedIds(ids) => {
                    self.saved_ids = ids.into_iter().collect();
                }
                Event::UsersFound(users) => { self.dm_users = users; }
                Event::DirectOpened(ch) => {
                    self.new_dm = false;
                    self.dm_users.clear();
                    self.dm_selected.clear();
                    self.dm_query.clear();
                    self.open_channel(ch.id);
                }
                Event::SavedPosts { posts, users } => {
                    if self.search_open && self.saved_view {
                        self.search_posts = posts;
                        self.users.extend(users);
                        self.search_loading = false;
                        self.pinned_view = false;
                    }
                }
                Event::SidebarCategories { team_id, categories } => {
                    if self.sidebar_team != team_id {
                        self.category_collapsed.clear();
                    }
                    self.sidebar_team = team_id;
                    self.sidebar_categories = categories;
                    self.category_collapsed.retain(|id, _|
                        self.sidebar_categories.iter().any(|category| category.id == *id));
                }
                Event::SidebarCategoryCollapseSaved { team_id, category_id, collapsed } => {
                    if team_id == self.sidebar_team {
                        if let Some(category) = self.sidebar_categories.iter_mut()
                            .find(|category| category.id == category_id) {
                            category.collapsed = collapsed;
                        }
                        if self.category_collapsed.get(&category_id).copied() == Some(collapsed) {
                            self.category_collapsed.remove(&category_id);
                        }
                    }
                }
                Event::SidebarCategoryCollapseFailed { team_id, category_id, message } => {
                    if team_id == self.sidebar_team
                        && self.category_collapsed.contains_key(&category_id) {
                        // Server may be older or restrict this endpoint. Keep the
                        // user's state for the current session and show the failure.
                        self.notice = message;
                    }
                }
                Event::SidebarCategoryActionDone { team_id, action } => {
                    if team_id == self.category_edit_team {
                        self.category_edit_busy = false;
                        self.category_edit_open = false;
                        self.category_delete_confirm = None;
                        self.category_title_input.clear();
                        self.category_edit_id.clear();
                    }
                    self.notice = action;
                }
                Event::SidebarCategoryActionFailed { team_id, message } => {
                    if team_id == self.category_edit_team {
                        self.category_edit_busy = false;
                        self.notice = message;
                    }
                }
                Event::SidebarLayoutSaved { team_id, description } => {
                    if team_id == self.team_id { self.notice = description; }
                }
                Event::SidebarLayoutFailed { team_id, message } => {
                    if team_id == self.team_id { self.notice = message; }
                }
                Event::SidebarChannelMoved { team_id } => {
                    if team_id == self.team_id {
                        self.notice = "Канал перемещён в категорию".into();
                    }
                }
                Event::SidebarChannelMoveFailed { team_id, message } => {
                    if team_id == self.team_id {
                        self.notice = message;
                    }
                }
                Event::Teams(teams) => {
                    if self.team_id.is_empty() {
                        self.team_id = teams.first().map(|t| t.id.clone()).unwrap_or_default();
                    }
                    self.teams = teams;
                }
                Event::Memberships(members) => {
                    self.membership = members.into_iter().map(|m| (m.channel_id.clone(),m)).collect();
                }
                Event::Posts { channel_id, posts, users } => {
                    if channel_id == self.channel_id && self.history_loading
                        && posts.first().map(|p| &p.id) != self.posts.first().map(|p| &p.id) {
                        self.history_anchor = self.history_anchor_pending.take();
                        self.history_browsing = true;
                    }
                    // Browsing older pages must never replace the recent-chat
                    // cache with an old history window. Otherwise switching
                    // away and back flashes stale messages before REST loads.
                    if !self.history_browsing {
                        if self.recent_posts.len() >= 5 && !self.recent_posts.contains_key(&channel_id) {
                            if let Some(old) = self.recent_posts.keys().next().cloned() {
                                self.recent_posts.remove(&old);
                            }
                        }
                        let first = posts.len().saturating_sub(120);
                        self.recent_posts.insert(channel_id.clone(), posts[first..].to_vec());
                    }
                    if channel_id == self.channel_id {
                        self.schedule_images(&posts);
                        self.posts = posts;
                        self.queue_visible_file_infos();
                        // Honor the 75-second presence rate limit during busy chats.
                        self.refresh_dm_identities(false);
                    }
                    self.users.extend(users);
                }
                Event::OlderHistoryDone { channel_id, has_more } => {
                    if channel_id == self.channel_id {
                        self.history_loading = false;
                        self.history_exhausted = !has_more;
                        self.history_anchor_pending = None;
                    }
                }
                Event::Thread { root_id, posts, users } => {
                    if root_id == self.thread_id {
                        self.schedule_images(&posts);
                        self.thread_posts = posts;
                        self.queue_visible_file_infos();
                    }
                    self.users.extend(users);
                }
                Event::SearchResults { request_id, posts, users } => {
                    if self.accept_search_result(request_id) && !self.search_result_files {
                        self.search_posts = posts;
                        self.users.extend(users);
                        self.search_loading = false;
                    }
                }
                Event::FileSearchResults { request_id, hits } => {
                    if self.accept_search_result(request_id) && self.search_result_files {
                        self.file_search_hits = hits;
                        self.search_loading = false;
                    }
                }
                Event::SearchFailed { request_id, message } => {
                    if self.accept_search_result(request_id) {
                        self.search_loading = false;
                        self.search_result_error = message;
                    }
                }
                Event::Typing { channel_id, user_id, root_id } => {
                    if channel_id == self.channel_id && user_id != self.my_id {
                        self.typing_users.retain(|_, (_, _, when)|
                            when.elapsed() < Duration::from_secs(6));
                        if self.typing_users.len() < 8 || self.typing_users.contains_key(&user_id) {
                            self.typing_users.insert(user_id,
                                (channel_id, root_id, Instant::now()));
                        }
                    }
                }
                Event::StatusProfiles(users) => {
                    self.custom_statuses = users.into_iter().filter_map(|user|
                        user.custom_status.map(|status| (user.id, status))).collect();
                }
                Event::UserStatuses(statuses) => {
                    self.user_statuses = statuses.into_iter().map(|s| (s.user_id, s.status)).collect();
                }
                Event::AvatarBytes { user_id, bytes } => {
                    self.avatar_requests.remove(&user_id);
                    if let Some(texture) = texture_from_bytes(ctx, &bytes, 40, &format!("avatar-{user_id}")) {
                        if self.avatars.len() >= 128 && !self.avatars.contains_key(&user_id) {
                            if let Some(old) = self.avatars.keys().next().cloned() {
                                self.avatars.remove(&old);
                            }
                        }
                        self.avatars.insert(user_id.clone(), texture);
                        self.avatar_failures.remove(&user_id);
                    } else {
                        self.avatar_failures.insert(user_id, Instant::now());
                    }
                }
                Event::AvatarMissing(user_id) => {
                    self.avatar_requests.remove(&user_id);
                    if self.avatar_failures.len() >= 75 { self.avatar_failures.clear(); }
                    self.avatar_failures.insert(user_id, Instant::now());
                }
                Event::FileInfoLoaded(info) => {
                    self.file_requests.remove(&info.id);
                    self.missing_files.remove(&info.id);
                    if self.file_infos.len() >= 100 && !self.file_infos.contains_key(&info.id) {
                        if let Some(old) = self.file_infos.keys().next().cloned() {
                            self.file_infos.remove(&old);
                        }
                    }
                    if self.show_image_previews
                        && info.previewable() && !self.previews.contains_key(&info.id)
                        && !self.preview_failures.get(&info.id)
                            .is_some_and(|when| when.elapsed() < Duration::from_secs(90))
                        && self.preview_requests.len() < 15
                        && self.preview_requests.insert(info.id.clone()) {
                        self.command(Command::LoadThumbnail(info.id.clone()));
                    }
                    self.file_infos.insert(info.id.clone(), info);
                    self.queue_visible_file_infos();
                }
                Event::FileInfoMissing(id) => {
                    self.file_requests.remove(&id);
                    if self.missing_files.len() >= 60 { self.missing_files.clear(); }
                    self.missing_files.insert(id, Instant::now());
                    self.queue_visible_file_infos();
                }
                Event::ThumbnailReady { file_id, image } => {
                    self.preview_requests.remove(&file_id);
                    if self.connected {
                        if self.previews.len() >= 15 && !self.previews.contains_key(&file_id) {
                            if let Some(old) = self.previews.keys().next().cloned() {
                                self.previews.remove(&old);
                            }
                        }
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            image.size, &image.rgba);
                        let texture = ctx.load_texture(
                            format!("preview-{file_id}"), color,
                            egui::TextureOptions::LINEAR);
                        self.preview_failures.remove(&file_id);
                        self.previews.insert(file_id, texture);
                        ctx.request_repaint();
                    }
                }
                Event::ThumbnailMissing(id) => {
                    self.preview_requests.remove(&id);
                    self.preview_failures.insert(id, Instant::now());
                }
                Event::ImageViewerReady { file_id, image } => {
                    if self.connected && self.image_view_id == file_id {
                        self.image_view_loading = false;
                        let color = egui::ColorImage::from_rgba_unmultiplied(
                            image.size, &image.rgba);
                        self.image_view_texture = Some((file_id.clone(),
                            ctx.load_texture(format!("full-image-{file_id}"),
                                color, egui::TextureOptions::LINEAR)));
                        ctx.request_repaint();
                    }
                }
                Event::ImageViewerUnavailable(id) => {
                    if self.image_view_id == id {
                        self.image_view_loading = false;
                        self.image_view_failed = true;
                        self.notice = "Оригинал изображения не удалось открыть: превышен лимит или формат недоступен".into();
                    }
                }
                Event::FileName { file_id, name } => {
                    let suggested = std::path::Path::new(&name).file_name()
                        .and_then(|n| n.to_str()).unwrap_or("attachment.bin");
                    if let Some(path) = rfd::FileDialog::new().set_file_name(suggested).save_file() {
                        self.command(Command::DownloadFile { file_id, path });
                    }
                }
                Event::Viewed(id) => {
                    if let Some(m) = self.membership.get_mut(&id) {
                        m.msg_count = self.channels.iter().find(|c| c.id == id).map(|c| c.total_msg_count).unwrap_or(m.msg_count); m.mention_count = 0;
                    }
                }
                Event::ScheduledCreated { channel_id, root_id, message } => {
                    self.schedule_creating = false;
                    self.schedule_edit_post = None;
                    self.schedule_compose_open = false;
                    self.schedule_error.clear();
                    // Clear only the exact draft that was scheduled. New edits made while
                    // the HTTP request was pending are never discarded.
                    if root_id.is_empty() {
                        if self.channel_id == channel_id && self.draft.trim() == message.trim() {
                            self.draft.clear();
                        }
                        if self.drafts.get(&channel_id).is_some_and(|d| d.trim() == message.trim()) {
                            self.drafts.remove(&channel_id);
                        }
                    } else {
                        let key = format!("{channel_id}:{root_id}");
                        if self.channel_id == channel_id && self.thread_id == root_id
                            && self.thread_draft.trim() == message.trim() {
                            self.thread_draft.clear();
                        }
                        if self.thread_drafts.get(&key).is_some_and(|d| d.trim() == message.trim()) {
                            self.thread_drafts.remove(&key);
                        }
                    }
                    self.schedule_message.clear();
                    self.notice = "Отложенное сообщение создано на сервере".into();
                    self.persist_drafts(true);
                    if self.schedule_list_open && !self.scheduled_team.is_empty() {
                        self.command(Command::LoadScheduledPosts(self.scheduled_team.clone()));
                    }
                }
                Event::ScheduledUpdated(id) => {
                    self.schedule_creating = false;
                    self.schedule_compose_open = false;
                    self.schedule_edit_post = None;
                    self.schedule_error.clear();
                    self.schedule_message.clear();
                    self.notice = format!("Запланированное сообщение {} обновлено", &id.chars().take(8).collect::<String>());
                    if self.schedule_list_open && !self.scheduled_team.is_empty() {
                        self.scheduled_loading = true;
                        self.command(Command::LoadScheduledPosts(self.scheduled_team.clone()));
                    }
                }
                Event::ScheduledPosts { team_id, posts } => {
                    if team_id == self.scheduled_team {
                        self.scheduled_loading = false;
                        self.scheduled_posts = posts;
                        self.schedule_error.clear();
                    }
                }
                Event::ScheduledDeleted(id) => {
                    self.scheduled_posts.retain(|item| item.id != id);
                    self.scheduled_delete_confirm = None;
                    self.notice = "Отложенное сообщение отменено на сервере".into();
                }
                Event::ScheduledError { is_create, message } => {
                    if is_create { self.schedule_creating = false; }
                    else { self.scheduled_loading = false; }
                    self.schedule_error = message.chars().take(300).collect();
                }
                Event::UploadProgress { transfer_id, bytes, total } => {
                    if let Some(upload) = self.active_upload.as_mut().filter(|u| u.id == transfer_id) {
                        upload.total = total;
                        upload.bytes = bytes.min(total);
                        ctx.request_repaint();
                    }
                }
                Event::UploadPublishing { transfer_id } => {
                    if let Some(upload) = self.active_upload.as_mut().filter(|u| u.id == transfer_id) {
                        upload.publishing = true;
                        ctx.request_repaint();
                    }
                }
                Event::UploadCancelled { transfer_id } => {
                    if self.active_upload.as_ref().is_some_and(|u| u.id == transfer_id) {
                        self.active_upload = None;
                        self.sending = false;
                        self.sending_thread = false;
                        self.notice = "Загрузка отменена до отправки сообщения. Черновик и файлы сохранены.".into();
                    }
                }
                Event::SendFailed { transfer_id, message } => {
                    if self.active_upload.as_ref().is_some_and(|u| u.id == transfer_id) {
                        self.active_upload = None;
                    }
                    self.sending = false;
                    self.sending_thread = false;
                    self.notice = message.chars().take(450).collect();
                }
                Event::SlashCommands { team_id, commands } => {
                    if self.connected && self.slash_catalog_team == team_id {
                        self.slash_catalog = commands;
                    }
                }
                Event::SlashExecuted { channel_id, root_id, command, response } => {
                    let from_thread = !root_id.is_empty();
                    if from_thread { self.sending_thread = false; } else { self.sending = false; }
                    let draft_key = format!("{channel_id}:{root_id}");
                    if from_thread {
                        if self.channel_id == channel_id && self.thread_id == root_id
                            && self.thread_draft.trim() == command {
                            self.thread_draft.clear();
                        }
                        if self.thread_drafts.get(&draft_key)
                            .is_some_and(|text| text.trim() == command) {
                            self.thread_drafts.remove(&draft_key);
                        }
                    } else {
                        if self.channel_id == channel_id && self.draft.trim() == command {
                            self.draft.clear();
                        }
                        if self.drafts.get(&channel_id)
                            .is_some_and(|text| text.trim() == command) {
                            self.drafts.remove(&channel_id);
                        }
                    }
                    self.persist_drafts(true);
                    // Ephemeral server responses are not ordinary channel
                    // posts; show them locally without persisting their text.
                    if self.channel_id == channel_id {
                        self.slash_ephemeral = crate::slash_commands::safe_response_text(&response)
                            .map(|text| (channel_id, root_id, text));
                    }
                    self.notice = "Slash-команда выполнена".into();
                }
                Event::SlashFailed { channel_id, root_id, message } => {
                    if root_id.is_empty() { self.sending = false; }
                    else { self.sending_thread = false; }
                    if self.channel_id == channel_id
                        && self.thread_id == root_id {
                        self.notice = message.chars().take(400).collect();
                    }
                    // Preserve draft on failure; user can edit or retry it.
                }
                Event::Sent { transfer_id, channel_id, root_id, message, paths, priority } => {
                    if self.active_upload.as_ref().is_some_and(|u| u.id == transfer_id) {
                        self.active_upload = None;
                    }
                    let is_thread = root_id.as_deref().is_some_and(|root| !root.is_empty());
                    let key = attachment_context(&channel_id, root_id.as_deref());
                    // Never wipe a draft switched or modified during the async upload.
                    let unchanged_paths = self.pending_attachments.get(&key)
                        .map_or(paths.is_empty(), |pending| pending == &paths);
                    if unchanged_paths {
                        self.pending_attachments.remove(&key);
                        if is_thread {
                            let root = root_id.as_deref().unwrap_or_default();
                            let draft_key = format!("{channel_id}:{root}");
                            if self.channel_id == channel_id && self.thread_id == root
                                && self.thread_draft.trim() == message {
                                self.thread_draft.clear();
                            }
                            if self.thread_drafts.get(&draft_key)
                                .is_some_and(|text| text.trim() == message) {
                                self.thread_drafts.remove(&draft_key);
                            }
                        } else {
                            if self.channel_id == channel_id && self.draft.trim() == message {
                                self.draft.clear();
                                if self.priority_channel == channel_id
                                    && self.compose_priority == priority {
                                    self.compose_priority = ComposePriority::default();
                                }
                            }
                            if self.drafts.get(&channel_id)
                                .is_some_and(|text| text.trim() == message) {
                                self.drafts.remove(&channel_id);
                            }
                        }
                    }
                    if is_thread { self.sending_thread = false; }
                    else { self.sending = false; }
                    self.persist_drafts(true);
                    self.notice.clear();
                }
                Event::PostPeopleLoaded { request_id, users } => {
                    if let Some(viewer) = self.post_people_viewer.as_mut()
                        .filter(|viewer| viewer.request_id == request_id) {
                        viewer.loading = false;
                        for user in users {
                            viewer.names.insert(user.id.clone(),
                                format!("{} (@{})", user.label(), user.username));
                        }
                    }
                }
                Event::PostPeopleFailed { request_id, message } => {
                    if let Some(viewer) = self.post_people_viewer.as_mut()
                        .filter(|viewer| viewer.request_id == request_id) {
                        viewer.loading = false;
                        viewer.error = message.chars().take(320).collect();
                    }
                }
                Event::AckUpdated { post_id, acknowledged } => {
                    self.ack_pending.remove(&post_id);
                    let me = self.my_id.clone();
                    let now = Utc::now().timestamp_millis();
                    let sync_post = |post: &mut Post| {
                        crate::ack_state::apply_ack(post, &post_id, &me, acknowledged, now);
                    };
                    for post in &mut self.posts { sync_post(post); }
                    for post in &mut self.thread_posts { sync_post(post); }
                    for post in &mut self.search_posts { sync_post(post); }
                    for cached in self.recent_posts.values_mut() {
                        for post in cached { sync_post(post); }
                    }
                    self.notice = if acknowledged {
                        "Сообщение подтверждено на сервере".into()
                    } else { "Подтверждение снято на сервере".into() };
                }
                Event::AckFailed { post_id, message } => {
                    if self.ack_pending.remove(&post_id) {
                        self.notice = message.chars().take(400).collect();
                    }
                }
                Event::ForwardDone { source_post_id, target_channel_id } => {
                    if self.forward_source_id == source_post_id {
                        self.forward_busy = false;
                        self.forward_source_id.clear();
                        self.forward_comment.clear();
                        self.forward_error.clear();
                        self.forward_confirmed = false;
                        self.forward_selection = None;
                        let label = self.channels.iter().find(|c| c.id == target_channel_id)
                            .map(|ch| ch.label(&self.users, &self.my_id))
                            .unwrap_or_else(|| "выбранную переписку".into());
                        self.notice = format!("Сообщение успешно переслано в {label}");
                    }
                }
                Event::ForwardFailed { source_post_id, message } => {
                    if self.forward_source_id == source_post_id {
                        self.forward_busy = false;
                        self.forward_confirmed = false;
                        self.forward_error = message.chars().take(420).collect();
                    }
                }
                Event::ReminderSaved(post_id) => {
                    if self.reminder_post_id == post_id {
                        self.reminder_post_id.clear();
                        self.reminder_busy = false;
                        self.reminder_error.clear();
                        self.notice = "Напоминание установлено. В нужное время Mattermost отправит личное сообщение.".into();
                    }
                }
                Event::ReminderError { post_id, message } => {
                    if self.reminder_post_id == post_id {
                        self.reminder_busy = false;
                        self.reminder_error = message.chars().take(350).collect();
                    }
                }
                Event::ReactionChanged { post_id, emoji, added } => {
                    for post in self.posts.iter_mut().chain(&mut self.thread_posts)
                        .chain(&mut self.search_posts).filter(|p| p.id == post_id) {
                        post.set_reaction(&self.my_id, &emoji, added);
                    }
                    self.notice = format!("Реакция :{emoji}: {}", if added { "добавлена" } else { "снята" });
                    if added { self.quick_reactions.added(emoji); }
                }
                Event::OperationDone(message) => {
                    self.editing_id.clear(); self.delete_id.clear();
                    self.editing_focus_pending = false; self.notice = message;
                }
                Event::Disconnected => {
                    self.picker_items.clear();
                    self.picker_page = 0;
                    self.picker_loading = false;
                    self.picker_done = false;
                    self.picker_error = None;
                    self.emoji_picker_post = None;
                    self.quick_reactions = Default::default();
                    self.persist_drafts(true);
                    self.editing_id.clear();
                    self.editing_text.clear();
                    self.editing_focus_pending = false;
                    self.hovered_post_id = Default::default();
                    self.open_post_menu = None;
                    self.expanded_posts.clear();
                    self.slash_catalog_team.clear();
                    self.slash_catalog.clear();
                    self.slash_ephemeral = None;
                    self.reminder_post_id.clear(); self.reminder_busy = false;
                    self.reminder_error.clear();
                    self.forward_source_id.clear(); self.forward_comment.clear();
                    self.forward_selection = None; self.forward_confirmed = false;
                    self.forward_excerpt.clear(); self.forward_target_id.clear();
                    self.forward_busy = false; self.forward_error.clear();
                    self.ack_pending.clear();
                    self.post_people_viewer = None;
                    self.broadcast_pending = None;
                    self.broadcast_approved = None;
                    self.reset_notification_session();
                    self.connected = false; self.connecting = false;
                    self.sending = false; self.sending_thread = false;
                    if let Some(upload) = self.active_upload.take() {
                        upload.cancel.store(true, Ordering::Release);
                    }
                    self.mfa_phase = false;
                    self.password.clear(); self.otp.clear(); self.token.clear();
                    self.channel_id.clear(); self.thread_id.clear();
                    self.reset_history_state();
                    self.user_settings_open = false;
                    self.account_user = None; self.account_loading = false;
                    self.account_saving = false; self.account_error.clear();
                    self.account_notice.clear();
                    self.nav_back.clear(); self.nav_forward.clear(); self.nav_skip_record = false;
                    self.jump_target = None; self.jump_mode = false;
                    self.channels.clear(); self.posts.clear(); self.thread_posts.clear();
                    self.recent_posts.clear();
                    self.teams.clear(); self.membership.clear(); self.users.clear();
                    self.user_statuses.clear(); self.custom_statuses.clear(); self.avatars.clear(); self.avatar_requests.clear();
                    self.avatar_failures.clear(); self.file_infos.clear(); self.file_requests.clear();
                    self.missing_files.clear(); self.preview_failures.clear();
                    self.typing_users.clear(); self.last_typing_context.clear();
                    self.last_presence_refresh = Instant::now() - Duration::from_secs(120);
                    self.sidebar_team.clear(); self.sidebar_categories.clear();
                    self.category_collapsed.clear();
                    self.category_edit_open = false; self.category_edit_busy = false;
                    self.category_edit_team.clear(); self.category_edit_id.clear();
                    self.category_title_input.clear(); self.category_delete_confirm = None;
                    self.favorites.clear(); self.saved_ids.clear(); self.drafts.clear();
                    self.thread_drafts.clear(); self.pending_attachments.clear();
                    self.clipboard_owned.clear();
                    self.clipboard_epoch = self.clipboard_epoch.wrapping_add(1);
                    self.clipboard_pending = false;
                    self.local_preview_textures.clear();
                    self.local_preview_failed.clear();
                    self.local_preview_requested.clear();
                    self.draft_scope.clear();
                    self.draft_restoring = false; self.draft_ready = false;
                    self.draft_browser_open = false; self.last_draft_snapshot.clear();
                    self.schedule_compose_open = false; self.schedule_list_open = false;
                    self.schedule_creating = false; self.scheduled_loading = false;
                    self.schedule_edit_post = None;
                    self.schedule_message.clear(); self.schedule_channel.clear();
                    self.schedule_root.clear(); self.schedule_error.clear();
                    self.scheduled_posts.clear(); self.scheduled_team.clear();
                    self.scheduled_delete_confirm = None;
                    self.my_handle.clear(); self.emoji_picker_post = None;
                    self.emoji_results.clear(); self.search_filters_open = false;
                    self.custom_gallery_open = false; self.custom_emojis.clear();
                    self.emoji_images.clear();
                    self.emoji_animations.clear(); self.inline_emoji.clear();
                    self.inline_emoji_requested.clear(); self.emoji_image_requested.clear();
                    self.inline_emoji_failed.clear(); self.emoji_image_failed.clear();
                    self.emoji_creators.clear(); self.emoji_upload_name.clear();
                    self.emoji_delete_confirm = None;
                    self.dm_users.clear(); self.dm_selected.clear(); self.new_dm = false;
                    self.close_search_results();
                    self.search_mode_files = false;
                    self.search_text.clear(); self.search_extension.clear();
                    self.active_search_query.clear(); self.active_search_text.clear();
                    self.search_result_scope.clear(); self.search_filter_error.clear();
                    self.search_only_me = false; self.search_only_channel = false;
                    self.search_has_files = false; self.search_from_user.clear();
                    self.search_in_channel.clear(); self.search_on_date.clear();
                    self.search_after_date.clear(); self.search_before_date.clear();
                    self.directory_open = false; self.directory.clear();
                    self.create_open = false; self.invite_users.clear();
                    self.members_open = false; self.member_users.clear();
                    self.profile = None; self.leave_confirm = false;
                    self.settings_open = false; self.remove_member_confirm = None;
                    self.bookmarks.clear(); self.bookmarks_channel.clear();
                    self.bookmarks_open = false; self.bookmarks_error.clear();
                    self.bookmark_edit_id = None; self.bookmark_delete_confirm = None;
                    self.bookmark_name.clear(); self.bookmark_link.clear();
                    self.custom_open = false; self.custom_label.clear();
                    self.followed_open = false; self.followed_team.clear();
                    self.followed_threads.clear(); self.followed_roots.clear();
                    self.followed_page = 0; self.followed_total = 0;
                    self.followed_has_more = false; self.followed_loading = false;
                    self.followed_unread_only = false;
                    self.mention_users.clear(); self.mention_query.clear();
                    self.mention_active = false; self.mention_context.clear();
                    self.avatars.clear(); self.previews.clear();
                    self.close_image_viewer();
                    self.avatar_requests.clear(); self.avatar_failures.clear();
                    self.preview_requests.clear(); self.preview_failures.clear();
                    self.file_infos.clear(); self.file_requests.clear(); self.missing_files.clear();
                }
                Event::Error(e) => {
                    self.notice = e; self.connecting = false;
                    // Search requests have their own correlated failure event.
                    // Do not let unrelated background errors clear their spinner.
                    if self.saved_view || self.pinned_view { self.search_loading = false; }
                }
            }
        }
        for _ in 0..32 {
            let Some(event) = self.notification_service.next_event() else { break; };
            use crate::notifications::Event as ToastEvent;
            match event {
                ToastEvent::Shown { epoch, target, test } if epoch == self.notification_service.epoch() => {
                    if let Some(target) = target { self.last_alert = Some(target); }
                    if test { self.notice = "Windows принял тестовое уведомление. Нажми на него, чтобы проверить переход.".into(); }
                }
                ToastEvent::Activated { epoch, target } if epoch == self.notification_service.epoch() => {
                    if let Some(target) = target { self.open_notification_target(ctx, target); }
                    else {
                        self.restore_from_tray(ctx);
                        self.notice = "Переход из тестового уведомления работает".into();
                    }
                }
                ToastEvent::Failed { epoch, test, message } if epoch == self.notification_service.epoch() => {
                    if test { self.notice = format!("Не удалось показать уведомление Windows: {message}"); }
                }
                _ => {}
            }
        }
        self.update_notification_badge();
    }

    fn request_avatar(&mut self, id: &str) {
        if id.is_empty() || self.avatars.contains_key(id)
            || self.avatar_requests.contains(id) || self.avatar_requests.len() >= 30 {
            return;
        }
        if self.avatar_failures.get(id).is_some_and(|at| at.elapsed() < Duration::from_secs(120)) {
            return;
        }
        self.avatar_failures.remove(id);
        self.avatar_requests.insert(id.to_owned());
        self.command(Command::LoadAvatar(id.to_owned()));
    }

    fn refresh_dm_identities(&mut self, force: bool) {
        if !self.connected { return; }
        let refresh_status = force || self.last_presence_refresh.elapsed() >= Duration::from_secs(75);
        let mut ids = Vec::new();
        if let Some(ch) = self.channels.iter().find(|c| c.id == self.channel_id) {
            if let Some(peer) = direct_peer_id(ch, &self.my_id) {
                ids.push(peer.to_owned());
            }
        }
        for post in self.posts.iter().rev().take(18)
            .chain(self.thread_posts.iter().rev().take(8)) {
            if !post.user_id.is_empty() { ids.push(post.user_id.clone()); }
        }
        ids.extend(direct_peer_ids(&self.channels, &self.my_id, 200));
        let mut seen = HashSet::new();
        ids.retain(|id| seen.insert(id.clone()));
        // Image work can continue while the presence status refresh is throttled.
        for id in ids.iter().take(100) { self.request_avatar(id); }
        if refresh_status {
            self.last_presence_refresh = Instant::now();
            ids.truncate(48);
            if !ids.is_empty() { self.command(Command::LoadStatuses(ids)); }
        }
    }

    fn queue_visible_file_infos(&mut self) {
        let mut ids = Vec::new();
        let mut seen = HashSet::new();
        // Keep the newest visible discussion attachments first, without
        // enumerating the entire message history or server file directory.
        for post in self.thread_posts.iter().rev().take(45)
            .chain(self.posts.iter().rev().take(90)) {
            for id in post.file_ids.iter().take(8) {
                if seen.insert(id.clone()) {
                    ids.push(id.clone());
                }
                if ids.len() >= 90 { break; }
            }
            if ids.len() >= 90 { break; }
        }
        for id in ids {
            if self.file_requests.len() >= 24 { break; }
            if !self.file_infos.contains_key(&id)
                && !self.missing_files.get(&id)
                    .is_some_and(|at| at.elapsed() < Duration::from_secs(120))
                && self.file_requests.insert(id.clone()) {
                self.command(Command::LoadFileInfo(id));
            }
        }
    }

    fn emoji_needs_asset(&self, id: &str) -> bool {
        !id.is_empty()
            && !self.emoji_images.contains_key(id)
            && !self.emoji_animations.contains_key(id)
            && !self.emoji_image_requested.contains(id)
            && !self.emoji_image_failed.get(id)
                .is_some_and(|at| at.elapsed() < Duration::from_secs(120))
    }

    fn queue_emoji_asset(&mut self, id: String) {
        if self.emoji_image_requested.len() < 32 && self.emoji_needs_asset(&id) {
            self.emoji_image_failed.remove(&id);
            self.emoji_image_requested.insert(id.clone());
            self.command(Command::LoadEmojiImage(id));
        }
    }

    fn schedule_images(&mut self, posts: &[Post]) {
        let mut names = Vec::new();
        let mut image_ids = Vec::new();
        // Prefer the newest visible messages, not the oldest loaded history.
        for post in posts.iter().rev().take(90) {
            let mut candidates = shortcode_candidates(&post.message);
            for reaction in post.metadata.reactions.iter().take(24) {
                if emojis::get_by_shortcode(&reaction.emoji_name).is_none()
                    && !candidates.contains(&reaction.emoji_name) {
                    candidates.push(reaction.emoji_name.clone());
                }
            }
            for name in candidates {
                if let Some(id) = self.inline_emoji.get(&name) {
                    if image_ids.len() < 32 && self.emoji_needs_asset(id)
                        && !image_ids.contains(id) {
                        image_ids.push(id.clone());
                    }
                } else if names.len() < 32
                    && self.inline_emoji_requested.len() < 32
                    && !self.inline_emoji_requested.contains(&name)
                    && !self.inline_emoji_failed.get(&name)
                        .is_some_and(|at| at.elapsed() < Duration::from_secs(120))
                    && self.inline_emoji_requested.insert(name.clone()) {
                    names.push(name);
                }
            }
        }
        for chunk in names.chunks(8) {
            self.command(Command::ResolveInlineEmojis(chunk.to_vec()));
        }
        for id in image_ids { self.queue_emoji_asset(id); }
        for post in posts.iter().rev().take(90) {
            self.request_avatar(&post.user_id);
        }
    }

    fn emoji_texture<'a>(&'a self, emoji_id: &str, ctx: &egui::Context)
        -> Option<&'a egui::TextureHandle> {
        if let Some(animation) = self.emoji_animations.get(emoji_id) {
            if let Some((texture, delay)) = animation.current() {
                ctx.request_repaint_after(delay);
                return Some(texture);
            }
        }
        self.emoji_images.get(emoji_id)
    }

    fn connect(&mut self) {
        let auth = if self.token_mode && !self.mfa_phase {
            Authentication::Token(std::mem::take(&mut self.token))
        } else {
            Authentication::Password {
                login: self.login.clone(),
                // Keep the password only in memory until MFA completes.
                password: self.password.clone(),
                otp: std::mem::take(&mut self.otp),
            }
        };
        self.notice.clear(); self.connecting = true;
        self.command(Command::Connect { server: self.server.clone(), auth });
    }

    fn typing_label(&self, root_id: &str) -> Option<String> {
        let mut names = Vec::new();
        for (user, (channel_id, parent, at)) in &self.typing_users {
            if channel_id == &self.channel_id && parent == root_id
                && at.elapsed() < Duration::from_secs(5) {
                names.push(self.users.get(user)
                    .cloned().unwrap_or_else(|| "Участник".into()));
            }
        }
        names.sort(); names.dedup(); names.truncate(3);
        if names.is_empty() { None }
        else if names.len() == 1 { Some(format!("{} печатает…", names[0])) }
        else { Some(format!("{} печатают…", names.join(", "))) }
    }

    fn thread_draft_key(&self) -> String {
        format!("{}:{}", self.channel_id, self.thread_id)
    }

    fn stash_thread_draft(&mut self) {
        if self.channel_id.is_empty() || self.thread_id.is_empty() { return; }
        let key = self.thread_draft_key();
        if self.thread_draft.trim().is_empty() {
            self.thread_drafts.remove(&key);
        } else {
            self.thread_drafts.insert(key, self.thread_draft.clone());
        }
    }

    fn switch_thread(&mut self, root: String) {
        self.stash_thread_draft();
        if self.thread_id != root {
            self.editing_id.clear();
            self.editing_text.clear();
            self.editing_focus_pending = false;
            self.hovered_post_id = Default::default();
            self.open_post_menu = None;
            self.expanded_posts.clear();
        }
        self.slash_ephemeral = None;
        self.reminder_post_id.clear(); self.reminder_busy = false;
        self.reminder_error.clear();
        if !self.forward_busy {
            self.forward_source_id.clear();
            self.forward_comment.clear();
            self.forward_selection = None;
            self.forward_confirmed = false;
            self.forward_error.clear();
        }
        self.thread_id = root;
        self.thread_draft = if self.thread_id.is_empty() { String::new() }
            else { self.thread_drafts.get(&self.thread_draft_key())
                .cloned().unwrap_or_default() };
    }

    fn draft_snapshot(&self) -> HashMap<String, String> {
        let mut result = HashMap::new();
        for (id, text) in &self.drafts {
            if !text.trim().is_empty() {
                result.insert(format!("c:{id}"), text.clone());
            }
        }
        if !self.channel_id.is_empty() {
            let id = format!("c:{}", self.channel_id);
            if self.draft.trim().is_empty() { result.remove(&id); }
            else { result.insert(id, self.draft.clone()); }
        }
        for (id, text) in &self.thread_drafts {
            if !text.trim().is_empty() {
                result.insert(format!("t:{id}"), text.clone());
            }
        }
        if !self.thread_id.is_empty() && !self.channel_id.is_empty() {
            let id = format!("t:{}", self.thread_draft_key());
            if self.thread_draft.trim().is_empty() { result.remove(&id); }
            else { result.insert(id, self.thread_draft.clone()); }
        }
        crate::draft_store::filter_drafts(result)
    }

    /// Coalesce all editor changes and send only changed snapshots to the
    /// background DPAPI writer. No encryption or filesystem work on UI thread.
    fn persist_drafts(&mut self, force: bool) {
        if !self.draft_ready || self.draft_scope.is_empty() { return; }
        if !force && self.last_draft_scan.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_draft_scan = Instant::now();
        let snapshot = self.draft_snapshot();
        if !force && snapshot == self.last_draft_snapshot { return; }
        if self.draft_store.save(self.draft_scope.clone(), snapshot.clone()) {
            self.last_draft_snapshot = snapshot;
        }
    }

    fn handle_draft_events(&mut self) {
        while let Some(event) = self.draft_store.try_recv() {
            match event {
                DraftResponse::Loaded { account, drafts } => {
                    if account != self.draft_scope || !self.draft_restoring { continue; }
                    self.draft_restoring = false;
                    for (key, text) in drafts {
                        if let Some(id) = key.strip_prefix("c:") {
                            self.drafts.entry(id.to_owned()).or_insert(text);
                        } else if let Some(id) = key.strip_prefix("t:") {
                            self.thread_drafts.entry(id.to_owned()).or_insert(text);
                        }
                    }
                    if !self.channel_id.is_empty() && self.draft.is_empty() {
                        self.draft = self.drafts.get(&self.channel_id)
                            .cloned().unwrap_or_default();
                    }
                    if !self.thread_id.is_empty() && self.thread_draft.is_empty() {
                        self.thread_draft = self.thread_drafts.get(&self.thread_draft_key())
                            .cloned().unwrap_or_default();
                    }
                    self.last_draft_snapshot = self.draft_snapshot();
                    self.draft_ready = true;
                    // Silent success; no persistent footer.
                }
                DraftResponse::Failed(message) => {
                    self.notice = message;
                    self.draft_ready = false;
                }
            }
        }
    }

    fn clear_saved_drafts(&mut self) {
        self.drafts.clear();
        self.thread_drafts.clear();
        self.draft.clear();
        self.thread_draft.clear();
        self.last_draft_snapshot.clear();
        if !self.draft_scope.is_empty() && self.draft_ready {
            self.draft_store.clear(self.draft_scope.clone());
        }
        self.notice = "Черновики очищены".into();
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        if !self.tray.as_ref().is_some_and(SystemTray::can_hide) {
            self.notice = "Трей Windows недоступен — окно остаётся открытым".into();
            return;
        }
        self.persist_drafts(true);
        self.persist_preferences(true);
        self.tray_hidden = self.tray.as_ref().is_some_and(SystemTray::hide);
        if !self.tray_hidden {
            self.notice = "Не удалось свернуть окно в трей".into();
        }
        ctx.request_repaint();
    }

    fn restore_from_tray(&mut self, ctx: &egui::Context) {
        self.tray_hidden = false;
        self.start_hidden = false;
        if let Some(tray) = self.tray.as_ref() {
            tray.restore();
        } else {
            // Visible fallback if native tray initialization failed.
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        ctx.request_repaint();
    }

    fn poll_tray(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if !self.tray_attempted {
            self.tray_attempted = true;
            match SystemTray::new(ctx.clone(), frame, self.tray_activation) {
                Ok(manager) => self.tray = Some(manager),
                Err(message) => {
                    self.start_hidden = false;
                    self.notice = format!("Трей недоступен: {message}");
                }
            }
            // eframe shows the root window after its first pass. Do not hide
            // until the next pass, when initialization is complete.
            ctx.request_repaint();
            return;
        }
        if self.tray.as_ref().is_some_and(|tray| !tray.is_alive()) {
            self.restore_from_tray(ctx);
            self.tray.take();
            self.notice = "Работа трея прервана — окно восстановлено".into();
        }
        if self.tray.is_none() && crate::system_tray::take_activation(self.tray_activation) {
            self.restore_from_tray(ctx);
        }
        if self.tray_hidden && self.tray.as_ref().is_some_and(|tray| !tray.is_hidden()) {
            self.tray_hidden = false;
        }
        // Process a whole bounded batch before the optional initial hide.
        for _ in 0..32 {
            let action = self.tray.as_ref().and_then(SystemTray::next_action);
            let Some(action) = action else { break };
            match action {
                TrayAction::Show => self.restore_from_tray(ctx),
                TrayAction::Hide => {
                    self.start_hidden = false;
                    self.hide_to_tray(ctx);
                }
                TrayAction::OpenLastAlert => {
                    self.restore_from_tray(ctx);
                    if let Some(target) = self.last_alert.clone() {
                        self.open_notification_target(ctx, target);
                    }
                }
                TrayAction::ToggleNotifications => {
                    self.notifications_enabled = !self.notifications_enabled;
                    self.sync_notification_policy();
                    self.persist_preferences(true);
                }
                TrayAction::Quit => {
                    self.tray_quitting = true;
                    self.start_hidden = false;
                    self.tray_hidden = false;
                    self.persist_preferences(true);
                    self.persist_drafts(true);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }
        if std::mem::take(&mut self.start_hidden) {
            self.hide_to_tray(ctx);
        }
    }

    fn select_sidebar_team(&mut self, team: String) {
        if self.team_id == team { return; }
        self.team_id.clone_from(&team);
        self.sidebar_categories.clear();
        self.sidebar_team.clear();
        if !team.is_empty() {
            self.command(Command::LoadSidebarCategories(team));
        }
    }


    fn jump_unread_channel(&mut self, reverse: bool) {
        let mut order = Vec::new();
        let mut seen = HashSet::new();
        if self.sidebar_team == self.team_id {
            for category in &self.sidebar_categories {
                for id in &category.channel_ids {
                    if self.channels.iter().any(|ch| ch.id == *id
                        && is_visible(ch, &self.team_id, "", false, false, &self.users, &self.my_id))
                        && seen.insert(id.clone()) {
                        order.push(id.clone());
                    }
                }
            }
        }
        for ch in &self.channels {
            if is_visible(ch, &self.team_id, "", false, false, &self.users, &self.my_id)
                && seen.insert(ch.id.clone()) {
                order.push(ch.id.clone());
            }
        }
        let unread: HashSet<String> = self.channels.iter().filter(|ch|
            self.membership.get(&ch.id).is_some_and(|m|
                ch.total_msg_count > m.msg_count || m.mention_count > 0)
        ).map(|ch| ch.id.clone()).collect();
        if let Some(id) = next_unread_id(&order, &self.channel_id, &unread, reverse) {
            self.open_channel(id);
        } else {
            self.notice = "Других непрочитанных каналов нет".into();
        }
    }

    fn go_back(&mut self) {
        if let Some(id) = self.nav_back.pop() {
            remember_channel(&mut self.nav_forward, &self.channel_id);
            self.nav_skip_record = true;
            self.open_channel(id);
        }
    }

    fn go_forward(&mut self) {
        if let Some(id) = self.nav_forward.pop() {
            remember_channel(&mut self.nav_back, &self.channel_id);
            self.nav_skip_record = true;
            self.open_channel(id);
        }
    }

    fn request_older_history(&mut self) {
        if self.channel_id.is_empty() || self.history_loading || self.history_exhausted {
            return;
        }
        // Anchor the previously oldest row when a new page arrives,
        // preventing jump-to-top after prepending history.
        self.history_anchor_pending = self.posts.iter()
            .find(|post| post.delete_at == 0 && post.is_channel_root())
            .map(|post| post.id.clone());
        self.history_loading = true;
        self.command(Command::LoadOlder);
    }

    fn reset_history_state(&mut self) {
        self.history_loading = false;
        self.history_exhausted = false;
        self.history_browsing = false;
        self.history_anchor_pending = None;
        self.history_anchor = None;
        self.history_scroll_latest = false;
    }

    fn open_channel(&mut self, id: String) {
        if self.channel_id == id { self.nav_skip_record = false; return; }
        self.new_messages_marker = self.channels.iter().find(|ch| ch.id == id)
            .and_then(|ch| self.membership.get(&id)
                .and_then(|member| crate::new_messages::on_open(ch, member)))
            .map(|at| (id.clone(), at));
        self.unread_scroll_pending = self.new_messages_marker.is_some();
        self.editing_id.clear();
        self.editing_text.clear();
        self.editing_focus_pending = false;
        self.hovered_post_id = Default::default();
        self.open_post_menu = None;
        self.expanded_posts.clear();
        self.slash_ephemeral = None;
        self.reminder_post_id.clear(); self.reminder_busy = false;
        self.reminder_error.clear();
        if !self.forward_busy {
            self.forward_source_id.clear();
            self.forward_comment.clear();
            self.forward_selection = None;
            self.forward_confirmed = false;
            self.forward_error.clear();
        }
        self.post_people_viewer = None;
        self.broadcast_pending = None;
        self.broadcast_approved = None;
        if !std::mem::take(&mut self.nav_skip_record) {
            remember_channel(&mut self.nav_back, &self.channel_id);
            self.nav_forward.clear();
        }
        self.stash_thread_draft();
        if !self.channel_id.is_empty() {
            if self.draft.trim().is_empty() { self.drafts.remove(&self.channel_id); }
            else { self.drafts.insert(self.channel_id.clone(), self.draft.clone()); }
        }
        let restore = self.drafts.get(&id).cloned().unwrap_or_default();
        self.channel_id = id.clone();
        self.reset_history_state();
        self.thread_id.clear(); self.thread_posts.clear();
        self.posts = self.recent_posts.get(&id).cloned().unwrap_or_default();
        self.close_search_results();
        self.members_open = false; self.leave_confirm = false;
        self.bookmarks.clear(); self.bookmarks_channel.clear();
        self.bookmarks_open = false; self.bookmarks_error.clear();
        self.bookmark_edit_id = None; self.bookmark_delete_confirm = None;
        self.bookmark_name.clear(); self.bookmark_link.clear();
        self.jump_target = None; self.jump_mode = false;
        self.draft = restore; self.thread_draft.clear();
        self.command(Command::SelectChannel(id.clone()));
        self.command(Command::LoadBookmarks(id));
    }

    fn close_search_results(&mut self) {
        self.search_request_id = self.search_request_id.wrapping_add(1);
        self.search_open = false;
        self.search_loading = false;
        self.search_posts.clear();
        self.file_search_hits.clear();
        self.search_result_files = false;
        self.search_result_error.clear();
        self.active_search_query.clear();
        self.active_search_text.clear();
        self.search_result_scope.clear();
        self.saved_view = false;
        self.pinned_view = false;
    }

    fn accept_search_result(&self, request_id: u64) -> bool {
        crate::advanced_search::accept_response(self.search_request_id, request_id,
            self.connected && self.search_open && !self.saved_view && !self.pinned_view)
    }

    fn search(&mut self) {
        let current_channel = if self.search_only_channel {
            // Mattermost in: accepts the channel slug (name), not its
            // opaque API channel ID. Avoid returning silently empty search.
            self.channels.iter().find(|ch| ch.id == self.channel_id)
                .map(|ch| ch.name.as_str()).unwrap_or("")
        } else { self.search_in_channel.trim() };
        let author = if self.search_only_me {
            self.my_handle.as_str()
        } else { self.search_from_user.trim() };
        if (self.search_only_channel && current_channel.is_empty())
            || (self.search_only_me && author.is_empty()) {
            self.search_filter_error = "Выбранный фильтр недоступен: открой канал или дождись загрузки профиля.".into();
            self.search_filters_open = true;
            return;
        }
        let facets = crate::advanced_search::SearchFacets {
            author: (!author.is_empty()).then_some(author),
            channel: (!current_channel.is_empty()).then_some(current_channel),
            after: &self.search_after_date,
            before: &self.search_before_date,
            on: &self.search_on_date,
            files: self.search_has_files,
        };
        let query = if self.search_mode_files {
            crate::advanced_search::build_file_search_query(&self.search_text, facets, &self.search_extension)
        } else { crate::advanced_search::build_search_query(&self.search_text, facets) };
        let terms = match query {
            Ok(terms) => {
                self.search_filter_error.clear();
                terms
            }
            Err(message) => {
                self.search_filter_error = message;
                self.search_filters_open = true;
                return;
            }
        };
        // A selected current channel pins file search to its actual team
        // rather than accidentally matching a same-named channel elsewhere.
        let team_id = if self.search_only_channel {
            self.channels.iter().find(|ch| ch.id == self.channel_id)
                .map(|ch| ch.team_id.clone()).filter(|id| !id.is_empty())
        } else {
            (!self.team_id.is_empty()).then(|| self.team_id.clone())
        };
        let scope = team_id.as_ref().map(|id| self.teams.iter().find(|team| &team.id == id)
            .map(|team| team.label().to_owned()).unwrap_or_else(|| "Выбранная команда".into()))
            .unwrap_or_else(|| "Все доступные команды".into());
        self.close_search_results();
        self.active_search_query = terms.clone();
        self.active_search_text = self.search_text.clone();
        self.search_result_files = self.search_mode_files;
        self.search_result_scope = scope;
        self.search_open = true; self.search_loading = true;
        self.switch_thread(String::new());
        let request_id = self.search_request_id;
        if self.search_result_files {
            self.command(Command::SearchFiles { request_id, team_id, terms });
        } else {
            self.command(Command::Search { request_id, terms });
        }
    }

    fn open_schedule_composer(&mut self, thread: bool) {
        let text = if thread { &self.thread_draft } else { &self.draft };
        if text.trim().is_empty() || self.channel_id.is_empty() { return; }
        let local = Local::now() + chrono::Duration::hours(1);
        self.schedule_date = local.format("%Y-%m-%d").to_string();
        self.schedule_time = local.format("%H:%M").to_string();
        self.schedule_channel = self.channel_id.clone();
        self.schedule_root = if thread { self.thread_id.clone() } else { String::new() };
        self.schedule_message = text.clone();
        self.schedule_error.clear();
        self.schedule_creating = false;
        self.schedule_edit_post = None;
        self.schedule_compose_open = true;
    }

    fn open_schedule_editor(&mut self, post: ScheduledPost) {
        if !post.can_edit_as_text() || post.user_id != self.my_id {
            self.notice = "Это сообщение нельзя безопасно редактировать в Lite".into();
            return;
        }
        let Some(time) = DateTime::<Utc>::from_timestamp_millis(post.scheduled_at) else {
            self.notice = "Время запланированного сообщения некорректно".into();
            return;
        };
        let local = time.with_timezone(&Local);
        self.schedule_channel = post.channel_id.clone();
        self.schedule_root = post.root_id.clone();
        self.schedule_message = post.message.clone();
        self.schedule_date = local.format("%Y-%m-%d").to_string();
        self.schedule_time = local.format("%H:%M").to_string();
        self.schedule_error.clear();
        self.schedule_creating = false;
        self.schedule_edit_post = Some(post);
        self.schedule_compose_open = true;
    }

    fn open_scheduled_list(&mut self) {
        let team = if self.team_id.is_empty() {
            self.teams.first().map(|t| t.id.clone()).unwrap_or_default()
        } else { self.team_id.clone() };
        if team.is_empty() {
            self.notice = "Сначала выбери команду".into();
            return;
        }
        self.scheduled_team = team.clone();
        self.scheduled_posts.clear();
        self.scheduled_loading = true;
        self.schedule_list_open = true;
        self.command(Command::LoadScheduledPosts(team));
    }

    fn stage_clipboard_image(&mut self, context: String, file: CapturedImage) {
        if !self.connected {
            return;
        }
        if self.active_upload.as_ref().is_some_and(|upload| upload.context == context) {
            self.notice = "Заверши отправку, прежде чем добавлять скриншот в этот черновик".into();
            return;
        }
        if !self.pending_attachments.contains_key(&context)
            && self.pending_attachments.len() >= 24 {
            self.notice = "Слишком много черновиков с вложениями".into();
            return;
        }
        let path = file.path.clone();
        let valid = std::fs::metadata(&path).ok()
            .is_some_and(|meta| meta.is_file() && meta.len() > 0
                && meta.len() <= 8 * 1024 * 1024);
        if !valid {
            self.notice = "Временный PNG отсутствует или превышает 8 МиБ".into();
            return;
        }
        let staged = self.pending_attachments.entry(context.clone()).or_default();
        if staged.len() >= 5 {
            self.notice = "Максимум 5 вложений в одном сообщении".into();
            return;
        }
        if staged.contains(&path) {
            return;
        }
        staged.push(path.clone());
        self.clipboard_owned.insert(path, file);
        self.notice = if context == self.attachment_key(false)
            || context == self.attachment_key(true) {
            "Скриншот добавлен в черновик. Нажми «Отправить», когда будешь готов.".into()
        } else {
            "Скриншот добавлен в исходный черновик. Вернись к диалогу для просмотра.".into()
        };
    }

    fn poll_clipboard_images(&mut self, ctx: &egui::Context) {
        for _ in 0..3 {
            let Some(result) = self.clipboard_capture.next() else { break };
            match result {
                CaptureResult::Image { generation, context, file } => {
                    if generation == self.clipboard_epoch && self.connected {
                        self.clipboard_pending = false;
                        self.stage_clipboard_image(context, file);
                        ctx.request_repaint();
                    }
                    // Old-session captures are dropped here, removing temporary PNGs.
                }
                CaptureResult::Empty { generation, explicit } => {
                    if generation == self.clipboard_epoch {
                        self.clipboard_pending = false;
                        if explicit {
                            self.notice = "В буфере обмена нет изображения. Для текста используй обычный Ctrl+V.".into();
                        }
                    }
                }
                CaptureResult::Failed { generation, message } => {
                    if generation == self.clipboard_epoch {
                        self.clipboard_pending = false;
                        self.notice = message.into();
                    }
                }
            }
        }
        if self.clipboard_pending {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn poll_local_previews(&mut self, ctx: &egui::Context) {
        // Unstage / logout evicts textures, including paths no longer visible.
        // Never store absolute paths or decoded image data on disk.
        let staged: HashSet<PathBuf> = self.pending_attachments.values()
            .flat_map(|paths| paths.iter().cloned()).collect();
        // Clean up only files owned by this application. Keep them alive while
        // staging; a successful send or explicit unstage releases TempPath.
        self.clipboard_owned.retain(|path, _| staged.contains(path));
        self.local_preview_textures.retain(|path, _| staged.contains(path));
        self.local_preview_failed.retain(|path| staged.contains(path));

        for _ in 0..8 {
            let Some((path, result)) = self.local_previewer.next() else { break };
            self.local_preview_requested.remove(&path);
            if !self.connected || !staged.contains(&path) { continue; }
            match result {
                Some(pixels) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        pixels.size, &pixels.rgba);
                    let texture = ctx.load_texture(
                        "local-staged-preview", image, egui::TextureOptions::LINEAR);
                    if self.local_preview_textures.len() >= 12
                        && !self.local_preview_textures.contains_key(&path) {
                        if let Some(old) = self.local_preview_textures.keys().next().cloned() {
                            self.local_preview_textures.remove(&old);
                        }
                    }
                    self.local_preview_textures.insert(path, texture);
                    ctx.request_repaint();
                }
                None => {
                    if self.local_preview_failed.len() >= 64 {
                        self.local_preview_failed.clear();
                    }
                    self.local_preview_failed.insert(path);
                }
            }
        }
        if !self.local_preview_requested.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn attachment_key(&self, thread: bool) -> String {
        attachment_context(&self.channel_id,
            if thread { Some(&self.thread_id) } else { None })
    }

    fn queue_attachments(&mut self, thread: bool, paths: Vec<PathBuf>) {
        if !self.connected || self.channel_id.is_empty() { return; }
        let key = self.attachment_key(thread);
        if !self.pending_attachments.contains_key(&key)
            && self.pending_attachments.len() >= 24 {
            self.notice = "Слишком много каналов с ожидающими вложениями".into();
            return;
        }
        let pending = self.pending_attachments.entry(key).or_default();
        let mut errors = 0usize;
        for path in paths.into_iter().take(10) {
            if pending.len() >= 5 { errors += 1; continue; }
            if pending.contains(&path) { continue; }
            let valid = std::fs::metadata(&path).ok()
                .is_some_and(|meta| meta.is_file()
                    && meta.len() > 0 && meta.len() <= 200 * 1024 * 1024);
            if valid { pending.push(path); } else { errors += 1; }
        }
        if errors > 0 {
            self.notice = format!("Не добавлено файлов: {errors}. До 5 вложений по 200 МиБ каждое.");
        } else if !pending.is_empty() {
            self.notice = "Файлы прикреплены к черновику. Для отправки нажми «Отправить».".into();
        }
    }

    fn active_slash_team(&self) -> String {
        self.channels.iter().find(|ch| ch.id == self.channel_id)
            .map(|ch| ch.team_id.clone())
            .filter(|id| !id.is_empty())
            .or_else(|| (!self.team_id.is_empty()).then(|| self.team_id.clone()))
            .or_else(|| self.teams.first().map(|team| team.id.clone()))
            .unwrap_or_default()
    }

    fn send(&mut self, thread: bool) {
        // Priority choices are scoped to the visible channel and cannot leak
        // into a different channel or a reply composer.
        let priority = if !thread && self.priority_channel == self.channel_id {
            self.compose_priority
        } else { ComposePriority::default() };
        let text = if thread { &self.thread_draft } else { &self.draft };
        let key = self.attachment_key(thread);
        let paths = self.pending_attachments.get(&key).cloned().unwrap_or_default();
        // One in-flight send at a time; the worker serializes HTTP requests.
        if (text.trim().is_empty() && paths.is_empty())
            || self.sending || self.sending_thread || self.channel_id.is_empty() { return; }
        // /command is not a normal chat post. Invoke the user-level Mattermost
        // endpoint with the original argument string, even in DM/group DMs.
        if crate::slash_commands::is_command(text.trim()) {
            if priority.level != PriorityLevel::Normal {
                self.notice = "Slash-команда не является сообщением. Сначала выберите обычный приоритет.".into();
                return;
            }
            if !paths.is_empty() {
                self.notice = "Slash-команды не поддерживают вложения. Убери файлы или отправь их отдельным сообщением.".into();
                return;
            }
            let command = text.trim().to_owned();
            self.command(Command::ExecuteSlash {
                channel_id: self.channel_id.clone(),
                team_id: self.active_slash_team(),
                root_id: if thread { self.thread_id.clone() } else { String::new() },
                command
            });
            if thread { self.sending_thread = true; } else { self.sending = true; }
            return;
        }
        // Warn before any mass mention in a public/private channel. A click
        // to confirm only authorizes this exact channel/thread/text snapshot.
        let regular_channel = self.channels.iter().any(|ch|
            ch.id == self.channel_id && matches!(ch.kind.as_str(), "O" | "P"));
        if regular_channel {
            let mentions = crate::broadcast_mentions::find_broadcasts(text.trim());
            if !mentions.is_empty() {
                let confirmation = BroadcastConfirmation {
                    channel_id: self.channel_id.clone(),
                    root_id: if thread { self.thread_id.clone() } else { String::new() },
                    text: text.trim().to_owned(),
                    mentions, thread,
                };
                if self.broadcast_approved.as_ref() != Some(&confirmation) {
                    self.broadcast_pending = Some(confirmation);
                    return;
                }
            }
        }
        self.broadcast_approved = None;
        self.next_transfer_id = self.next_transfer_id.wrapping_add(1).max(1);
        let transfer_id = self.next_transfer_id;
        let cancelled = Arc::new(AtomicBool::new(false));
        if !paths.is_empty() {
            let total = paths.iter().filter_map(|p| std::fs::metadata(p).ok())
                .map(|metadata| metadata.len()).sum();
            self.active_upload = Some(UploadView {
                id: transfer_id, context: key, bytes: 0, total,
                publishing: false, cancelling: false,
                cancel: Arc::clone(&cancelled),
            });
        }
        self.command(Command::Send {
            transfer_id, cancelled,
            channel_id: self.channel_id.clone(), message: text.trim().to_owned(),
            root_id: if thread { Some(self.thread_id.clone()) } else { None },
            paths, priority
        });
        if thread { self.sending_thread = true; } else { self.sending = true; }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Thread(id) => {
                self.switch_thread(id.clone()); self.thread_posts.clear();
                self.close_search_results(); self.command(Command::OpenThread(id));
            }
            Action::React(id) => self.command(Command::React { post_id: id, emoji: "thumbsup".into() }),
            Action::ReactEmoji(id, emoji) => self.command(Command::React { post_id: id, emoji }),
            Action::EmojiPicker(post_id) => {
                self.emoji_picker_post = Some(post_id);
                self.emoji_query.clear();
                self.emoji_results.clear();
                self.emoji_tab = 0;
            },
            Action::Quote(message, thread) => {
                let draft = if thread { &mut self.thread_draft } else { &mut self.draft };
                append_quoted_reply(draft, &message);
                self.persist_drafts(true);
            },
            Action::QuoteInThread { root_id, message } => {
                if self.thread_id != root_id {
                    self.switch_thread(root_id.clone());
                    self.thread_posts.clear();
                    self.close_search_results();
                    self.command(Command::OpenThread(root_id));
                }
                append_quoted_reply(&mut self.thread_draft, &message);
                self.persist_drafts(true);
            },
            Action::Edit(id, text) => {
                self.editing_id = id;
                self.editing_text = text;
                self.editing_focus_pending = true;
                self.editing_preview = false;
            }
            Action::Save(id) => {
                if !self.editing_text.trim().is_empty() {
                    self.command(Command::EditPost { post_id: id, message: self.editing_text.trim().into() });
                }
            }
            Action::Forward { post_id, source_channel, preview, selection } => {
                if self.forward_busy { return; }
                let choice = self.channels.iter()
                    .find(|ch| ch.id == source_channel)
                    .and_then(|source| {
                        self.channels.iter()
                            .find(|dest| self.membership.contains_key(&dest.id)
                                && crate::message_forward::forwardable_target(source, dest))
                            .map(|_| source.team_id.clone())
                    });
                if let Some(team) = choice {
                    self.forward_source_id = post_id;
                    self.forward_source_channel = source_channel;
                    self.forward_source_team = team;
                    self.forward_excerpt = preview;
                    self.forward_target_id.clear();
                    self.forward_selection = Some(selection);
                    self.forward_filter.clear();
                    self.forward_comment.clear();
                    self.forward_error.clear();
                    self.forward_busy = false;
                    self.forward_confirmed = false;
                } else {
                    self.notice = "Нет другой доступной переписки для пересылки".into();
                }
            }
            Action::ShowPostPeople(snapshot) => {
                self.people_request_id = self.people_request_id.wrapping_add(1).max(1);
                let ids = snapshot.visible_user_ids();
                let names = ids.iter().filter_map(|id|
                    self.users.get(id).map(|label| (id.clone(), label.clone())))
                    .collect();
                self.post_people_viewer = Some(PostPeopleViewer {
                    request_id: self.people_request_id,
                    snapshot,
                    names,
                    loading: !ids.is_empty(),
                    error: String::new(),
                });
                if !ids.is_empty() {
                    self.command(Command::LoadPostPeople {
                        request_id: self.people_request_id, ids
                    });
                }
            }
            Action::Ack(post_id, acknowledged) => {
                if self.ack_pending.insert(post_id.clone()) {
                    self.command(Command::SetPostAck { post_id, acknowledged });
                }
            }
            Action::Remind(post_id) => {
                let next = Local::now() + chrono::Duration::hours(1);
                self.reminder_post_id = post_id;
                self.reminder_date = next.format("%Y-%m-%d").to_string();
                self.reminder_time = next.format("%H:%M").to_string();
                self.reminder_busy = false;
                self.reminder_error.clear();
            }
            Action::CancelEdit => {
                self.editing_id.clear(); self.editing_text.clear();
                self.editing_focus_pending = false;
            }
            Action::Delete(id) => self.delete_id = id,
            Action::ConfirmDelete(id) => self.command(Command::DeletePost(id)),
            Action::CancelDelete => self.delete_id.clear(),
            Action::Channel(id) => self.open_channel(id),
            Action::Profile(id) => self.command(Command::LoadUserProfile(id)),
            Action::Jump(channel_id, post_id) => {
                self.command(Command::JumpToPost { channel_id, post_id });
            },
            Action::JumpThread { channel_id, root_id, post_id } => {
                self.command(Command::JumpToReply { channel_id, root_id, post_id });
            },
            Action::Saved(id, enabled) => {
                self.command(Command::ToggleSaved { post_id: id, enabled });
            }
            Action::Pin(post_id, pin) => {
                self.command(Command::PinPost { post_id, pin });
            }
            Action::MarkUnread(post_id) => self.command(Command::MarkPostUnread(post_id)),
            Action::File(file_id) => self.command(Command::FileName(file_id)),
            Action::OpenImage(file_id) => self.open_image_viewer(file_id),
        }
    }

    fn open_image_viewer(&mut self, file_id: String) {
        if file_id.is_empty() { return; }
        self.image_view_id = file_id.clone();
        self.image_view_scope = Some((self.channel_id.clone(), self.thread_id.clone()));
        self.image_view_loading = true;
        self.image_view_zoom = 1.0;
        self.image_view_failed = false;
        self.image_view_texture = None;
        self.command(Command::LoadImageViewer(file_id));
    }

    fn close_image_viewer(&mut self) {
        self.image_view_id.clear();
        self.image_view_scope = None;
        self.image_view_texture = None;
        self.image_view_loading = false;
        self.image_view_failed = false;
    }

    fn login_screen(&mut self, ctx: &egui::Context) {
        // Public branding is downloaded once from the official FinTechRobot asset host.
        // No access token, server URL or login data is sent with these requests.
        if !self.branding_started {
            self.branding_started = true;
            let (tx, rx) = std::sync::mpsc::channel();
            self.branding_rx = Some(rx);
            std::thread::spawn(move || {
                use std::io::Read;
                const ASSETS: [(bool, &str); 2] = [
                    (true, "https://static.tildacdn.com/tild3233-3061-4638-a334-383663636531/Robot.png"),
                    (false, "https://static.tildacdn.com/tild3962-6137-4662-b033-363434656138/FTR_logo_4.png"),
                ];
                let Ok(client) = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(7)).build() else { return };
                for (is_robot, url) in ASSETS {
                    let Ok(res) = client.get(url).send() else { continue };
                    if !res.status().is_success()
                        || res.content_length().is_some_and(|n| n > 1_000_000) { continue; }
                    let mut data = Vec::new();
                    if res.take(1_000_001).read_to_end(&mut data).is_ok()
                        && data.len() <= 1_000_000 {
                        let _ = tx.send((is_robot, data));
                    }
                }
            });
        }
        if let Some(rx) = self.branding_rx.as_ref() {
            while let Ok((robot, data)) = rx.try_recv() {
                if let Some(img) = texture_from_bytes(ctx, &data, 640,
                    if robot { "fintech-robot-mascot" } else { "fintech-robot-logo" }) {
                    if robot { self.branding_robot = Some(img); }
                    else { self.branding_logo = Some(img); }
                }
            }
        }
        if self.branding_robot.is_none() || self.branding_logo.is_none() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(12, 24, 36))
                .inner_margin(egui::Margin::same(22)))
            .show(ctx, |ui| {
                let max = ui.available_width();
                ui.vertical_centered(|ui| {
                    ui.add_space(10.0);
                    if let Some(logo) = &self.branding_logo {
                        ui.image((logo.id(), egui::vec2(336.0, 46.0)));
                    } else {
                        ui.heading(RichText::new("◢  ФинТехРобот")
                            .size(30.0).color(Color32::WHITE).strong());
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new("FINTECHROBOT  /  CHAT")
                        .size(12.0).color(Color32::from_rgb(105, 214, 203)).strong());
                    ui.add_space(16.0);
                });
                let wide = max >= 760.0;
                if wide {
                    ui.columns(2, |columns| {
                        branding_hero(&mut columns[0], self.branding_robot.as_ref());
                        self.login_form(&mut columns[1]);
                    });
                } else {
                    ui.vertical_centered(|ui| {
                        if let Some(robot) = &self.branding_robot {
                            ui.image((robot.id(), egui::vec2(100.0, 100.0)));
                        } else {
                            ui.label(RichText::new("🤖").size(45.0));
                        }
                        self.login_form(ui);
                    });
                }
                ui.add_space(14.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(
                        "Нативный клиент на Rust  ·  Быстрый вход  ·  Минимум RAM")
                        .color(MUTED).size(11.0));
                });
            });
    }

    fn login_form(&mut self, ui: &mut egui::Ui) {
        egui::Frame::default().fill(Color32::from_rgb(28, 46, 63))
            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(77, 95, 128)))
            .rounding(egui::Rounding::same(16))
            .inner_margin(egui::Margin::same(20))
            .show(ui, |ui| {
                ui.set_min_width(320.0);
                ui.set_max_width(465.0);
                ui.heading(RichText::new(if self.mfa_phase {
                    "Подтверждение входа"
                } else { "Добро пожаловать" }).color(Color32::WHITE).size(24.0));
                ui.label(RichText::new(if self.mfa_phase {
                    "Введите одноразовый код для завершения входа"
                } else { "Войдите в Mattermost" }).color(MUTED).size(12.0));
                ui.add_space(14.0);
                if self.mfa_phase {
                    ui.label("Код подтверждения");
                    ui.add(egui::TextEdit::singleline(&mut self.otp)
                        .password(true).hint_text("Код MFA")
                        .desired_width(f32::INFINITY));
                    if ui.small_button("Вернуться к логину и паролю").clicked() {
                        self.mfa_phase = false;
                        self.otp.clear();
                        self.password.clear();
                    }
                } else {
                    ui.collapsing("Настройки сервера", |ui| {
                        ui.label("Адрес сервера");
                        ui.add(egui::TextEdit::singleline(&mut self.server)
                            .hint_text("https://chat.example.com")
                            .desired_width(f32::INFINITY));
                        ui.checkbox(&mut self.token_mode, "Дополнительно: персональный API-токен");
                    });
                    ui.add_space(8.0);
                    if self.token_mode {
                        ui.label("Персональный токен");
                        ui.add(egui::TextEdit::singleline(&mut self.token)
                            .password(true).desired_width(f32::INFINITY));
                    } else {
                        ui.label("Логин или email");
                        ui.add(egui::TextEdit::singleline(&mut self.login)
                            .desired_width(f32::INFINITY));
                        ui.add_space(8.0);
                        ui.label("Пароль");
                        ui.add(egui::TextEdit::singleline(&mut self.password)
                            .password(true).desired_width(f32::INFINITY));
                    }
                }
                if !self.notice.is_empty() {
                    ui.colored_label(Color32::YELLOW,
                        self.notice.chars().take(210).collect::<String>());
                }
                ui.add_space(16.0);
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let enabled = !self.connecting && !self.server.is_empty()
                    && if self.mfa_phase { !self.otp.is_empty() }
                       else if self.token_mode { !self.token.is_empty() }
                       else { !self.login.is_empty() && !self.password.is_empty() };
                let login = ui.add_enabled(enabled,
                    egui::Button::new(if self.connecting { "Подключение…" }
                        else if self.mfa_phase { "Подтвердить →" }
                        else { "Войти →" })
                        .fill(Color32::from_rgb(75, 157, 145))
                        .min_size(egui::vec2(ui.available_width().max(280.0), 38.0)));
                if login.clicked() || (enter && enabled) { self.connect(); }
                ui.add_space(9.0);
                ui.label(RichText::new(
                    "Сессия защищена Windows DPAPI · Пароль и MFA не сохраняются · Без SSO")
                    .color(MUTED).size(10.0));
            });
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("app_header")
            .frame(egui::Frame::default().fill(self.theme_palette.role(TOP)).inner_margin(egui::Margin::symmetric(8, 5)))
            .show(ctx, |ui| {
                configure_sidebar_widgets(ui, self.theme_palette);
                let current_team = self.teams.iter().find(|t| t.id == self.team_id)
                    .map(|t| t.label().to_owned()).unwrap_or_else(|| "Все команды".to_owned());
                let mut switch_team = None;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("⋮").color(self.theme_palette.sidebar_muted).size(20.0));
                    ui.separator();
                    ui.label(RichText::new("MM").color(self.theme_palette.sidebar_muted).size(12.0));
                    ui.menu_button(RichText::new(format!("{}  ▾", current_team)).color(self.theme_palette.sidebar_text), |ui| {
                        if ui.button("Все команды").clicked() {
                            switch_team = Some(String::new());
                            ui.close_menu();
                        }
                        for team in &self.teams {
                            if ui.button(team.label()).clicked() {
                                switch_team = Some(team.id.clone());
                                ui.close_menu();
                            }
                        }
                    });
                    ui.separator();
                    ui.label(RichText::new("Mattermost Lite").color(self.theme_palette.sidebar_text).size(12.0));
                    if ui.add_enabled(!self.nav_back.is_empty(),
                        egui::Button::new("‹")).on_hover_text("Назад (Alt+←)").clicked() {
                        self.go_back();
                    }
                    if ui.add_enabled(!self.nav_forward.is_empty(),
                        egui::Button::new("›")).on_hover_text("Вперёд (Alt+→)").clicked() {
                        self.go_forward();
                    }
                    if ui.small_button("Непрочит. ↓")
                        .on_hover_text("Следующий непрочитанный канал (Alt+Shift+↓)").clicked() {
                        self.jump_unread_channel(false);
                    }
                    ui.add_space(7.0);
                    ui.add_space(5.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (status_name, status_color) = match self.my_status.as_str() {
                            "online" => ("В сети", Color32::from_rgb(57, 192, 104)),
                            "away" => ("Отошёл", Color32::from_rgb(241, 193, 61)),
                            "dnd" => ("Не беспокоить", Color32::from_rgb(230, 87, 93)),
                            _ => ("Не в сети", Color32::from_gray(160)),
                        };
                        let display_name = if self.custom_label.is_empty() {
                            self.me.clone()
                        } else { format!("{} · {}", self.me, self.custom_label.chars().take(28).collect::<String>()) };
                        ui.colored_label(status_color, "●").on_hover_text(status_name);
                        ui.menu_button(format!("{display_name}"), |ui| {
                            if ui.button("Настройки пользователя…").clicked() {
                                self.open_user_settings();
                                ui.close_menu();
                            }
                            ui.separator();
                            ui.checkbox(&mut self.send_typing_enabled,
                                "Показывать другим, когда я печатаю");
                            ui.checkbox(&mut self.notifications_enabled,
                                "Уведомления Windows");
                            ui.checkbox(&mut self.notifications_show_previews,
                                "Показывать текст сообщений в уведомлениях")
                                .on_hover_text("Текст может быть виден на экране блокировки и в Центре уведомлений");
                            if ui.button("Проверить уведомления").clicked() {
                                self.notice = "Проверяем системное уведомление Windows…".into();
                                self.send_windows_notification(ctx, "Mattermost Lite".into(),
                                    "Проверка системных уведомлений".into(), None, true);
                                ui.close_menu();
                            }
                            ui.separator();
                            for (status, title) in [
                                ("online", "В сети"),
                                ("away", "Отошёл"),
                                ("dnd", "Не беспокоить"),
                                ("offline", "Не в сети"),
                            ] {
                                if ui.button(title).clicked() {
                                    self.command(Command::SetMyStatus(status.into()));
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            if ui.button("Установить пользовательский статус").clicked() {
                                self.custom_open = true;
                                ui.close_menu();
                            }
                            if ui.button("Очистить пользовательский статус").clicked() {
                                self.command(Command::ClearCustomStatus);
                                ui.close_menu();
                            }
                            ui.separator();
                            ui.label(format!("Масштаб интерфейса: {}%", (self.zoom_factor * 100.0).round() as u32));
                            ui.horizontal(|ui| {
                                if ui.small_button("-").on_hover_text("Уменьшить").clicked() {
                                    self.zoom_factor = next_zoom(self.zoom_factor, -1);
                                    ctx.set_zoom_factor(self.zoom_factor);
                                }
                                if ui.small_button("100%").on_hover_text("Сбросить масштаб").clicked() {
                                    self.zoom_factor = 1.0;
                                    ctx.set_zoom_factor(self.zoom_factor);
                                }
                                if ui.small_button("+").on_hover_text("Увеличить").clicked() {
                                    self.zoom_factor = next_zoom(self.zoom_factor, 1);
                                    ctx.set_zoom_factor(self.zoom_factor);
                                }
                            });
                            ui.small(&self.font_status);
                            ui.separator();
                            ui.small("Цветные эмодзи: Twemoji · CC BY 4.0");
                            ui.hyperlink_to("Авторы и лицензия Twemoji",
                                "https://creativecommons.org/licenses/by/4.0/");
                            if self.tray.is_some() {
                                ui.separator();
                                ui.checkbox(&mut self.close_to_tray,
                                    "Закрытие окна сворачивает в трей");
                                if ui.button("Свернуть в трей").clicked() {
                                    self.hide_to_tray(ctx);
                                    ui.close_menu();
                                }
                            }
                        });
                    });
                });
                if let Some(team) = switch_team {
                    self.select_sidebar_team(team);
                }
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    if ui.small_button("Каналы").clicked() {
                        self.close_search_results();
                    }
                    ui.add_space(8.0);
                    if native_icons::button(ui, UiIcon::Add).on_hover_text("Каталог публичных каналов").clicked() {
                        let team_id = if self.team_id.is_empty() {
                            self.teams.first().map(|t| t.id.clone()).unwrap_or_default()
                        } else { self.team_id.clone() };
                        if !team_id.is_empty() {
                            self.directory_team = team_id.clone();
                            self.directory_open = true;
                            self.command(Command::ExploreChannels { team_id, search: String::new() });
                        }
                    }
                    if native_icons::button(ui, UiIcon::Refresh).on_hover_text("Обновить список каналов").clicked() {
                        self.command(Command::RefreshChannels);
                    }
                    ui.add_space(8.0);
                    let available = (ui.available_width() - 255.0).clamp(100.0, 490.0);
                    let response = ui.add_sized([available, 23.0],
                        egui::TextEdit::singleline(&mut self.search_text)
                            .id(egui::Id::new("global_search"))
                            .hint_text(if self.search_mode_files { "Найти файл…" } else { "Найти сообщение…" }));
                    let enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if native_icons::button(ui, UiIcon::Search)
                        .on_hover_text(if self.search_mode_files { "Поиск файлов" } else { "Поиск сообщений" })
                        .clicked() || enter { self.search(); }
                    if ui.selectable_label(self.search_mode_files, "Файлы")
                        .on_hover_text("Переключить поиск сообщений / файлов").clicked() {
                        self.search_mode_files = !self.search_mode_files;
                        if self.search_mode_files { self.search_filters_open = true; }
                    }
                    if native_icons::button(ui, UiIcon::Settings).on_hover_text("Фильтры поиска").clicked() {
                        self.search_filters_open = !self.search_filters_open;
                    }
                    if ui.small_button("@").on_hover_text("Поиск упоминаний").clicked() {
                        self.search_mode_files = false;
                        self.search_text = "@" .to_owned() + &self.me;
                        self.search();
                    }
                    if ui.small_button(if self.dark { "Светлая" } else { "Тёмная" })
                        .on_hover_text("Переключить на стандартную тему Mattermost").clicked() {
                        self.theme_mode = if self.dark { "quartz" } else { "indigo" }.into();
                    }
                    if native_icons::button(ui, UiIcon::Emoji)
                        .on_hover_text("Каталог и загрузка эмодзи").clicked() {
                        self.custom_gallery_open = true;
                        self.custom_emoji_page = 0;
                        self.command(Command::LoadCustomEmojis(0));
                    }
                    if native_icons::button(ui, if self.notifications_enabled { UiIcon::Bell } else { UiIcon::Muted })
                        .on_hover_text("Уведомления Windows (без содержания сообщений)").clicked() {
                        self.notifications_enabled = !self.notifications_enabled;
                    }
                });
            });
        if self.search_filters_open {
            egui::TopBottomPanel::top("search_facets")
                .frame(egui::Frame::default().fill(self.theme_palette.role(TOP)).inner_margin(egui::Margin::symmetric(10, 4)))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut self.search_only_me, "От меня");
                        ui.checkbox(&mut self.search_only_channel, "В текущем канале");
                        if self.search_mode_files {
                            ui.label("Расширение:");
                            ui.add(egui::TextEdit::singleline(&mut self.search_extension)
                                .desired_width(80.0).hint_text("pdf"));
                        } else {
                            ui.checkbox(&mut self.search_has_files, "С вложениями");
                        }
                        if ui.small_button("Найти").clicked() { self.search(); }
                        if ui.small_button("Сбросить").clicked() {
                            self.search_only_me = false;
                            self.search_only_channel = false;
                            self.search_has_files = false;
                            self.search_extension.clear();
                            self.search_from_user.clear();
                            self.search_in_channel.clear();
                            self.search_after_date.clear();
                            self.search_before_date.clear();
                            self.search_on_date.clear();
                            self.search_filter_error.clear();
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Автор:");
                        ui.add_enabled(!self.search_only_me,
                            egui::TextEdit::singleline(&mut self.search_from_user)
                                .desired_width(135.0).hint_text("username"))
                            .on_hover_text("Имя пользователя Mattermost для фильтра from:");
                        ui.label("Канал:");
                        ui.add_enabled(!self.search_only_channel,
                            egui::TextEdit::singleline(&mut self.search_in_channel)
                                .desired_width(155.0).hint_text("slug или ID"))
                            .on_hover_text("Фильтр in: (системное имя или ID канала)");
                        ui.label("На дату:");
                        ui.add(egui::TextEdit::singleline(&mut self.search_on_date)
                            .desired_width(105.0).hint_text("ГГГГ-ММ-ДД"));
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("После:");
                        ui.add(egui::TextEdit::singleline(&mut self.search_after_date)
                            .desired_width(105.0).hint_text("ГГГГ-ММ-ДД"));
                        ui.label("До:");
                        ui.add(egui::TextEdit::singleline(&mut self.search_before_date)
                            .desired_width(105.0).hint_text("ГГГГ-ММ-ДД"));
                        ui.weak("На дату либо период; оператор можно также написать вручную.");
                        if self.search_mode_files {
                            ui.weak("Поиск файлов: в выбранной команде или во всех командах при отсутствии выбора. Содержимое — если индексируется сервером.");
                        }
                    });
                    if !self.search_filter_error.is_empty() {
                        ui.colored_label(Color32::from_rgb(223, 100, 88),
                            &self.search_filter_error);
                    }
                });
        }
    }

    fn teams_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("team_rail").resizable(false).exact_width(66.0)
            .frame(egui::Frame::default().fill(self.theme_palette.role(RAIL)).inner_margin(egui::Margin::symmetric(6, 10)))
            .show(ctx, |ui| {
                configure_sidebar_widgets(ui, self.theme_palette);
                ui.vertical_centered(|ui| {
                    ui.small("КОМ.");
                    ui.add_space(12.0);
                    if ui.add_sized([46.0, 42.0], egui::Button::new("◎")
                        .fill(if self.team_id.is_empty() { self.theme_palette.role(ACTIVE) } else { self.theme_palette.role(RAIL) }))
                        .on_hover_text("Все команды").clicked() { self.team_id.clear(); }
                    ui.add_space(8.0);
                    for team in &self.teams {
                        let short = initials(team.label());
                        let fill = if team.id == self.team_id { self.theme_palette.role(ACTIVE) } else { self.theme_palette.role(RAIL) };
                        if ui.add_sized([46.0, 45.0],
                            egui::Button::new(RichText::new(if short.is_empty() { "?" } else { &short }).strong().color(self.theme_palette.sidebar_text))
                                .fill(fill))
                            .on_hover_text(team.label()).clicked() {
                            self.team_id = team.id.clone();
                        }
                        ui.add_space(4.0);
                    }
                });
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context, cycle_reverse: Option<bool>) {
        egui::SidePanel::left("channel_sidebar")
            .resizable(true).default_width(264.0).min_width(200.0).max_width(350.0)
            .frame(egui::Frame::default().fill(self.theme_palette.role(NAV)).inner_margin(egui::Margin::symmetric(8, 8)))
            .show(ctx, |ui| {
                configure_sidebar_widgets(ui, self.theme_palette);
                let team_name = self.teams.iter().find(|t| t.id == self.team_id)
                    .map(|t| t.label().to_owned()).unwrap_or_else(|| "Все команды".into());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}  ▾", team_name)).strong().color(self.theme_palette.sidebar_text).size(14.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if native_icons::button(ui, UiIcon::Add).on_hover_text("Открыть каталог каналов").clicked() {
                            let team_id = if self.team_id.is_empty() {
                                self.teams.first().map(|t| t.id.clone()).unwrap_or_default()
                            } else { self.team_id.clone() };
                            if !team_id.is_empty() {
                                self.directory_team = team_id.clone();
                                self.directory_open = true;
                                self.command(Command::ExploreChannels { team_id, search: String::new() });
                            }
                        }
                    });
                });
                ui.add_space(6.0);
                ui.add(egui::TextEdit::singleline(&mut self.channel_filter)
                    .id(egui::Id::new("channel_filter"))
                    .hint_text("Найти канал").desired_width(f32::INFINITY));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.selectable_label(self.unread_only, RichText::new("Непрочитанные").strong())
                        .on_hover_text("Показать только непрочитанные").clicked() {
                        self.unread_only = !self.unread_only;
                    }
                    let mentions: i64 = self.membership.values().map(|m| m.mention_count.max(0)).sum();
                    if mentions > 0 {
                        ui.colored_label(Color32::from_rgb(235, 111, 94), mentions.to_string());
                    }
                });
                // Official sidebar keeps secondary actions behind a compact
                // action menu instead of eight rows above the channel list.
                let draft_count = self.drafts.values().filter(|text| !text.trim().is_empty()).count()
                    + self.thread_drafts.values().filter(|text| !text.trim().is_empty()).count()
                    + usize::from(!self.channel_id.is_empty() && !self.draft.trim().is_empty()
                        && !self.drafts.contains_key(&self.channel_id))
                    + usize::from(!self.thread_id.is_empty() && !self.thread_draft.trim().is_empty()
                        && !self.thread_drafts.contains_key(&self.thread_draft_key()));
                ui.horizontal(|ui| {
                    if ui.small_button("+ Сообщение")
                        .on_hover_text("Создать личную или групповую беседу").clicked() {
                        self.new_dm = !self.new_dm;
                    }
                    ui.menu_button("⋯", |ui| {
                        ui.set_min_width(192.0);
                        if ui.button("Сохранённые сообщения").clicked() {
                            self.close_search_results();
                            self.saved_view = true;
                            self.search_open = true;
                            self.search_loading = true;
                            self.command(Command::LoadSaved);
                            ui.close_menu();
                        }
                        if ui.button(format!("Черновики ({draft_count})")).clicked() {
                            self.draft_browser_open = true;
                            ui.close_menu();
                        }
                        if ui.button("Отложенные сообщения").clicked() {
                            self.open_scheduled_list();
                            ui.close_menu();
                        }
                        if ui.button("Отслеживаемые треды").clicked() {
                            self.open_followed_threads();
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.label("Показывать последних ЛС");
                        for limit in [10, 20, 40, 100] {
                            if ui.selectable_label(self.dm_sidebar_limit == limit,
                                format!("{limit} диалогов")).clicked() {
                                self.dm_sidebar_limit = limit;
                                ui.close_menu();
                            }
                        }
                    });
                });
                if self.new_dm {
                    ui.separator();
                    ui.label(RichText::new("Поиск пользователей").strong().color(self.theme_palette.sidebar_text));
                    let input = ui.add(egui::TextEdit::singleline(&mut self.dm_query)
                        .id(egui::Id::new("dm_search"))
                        .hint_text("Имя или логин").desired_width(f32::INFINITY));
                    let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (enter || ui.small_button("Найти").clicked())
                        && self.dm_query.chars().count() >= 2 {
                        self.command(Command::SearchUsers(self.dm_query.clone()));
                    }
                    let mut selected = self.dm_selected.clone();
                    egui::ScrollArea::vertical().max_height(145.0).show(ui, |ui| {
                        for user in &self.dm_users {
                            let mut checked = selected.contains(&user.id);
                            if ui.checkbox(&mut checked, format!("@{} ({})", user.username, user.label())).changed() {
                                if checked { selected.insert(user.id.clone()); }
                                else { selected.remove(&user.id); }
                            }
                        }
                    });
                    self.dm_selected = selected;
                    if ui.add_enabled(!self.dm_selected.is_empty(),
                        egui::Button::new(if self.dm_selected.len() > 1 { "Групповой диалог" } else { "Открыть диалог" }))
                        .clicked() {
                        self.command(Command::OpenDirect(self.dm_selected.iter().cloned().collect()));
                    }
                    ui.separator();
                }
                let draft_count = self.drafts.values().filter(|text| !text.trim().is_empty()).count()
                    + self.thread_drafts.values().filter(|text| !text.trim().is_empty()).count()
                    + usize::from(!self.channel_id.is_empty() && !self.draft.trim().is_empty()
                        && !self.drafts.contains_key(&self.channel_id))
                    + usize::from(!self.thread_id.is_empty() && !self.thread_draft.trim().is_empty()
                        && !self.thread_drafts.contains_key(&self.thread_draft_key()));
                if ui.small_button(format!("Черновики · {draft_count}"))
                    .on_hover_text("Открыть локальные защищённые черновики").clicked() {
                    self.draft_browser_open = true;
                }
                ui.separator();
                let filter = self.channel_filter.trim().to_lowercase();
                let unread_dm: HashSet<String> = self.channels.iter()
                    .filter(|ch| self.membership.get(&ch.id).is_some_and(|m|
                        ch.total_msg_count > m.msg_count || m.mention_count > 0))
                    .map(|ch| ch.id.clone()).collect();
                let grouped_dm_ids: HashSet<String> = if self.sidebar_team == self.team_id {
                    self.sidebar_categories.iter()
                        .filter(|cat| cat.kind == "custom")
                        .flat_map(|cat| cat.channel_ids.iter().cloned()).collect()
                } else { HashSet::new() };
                let allowed_dms = visible_dm_ids(&self.channels, &self.favorites,
                    &grouped_dm_ids, &unread_dm, &self.channel_id, self.dm_sidebar_limit,
                    chrono::Utc::now().timestamp_millis());
                if !self.sidebar_categories.is_empty()
                    && self.sidebar_team == self.team_id
                    && ui.small_button("+ Категория").on_hover_text(
                        "Создать личную категорию каналов на сервере Mattermost").clicked() {
                    self.category_edit_open = true;
                    self.category_edit_team = self.team_id.clone();
                    self.category_edit_id.clear();
                    self.category_title_input.clear();
                    self.category_edit_busy = false;
                }
                let move_targets: Vec<(String, String)> = if self.sidebar_team == self.team_id {
                    self.sidebar_categories.iter().filter_map(|cat| match cat.kind.as_str() {
                        "custom" => Some((cat.id.clone(), cat.display_name.clone())),
                        "channels" => Some((cat.id.clone(), "Каналы".into())),
                        _ => None,
                    }).collect()
                } else { Vec::new() };
                let mut move_action: Option<(String, String)> = None;
                let mut open_channel = None;
                let mut navigation_order = Vec::new();
                let mut sections = self.sections;
                let mut toggle_category: Option<(String, bool)> = None;
                let mut rename_category: Option<(String, String)> = None;
                let mut delete_category: Option<(String, String)> = None;
                let mut reorder_category: Option<(String, i8)> = None;
                let mut reorder_channel: Option<(String, String, i8)> = None;
                let mut drop_channel: Option<(String, String, String, bool)> = None;
                let mut cross_drop: Option<(String, String, String, Option<String>, bool)> = None;
                let mut category_sorting: Option<(String, String)> = None;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if !self.sidebar_categories.is_empty() && self.sidebar_team == self.team_id {
                        for (category_index, category) in self.sidebar_categories.iter().enumerate() {
                            let collapsed = self.category_collapsed.get(&category.id)
                                .copied().unwrap_or(category.collapsed);
                            let title = match category.kind.as_str() {
                                "favorites" => "ИЗБРАННОЕ".to_owned(),
                                "channels" => "КАНАЛЫ".to_owned(),
                                "direct_messages" => "ЛИЧНЫЕ СООБЩЕНИЯ".to_owned(),
                                _ => category.display_name.clone(),
                            };
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let header_response = ui.selectable_label(false,
                                    RichText::new(format!("{}  {}",
                                        if collapsed { "▸" } else { "▾" }, title))
                                        .color(self.theme_palette.sidebar_muted)
                                        .strong().size(11.0));
                                if header_response.clicked() {
                                    toggle_category = Some((category.id.clone(), !collapsed));
                                }
                                if !self.unread_only && filter.is_empty()
                                    && matches!(category.kind.as_str(), "custom" | "channels") {
                                    if let Some(dragged) =
                                        header_response.dnd_hover_payload::<SidebarDragChannel>() {
                                        if dragged.team_id == self.team_id
                                            && dragged.category_id != category.id {
                                            ui.painter().rect_stroke(
                                                header_response.rect.expand(2.0), 3.0,
                                                egui::Stroke::new(1.5, self.theme_palette.active),
                                                egui::StrokeKind::Outside);
                                            if let Some(released) =
                                                header_response.dnd_release_payload::<SidebarDragChannel>() {
                                                if released == dragged {
                                                    cross_drop = Some((
                                                        dragged.category_id.clone(),
                                                        category.id.clone(),
                                                        dragged.channel_id.clone(), None, false));
                                                }
                                            }
                                        }
                                    }
                                }
                                if matches!(category.kind.as_str(),
                                    "custom" | "channels" | "favorites" | "direct_messages") {
                                    ui.menu_button("⋯", |ui| {
                                        let current_sort = sidebar_sort_mode(category);
                                        ui.menu_button("Сортировка", |ui| {
                                            for (value, caption) in [
                                                ("manual", "Вручную"),
                                                ("alpha", "По алфавиту"),
                                                ("recent", "По активности")
                                            ] {
                                                if value == "manual" && category.kind == "direct_messages" {
                                                    continue;
                                                }
                                                if ui.selectable_label(current_sort == value, caption).clicked() {
                                                    category_sorting = Some((category.id.clone(), value.into()));
                                                    ui.close_menu();
                                                }
                                            }
                                        });
                                        if category.kind == "custom" {
                                        ui.separator();
                                        if ui.add_enabled(category_index > 0,
                                            egui::Button::new("Переместить выше")).clicked() {
                                            reorder_category = Some((category.id.clone(), -1));
                                            ui.close_menu();
                                        }
                                        if ui.add_enabled(category_index + 1 < self.sidebar_categories.len(),
                                            egui::Button::new("Переместить ниже")).clicked() {
                                            reorder_category = Some((category.id.clone(), 1));
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("Переименовать").clicked() {
                                            rename_category = Some((category.id.clone(),
                                                category.display_name.clone()));
                                            ui.close_menu();
                                        }
                                        if ui.button("Удалить категорию").clicked() {
                                            delete_category = Some((category.id.clone(),
                                                category.display_name.clone()));
                                            ui.close_menu();
                                        }
                                        }
                                    });
                                }
                            });
                            if collapsed { continue; }
                            let ordered_ids = sidebar_display_ids(
                                category, &self.channels, &self.users, &self.my_id);
                            for (channel_index, channel_id) in ordered_ids.iter().enumerate() {
                                let Some(ch) = self.channels.iter().find(|c| &c.id == channel_id) else { continue; };
                                if matches!(ch.kind.as_str(), "D" | "G")
                                    && !allowed_dms.contains(&ch.id) { continue; }
                                let (unread, mention) = self.membership.get(&ch.id)
                                    .map(|m| ((ch.total_msg_count - m.msg_count).max(0), m.mention_count))
                                    .unwrap_or((0, 0));
                                if !is_visible(ch, &self.team_id, &filter, self.unread_only,
                                    unread > 0 || mention > 0, &self.users, &self.my_id) {
                                    continue;
                                }
                                if cycle_reverse.is_some() { navigation_order.push(ch.id.clone()); }
                                let mut label = ch.label(&self.users, &self.my_id);
                                if let Some(rest) = label.strip_prefix("# ") { label = rest.to_string(); }
                                if ch.kind == "D" { label = label.trim_start_matches('@').to_owned(); }
                                if label.chars().count() > 25 {
                                    label = format!("{}…", label.chars().take(24).collect::<String>());
                                }
                                let selected = ch.id == self.channel_id;
                                ui.horizontal(|ui| {
                                    let fg = if selected || mention > 0 || unread > 0 { self.theme_palette.sidebar_text } else { self.theme_palette.sidebar_muted };
                                    paint_sidebar_identity(ui, ch, &self.my_id,
                                        &self.avatars, &self.users, &self.user_statuses, &self.custom_statuses, self.dark);
                                    let text = RichText::new(label.clone())
                                        .color(fg).size(13.0);
                                    let btn = egui::Button::new(if unread > 0 { text.strong() } else { text })
                                        .fill(if selected { self.theme_palette.selected } else { self.theme_palette.nav }).frame(selected);
                                    let badge = crate::message_presentation::unread_badge(unread, mention);
                                    let width = (ui.available_width()
                                        - if badge.is_some() { 45.0 } else { 23.0 }).max(64.0);
                                    let can_reorder = matches!(category.kind.as_str(),
                                        "custom" | "channels" | "favorites")
                                        && sidebar_sort_mode(category) == "manual"
                                        && ordered_ids.len() > 1
                                        && !self.unread_only && filter.is_empty();
                                    let can_cross_drag = !self.unread_only && filter.is_empty()
                                        && matches!(category.kind.as_str(), "custom" | "channels");
                                    let btn = if can_reorder || can_cross_drag {
                                        btn.sense(egui::Sense::click_and_drag())
                                    } else { btn };
                                    let response = ui.add_sized([width, 23.0], btn);
                                    if response.clicked() {
                                        open_channel = Some(ch.id.clone());
                                    }
                                    if can_reorder || can_cross_drag {
                                        response.dnd_set_drag_payload(SidebarDragChannel {
                                            team_id: self.team_id.clone(),
                                            category_id: category.id.clone(),
                                            channel_id: ch.id.clone(),
                                        });
                                        if let Some(held) =
                                            response.dnd_hover_payload::<SidebarDragChannel>() {
                                            if held.team_id == self.team_id
                                                && held.channel_id != ch.id
                                                && (held.category_id == category.id
                                                    || matches!(category.kind.as_str(), "custom" | "channels")) {
                                                let before = ui.ctx().pointer_hover_pos()
                                                    .is_some_and(|p| p.y < response.rect.center().y);
                                                let y = if before { response.rect.top() }
                                                    else { response.rect.bottom() };
                                                ui.painter().line_segment([
                                                    egui::pos2(response.rect.left(), y),
                                                    egui::pos2(response.rect.right(), y)
                                                ], egui::Stroke::new(2.0,
                                                    self.theme_palette.role(ACTIVE)));
                                                if let Some(released) =
                                                    response.dnd_release_payload::<SidebarDragChannel>() {
                                                    if released == held {
                                                        if held.category_id == category.id {
                                                            if can_reorder && category.channel_ids.iter()
                                                                .position(|id| id == &held.channel_id)
                                                                .and_then(|source_index|
                                                                    sidebar_drop_index(source_index,
                                                                        channel_index, before))
                                                                .is_some() {
                                                                drop_channel = Some((category.id.clone(),
                                                                    held.channel_id.clone(), ch.id.clone(), before));
                                                            }
                                                        } else {
                                                            cross_drop = Some((
                                                                held.category_id.clone(),
                                                                category.id.clone(),
                                                                held.channel_id.clone(),
                                                                Some(ch.id.clone()), before));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if matches!(category.kind.as_str(), "custom" | "channels" | "favorites")
                                        || matches!(ch.kind.as_str(), "O" | "P") {
                                        response.context_menu(|ui| {
                                            if !can_reorder && sidebar_sort_mode(category) != "manual"
                                                && matches!(category.kind.as_str(),
                                                    "custom" | "channels" | "favorites") {
                                                ui.weak("Чтобы менять порядок, выберите сортировку «Вручную»");
                                                ui.separator();
                                            }
                                            if can_reorder {
                                                ui.strong("Порядок в категории");
                                                if ui.add_enabled(channel_index > 0,
                                                    egui::Button::new("Переместить выше")).clicked() {
                                                    reorder_channel = Some((category.id.clone(), ch.id.clone(), -1));
                                                    ui.close_menu();
                                                }
                                                if ui.add_enabled(channel_index + 1 < ordered_ids.len(),
                                                    egui::Button::new("Переместить ниже")).clicked() {
                                                    reorder_channel = Some((category.id.clone(), ch.id.clone(), 1));
                                                    ui.close_menu();
                                                }
                                                if ui.add_enabled(channel_index > 0,
                                                    egui::Button::new("В начало категории")).clicked() {
                                                    reorder_channel = Some((category.id.clone(), ch.id.clone(), -2));
                                                    ui.close_menu();
                                                }
                                                if ui.add_enabled(channel_index + 1 < ordered_ids.len(),
                                                    egui::Button::new("В конец категории")).clicked() {
                                                    reorder_channel = Some((category.id.clone(), ch.id.clone(), 2));
                                                    ui.close_menu();
                                                }
                                                ui.separator();
                                            }
                                            if matches!(ch.kind.as_str(), "O" | "P") {
                                                ui.strong("Переместить в категорию");
                                                for (target_id, target_name) in &move_targets {
                                                    if target_id == &category.id { continue; }
                                                    if ui.button(target_name).clicked() {
                                                        move_action = Some((ch.id.clone(), target_id.clone()));
                                                        ui.close_menu();
                                                    }
                                                }
                                            }
                                        });
                                    }
                                    if let Some(badge) = &badge { paint_sidebar_counter(ui, badge); }
                                });
                            }
                        }
                    } else {
                    for (kind, title) in [
                        (0, "ИЗБРАННОЕ"), (1, "КАНАЛЫ"), (2, "ЛИЧНЫЕ СООБЩЕНИЯ")
                    ] {
                        ui.add_space(6.0);
                        if ui.selectable_label(false,
                            RichText::new(format!("{}  {}", if sections[kind] { "▾" } else { "▸" }, title))
                                .color(self.theme_palette.sidebar_muted).strong().size(11.0)).clicked() {
                            sections[kind] = !sections[kind];
                        }
                        if !sections[kind] { continue; }
                        for ch in &self.channels {
                            let dm = ch.kind == "D" || ch.kind == "G";
                            if dm && !allowed_dms.contains(&ch.id) { continue; }
                            let fav = self.favorites.contains(&ch.id);
                            if (kind == 0 && !fav) || (kind == 1 && (dm || fav)) || (kind == 2 && (!dm || fav)) {
                                continue;
                            }
                            let (unread, mention) = self.membership.get(&ch.id)
                                .map(|m| ((ch.total_msg_count - m.msg_count).max(0), m.mention_count))
                                .unwrap_or((0, 0));
                            if !is_visible(ch, &self.team_id, &filter, self.unread_only,
                                unread > 0 || mention > 0, &self.users, &self.my_id) { continue; }
                            if cycle_reverse.is_some() { navigation_order.push(ch.id.clone()); }
                            let mut text = ch.label(&self.users, &self.my_id);
                            if let Some(s) = text.strip_prefix("# ") { text = s.to_string(); }
                            if ch.kind == "D" { text = text.trim_start_matches('@').to_owned(); }
                            if text.chars().count() > 25 {
                                text = format!("{}…", text.chars().take(24).collect::<String>());
                            }
                            let selected = ch.id == self.channel_id;
                            ui.horizontal(|ui| {
                                let fg = if selected || mention > 0 || unread > 0 { self.theme_palette.sidebar_text } else { self.theme_palette.sidebar_muted };
                                paint_sidebar_identity(ui, ch, &self.my_id,
                                    &self.avatars, &self.users, &self.user_statuses, &self.custom_statuses, self.dark);
                                let label = RichText::new(text.clone())
                                    .color(fg).size(13.0);
                                let button = egui::Button::new(if unread > 0 { label.strong() } else { label })
                                    .fill(if selected { self.theme_palette.selected } else { self.theme_palette.nav })
                                    .frame(selected);
                                let badge = crate::message_presentation::unread_badge(unread, mention);
                                    let width = (ui.available_width()
                                        - if badge.is_some() { 45.0 } else { 23.0 }).max(64.0);
                                if ui.add_sized([width, 23.0], button).clicked() {
                                    open_channel = Some(ch.id.clone());
                                }
                                if let Some(badge) = &badge { paint_sidebar_counter(ui, badge); }
                            });
                        }
                    }
                    }
                });
                if let Some(reverse) = cycle_reverse {
                    if let Some(index) = adjacent_index(navigation_order.len(),
                        navigation_order.iter().position(|id| id == &self.channel_id), reverse) {
                        open_channel = Some(navigation_order.swap_remove(index));
                    }
                }
                self.sections = sections;
                if let Some((id, direction)) = reorder_category {
                    self.command(Command::ReorderSidebarCategory {
                        team_id: self.team_id.clone(), category_id: id, direction
                    });
                }
                if let Some((category_id, channel_id, direction)) = reorder_channel {
                    self.command(Command::ReorderSidebarChannel {
                        team_id: self.team_id.clone(), category_id, channel_id, direction
                    });
                }
                if let Some((category_id, source_id, target_id, before)) = drop_channel {
                    self.command(Command::DropSidebarChannel {
                        team_id: self.team_id.clone(), category_id,
                        source_id, target_id, before
                    });
                }
                if let Some((source_category, target_category, channel_id, anchor_id, before)) = cross_drop {
                    self.command(Command::CrossDropSidebarChannel {
                        team_id: self.team_id.clone(),
                        source_category, target_category, channel_id, anchor_id, before
                    });
                }
                if let Some((category_id, sorting)) = category_sorting {
                    self.command(Command::SetSidebarSorting {
                        team_id: self.team_id.clone(), category_id, sorting
                    });
                }
                if let Some((id, title)) = rename_category {
                    self.category_edit_open = true;
                    self.category_edit_team = self.team_id.clone();
                    self.category_edit_id = id;
                    self.category_title_input = title;
                    self.category_edit_busy = false;
                }
                if let Some((id, title)) = delete_category {
                    self.category_edit_team = self.team_id.clone();
                    self.category_delete_confirm = Some((self.team_id.clone(), id, title));
                    self.category_edit_busy = false;
                }
                if let Some((id, state)) = toggle_category {
                    self.category_collapsed.insert(id.clone(), state);
                    if self.sidebar_team == self.team_id
                        && self.sidebar_categories.iter().any(|category| category.id == id) {
                        self.command(Command::SetSidebarCategoryCollapsed {
                            team_id: self.team_id.clone(), category_id: id, collapsed: state
                        });
                    }
                }
                if let Some((channel_id, category_id)) = move_action {
                    self.command(Command::MoveSidebarChannel {
                        team_id: self.team_id.clone(), channel_id, category_id
                    });
                }
                if let Some(id) = open_channel { self.open_channel(id); }
                ui.separator();
                if ui.small_button("Настройки / выход").clicked() { self.command(Command::Disconnect); }
            });
    }

    /// Preserve CommonMark as the source of truth for complex syntax.
    /// Only safe, simple inline text with emoji gets a native color atlas;
    /// keeping bold/italic/code in the same line avoids split Markdown blocks.
    fn show_post_markdown(&mut self, ui: &mut egui::Ui, source: &str) {
        let message = crate::code_blocks::format_prose(source, |prose| {
            let message = render_standard_emoji_shortcodes_with_fallback(prose,
                |symbol| color_emoji::available(symbol)
                    || font_support::emoji_supported(ui.ctx(), symbol));
            let message = readable_literal_emojis(&message,
                |symbol| color_emoji::available(symbol)
                    || font_support::emoji_supported(ui.ctx(), symbol));
            crate::linkify::autolink_plain_urls(&message)
        });
        let Some(lines) = crate::inline_rich::parse_message(&message, &self.inline_emoji)
            else {
                CommonMarkViewer::new().show(ui, &mut self.markdown_cache, &message);
                return;
            };
        for parts in lines {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for part in parts {
                    match part {
                        Part::Text { content, style } => {
                            let mut text = RichText::new(content);
                            if style.bold { text = text.strong(); }
                            if style.italic { text = text.italics(); }
                            if style.strike { text = text.strikethrough(); }
                            if style.code {
                                text = text.monospace()
                                    .background_color(self.theme_palette.role(SURFACE));
                            }
                            ui.label(text);
                        }
                        Part::Unicode(symbol) => {
                            if let Some(id) = self.color_emojis.texture(ui.ctx(), &symbol) {
                                ui.image((id, egui::vec2(20.0, 20.0)))
                                    .on_hover_text(symbol);
                            } else {
                                ui.label(symbol);
                            }
                        }
                        Part::Custom { name, id } => {
                            if let Some(texture) = self.emoji_texture(&id, ui.ctx()) {
                                ui.image((texture.id(), egui::vec2(20.0, 20.0)))
                                    .on_hover_text(format!(":{name}:"));
                            } else {
                                ui.label(format!(":{name}:"));
                            }
                        }
                    }
                }
            });
        }
    }

    fn posts_view(&mut self, ui: &mut egui::Ui, posts: &[Post], thread: bool) -> Option<Action> {
        let mut action = None;
        let newest_post = posts.iter().rev()
            .find(|post| post.delete_at == 0 && post.is_channel_root() && !post.is_system())
            .map(|post| post.id.clone());
        let first_unread = if thread { None }
            else { self.new_messages_marker.as_ref()
                .filter(|(channel, _)| channel == &self.channel_id)
                .and_then(|(_, cutoff)| crate::new_messages::first_unread_post_id(posts, *cutoff))
                .map(str::to_owned) };
        // Each conversation has a stable scroll position. Reusing one scroll
        // ID across all channels caused visual jumps on chat switches.
        let scroll_id = if thread {
            format!("thread-scroll-{}-{}", self.channel_id, self.thread_id)
        } else {
            format!("channel-scroll-{}", self.channel_id)
        };
        let mut pointed_post: Option<&str> = None;
        let mut hovered_toolbar_post: Option<&str> = None;
        let scroll = egui::ScrollArea::vertical()
            .id_salt(scroll_id)
            .stick_to_bottom(!self.jump_mode && !self.history_browsing)
            .auto_shrink([false, false]).show(ui, |ui| {
            let mut previous_date = String::new();
            let mut previous_author = String::new();
            let mut previous_timestamp = 0_i64;
            let pointer = ui.ctx().pointer_hover_pos();
            for post in posts.iter().filter(|p| p.delete_at == 0
                && (thread || p.is_channel_root())) {
                if first_unread.as_deref() == Some(post.id.as_str()) {
                    previous_author.clear();
                    previous_timestamp = 0;
                    ui.add_space(5.0);
                    let divider = ui.horizontal(|ui| {
                        ui.colored_label(self.theme_palette.separator,
                            RichText::new("Новые сообщения").strong().size(11.5));
                        let remaining = ui.available_width().max(1.0);
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(remaining, 1.0), egui::Sense::hover());
                        ui.painter().line_segment([rect.left_center(), rect.right_center()],
                            egui::Stroke::new(1.0, self.theme_palette.separator));
                    });
                    ui.add_space(6.0);
                    if self.unread_scroll_pending {
                        ui.scroll_to_rect(divider.response.rect, Some(egui::Align::Center));
                        self.unread_scroll_pending = false;
                    }
                }
                if let Some(date) = DateTime::<Utc>::from_timestamp_millis(post.create_at) {
                    let date = date.with_timezone(&Local).format("%d.%m.%Y").to_string();
                    if previous_date != date {
                        previous_date = date.clone();
                        previous_author.clear();
                        ui.add_space(7.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(date).size(11.5)
                                .color(self.theme_palette.role(MUTED)));
                        });
                        ui.add_space(7.0);
                    }
                }
                // System events (join/leave/add/remove/rename) must not look
                // like user-authored chat messages with avatars and actions.
                if post.is_system() {
                    previous_author.clear();
                    if !self.show_system_messages { continue; }
                    ui.add_space(3.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(post.system_summary())
                            .size(11.0).italics()
                            .color(self.theme_palette.role(MUTED)));
                    });
                    ui.add_space(4.0);
                    continue;
                }
                let user = self.users.get(&post.user_id).cloned().unwrap_or_else(|| "?".into());
                let is_mine = post.user_id == self.my_id;
                // Avoid allocating three Strings for each loaded post on every frame.
                let menu_open_for_post = crate::message_actions::menu_matches(
                    self.open_post_menu.as_ref().map(|(ch, root, id, _)|
                        (ch.as_str(), root.as_str(), id.as_str())),
                    &self.channel_id,
                    if thread { self.thread_id.as_str() } else { "" },
                    &post.id,
                );
                let extra_actions = crate::message_actions::show_inline_actions(
                    self.compact_post_actions,
                    self.hovered_post_id[usize::from(thread)] == post.id,
                    self.editing_id == post.id,
                    self.delete_id == post.id,
                    menu_open_for_post,
                );
                let grouped = crate::message_presentation::same_author_group(
                    &previous_author, previous_timestamp,
                    &post.user_id, post.create_at, true);
                previous_author.clone_from(&post.user_id);
                previous_timestamp = post.create_at;
                let row = ui.horizontal(|ui| {
                    if self.show_avatars {
                        let avatar_size = if self.compact_messages
                            && self.avatars.contains_key(&post.user_id) { 25.0 } else { 31.0 };
                        if grouped {
                            // Reserve the same column to keep text aligned.
                            ui.allocate_space(egui::vec2(avatar_size, 0.0));
                        } else if let Some(avatar) = self.avatars.get(&post.user_id) {
                            ui.image((avatar.id(), egui::vec2(avatar_size, avatar_size)));
                        } else {
                            draw_avatar(ui, &user, &post.user_id);
                        }
                    }
                    ui.vertical(|ui| {
                        let body_width = ui.available_width().max(140.0);
                        ui.set_max_width(body_width);
                        if !grouped {
                            ui.horizontal_wrapped(|ui| {
                                if let Some(status) = self.user_statuses.get(&post.user_id) {
                                    let (dot, presence) = ui.allocate_exact_size(
                                        egui::vec2(9.0, 12.0), egui::Sense::hover());
                                    presence.on_hover_text(presence_label(status));
                                    ui.painter().circle_filled(dot.center(), 3.6,
                                        presence_color(status));
                                }
                                if ui.link(user.as_str()).on_hover_text("Открыть профиль пользователя").clicked() {
                                    action = Some(Action::Profile(post.user_id.clone()));
                                }
                                if let Some(status) = self.custom_statuses.get(&post.user_id).filter(|s| s.active()) {
                                    let label = custom_status_label(status);
                                    ui.add(egui::Label::new(RichText::new(&label).small()).truncate()).on_hover_text(label);
                                }
                                ui.weak(format_time(post.create_at, self.clock_24h));
                                if post.edit_at > 0 { ui.weak("(изменено)"); }
                            });
                        }
                        if let Some(priority) = &post.metadata.priority {
                            let (label, color) = match priority.priority.as_str() {
                                "important" => ("Важное сообщение", Color32::from_rgb(211, 143, 45)),
                                "urgent" => ("Срочное сообщение", Color32::from_rgb(213, 78, 68)),
                                _ => ("", Color32::TRANSPARENT),
                            };
                            if !label.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.colored_label(color, RichText::new(label).strong().size(11.5));
                                    if priority.persistent_notifications {
                                        ui.weak("Повторные уведомления");
                                    }
                                });
                            }
                        }
                        if self.editing_id == post.id {
                            let edit_id = egui::Id::new(format!("post_edit:{}", post.id));
                            let plain_enter = self.enter_to_send
                                && ui.memory(|m| m.has_focus(edit_id))
                                && ui.input(|input| input.raw.events.iter().any(|event|
                                    matches!(event, egui::Event::Key {
                                        key: egui::Key::Enter, pressed: true, repeat: false,
                                        modifiers, ..
                                    } if !modifiers.ctrl && !modifiers.shift
                                        && !modifiers.alt && !modifiers.command)));
                            let original_edit = plain_enter.then(|| self.editing_text.clone());
                            let mut edit_snippet = match editor_shortcut(ui, edit_id) {
                                Some(EditorShortcut::Format(snippet)) => Some(snippet),
                                Some(EditorShortcut::Preview) => {
                                    self.editing_preview = !self.editing_preview;
                                    None
                                }
                                None => None,
                            };
                            let edit = ui.add(egui::TextEdit::multiline(&mut self.editing_text)
                                .id(edit_id).desired_rows(3));
                            if self.editing_focus_pending {
                                edit.request_focus();
                                self.editing_focus_pending = false;
                            }
                            if let Some(previous) = original_edit {
                                self.editing_text = previous;
                                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), edit_id) {
                                    if let Some(mut cursor) = state.cursor.char_range() {
                                        let length = self.editing_text.chars().count();
                                        cursor.primary.index = cursor.primary.index.min(length);
                                        cursor.secondary.index = cursor.secondary.index.min(length);
                                        state.cursor.set_char_range(Some(cursor));
                                        state.store(ui.ctx(), edit_id);
                                    }
                                }
                                action = Some(Action::Save(post.id.clone()));
                            }
                            if edit.has_focus() && ui.input(|i|
                                i.modifiers.ctrl && i.key_pressed(egui::Key::Enter)) {
                                action = Some(Action::Save(post.id.clone()));
                            }
                            ui.horizontal_wrapped(|ui| {
                                for (label, snippet) in [
                                    ("B", "**жирный текст**"), ("I", "*курсив*"),
                                    ("S", "~~текст~~"), ("{}", "`код`"),
                                    ("•", "\n- пункт списка"), ("1.", "\n1. пункт списка"),
                                    ("H3", "### "), ("Цитата", "\n> цитата"),
                                    ("Ссылка", "[ссылка](https://)")
                                ] {
                                    if ui.small_button(label).clicked() {
                                        edit_snippet = Some(snippet);
                                    }
                                }
                                if ui.small_button(if self.editing_preview {
                                    "Скрыть превью" } else { "Предпросмотр" }).clicked() {
                                    self.editing_preview = !self.editing_preview;
                                }
                            });
                            if let Some(snippet) = edit_snippet {
                                format_editor_markdown(ui.ctx(), edit_id,
                                    &mut self.editing_text, snippet);
                            }
                            if self.editing_preview {
                                let preview = self.editing_text.clone();
                                ui.group(|ui| {
                                    ui.weak("Предпросмотр Markdown");
                                    self.show_post_markdown(ui, &preview);
                                });
                            }
                            ui.horizontal(|ui| {
                                if ui.small_button("Сохранить").clicked() { action = Some(Action::Save(post.id.clone())); }
                                if ui.small_button("Отмена").clicked() { action = Some(Action::CancelEdit); }
                            });
                        } else if self.collapse_long_messages
                            && crate::long_posts::should_fold(&post.message) {
                            if self.expanded_posts.is_expanded(&post.id) {
                                // Full, untouched Markdown only on demand.
                                self.show_post_markdown(ui, &post.message);
                                if ui.small_button("Свернуть сообщение").clicked() {
                                    self.expanded_posts.toggle(&post.id);
                                }
                            } else {
                                // Deliberately plain text: truncating CommonMark
                                // may cut links, fences and formatting mid-token.
                                // All files/reactions/actions remain below.
                                let teaser = crate::long_posts::preview(&post.message);
                                ui.label(RichText::new(teaser).size(12.5))
                                    .on_hover_text("Краткий текст без Markdown. "
                                        .to_owned()
                                        + "Полная разметка и ссылки доступны после раскрытия.");
                                if ui.small_button("Показать полностью").clicked() {
                                    self.expanded_posts.toggle(&post.id);
                                }
                            }
                        } else {
                            // Full Markdown rendering, including clickable links.
                            self.show_post_markdown(ui, &post.message);
                        }
                        if grouped && post.edit_at > 0 {
                            ui.label(RichText::new("(изменено)").size(10.5)
                                .color(self.theme_palette.role(MUTED)));
                        }
                        for id in post.file_ids.iter().take(12) {
                            let info = self.file_infos.get(id);
                            let file_card = ui.group(|ui| {
                                ui.set_max_width(ui.available_width().min(420.0).max(180.0));
                                let title = info.map(FileInfo::display_name)
                                    .unwrap_or_else(|| "Вложение (получаем имя…)".to_owned());
                                ui.horizontal_wrapped(|ui| {
                                    native_icons::inline(ui, UiIcon::Attach).on_hover_text("Вложение");
                                    ui.label(RichText::new("Файл").strong()
                                        .color(self.theme_palette.role(MUTED)));
                                    ui.label(RichText::new(title).strong());
                                });
                                if let Some(info) = info {
                                    let kind = if info.mime_type.is_empty() { "Файл" }
                                        else { info.mime_type.as_str() };
                                    ui.small(format!("{kind} · {}", info.display_size()));
                                } else if self.missing_files.get(id)
                                    .is_some_and(|at| at.elapsed() < Duration::from_secs(120)) {
                                    ui.small("Информация о файле временно недоступна");
                                } else {
                                    ui.small("Загрузка сведений о файле…");
                                }
                                if !self.show_image_previews && info.is_some_and(FileInfo::previewable) {
                                    ui.small("Предпросмотр скрыт в настройках отображения");
                                } else if let Some(texture) = self.previews.get(id) {
                                    let available = ui.available_width().max(32.0).min(310.0);
                                    let original = texture.size_vec2();
                                    let scale = (available / original.x.max(1.0))
                                        .min(220.0 / original.y.max(1.0)).min(1.0);
                                    if ui.add(egui::Image::new((texture.id(), original * scale))
                                        .sense(egui::Sense::click()))
                                        .on_hover_text("Открыть изображение крупнее").clicked() {
                                        action = Some(Action::OpenImage(id.clone()));
                                    }
                                } else if info.is_some_and(FileInfo::previewable) {
                                    if self.preview_requests.contains(id) {
                                        ui.horizontal(|ui| {
                                            ui.spinner();
                                            ui.small("Загружаем превью…");
                                        });
                                    } else if self.preview_failures.get(id)
                                        .is_some_and(|when| when.elapsed() < Duration::from_secs(90)) {
                                        ui.small("Превью недоступно — повторим позже");
                                    } else {
                                        ui.small("Изображение ожидает загрузки…");
                                    }
                                }
                                if ui.small_button("Скачать файл").clicked() {
                                    action = Some(Action::File(id.clone()));
                                }
                                if self.preview_failures.contains_key(id)
                                    && ui.small_button("Повторить превью").clicked() {
                                    self.preview_failures.remove(id);
                                }
                            });
                            // Old-history attachments also need metadata even
                            // when they fall outside the newest 90 messages.
                            let in_view = ui.is_rect_visible(file_card.response.rect);
                            if in_view && !self.file_infos.contains_key(id)
                                && !self.file_requests.contains(id)
                                && self.file_requests.len() < 24
                                && !self.missing_files.get(id)
                                    .is_some_and(|at| at.elapsed() < Duration::from_secs(120)) {
                                self.missing_files.remove(id);
                                self.file_requests.insert(id.clone());
                                self.command(Command::LoadFileInfo(id.clone()));
                            }
                            // Only visible images occupy the thumbnail queue.
                            if self.show_image_previews
                                && in_view
                                && self.file_infos.get(id).is_some_and(FileInfo::previewable)
                                && !self.previews.contains_key(id)
                                && !self.preview_failures.get(id)
                                    .is_some_and(|at| at.elapsed() < Duration::from_secs(90))
                                && !self.preview_requests.contains(id)
                                && self.preview_requests.len() < 15 {
                                self.preview_failures.remove(id);
                                self.preview_requests.insert(id.clone());
                                self.command(Command::LoadThumbnail(id.clone()));
                            }
                        }
                        if !post.metadata.reactions.is_empty() {
                            let reactions = grouped_reactions(&post.metadata.reactions, &self.my_id);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for (emoji, count, mine) in reactions.iter().take(24) {
                                    let image_id = self.inline_emoji.get(emoji)
                                        .or_else(|| self.custom_emojis.iter()
                                            .find(|custom| custom.name == *emoji).map(|c| &c.id))
                                        .and_then(|id| self.emoji_texture(id, ui.ctx()))
                                        .map(|texture| texture.id())
                                        .or_else(|| self.color_emojis.texture(
                                            ui.ctx(), &emoji_symbol(emoji)));
                                    if paint_reaction_chip(ui, emoji, *count, *mine,
                                        image_id, self.dark).clicked() {
                                        action = Some(Action::ReactEmoji(post.id.clone(), emoji.clone()));
                                    }
                                }
                            });
                        }
                        if let Some(priority) = &post.metadata.priority {
                            if priority.requested_ack {
                                let mine = priority.acknowledgements.iter().any(
                                    |ack| ack.user_id == self.my_id);
                                ui.horizontal_wrapped(|ui| {
                                    let label = if mine { "Подтверждено ✓" } else { "Подтвердить ознакомление" };
                                    if ui.add_enabled(!self.ack_pending.contains(&post.id),
                                        egui::Button::new(label))
                                        .on_hover_text(if mine {
                                            "Снять подтверждение (может быть ограничено сервером по времени)"
                                        } else {
                                            "Подтвердить прочтение/выполнение сообщения"
                                        }).clicked() {
                                        action = Some(Action::Ack(post.id.clone(), !mine));
                                    }
                                    if ui.link(format!("Подтвердили: {}", priority.acknowledgements.len()))
                                        .on_hover_text("Посмотреть, кто подтвердил ознакомление")
                                        .clicked() {
                                        action = Some(Action::ShowPostPeople(
                                            post_people::from_post(post, PeopleKind::Acknowledgements)));
                                    }
                                    if self.ack_pending.contains(&post.id) { ui.spinner(); }
                                });
                            }
                        }
                        if !thread && post.reply_count > 0 {
                            ui.horizontal(|ui| {
                                let title = reply_count_label(post.reply_count);
                                if ui.link(format!("Обсуждение · {title}"))
                                    .on_hover_text("Открыть ответы в треде").clicked() {
                                    action = Some(Action::Thread(post.id.clone()));
                                }
                                if post.last_reply_at > 0 {
                                    ui.weak(format!("Последний ответ: {}", format_time(post.last_reply_at, self.clock_24h)));
                                }
                            });
                        }
                        if self.delete_id == post.id {
                            ui.horizontal(|ui| {
                                ui.colored_label(Color32::RED, "Удалить сообщение?");
                                if ui.small_button("Да, удалить").clicked() {
                                    action = Some(Action::ConfirmDelete(post.id.clone()));
                                }
                                if ui.small_button("Отмена").clicked() { action = Some(Action::CancelDelete); }
                            });
                        }
                    });
                });
                // Floating post actions never add a row to message layout.
                if extra_actions && (self.open_post_menu.is_none() || menu_open_for_post) {
                    let previous_popup = self.open_post_menu.as_ref()
                        .filter(|_| menu_open_for_post).map(|owner| owner.3);
                    let mut popup = previous_popup;
                    let panel = ui.clip_rect();
                    let show_quick = self.one_click_reactions && panel.width() >= 260.0
                        && post.kind != "system_ephemeral" && post.kind != "ephemeral";
                    let position = egui::pos2(panel.right() - 4.0, row.response.rect.top() + 1.0);
                    // The root post may appear in both the timeline and the
                    // right-side thread; the two toolbars need separate egui IDs.
                    let tools = egui::Area::new(egui::Id::new((
                        "post_tools_v059",
                        self.channel_id.as_str(),
                        if thread { self.thread_id.as_str() } else { "" },
                        post.id.as_str(),
                    )))
                        .pivot(egui::Align2::RIGHT_TOP).fixed_pos(position).movable(false).order(egui::Order::Foreground)
                        .show(ui.ctx(), |ui| {
                            egui::Frame::default().fill(self.theme_palette.role(SURFACE))
                                .stroke(egui::Stroke::new(1.0, self.theme_palette.role(BORDER)))
                                .inner_margin(egui::Margin::symmetric(3, 2))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if !thread && extra_actions && ui.small_button("↩").on_hover_text("Ответить в обсуждении").clicked() {
                                            action = Some(Action::Thread(if post.root_id.is_empty() {
                                                post.id.clone()
                                            } else { post.root_id.clone() }));
                                        }
                                        if show_quick {
                                            for name in self.quick_reactions.names() {
                                                let mine = post.metadata.reactions.iter().any(|reaction|
                                                    reaction.user_id == self.my_id && reaction.emoji_name == *name);
                                                let symbol = emoji_symbol(name);
                                                let texture = self.inline_emoji.get(name)
                                                    .and_then(|id| self.emoji_texture(id, ui.ctx()))
                                                    .map(|texture| texture.id())
                                                    .or_else(|| self.color_emojis.texture(ui.ctx(), &symbol));
                                                let button = if let Some(id) = texture {
                                                    egui::Button::image(egui::Image::new((id, egui::vec2(18.0, 18.0))))
                                                } else {
                                                    egui::Button::new(name.chars().take(3).collect::<String>())
                                                };
                                                let verb = if mine { "Снять" } else { "Поставить" };
                                                if ui.add(button.selected(mine))
                                                    .on_hover_text(format!("{verb} реакцию :{name}:")).clicked() {
                                                    action = Some(Action::ReactEmoji(post.id.clone(), name.clone()));
                                                }
                                            }
                                        }
                                        let saved = self.saved_ids.contains(&post.id);
                                        if native_icons::button(ui, UiIcon::Bookmark)
                                            .on_hover_text(if saved { "Убрать из сохранённых" } else { "Сохранить сообщение" })
                                            .clicked() {
                                            action = Some(Action::Saved(post.id.clone(), !saved));
                                        }
                                        let reactions = native_icons::button(ui, UiIcon::Emoji)
                                            .on_hover_text("Поставить реакцию");
                                        crate::message_actions::popup_button(ui, &reactions,
                                            crate::message_actions::PopupKind::Reactions, &mut popup, |ui| {
                                            for (symbol, id) in [
                                                ("👍", "thumbsup"), ("👀", "eyes"), ("✅", "white_check_mark"),
                                                ("❤️", "heart"), ("🎉", "tada"), ("😄", "smile")
                                            ] {
                                                let displayed = if font_support::emoji_supported(ui.ctx(), symbol) {
                                                    symbol.to_owned()
                                                } else { format!(":{id}:") };
                                                if ui.button(displayed).clicked() {
                                                    action = Some(Action::ReactEmoji(post.id.clone(), id.to_owned()));
                                                    return true;
                                                }
                                            }
                                            ui.separator();
                                            ui.add(egui::TextEdit::singleline(&mut self.reaction_input)
                                                .hint_text("Имя эмодзи, например rocket").desired_width(185.0));
                                            if ui.button("Поставить реакцию").clicked() {
                                                let emoji = self.reaction_input.trim().trim_matches(':').to_owned();
                                                action = Some(Action::ReactEmoji(post.id.clone(), emoji));
                                                self.reaction_input.clear();
                                                return true;
                                            }
                                            if ui.button("Каталог эмодзи…").clicked() {
                                                action = Some(Action::EmojiPicker(post.id.clone()));
                                                return true;
                                            }
                                            false
                                        });
                                        let more = native_icons::button(ui, UiIcon::More)
                                            .on_hover_text("Дополнительные действия");
                                        crate::message_actions::popup_button(ui, &more,
                                            crate::message_actions::PopupKind::More, &mut popup, |ui| {
                                            let currently_saved = self.saved_ids.contains(&post.id);
                                            if ui.button(if currently_saved { "Убрать из сохранённых" } else { "Сохранить сообщение" }).clicked() {
                                                action = Some(Action::Saved(post.id.clone(), !currently_saved));
                                                return true;
                                            }
                                            if ui.button(if post.is_pinned { "Открепить" } else { "Закрепить" }).clicked() {
                                                action = Some(Action::Pin(post.id.clone(), !post.is_pinned));
                                                return true;
                                            }
                                            if ui.button("Скопировать ссылку").clicked() {
                                                let link = format!("{}/_redirect/pl/{}", self.server.trim_end_matches('/'), post.id);
                                                ui.ctx().copy_text(link);
                                                return true;
                                            }
                                            if ui.button("Пометить как непрочитанное").clicked() {
                                                action = Some(Action::MarkUnread(post.id.clone()));
                                                return true;
                                            }
                                            if ui.button("Напомнить позже…").clicked() {
                                                action = Some(Action::Remind(post.id.clone()));
                                                return true;
                                            }
                                            if !post.metadata.reactions.is_empty()
                                                && ui.button("Кто поставил реакции…").clicked() {
                                                action = Some(Action::ShowPostPeople(
                                                    post_people::from_post(post, PeopleKind::Reactions)));
                                                return true;
                                            }
                                            if self.channels.iter().any(|ch|
                                                crate::message_forward::forwardable_source(post, ch))
                                                && ui.button("Переслать…").clicked() {
                                                action = Some(Action::Forward {
                                                    post_id: post.id.clone(),
                                                    source_channel: post.channel_id.clone(),
                                                    preview: crate::message_forward::snippet(&post.message),
                                                    selection: crate::message_forward::ForwardSelection {
                                                        edit_at: post.edit_at, message: post.message.clone(),
                                                        file_ids: post.file_ids.clone(), include_files: false,
                                                    },
                                                });
                                                return true;
                                            }
                                            if !post.message.trim().is_empty() {
                                                if ui.button("Цитировать в ответе").clicked() {
                                                    action = Some(Action::Quote(post.message.clone(), thread));
                                                    return true;
                                                }
                                                if ui.button("Цитировать в обсуждении").clicked() {
                                                    action = Some(Action::QuoteInThread {
                                                        root_id: if post.root_id.is_empty() {
                                                            post.id.clone()
                                                        } else { post.root_id.clone() },
                                                        message: post.message.clone(),
                                                    });
                                                    return true;
                                                }
                                            }
                                            if ui.button("Копировать текст").clicked() {
                                                ui.ctx().copy_text(post.message.clone());
                                                return true;
                                            }
                                            // Keep all actions accessible without hover,
                                            // including for keyboard navigation and touch.
                                            if is_mine {
                                                ui.separator();
                                                if ui.button("Изменить сообщение").clicked() {
                                                    action = Some(Action::Edit(post.id.clone(), post.message.clone()));
                                                    return true;
                                                }
                                                if ui.button("Удалить сообщение").clicked() {
                                                    action = Some(Action::Delete(post.id.clone()));
                                                    return true;
                                                }
                                            }
                                            if !thread {
                                                ui.separator();
                                                if ui.button("Ответить в обсуждении").clicked() {
                                                    action = Some(Action::Thread(post.id.clone()));
                                                    return true;
                                                }
                                            }
                                            if ui.button("Каталог эмодзи…").clicked() {
                                                action = Some(Action::EmojiPicker(post.id.clone()));
                                                return true;
                                            }
                                            false
                                        });
                                    });
            
                                });
                        });
                    if popup != previous_popup {
                        self.open_post_menu = popup.map(|kind| (
                            self.channel_id.clone(),
                            if thread { self.thread_id.clone() } else { String::new() },
                            post.id.clone(), kind,
                        ));
                    }
                    if pointer.is_some_and(|pos|
                        tools.response.rect.expand(5.0).contains(pos)) {
                        hovered_toolbar_post = Some(post.id.as_str());
                    }
                }
                if !thread && self.history_anchor.as_deref() == Some(post.id.as_str()) {
                    ui.scroll_to_rect(row.response.rect, Some(egui::Align::Min));
                    self.history_anchor = None;
                }
                if !thread && self.history_scroll_latest
                    && newest_post.as_deref() == Some(post.id.as_str()) {
                    ui.scroll_to_rect(row.response.rect, Some(egui::Align::Max));
                    self.history_scroll_latest = false;
                }
                if self.jump_target.as_deref() == Some(post.id.as_str()) {
                    ui.scroll_to_rect(row.response.rect, Some(egui::Align::Center));
                    self.jump_target = None;
                }
                if pointer.is_some_and(|pos| crate::message_actions::row_hover_rect(
                    row.response.rect, ui.clip_rect()).contains(pos)) {
                    pointed_post = Some(post.id.as_str());
                }
                // Messages from the same author form a compact visual group.
                ui.add_space(if grouped { 2.0 }
                    else if self.compact_messages { 3.0 } else { 8.0 });
                if !grouped && !self.compact_messages { ui.separator(); }
            }
        });
        // Hover selection is ephemeral and scoped to the currently rendered
        // scroll panel. No post bodies, identities, or network requests are
        // retained to implement compact actions.
        // If a server refresh removed the menu's post, do not leave a stale
        // popup pin that suppresses hover for the remaining conversation.
        let menu_post_missing = self.open_post_menu.as_ref().is_some_and(|(ch, root, id, _)| {
            ch == &self.channel_id
                && root.as_str() == if thread { self.thread_id.as_str() } else { "" }
                && !posts.iter().any(|post| post.id == *id
                    && post.delete_at == 0 && (thread || post.is_channel_root()))
        });
        if menu_post_missing { self.open_post_menu = None; }
        let pointer_in_scroll = ui.ctx().pointer_hover_pos()
            .is_some_and(|pos| scroll.inner_rect.contains(pos));
        let next_hover = if self.open_post_menu.is_some() {
            // A menu anchored to another post must not be replaced by hover.
            ""
        } else {
            crate::message_actions::next_hovered(
                pointer_in_scroll || hovered_toolbar_post.is_some(),
                hovered_toolbar_post.or(pointed_post)).unwrap_or_default()
        };
        let hovered = &mut self.hovered_post_id[usize::from(thread)];
        if hovered.as_str() != next_hover {
            hovered.clear();
            hovered.push_str(next_hover);
            ui.ctx().request_repaint();
        }
        if !thread {
            let wheel_y = ui.input(|input| input.raw_scroll_delta.y);
            let pointer_inside = ui.ctx().pointer_hover_pos()
                .is_some_and(|pos| scroll.inner_rect.contains(pos));
            if should_request_older_history(scroll.state.offset.y,
                wheel_y, pointer_inside, self.history_loading, self.history_exhausted) {
                self.request_older_history();
            }
        }
        action
    }

    fn insert_composer_emoji(&mut self, ctx: &egui::Context, target: &str, name: &str) -> bool {
        let Some(thread) = picker_target_thread(target, &self.channel_id, &self.thread_id)
            else { return false };
        let symbol = emoji_for_message(name);
        let draft = if thread { &mut self.thread_draft } else { &mut self.draft };
        format_editor_markdown(ctx, composer_editor_id(thread), draft, &symbol);
        self.persist_drafts(true);
        true
    }

    fn composer(&mut self, ui: &mut egui::Ui, thread: bool) {
        if !thread && self.priority_channel != self.channel_id {
            self.priority_channel = self.channel_id.clone();
            self.compose_priority = ComposePriority::default();
        }
        let pending = if thread { self.sending_thread } else { self.sending };
        let context = self.attachment_key(thread);
        let attachments = self.pending_attachments.get(&context)
            .cloned().unwrap_or_default();
        let has_files = !attachments.is_empty();
        // Queue previews only for the visible composer. A bounded worker
        // decodes small images; the UI never reads image bytes from disk.
        for path in &attachments {
            if self.local_preview_requested.len() >= 8 { break; }
            if local_preview::may_preview(path)
                && !self.local_preview_textures.contains_key(path)
                && !self.local_preview_requested.contains(path)
                && !self.local_preview_failed.contains(path)
                && self.local_previewer.request(path.clone()) {
                self.local_preview_requested.insert(path.clone());
            }
        }
        let root_id = if thread { self.thread_id.clone() } else { String::new() };
        if let Some((channel_id, root, response)) = self.slash_ephemeral.clone() {
            if channel_id == self.channel_id && root == root_id {
                let mut close = false;
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.strong("Ответ команды · только для вас");
                        if ui.small_button("×").on_hover_text("Скрыть ответ команды")
                            .clicked() { close = true; }
                    });
                    self.show_post_markdown(ui, &response);
                });
                if close { self.slash_ephemeral = None; }
            }
        }
        let draft = if thread { &mut self.thread_draft } else { &mut self.draft };
        let editor_id = composer_editor_id(thread);
        // Only capture the original text on the frame of a plain Enter.
        // egui's multiline editor may insert a newline before returning;
        // in Enter-to-send mode the original draft must be sent instead.
        let current_mentions_open = self.mention_active
            && self.mention_context == context;
        let plain_enter_send = self.enter_to_send
            && ui.memory(|m| m.has_focus(editor_id))
            && ui.input(|input| input.raw.events.iter().any(|event|
                matches!(event, egui::Event::Key {
                    key: egui::Key::Enter, pressed: true, repeat: false, modifiers, ..
                } if crate::composer_keys::plain_enter_sends(
                    true, true, current_mentions_open, pending,
                    true, false,
                    modifiers.ctrl, modifiers.shift, modifiers.alt, modifiers.command))));
        let original_before_enter = plain_enter_send.then(|| draft.clone());
        let mut send = plain_enter_send;
        let mut edit_last = false;
        let mut schedule = false;
        let mut attach = !pending && attachments.len() < 5 && ui.memory(|m| m.has_focus(editor_id))
            && ui.input_mut(|input| input.modifiers.matches_exact(egui::Modifiers::CTRL)
                && input.consume_key(egui::Modifiers::CTRL, egui::Key::U));
        let mut open_emoji = false;
        let mut open_slash_picker = false;
        let mut toggle_preview = false;
        let mut paste_image = false;
        let mut explicit_paste = false;
        let mut active = false;
        let mut edited = false;
        let mut code_block = false;
        let mut insert: Option<&'static str> = None;
        egui::Frame::default().fill(self.theme_palette.editor)
            .stroke(egui::Stroke::new(2.0_f32, self.theme_palette.border))
            .inner_margin(egui::Margin::symmetric(9, 7))
            .show(ui, |ui| {
                if !pending {
                    match editor_shortcut(ui, editor_id) {
                        Some(EditorShortcut::Format(snippet)) => insert = Some(snippet),
                        Some(EditorShortcut::Preview) => toggle_preview = true,
                        None => {}
                    }
                }
                let editor = egui::TextEdit::multiline(draft)
                    .id(editor_id)
                    .desired_rows(2).frame(false).desired_width(f32::INFINITY)
                    .hint_text(if thread { "Ответить в этой теме…" } else { "Написать сообщение…" });
                let editor_response = ui.add_enabled(!pending, editor);
                active = editor_response.has_focus();
                edited = editor_response.changed();
                if let Some(ref previous) = original_before_enter {
                    *draft = previous.clone();
                    // If TextEdit processed the newline, return the cursor
                    // to a valid position in the restored text.
                    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), editor_id) {
                        if let Some(mut selection) = state.cursor.char_range() {
                            let limit = draft.chars().count();
                            selection.primary.index = selection.primary.index.min(limit);
                            selection.secondary.index = selection.secondary.index.min(limit);
                            state.cursor.set_char_range(Some(selection));
                            state.store(ui.ctx(), editor_id);
                        }
                    }
                    edited = false;
                }
                if active && !pending {
                    // Clipboard text is still handled by egui TextEdit. When
                    // an image is present, the separate worker stages a PNG.
                    paste_image = ui.input(|input| input.raw.events.iter().any(|event|
                        matches!(event, egui::Event::Key {
                            key: egui::Key::V, pressed: true, modifiers, ..
                        } if modifiers.ctrl && !modifiers.alt && !modifiers.shift)));
                }
                ui.horizontal_wrapped(|ui| {
                    for (label, tooltip, snippet) in [
                        ("B", "Вставить жирный Markdown", "**жирный текст**"),
                        ("I", "Вставить курсив", "*курсив*"),
                    ] {
                        if ui.add_enabled(!pending, egui::Button::new(label).small()).on_hover_text(tooltip).clicked() {
                            insert = Some(snippet);
                        }
                    }
                    if ui.add_enabled(!pending, egui::Button::new("Эмодзи"))
                        .on_hover_text("Вставить эмодзи в сообщение").clicked() {
                        open_emoji = true;
                    }
                    code_block = ui.add_enabled(!pending, egui::Button::new("Блок кода").small())
                        .on_hover_text("Оформить выделение как многострочный код").clicked();
                    if ui.add_enabled_ui(!pending && attachments.len() < 5, |ui|
                        native_icons::button(ui, UiIcon::Attach)
                            .on_hover_text("Прикрепить файлы (Ctrl+U)").clicked()).inner {
                        attach = true;
                    }
                    if ui.small_button(if self.composer_expanded[usize::from(thread)] { "Свернуть" } else { "Ещё…" }).clicked() {
                        self.composer_expanded[usize::from(thread)] = !self.composer_expanded[usize::from(thread)];
                    }
                });
                if self.composer_expanded[usize::from(thread)] {
                ui.horizontal_wrapped(|ui| {
                    for (label, tooltip, snippet) in [
                        ("S", "Вставить зачёркнутый текст", "~~текст~~"),
                        ("{}", "Вставить код", "`код`"),
                        ("•", "Маркированный список", "\n- пункт списка"),
                        ("1.", "Нумерованный список", "\n1. пункт списка"),
                        ("H3", "Заголовок третьего уровня", "### "),
                        ("Цитата", "Оформить строки как цитату", "\n> цитата"),
                        ("Ссылка", "Вставить ссылку", "[ссылка](https://)"),
                    ] {
                        if ui.add_enabled(!pending, egui::Button::new(label).small()).on_hover_text(tooltip).clicked() {
                            insert = Some(snippet);
                        }
                    }
                    let shown = if thread { self.thread_preview } else { self.compose_preview };
                    if ui.small_button(if shown { "Скрыть превью" } else { "Предпросмотр" })
                        .on_hover_text("Показать отформатированное сообщение")
                        .clicked() { toggle_preview = true; }
                    if ui.add_enabled(!pending, egui::Button::new("Скриншот"))
                        .on_hover_text("Вставить изображение из буфера обмена (Ctrl+V)").clicked() {
                        paste_image = true;
                        explicit_paste = true;
                    }
                    if ui.add_enabled(!pending && draft.trim().is_empty(),
                        egui::Button::new("Команды /"))
                        .on_hover_text("Доступные команды и интеграции Mattermost").clicked() {
                        open_slash_picker = true;
                    }
                    if ui.add_enabled(!pending && !has_files && !draft.trim().is_empty()
                        && (thread || self.compose_priority.level == PriorityLevel::Normal),
                        egui::Button::new("Позже…")).on_hover_text("Запланировать отправку на сервере").clicked() {
                        schedule = true;
                    }
                });
                // Priority is a property of the root post, not of thread replies.
                // Leave scheduling separate: that endpoint does not accept this
                // metadata, so the Later button is disabled for priority posts.
                if !thread {
                    ui.horizontal_wrapped(|ui| {
                        ui.weak("Приоритет:");
                        ui.add_enabled_ui(!pending, |ui| {
                            let original = self.compose_priority.level;
                            egui::ComboBox::from_id_salt("compose_priority")
                                .selected_text(self.compose_priority.level.label())
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.compose_priority.level,
                                        PriorityLevel::Normal, "Обычное");
                                    ui.selectable_value(&mut self.compose_priority.level,
                                        PriorityLevel::Important, "Важное");
                                    ui.selectable_value(&mut self.compose_priority.level,
                                        PriorityLevel::Urgent, "Срочное");
                                });
                            if original != self.compose_priority.level {
                                self.compose_priority.persistent_notifications = false;
                                self.compose_priority.requested_ack =
                                    self.compose_priority.level == PriorityLevel::Urgent;
                            }
                            if self.compose_priority.level != PriorityLevel::Normal {
                                ui.checkbox(&mut self.compose_priority.requested_ack,
                                    "Запросить подтверждение");
                            }
                            if self.compose_priority.level == PriorityLevel::Urgent
                                && self.compose_priority.requested_ack {
                                ui.checkbox(&mut self.compose_priority.persistent_notifications,
                                    "Повторные уведомления")
                                    .on_hover_text("Сервер будет повторять уведомления до подтверждения");
                            } else {
                                self.compose_priority.persistent_notifications = false;
                            }
                        });
                    });
                }
                } else if !thread && self.compose_priority.level != PriorityLevel::Normal {
                    ui.small(self.compose_priority.level.label());
                }
                if send_button(ui, !pending && (!draft.trim().is_empty() || has_files),
                    self.theme_palette.role(ACTIVE), self.enter_to_send).clicked() {
                    send = true;
                }
            });
        if toggle_preview {
            if thread { self.thread_preview = !self.thread_preview; }
            else { self.compose_preview = !self.compose_preview; }
        }
        if (if thread { self.thread_preview } else { self.compose_preview }) {
            let preview = if thread { self.thread_draft.clone() } else { self.draft.clone() };
            if !preview.trim().is_empty() {
                ui.group(|ui| {
                    ui.weak("Предпросмотр Markdown");
                    egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                        self.show_post_markdown(ui, &preview);
                    });
                });
            }
        }
        if paste_image && !self.clipboard_pending {
            if self.clipboard_capture.request(
                self.clipboard_epoch, context.clone(), explicit_paste) {
                self.clipboard_pending = true;
                ui.ctx().request_repaint_after(Duration::from_millis(120));
            } else if explicit_paste {
                self.notice = "Загрузка скриншота уже выполняется".into();
            }
        }
        // One preview row per file, without reading file contents into UI memory.
        let mut remove_attachment = None;
        if !attachments.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.weak(format!("Вложения ({}/5):", attachments.len()));
                for (index, path) in attachments.iter().enumerate() {
                    let name = path.file_name().and_then(|value| value.to_str())
                        .unwrap_or("Файл");
                    let size = std::fs::metadata(path).ok()
                        .map(|info| attachment_display_size(info.len()))
                        .unwrap_or_else(|| "недоступен".into());
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            if let Some(texture) = self.local_preview_textures.get(path) {
                                let original = texture.size_vec2();
                                ui.image((texture.id(), original));
                            } else if self.local_preview_requested.contains(path) {
                                ui.spinner();
                            }
                            ui.vertical(|ui| {
                                ui.label(format!("{} · {}",
                                    name.chars().take(50).collect::<String>(), size));
                                if ui.add_enabled(!pending, egui::Button::new("Убрать"))
                                    .on_hover_text("Убрать вложение из черновика").clicked() {
                                    remove_attachment = Some(index);
                                }
                            });
                        });
                    });
                }
            });
            ui.small("Файлы отправятся вместе с текстом одним сообщением. До 5 файлов. GIF показывается статичным кадром.");
            if pending {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak("Отправка… ход передачи и отмена — в нижней панели.");
                });
                ui.ctx().request_repaint_after(Duration::from_millis(250));
            }
        }
        if let Some(index) = remove_attachment {
            if let Some(files) = self.pending_attachments.get_mut(&context) {
                if index < files.len() {
                    let removed = files.remove(index);
                    self.clipboard_owned.remove(&removed);
                }
                if files.is_empty() { self.pending_attachments.remove(&context); }
            }
        }
        if code_block {
            let draft = if thread { &mut self.thread_draft } else { &mut self.draft };
            let mut state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
            let range = state.cursor.char_range().map(|range| {
                let a = range.primary.index;
                let b = range.secondary.index;
                a.min(b)..a.max(b)
            });
            let body = crate::code_blocks::insert(draft, range);
            use egui::text::{CCursor, CCursorRange};
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(body.start), CCursor::new(body.end))));
            state.store(ui.ctx(), editor_id);
            ui.memory_mut(|memory| memory.request_focus(editor_id));
            self.persist_drafts(true);
        }
        if let Some(snippet) = insert {
            let draft = if thread { &mut self.thread_draft } else { &mut self.draft };
            format_editor_markdown(ui.ctx(), editor_id, draft, snippet);
            self.persist_drafts(true);
        }
        if open_slash_picker {
            let draft = if thread { &mut self.thread_draft } else { &mut self.draft };
            if draft.trim().is_empty() {
                *draft = "/".into();
                ui.memory_mut(|m| m.request_focus(editor_id));
                self.persist_drafts(true);
            }
        }
        // Autocomplete is fetched once per team on demand, not per keystroke.
        // A missing/forbidden catalog never blocks manually typed commands.
        let slash_query = crate::slash_commands::typed_trigger(
            if thread { &self.thread_draft } else { &self.draft }).map(str::to_owned);
        if let Some(query) = slash_query {
            let team_id = self.active_slash_team();
            if !team_id.is_empty() && self.slash_catalog_team != team_id {
                self.slash_catalog_team = team_id.clone();
                self.slash_catalog.clear();
                self.command(Command::LoadSlashCommands(team_id));
            }
            let mut picked: Option<String> = None;
            ui.horizontal_wrapped(|ui| {
                ui.weak("Команды:");
                let mut visible = 0;
                for cmd in &self.slash_catalog {
                    if !cmd.trigger.starts_with(&query) { continue; }
                    if visible >= 8 { break; }
                    visible += 1;
                    let description = if cmd.auto_complete_desc.is_empty() {
                        &cmd.display_name
                    } else { &cmd.auto_complete_desc };
                    if ui.small_button(format!("/{}", cmd.trigger))
                        .on_hover_text(format!("{description} {}", cmd.auto_complete_hint))
                        .clicked() {
                        picked = Some(cmd.trigger.clone());
                    }
                }
                if visible == 0 {
                    ui.small("Можно ввести slash-команду вручную.");
                }
            });
            if let Some(trigger) = picked {
                let draft = if thread { &mut self.thread_draft } else { &mut self.draft };
                if crate::slash_commands::complete_first_token(draft, &trigger) {
                    ui.memory_mut(|m| m.request_focus(editor_id));
                    self.persist_drafts(true);
                }
            }
        }
        let mention_context = self.attachment_key(thread);
        if active && !pending {
            let text = if thread { &self.thread_draft } else { &self.draft };
            if let Some(prefix) = active_mention(text) {
                if !self.mention_active || self.mention_query != prefix
                    || self.mention_context != mention_context {
                    self.mention_active = true;
                    self.mention_query = prefix.clone();
                    self.mention_context = mention_context.clone();
                    self.mention_users.clear();
                    self.command(Command::SearchMentions {
                        term: prefix, channel_id: self.channel_id.clone()
                    });
                }
            } else {
                self.mention_active = false;
                self.mention_query.clear();
                self.mention_users.clear();
            }
        }
        // Editor focus moves to the suggestion button before the click is
        // handled. Keep the list visible long enough to accept that click.
        if self.mention_active && self.mention_context == mention_context && !pending {
            let prefix = self.mention_query.to_lowercase();
            let mut chosen: Option<String> = None;
            ui.horizontal_wrapped(|ui| {
                ui.weak("Упомянуть:");
                let in_regular_channel = self.channels.iter().any(|ch|
                    ch.id == self.channel_id && matches!(ch.kind.as_str(), "O" | "P"));
                for (trigger, description) in
                    crate::broadcast_mentions::suggestions(&prefix, in_regular_channel) {
                    if ui.small_button(format!("@{trigger}"))
                        .on_hover_text(description).clicked() {
                        chosen = Some(trigger.to_owned());
                    }
                }
                for user in self.mention_users.iter().filter(|u| {
                    prefix.is_empty() || u.username.to_lowercase().contains(&prefix)
                        || u.label().to_lowercase().contains(&prefix)
                }).take(8) {
                    if ui.small_button(format!("@{}", user.username))
                        .on_hover_text(user.label()).clicked() {
                        chosen = Some(user.username.clone());
                    }
                }
            });
            if let Some(username) = chosen {
                let text = if thread { &mut self.thread_draft } else { &mut self.draft };
                if insert_mention(text, &username) {
                    self.mention_active = false;
                    self.mention_context.clear();
                    self.mention_query.clear();
                    self.mention_users.clear();
                    self.persist_drafts(true);
                }
            }
        }
        if edited && !pending && self.send_typing_enabled {
            let nonempty = if thread { !self.thread_draft.trim().is_empty() }
                else { !self.draft.trim().is_empty() };
            let context = format!("{}:{}", self.channel_id,
                if thread { self.thread_id.as_str() } else { "" });
            if nonempty && !self.channel_id.is_empty()
                && (self.last_typing_context != context
                    || self.last_typing_sent.elapsed() >= Duration::from_secs(4)) {
                self.last_typing_sent = Instant::now();
                self.last_typing_context = context;
                self.command(Command::Typing {
                    channel_id: self.channel_id.clone(),
                    root_id: if thread { self.thread_id.clone() } else { String::new() }
                });
            }
        }
        if active && !pending && !has_files
            && (if thread { self.thread_draft.trim().is_empty() } else { self.draft.trim().is_empty() })
            && ui.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::ArrowUp)) {
            edit_last = true;
        }
        if active && !pending && ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter)) {
            send = true;
        }
        if schedule { self.open_schedule_composer(thread); }
        if open_emoji && !self.channel_id.is_empty() {
            let root = if thread { self.thread_id.as_str() } else { "" };
            self.act(Action::EmojiPicker(
                composer_emoji_target(&self.channel_id, root)
            ));
        }
        if edit_last {
            let source = if thread { &self.thread_posts } else { &self.posts };
            if let Some(post) = crate::composer_keys::latest_editable_post(
                source, &self.my_id, &self.channel_id,
                if thread { &self.thread_id } else { "" }) {
                self.act(Action::Edit(post.id.clone(), post.message.clone()));
            }
        }
        if send { self.send(thread); }
        if attach && !self.channel_id.is_empty() {
            if let Some(paths) = rfd::FileDialog::new().pick_files() {
                self.queue_attachments(thread, paths);
            }
        }
    }

    fn center(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(self.theme_palette.role(SURFACE)).inner_margin(egui::Margin::symmetric(12, 8)))
            .show(ctx, |ui| {
                ui.visuals_mut().override_text_color = Some(self.theme_palette.role(WHITE));
                if self.channel_id.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(100.0);
                        ui.heading("Выбери канал или обсуждение");
                        ui.label("Mattermost Lite — нативный Rust-клиент");
                    });
                    return;
                }
                let ch = self.channels.iter().find(|ch| ch.id == self.channel_id);
                let title = ch.map(|ch| ch.label(&self.users, &self.my_id)).unwrap_or_else(|| "Канал".into());
                let header = ch.map(|ch| ch.header.clone()).unwrap_or_default();
                let purpose = ch.map(|ch| ch.purpose.clone()).unwrap_or_default();
                let channel_kind = ch.map(|ch| ch.kind.clone()).unwrap_or_default();
                let regular_channel = channel_kind == "O" || channel_kind == "P";
                let mut open_settings = false;
                let mut favorite = false;
                let mut open_members = false;
                let mut open_pinned = false;
                let mut open_bookmarks = false;
                // Upstream keeps the title at left and channel tools aligned
                // to the far right; overflow prevents controls from pushing
                // the title offscreen in narrow split panes.
                ui.horizontal(|ui| {
                    let starred = self.favorites.contains(&self.channel_id);
                    if ui.small_button(if starred { "★" } else { "☆" })
                        .on_hover_text(if starred { "Убрать из Избранного" }
                            else { "Добавить в Избранное" }).clicked() { favorite = true; }
                    let width = ui.available_width();
                    let visible_chars = if width < 350.0 { 19 } else { 45 };
                    let title = if channel_kind == "P" {
                        native_icons::inline(ui, UiIcon::Lock).on_hover_text("Закрытый канал");
                        title.trim_start_matches("# ").to_owned()
                    } else { title.clone() };
                    let short_title = if title.chars().count() > visible_chars {
                        format!("{}…", title.chars().take(visible_chars - 1).collect::<String>())
                    } else { title.clone() };
                    ui.label(RichText::new(short_title).size(15.0).strong()
                        .color(self.theme_palette.role(WHITE))).on_hover_text(&title);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.menu_button("⋯", |ui| {
                            if ui.button("Информация и настройки канала…").clicked() {
                                open_settings = true;
                                ui.close_menu();
                            }
                            if ui.button("Закреплённые сообщения").clicked() {
                                open_pinned = true;
                                ui.close_menu();
                            }
                            if ui.button("Закладки канала").clicked() {
                                open_bookmarks = true;
                                ui.close_menu();
                            }
                            if ui.button("Обновить переписку").clicked() {
                                self.command(Command::SelectChannel(self.channel_id.clone()));
                                ui.close_menu();
                            }
                            if regular_channel {
                                ui.separator();
                                if ui.button("Выйти из канала…").clicked() {
                                    self.leave_confirm = true;
                                    ui.close_menu();
                                }
                            }
                        });
                        if native_icons::button(ui, UiIcon::Search)
                            .on_hover_text("Поиск по этому каналу").clicked() {
                            self.search_mode_files = false;
                            self.search_only_channel = true;
                            self.search_filters_open = true;
                            self.search_text.clear();
                            self.search();
                        }
                        if width > 380.0 {
                            if native_icons::button(ui, UiIcon::Bookmark)
                                .on_hover_text("Закладки канала").clicked() {
                                open_bookmarks = true;
                            }
                            if native_icons::button(ui, UiIcon::Pin)
                                .on_hover_text("Закреплённые сообщения").clicked() {
                                open_pinned = true;
                            }
                        }
                        if channel_kind != "D" && channel_kind != "G" {
                            if native_icons::button(ui, UiIcon::Users)
                                .on_hover_text("Участники канала").clicked() {
                                open_members = true;
                            }
                        }
                    });
                });
                if open_settings {
                    self.settings_id = self.channel_id.clone();
                    self.settings_title = title;
                    self.settings_header = header.clone();
                    self.settings_purpose = purpose;
                    self.settings_kind = channel_kind;
                    let props = self.membership.get(&self.settings_id)
                        .map(|member| &member.notify_props);
                    let value = |key: &str| props.and_then(|p| p.get(key))
                        .cloned().unwrap_or_else(|| "default".into());
                    self.settings_desktop = value("desktop");
                    self.settings_email = value("email");
                    self.settings_push = value("push");
                    self.settings_ignore_mentions = value("ignore_channel_mentions");
                    self.settings_open = true;
                }
                if open_members {
                    self.command(Command::ChannelMembers(self.channel_id.clone()));
                }
                if open_bookmarks {
                    self.bookmarks_open = true;
                    self.bookmarks_error.clear();
                    self.command(Command::LoadBookmarks(self.channel_id.clone()));
                }
                if open_pinned {
                    self.close_search_results();
                    self.pinned_view = true;
                    self.saved_view = false;
                    self.search_loading = true;
                    self.search_open = true;
                    self.command(Command::LoadPinned(self.channel_id.clone()));
                }
                if favorite {
                    let enabled = !self.favorites.contains(&self.channel_id);
                    self.command(Command::ToggleFavorite {
                        channel_id: self.channel_id.clone(), enabled
                    });
                }
                if !header.is_empty() { ui.label(RichText::new(header).color(self.theme_palette.role(MUTED)).size(11.0)); }
                if self.bookmarks_channel == self.channel_id && !self.bookmarks.is_empty() {
                    let mut download = None;
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("🔖 Закладки").color(self.theme_palette.role(MUTED)).size(11.0));
                        for bookmark in self.bookmarks.iter().take(12) {
                            let label: String = bookmark.display_name.chars().take(36).collect();
                            match bookmark.kind.as_str() {
                                "file" if !bookmark.file_id.is_empty() => {
                                    native_icons::inline(ui, UiIcon::Attach);
                                    if ui.small_button(label).clicked() {
                                        download = Some(bookmark.file_id.clone());
                                    }
                                }
                                _ => {
                                    if let Some(target) = safe_bookmark_target(bookmark, &self.server) {
                                        ui.hyperlink_to(label, target);
                                    } else {
                                        ui.label(RichText::new(label).color(self.theme_palette.role(MUTED)));
                                    }
                                }
                            }
                        }
                    });
                    if let Some(file_id) = download {
                        self.command(Command::FileName(file_id));
                    }
                }
                ui.add_space(5.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if self.history_loading {
                        ui.spinner();
                        ui.weak("Загружаем историю…");
                    } else if self.history_exhausted {
                        ui.weak("Начало доступной истории");
                    } else if ui.small_button("↑ Старые сообщения")
                        .on_hover_text("История также подгружается при прокрутке вверх").clicked() {
                        self.request_older_history();
                    }
                    if self.history_browsing && ui.small_button("↓ К последним")
                        .on_hover_text("Вернуться к актуальной переписке").clicked() {
                        self.reset_history_state();
                        self.history_scroll_latest = true;
                        self.posts.clear();
                        self.command(Command::SelectChannel(self.channel_id.clone()));
                    }
                });
                let posts = std::mem::take(&mut self.posts);
                composer_dock(ui, false, |ui| {
                    self.composer(ui, false);
                    if let Some(text) = self.typing_label("") {
                        ui.label(RichText::new(text).size(11.0).color(self.theme_palette.role(MUTED)));
                    }
                });
                let action = self.posts_view(ui, &posts, false);
                self.posts = posts;
                if let Some(action) = action { self.act(action); }
            });
    }

    fn file_search_panel(&mut self, ui: &mut egui::Ui) {
        ui.weak(&self.search_result_scope);
        ui.separator();
        if self.search_loading {
            ui.spinner();
            return;
        }
        if !self.search_result_error.is_empty() {
            ui.colored_label(Color32::from_rgb(223, 100, 88), &self.search_result_error);
            return;
        }
        if self.file_search_hits.is_empty() {
            ui.weak("Файлы не найдены");
            return;
        }
        ui.weak(format!("Файлов на странице: {}", self.file_search_hits.len()));
        if self.file_search_hits.len() == crate::model::FILE_SEARCH_LIMIT {
            ui.weak("Показано до 60 файлов; уточни запрос для остальных.");
        }
        let mut download = None;
        let mut jump = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for hit in &self.file_search_hits {
                ui.push_id(&hit.info.id, |ui| {
                    ui.group(|ui| {
                        ui.strong(hit.info.display_name());
                        ui.weak(format!("{} · {}", hit.info.display_size(),
                            hit.info.extension.chars().take(16).collect::<String>().to_uppercase()));
                        if let Some(ch) = self.channels.iter().find(|ch| ch.id == hit.channel_id) {
                            ui.small(ch.label(&self.users, &self.my_id));
                        }
                        if hit.create_at > 0 { ui.small(format_time(hit.create_at, self.clock_24h)); }
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("Скачать").clicked() {
                                download = Some(hit.info.id.clone());
                            }
                            if !hit.post_id.is_empty() && ui.small_button("К сообщению").clicked() {
                                jump = Some((hit.info.id.clone(), hit.post_id.clone()));
                            }
                        });
                    });
                });
            }
        });
        if let Some(file_id) = download { self.command(Command::FileName(file_id)); }
        if let Some((file_id, post_id)) = jump {
            self.command(Command::JumpToFilePost { file_id, post_id });
        }
    }

    fn right(&mut self, ctx: &egui::Context) {
        if !self.search_open && self.thread_id.is_empty() { return; }
        egui::SidePanel::right("thread_panel").resizable(true)
            .default_width(310.0).min_width(230.0)
            .frame(egui::Frame::default().fill(self.theme_palette.role(SURFACE)).inner_margin(egui::Margin::symmetric(10, 8)))
            .show(ctx, |ui| {
                ui.visuals_mut().override_text_color = Some(self.theme_palette.role(WHITE));
                if self.search_open {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(if self.saved_view { "Сохранённые сообщения" } else if self.pinned_view { "Закреплённые сообщения" } else if self.search_result_files { "Найденные файлы" } else { "Результаты поиска" })
                            .color(self.theme_palette.role(WHITE)).strong().size(14.0));
                        if ui.small_button("×").clicked() { self.close_search_results(); }
                    });
                    if !self.search_open { return; }
                    if !self.saved_view && !self.pinned_view {
                        ui.label(RichText::new(format!("Запрос: {}", self.active_search_query)).color(self.theme_palette.role(MUTED)));
                        let mut switch = None;
                        ui.horizontal_wrapped(|ui| {
                            if ui.selectable_label(!self.search_result_files, "Сообщения").clicked() && self.search_result_files {
                                switch = Some(false);
                            }
                            if ui.selectable_label(self.search_result_files, "Файлы").clicked() && !self.search_result_files {
                                switch = Some(true);
                            }
                        });
                        if let Some(files) = switch {
                            self.search_mode_files = files;
                            self.search();
                        }
                        if self.search_result_files {
                            self.file_search_panel(ui);
                            return;
                        }
                    }
                    ui.separator();
                    if !self.search_result_error.is_empty() {
                        ui.colored_label(Color32::from_rgb(223, 100, 88), &self.search_result_error);
                        return;
                    }
                    if self.search_loading {
                        ui.spinner();
                    } else if self.search_posts.is_empty() {
                        ui.weak("Нет результатов");
                    } else {
                        ui.weak(format!("Сообщений: {}", self.search_posts.len()));
                    }
                    let mut action = None;
                    let mut requested_files = Vec::<String>::new();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for p in self.search_posts.iter().filter(|_| !self.search_loading) {
                            let author = self.users.get(&p.user_id)
                                .map(String::as_str).unwrap_or("Участник");
                            let channel = self.channels.iter().find(|ch| ch.id == p.channel_id)
                                .map(|ch| ch.display_name.as_str()).unwrap_or("Канал");
                            ui.strong(author);
                            ui.small(format!("#{} · {}", channel, format_time(p.create_at, self.clock_24h)));
                            let query = if self.saved_view || self.pinned_view {
                                "" 
                            } else { &self.active_search_text };
                            ui.label(highlighted_snippet(&p.message, query));
                            if p.delete_at == 0 {
                                for id in crate::advanced_search::result_attachment_ids(&p.file_ids) {
                                    let card = ui.push_id((p.id.as_str(), id), |ui| {
                                        ui.group(|ui| {
                                            if let Some(info) = self.file_infos.get(id) {
                                                ui.label(RichText::new(info.display_name()).strong());
                                                ui.weak(info.display_size());
                                            } else if self.missing_files.get(id)
                                                .is_some_and(|at| at.elapsed() < Duration::from_secs(120)) {
                                                ui.weak("Сведения о вложении недоступны");
                                            } else {
                                                ui.weak("Вложение · загрузка сведений");
                                            }
                                            if ui.small_button("Скачать файл").clicked() {
                                                action = Some(Action::File(id.to_owned()));
                                            }
                                        });
                                    });
                                    if ui.is_rect_visible(card.response.rect)
                                        && requested_files.len() < 24
                                        && !self.file_infos.contains_key(id)
                                        && !self.file_requests.contains(id)
                                        && !self.missing_files.get(id)
                                            .is_some_and(|at| at.elapsed() < Duration::from_secs(120))
                                        && !requested_files.iter().any(|queued| queued == id) {
                                        requested_files.push(id.to_owned());
                                    }
                                }
                                if p.file_ids.len() > 8 {
                                    ui.weak("Остальные вложения доступны в исходном сообщении.");
                                }
                            }
                            if ui.small_button("Перейти к сообщению").clicked() {
                                action = Some(if p.root_id.is_empty() {
                                    Action::Jump(p.channel_id.clone(), p.id.clone())
                                } else {
                                    Action::JumpThread {
                                        channel_id: p.channel_id.clone(),
                                        root_id: p.root_id.clone(),
                                        post_id: p.id.clone(),
                                    }
                                });
                            }
                            ui.separator();
                        }
                    });
                    for id in requested_files {
                        if self.file_requests.len() >= 24 { break; }
                        if self.file_requests.insert(id.clone()) {
                            self.command(Command::LoadFileInfo(id));
                        }
                    }
                    if let Some(action) = action { self.act(action); }
                } else {
                    let mut follow_action = None;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("‹  Обсуждение").color(self.theme_palette.role(WHITE)).strong().size(14.0));
                        let following = self.followed_roots.contains(&self.thread_id);
                        if ui.small_button(if following { "✓ Отслеживается" } else { "☆ Отслеживать" })
                            .on_hover_text("Отслеживание обсуждения на сервере Mattermost").clicked() {
                            follow_action = Some(!following);
                        }
                        if ui.small_button("×").on_hover_text("Закрыть обсуждение").clicked() {
                            self.switch_thread(String::new());
                            self.thread_posts.clear();
                            self.command(Command::CloseThread);
                        }
                    });
                    if let Some(follow) = follow_action {
                        let team_id = self.channels.iter().find(|ch| ch.id == self.channel_id)
                            .map(|ch| ch.team_id.clone())
                            .filter(|id| !id.is_empty())
                            .unwrap_or_else(|| {
                                if self.team_id.is_empty() {
                                    self.teams.first().map(|t| t.id.clone()).unwrap_or_default()
                                } else { self.team_id.clone() }
                            });
                        if !team_id.is_empty() && !self.thread_id.is_empty() {
                            if self.followed_team != team_id {
                                self.followed_threads.clear();
                                self.followed_roots.clear();
                                self.followed_page = 0;
                                self.followed_total = 0;
                                self.followed_has_more = false;
                            }
                            self.followed_team = team_id.clone();
                            self.command(Command::SetThreadFollowing {
                                team_id, root_id: self.thread_id.clone(), follow
                            });
                        }
                    }
                    ui.separator();
                    let replies = self.thread_posts.iter().filter(|p|
                        p.delete_at == 0 && !p.root_id.is_empty()).count() as i64;
                    ui.label(RichText::new(reply_count_label(replies))
                        .color(self.theme_palette.role(MUTED)).size(11.5));
                    let posts = std::mem::take(&mut self.thread_posts);
                    composer_dock(ui, true, |ui| {
                        self.composer(ui, true);
                        if let Some(text) = self.typing_label(&self.thread_id) {
                            ui.label(RichText::new(text).size(11.0).color(self.theme_palette.role(MUTED)));
                        }
                    });
                    let action = self.posts_view(ui, &posts, true);
                    self.thread_posts = posts;
                    if let Some(action) = action { self.act(action); }
                }
            });
    }

    fn render_custom_emoji_gallery(&mut self, ctx: &egui::Context) {
        let mut open = true;
        egui::Window::new("Корпоративные эмодзи")
            .open(&mut open).default_width(590.0).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Корпоративные эмодзи");
                    if native_icons::button(ui, UiIcon::Refresh).on_hover_text("Обновить").clicked() {
                        self.command(Command::LoadCustomEmojis(self.custom_emoji_page));
                    }
                });
                ui.small("Изображения и авторы загружаются с вашего сервера Mattermost.");
                ui.separator();
                ui.label("Добавить свой эмодзи");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.emoji_upload_name)
                        .hint_text("имя_эмодзи").desired_width(230.0));
                    if ui.button("Выбрать PNG / JPG / GIF…").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Изображения", &["png", "jpg", "jpeg", "gif"])
                            .pick_file() {
                            self.command(Command::UploadCustomEmoji {
                                name: self.emoji_upload_name.clone(), path
                            });
                        }
                    }
                });
                ui.small("До 512 КБ · Имя без пробелов · Доступность загрузки определяется настройками сервера");
                ui.separator();
                let mut open_creator = None;
                let mut delete = None;
                let mut load_ids = vec![];
                egui::ScrollArea::vertical().max_height(390.0).show(ui, |ui| {
                    for emoji in self.custom_emojis.iter() {
                        ui.horizontal_wrapped(|ui| {
                            if let Some(texture) = self.emoji_texture(&emoji.id, ui.ctx()) {
                                ui.image((texture.id(), egui::vec2(34.0, 34.0)));
                            } else if self.emoji_image_requested.len() + load_ids.len() < 32
                                && self.emoji_needs_asset(&emoji.id) {
                                load_ids.push(emoji.id.clone());
                            }
                            ui.strong(format!(":{}:", emoji.name));
                            if !emoji.creator_id.is_empty() {
                                let user = self.emoji_creators.get(&emoji.creator_id)
                                    .map(String::as_str).unwrap_or(&emoji.creator_id);
                                if ui.link(format!("Загрузил: {user}")).clicked() {
                                    open_creator = Some(emoji.creator_id.clone());
                                }
                            }
                            if emoji.creator_id == self.my_id
                                && ui.small_button("Удалить").clicked() {
                                delete = Some((emoji.id.clone(), emoji.name.clone()));
                            }
                        });
                        ui.separator();
                    }
                });
                if let Some(id) = open_creator { self.command(Command::LoadUserProfile(id)); }
                if let Some(item) = delete { self.emoji_delete_confirm = Some(item); }
                for id in load_ids {
                    self.queue_emoji_asset(id);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(self.custom_emoji_page > 0,
                        egui::Button::new("← Ранее")).clicked() {
                        self.custom_emoji_page -= 1;
                        self.command(Command::LoadCustomEmojis(self.custom_emoji_page));
                    }
                    ui.label(format!("Страница {}", self.custom_emoji_page + 1));
                    if ui.add_enabled(self.custom_emojis.len() >= 72
                        && self.custom_emoji_page < 100, egui::Button::new("Далее →")).clicked() {
                        self.custom_emoji_page += 1;
                        self.command(Command::LoadCustomEmojis(self.custom_emoji_page));
                    }
                });
            });
        self.custom_gallery_open = open;
        if let Some((id, name)) = self.emoji_delete_confirm.clone() {
            let mut confirm = true;
            egui::Window::new("Удалить эмодзи?")
                .open(&mut confirm).collapsible(false).show(ctx, |ui| {
                    ui.label(format!("Удалить :{}: с сервера?", name));
                    ui.horizontal(|ui| {
                        if ui.button("Удалить").clicked() {
                            self.command(Command::DeleteCustomEmoji(id.clone()));
                            self.emoji_delete_confirm = None;
                        }
                        if ui.button("Отмена").clicked() {
                            self.emoji_delete_confirm = None;
                        }
                    });
                });
            if !confirm { self.emoji_delete_confirm = None; }
        }
    }

    fn draft_browser(&mut self, ctx: &egui::Context) {
        if !self.draft_browser_open { return; }
        let mut open = true;
        let entries = self.draft_snapshot();
        let mut keys: Vec<_> = entries.keys().cloned().collect();
        keys.sort();
        let mut jump_channel = None;
        let mut jump_thread = None;
        let mut remove = None;
        egui::Window::new("Черновики")
            .open(&mut open).default_width(540.0).show(ctx, |ui| {
                ui.label("Тексты сохраняются зашифрованно для текущего пользователя Windows.");
                ui.small("Черновики не передаются на сервер до отправки сообщения.");
                if !self.draft_ready {
                    ui.colored_label(egui::Color32::YELLOW,
                        "Защищённое хранилище недоступно — сохранение только в памяти.");
                }
                ui.separator();
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    if keys.is_empty() {
                        ui.weak("Черновиков пока нет");
                    }
                    for key in &keys {
                        let Some(text) = entries.get(key) else { continue };
                        let (label, channel_id, root_id) = if let Some(id) = key.strip_prefix("c:") {
                            let label = self.channels.iter().find(|ch| ch.id == id)
                                .map(|ch| ch.label(&self.users, &self.my_id))
                                .unwrap_or_else(|| format!("Канал {id}"));
                            (label, id.to_string(), None)
                        } else if let Some(ids) = key.strip_prefix("t:") {
                            let Some((channel_id, root_id)) = ids.split_once(':') else { continue };
                            ("Обсуждение".into(), channel_id.to_owned(),
                                Some(root_id.to_owned()))
                        } else { continue };
                        let snippet: String = text.chars().take(90).collect();
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                if ui.link(label).on_hover_text("Вернуться к черновику").clicked() {
                                    if let Some(root) = root_id.clone() {
                                        jump_thread = Some((channel_id.clone(), root));
                                    } else {
                                        jump_channel = Some(channel_id.clone());
                                    }
                                }
                                ui.weak(snippet.replace('\n', " ").chars().take(90).collect::<String>());
                            });
                            if ui.small_button("×").on_hover_text("Удалить этот черновик").clicked() {
                                remove = Some(key.clone());
                            }
                        });
                        ui.separator();
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Удалить все сохранённые черновики").clicked() {
                        self.draft_delete_confirm = true;
                    }
                    ui.weak(format!("Записей: {}", keys.len()));
                });
            });
        self.draft_browser_open = open;
        if let Some(id) = remove {
            if let Some(channel) = id.strip_prefix("c:") {
                self.drafts.remove(channel);
                if channel == self.channel_id { self.draft.clear(); }
            } else if let Some(root) = id.strip_prefix("t:") {
                self.thread_drafts.remove(root);
                if root == self.thread_draft_key() { self.thread_draft.clear(); }
            }
            self.persist_drafts(true);
        }
        if let Some(id) = jump_channel {
            self.open_channel(id);
            self.draft_browser_open = false;
        }
        if let Some((channel_id, root_id)) = jump_thread {
            self.open_channel(channel_id);
            self.switch_thread(root_id.clone());
            self.command(Command::OpenThread(root_id));
            self.draft_browser_open = false;
        }
        if self.draft_delete_confirm {
            let mut confirm = true;
            egui::Window::new("Удалить все черновики?")
                .open(&mut confirm).collapsible(false).show(ctx, |ui| {
                    ui.label("Все локально сохранённые тексты этой учётной записи будут удалены.");
                    ui.horizontal(|ui| {
                        if ui.button("Удалить").clicked() {
                            self.clear_saved_drafts();
                            self.draft_delete_confirm = false;
                        }
                        if ui.button("Отмена").clicked() {
                            self.draft_delete_confirm = false;
                        }
                    });
                });
            if !confirm { self.draft_delete_confirm = false; }
        }
    }

    /// Native counterpart to the main Mattermost preference sections.
    /// Only functional, supported controls are editable; organization-level
    /// settings remain governed by the connected Mattermost server.
    fn user_settings_dialog(&mut self, ctx: &egui::Context) {
        if !self.user_settings_open { return; }
        let mut opened = true;
        egui::Window::new("Настройки пользователя — Mattermost Lite")
            .id(egui::Id::new("user_settings_v032"))
            .open(&mut opened).resizable(true)
            .default_width(620.0).min_width(410.0).max_height(660.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (index, label) in ["Профиль", "Уведомления", "Отображение",
                        "Боковая панель", "Рабочий стол", "Безопасность"]
                        .iter().enumerate() {
                        ui.selectable_value(&mut self.user_settings_tab, index, *label);
                    }
                });
                ui.separator();
                if self.account_loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Считываем персональные настройки с Mattermost…");
                    });
                }
                if !self.account_error.is_empty() {
                    ui.colored_label(self.theme_palette.role(MUTED),
                        format!("Настройки сервера: {}", self.account_error));
                    ui.weak("Это может быть ограничение корпоративной политики или временная ошибка сети.");
                }
                if !self.account_notice.is_empty() {
                    ui.label(&self.account_notice);
                }
                egui::ScrollArea::vertical().max_height(500.0).show(ui, |ui| {
                    match self.user_settings_tab {
                        0 => {
                            ui.heading("Учётная запись");
                            ui.label(format!("Имя: {}", self.me));
                            ui.horizontal(|ui| {
                                ui.small("Mattermost User ID:");
                                ui.monospace(&self.my_id);
                                if ui.small_button("Скопировать").clicked() {
                                    ui.ctx().copy_text(self.my_id.clone());
                                }
                            });
                            if ui.button("Открыть свой профиль").clicked() {
                                self.command(Command::LoadUserProfile(self.my_id.clone()));
                            }
                            ui.separator();
                            ui.heading("Статус присутствия");
                            ui.label(format!("Текущий статус: {}", self.my_status));
                            ui.horizontal_wrapped(|ui| {
                                for (value, name) in [("online", "В сети"),
                                    ("away", "Отошёл"), ("dnd", "Не беспокоить"),
                                    ("offline", "Не в сети")] {
                                    if ui.selectable_label(self.my_status == value, name).clicked() {
                                        self.command(Command::SetMyStatus(value.into()));
                                    }
                                }
                            });
                            if ui.button("Задать пользовательский статус…").clicked() {
                                self.custom_open = true;
                            }
                            ui.separator();
                            ui.heading("Редактирование моего профиля");
                            ui.weak("Изменения отправляются только от твоей учётной записи. Доступность полей зависит от политики Mattermost.");
                            ui.add_enabled_ui(self.account_user.is_some()
                                && !self.account_loading && !self.account_saving, |ui| {
                                ui.label("Псевдоним");
                                ui.add(egui::TextEdit::singleline(&mut self.account_nickname)
                                    .desired_width(320.0));
                                ui.label("Должность");
                                ui.add(egui::TextEdit::singleline(&mut self.account_position)
                                    .desired_width(320.0));
                                let changed = self.account_user.as_ref().is_some_and(|user|
                                    user.nickname != self.account_nickname
                                        || user.position != self.account_position);
                                if ui.add_enabled(changed,
                                    egui::Button::new("Сохранить профиль на сервере")).clicked() {
                                    self.account_saving = true;
                                    self.account_error.clear();
                                    self.account_notice.clear();
                                    self.command(Command::SaveMyProfile {
                                        nickname: self.account_nickname.clone(),
                                        position: self.account_position.clone(),
                                    });
                                }
                            });
                            ui.weak("Имя входа, пароль, email, права и MFA здесь не изменяются.");
                        }
                        1 => {
                            ui.heading("Уведомления");
                            ui.checkbox(&mut self.notifications_enabled,
                                "Показывать системные уведомления Windows");
                            ui.checkbox(&mut self.notifications_show_previews,
                                "Показывать автора, канал и текст новых сообщений");
                            ui.weak("Содержание может быть видно на экране блокировки Windows. Без предпросмотра имя канала, автор и текст скрыты.");
                            ui.checkbox(&mut self.notifications_sound, "Звук уведомлений Windows");
                            ui.checkbox(&mut self.notifications_badge, "Индикатор непрочитанного и упоминаний в трее");
                            ui.weak("Режим «Не беспокоить» Mattermost и системные политики Windows учитываются.");
                            ui.separator();
                            ui.checkbox(&mut self.send_typing_enabled,
                                "Передавать участникам индикатор набора текста");
                            if ui.button("Отправить тестовое уведомление").clicked() {
                                self.send_windows_notification(ctx, "Mattermost Lite".into(),
                                    "Тест уведомлений Windows".into(), None, true);
                            }
                            ui.separator();
                            ui.heading("Персональные уведомления Mattermost");
                            ui.weak("Читаются и сохраняются через API под текущим пользователем. Административный доступ не требуется; сервер может запрещать некоторые изменения.");
                            ui.add_enabled_ui(self.account_user.is_some()
                                && !self.account_loading && !self.account_saving, |ui| {
                                ui.label("Настольные уведомления (общее правило)");
                                egui::ComboBox::from_id_salt("account_global_desktop")
                                    .selected_text(match self.account_desktop.as_str() {
                                        "mention" => "Только упоминания и личные сообщения",
                                        "none" => "Выключены",
                                        _ => "Все сообщения",
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut self.account_desktop,
                                            "all".into(), "Все сообщения");
                                        ui.selectable_value(&mut self.account_desktop,
                                            "mention".into(), "Только упоминания и ЛС");
                                        ui.selectable_value(&mut self.account_desktop,
                                            "none".into(), "Выключены");
                                    });
                                ui.label("Письма на почту (если разрешены администратором)");
                                egui::ComboBox::from_id_salt("account_global_email")
                                    .selected_text(if self.account_email == "true" {
                                        "Разрешены"
                                    } else { "Выключены" })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut self.account_email,
                                            "true".into(), "Разрешены");
                                        ui.selectable_value(&mut self.account_email,
                                            "false".into(), "Выключены");
                                    });
                                ui.label("Мобильные push-уведомления (если подключено приложение)");
                                egui::ComboBox::from_id_salt("account_global_push")
                                    .selected_text(match self.account_push.as_str() {
                                        "all" => "Все сообщения",
                                        "none" => "Выключены",
                                        _ => "Только упоминания и ЛС",
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut self.account_push,
                                            "all".into(), "Все сообщения");
                                        ui.selectable_value(&mut self.account_push,
                                            "mention".into(), "Только упоминания и ЛС");
                                        ui.selectable_value(&mut self.account_push,
                                            "none".into(), "Выключены");
                                    });
                                let changed = self.account_user.as_ref().is_some_and(|user|
                                    user.notify_props.get("desktop").map(String::as_str)
                                        != Some(self.account_desktop.as_str())
                                    || user.notify_props.get("email").map(String::as_str)
                                        != Some(self.account_email.as_str())
                                    || user.notify_props.get("push").map(String::as_str)
                                        != Some(self.account_push.as_str()));
                                if ui.add_enabled(changed,
                                    egui::Button::new("Сохранить уведомления на сервере")).clicked() {
                                    self.account_saving = true;
                                    self.account_error.clear();
                                    self.account_notice.clear();
                                    self.command(Command::SaveMyNotifications {
                                        desktop: self.account_desktop.clone(),
                                        email: self.account_email.clone(),
                                        push: self.account_push.clone(),
                                    });
                                }
                            });
                            if ui.button("Перечитать настройки с сервера").clicked() {
                                self.account_loading = true;
                                self.account_error.clear();
                                self.account_notice.clear();
                                self.command(Command::LoadMyProfile);
                            }
                            ui.weak("Уведомления отдельных каналов настраиваются в меню канала. Настройка локальных Windows-уведомлений выше действует только в Mattermost Lite.");
                        }
                        2 => {
                            ui.heading("Отображение сообщений");
                            ui.horizontal(|ui| {
                                ui.label("Оформление:");
                                egui::ComboBox::from_id_salt("theme_preset_v055")
                                    .selected_text(match self.theme_mode.as_str() {
                                        "server" => "Как в основном Mattermost",
                                        "classic" => "Прежнее оформление Lite",
                                        "denim" => "Mattermost Denim",
                                        "sapphire" => "Mattermost Sapphire",
                                        "quartz" => "Mattermost Quartz",
                                        "indigo" => "Mattermost Indigo",
                                        "onyx" => "Mattermost Onyx",
                                        _ => "Тема",
                                    })
                                    .show_ui(ui, |ui| {
                                        for (value, label) in [
                                            ("server", "Как в основном Mattermost"),
                                            ("classic", "Прежняя тема Lite"),
                                            ("denim", "Denim · светлая"),
                                            ("sapphire", "Sapphire · светлая"),
                                            ("quartz", "Quartz · светлая"),
                                            ("indigo", "Indigo · тёмная"),
                                            ("onyx", "Onyx · тёмная")
                                        ] {
                                            ui.selectable_value(&mut self.theme_mode,
                                                value.into(), label);
                                        }
                                    });
                            });
                            if self.theme_mode == "classic" {
                                ui.checkbox(&mut self.dark, "Тёмный вариант прежней темы Lite");
                            }
                            ui.weak("В режиме «Как в основном Mattermost» используются "
                                .to_owned() + "ваши цвета с сервера, включая тему выбранной команды.");
                            ui.horizontal(|ui| {
                                ui.label("Масштаб интерфейса");
                                if ui.add(egui::Slider::new(&mut self.zoom_factor,
                                    0.8..=1.6).step_by(0.05)).changed() {
                                    ctx.set_zoom_factor(self.zoom_factor);
                                }
                                if ui.small_button("100%").clicked() {
                                    self.zoom_factor = 1.0;
                                    ctx.set_zoom_factor(1.0);
                                }
                            });
                            ui.separator();
                            ui.checkbox(&mut self.compact_messages,
                                "Компактное отображение сообщений");
                            ui.checkbox(&mut self.compact_post_actions,
                                "Скрывать дополнительные действия до наведения на сообщение");
                            ui.checkbox(&mut self.one_click_reactions,
                                "Показывать быстрые реакции на сообщениях");
                            ui.checkbox(&mut self.collapse_long_messages,
                                "Сворачивать длинные сообщения");
                            ui.weak("Длинные сообщения показываются кратко до раскрытия; "
                                .to_owned()
                                + "полный Markdown, ссылки и содержимое доступны по кнопке «Показать полностью». "
                                + "Вложения, реакции и действия остаются на месте.");
                            ui.weak("Реакции, ответ и меню ⋯ показываются при наведении на сообщение.");
                            ui.separator();
                            ui.heading("Редактор сообщений");
                            ui.checkbox(&mut self.enter_to_send,
                                "Отправлять сообщение по Enter");
                            ui.weak(if self.enter_to_send {
                                "Enter — отправить; Shift+Enter — новая строка. Ctrl+Enter всегда отправляет."
                            } else {
                                "Ctrl+Enter — отправить; Enter — новая строка. Можно включить отправку по Enter."
                            });
                            ui.weak("Стрелка вверх в пустом редакторе — редактировать последнее собственное сообщение.");
                            ui.checkbox(&mut self.show_avatars,
                                "Показывать аватары участников");
                            ui.checkbox(&mut self.show_image_previews,
                                "Разворачивать изображения в сообщениях");
                            ui.checkbox(&mut self.show_system_messages,
                                "Показывать системные события (приглашения, вход, выход)");
                            ui.checkbox(&mut self.clock_24h,
                                "24-часовой формат времени");
                            ui.weak("Системные события показываются приглушённо, без аватаров и кнопок ответа.");
                        }
                        3 => {
                            ui.heading("Боковая панель");
                            ui.label("Количество последних личных и групповых переписок:");
                            ui.horizontal_wrapped(|ui| {
                                for count in [10, 20, 40, 100] {
                                    ui.selectable_value(&mut self.dm_sidebar_limit,
                                        count, count.to_string());
                                }
                            });
                            ui.checkbox(&mut self.unread_only,
                                "Показывать только непрочитанные каналы");
                            ui.weak("Личные беседы, помещённые в созданные вами категории, сохраняются в списке независимо от лимита.");
                            ui.separator();
                            ui.weak("Категории, порядок и настройки отдельных каналов синхронизируются с сервером.");
                        }
                        4 => {
                            ui.heading("Рабочий стол");
                            ui.checkbox(&mut self.close_to_tray,
                                "При закрытии окна сворачивать приложение в трей");
                            ui.checkbox(&mut self.start_in_tray, "Запускать приложение в трее");
                            if self.tray.as_ref().is_some_and(SystemTray::can_hide) {
                                if ui.button("Свернуть в трей").clicked() {
                                    self.hide_to_tray(ctx);
                                }
                            } else {
                                ui.weak("Системный трей сейчас недоступен: окно не будет скрыто.");
                            }
                            let mut autostart = self.autostart_enabled;
                            if ui.add_enabled(cfg!(windows), egui::Checkbox::new(&mut autostart,
                                "Запускать при входе в Windows")).changed() {
                                match crate::windows_identity::set_autostart(autostart) {
                                    Ok(()) => self.autostart_enabled = autostart,
                                    Err(error) => self.notice = format!("Автозапуск: {error}"),
                                }
                            }
                            ui.weak("Автозапуск использует ярлык только текущего пользователя.");
                            ui.separator();
                            ui.label("Горячие клавиши:");
                            ui.small(if self.enter_to_send {
                                "Enter / Ctrl+Enter — отправить; Shift+Enter — новая строка"
                            } else { "Ctrl+Enter — отправить; Enter — новая строка" });
                            ui.small("Ctrl+K — быстрый переход по каналам и диалогам");
                            ui.small("Ctrl+J — черновики");
                            ui.small("Alt+← / Alt+→ — история переходов");
                            if ui.button("Все сочетания…").clicked() {
                                self.shortcuts_open = true;
                            }
                        }
                        _ => {
                            ui.heading("Безопасность и данные");
                            ui.label("Пароль и одноразовый код MFA не сохраняются.");
                            ui.label("Сессия и черновики защищены Windows DPAPI.");
                            ui.label("Настройки интерфейса хранятся локально без токенов и текстов переписок.");
                            ui.separator();
                            ui.heading("Диагностика без доступа к серверу");
                            ui.weak("Если что-то не загружается, скопируй краткий отчёт о состоянии клиента. Он не содержит сообщений, файлов, адрес сервера или учётных данных.");
                            if ui.button("Скопировать безопасный диагностический отчёт").clicked() {
                                let report = safe_diagnostic_report(
                                    self.connected, self.channels.len(), self.posts.len(),
                                    self.thread_posts.len(), self.previews.len(),
                                    self.preview_requests.len(), self.preview_failures.len(),
                                    self.history_loading, self.history_browsing);
                                ui.ctx().copy_text(report);
                                self.account_notice = "Отчёт без персональных данных скопирован".into();
                            }
                            ui.separator();
                            if ui.button("Отключиться от сервера и завершить сеанс").clicked() {
                                self.command(Command::Disconnect);
                                self.user_settings_open = false;
                            }
                            ui.weak("Разрешения, политики безопасности, 2FA и управление паролями задаются администратором Mattermost.");
                        }
                    }
                });
            });
        self.user_settings_open &= opened;
    }

    fn open_followed_threads(&mut self) {
        let team_id = if self.team_id.is_empty() {
            self.teams.first().map(|t| t.id.clone()).unwrap_or_default()
        } else { self.team_id.clone() };
        if !team_id.is_empty() {
            self.followed_team = team_id.clone();
            self.followed_open = true;
            self.followed_threads.clear();
            self.followed_roots.clear();
            self.followed_page = 0;
            self.followed_total = 0;
            self.followed_has_more = false;
            self.followed_loading = true;
            self.command(Command::LoadFollowedThreads { team_id, page: 0 });
        } else { self.notice = "Сначала выбери команду".into(); }
    }

    fn quick_switch_dialog(&mut self, ctx: &egui::Context) {
        if !self.quick_switch_open { return; }
        let mut open = true;
        let mut open_threads = false;
        let mut navigate_to: Option<String> = None;
        egui::Window::new("Быстрый переход · Ctrl+K")
            .id(egui::Id::new("quick_switch_window"))
            .anchor(egui::Align2::CENTER_TOP, [0.0, 75.0])
            .default_width(515.0)
            .collapsible(false).resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                let before = self.quick_switch_query.clone();
                ui.add(egui::TextEdit::singleline(&mut self.quick_switch_query)
                    .id(egui::Id::new("quick_switch_query"))
                    .desired_width(f32::INFINITY)
                    .hint_text("# — канал, @ — личный диалог, либо название…"));
                if before != self.quick_switch_query { self.quick_switch_selected = 0; }
                let candidates = crate::quick_switch::search(&self.channels, &self.users,
                    &self.my_id, &self.team_id, &self.quick_switch_query,
                    &self.favorites, &self.membership, 12);
                let show_threads = (!self.team_id.is_empty() || !self.teams.is_empty())
                    && crate::quick_switch::threads_match(&self.quick_switch_query);
                let count = candidates.len() + usize::from(show_threads);
                self.quick_switch_selected = self.quick_switch_selected
                    .min(count.saturating_sub(1));
                // The focused text field may consume arrows/Enter in processed input.
                let (up, down, enter) = ui.input(|input| {
                    let pressed = |key| input.raw.events.iter().any(|event|
                        matches!(event, egui::Event::Key {
                            key: pressed_key, pressed: true, ..
                        } if *pressed_key == key));
                    (pressed(egui::Key::ArrowUp),
                     pressed(egui::Key::ArrowDown),
                     pressed(egui::Key::Enter))
                });
                if count > 0 {
                    if down {
                        self.quick_switch_selected =
                            (self.quick_switch_selected + 1) % count;
                    } else if up {
                        self.quick_switch_selected =
                            (self.quick_switch_selected + count - 1) % count;
                    }
                    if enter {
                        if show_threads && self.quick_switch_selected == 0 {
                            open_threads = true;
                        } else {
                            navigate_to = Some(candidates[self.quick_switch_selected - usize::from(show_threads)].id.clone());
                        }
                    }
                }
                ui.add_space(4.0);
                if count == 0 {
                    ui.weak(if self.quick_switch_query.trim().starts_with('@') {
                        "Личных и групповых диалогов с таким именем не найдено."
                    } else if self.quick_switch_query.trim().starts_with('#') {
                        "Каналов с таким названием не найдено."
                    } else {
                        "Совпадений среди доступных диалогов и каналов нет."
                    });
                } else {
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        if show_threads {
                            let row = ui.selectable_label(self.quick_switch_selected == 0, "Отслеживаемые обсуждения");
                            if row.clicked() { open_threads = true; }
                            if (up || down) && self.quick_switch_selected == 0 {
                                row.scroll_to_me(Some(egui::Align::Center));
                            }
                        }
                        let mut previous_section = "";
                        for (index, item) in candidates.iter().enumerate() {
                            let index = index + usize::from(show_threads);
                            if self.quick_switch_query.trim().is_empty() {
                                let section = if item.unread { "Непрочитанные" }
                                    else if item.last_viewed_at > 0 { "Недавно открытые" }
                                    else { "Другие каналы и диалоги" };
                                if section != previous_section {
                                    ui.strong(section);
                                    previous_section = section;
                                }
                            }
                            let mut title = format!("{}   · {}", item.title, item.kind);
                            if item.mentions > 0 { title.push_str(&format!(" · @{}", item.mentions)); }
                            else if item.unread { title.push_str(" · новое"); }
                            if item.favorite { title.push_str(" · избранное"); }
                            let response = ui.selectable_label(
                                self.quick_switch_selected == index, title);
                            if response.clicked() { navigate_to = Some(item.id.clone()); }
                            if (up || down) && index == self.quick_switch_selected {
                                response.scroll_to_me(Some(egui::Align::Center));
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                ui.small("# каналы · @ диалоги · ↑/↓ выбрать · Enter перейти · Esc закрыть");
            });
        self.quick_switch_open = open;
        if open_threads || navigate_to.is_some() {
            self.quick_switch_open = false;
            self.quick_switch_query.clear();
            self.quick_switch_selected = 0;
            if open_threads { self.open_followed_threads(); }
            else if let Some(channel_id) = navigate_to { self.open_channel(channel_id); }
        }
    }

    fn broadcast_confirmation_dialog(&mut self, ctx: &egui::Context) {
        let Some(confirmation) = self.broadcast_pending.clone() else { return };
        let current_text = if confirmation.thread {
            &self.thread_draft
        } else { &self.draft };
        let current_root = if confirmation.thread {
            self.thread_id.as_str()
        } else { "" };
        if self.channel_id != confirmation.channel_id
            || current_root != confirmation.root_id
            || current_text.trim() != confirmation.text {
            self.broadcast_pending = None;
            return;
        }
        let mut open = true;
        let mut send_confirmed = false;
        let mut cancel = false;
        egui::Window::new("Подтвердить массовое упоминание")
            .id(egui::Id::new("broadcast_confirmation_v049"))
            .open(&mut open).collapsible(false).resizable(false)
            .default_width(425.0)
            .show(ctx, |ui| {
                ui.strong(format!("В сообщении обнаружены массовые упоминания: {}",
                    confirmation.mentions.iter().map(|name| format!("@{name}"))
                        .collect::<Vec<_>>().join(", ")));
                ui.label("Mattermost может уведомить большое число участников канала.");
                ui.weak("Отправка с этими упоминаниями требует отдельного подтверждения.");
                ui.horizontal(|ui| {
                    if ui.button("Отправить и уведомить").clicked() {
                        send_confirmed = true;
                    }
                    if ui.button("Вернуться к редактору").clicked() { cancel = true; }
                });
            });
        if send_confirmed {
            self.broadcast_pending = None;
            self.broadcast_approved = Some(confirmation.clone());
            self.send(confirmation.thread);
        } else if !open || cancel {
            self.broadcast_pending = None;
        }
    }

    fn post_people_dialog(&mut self, ctx: &egui::Context) {
        let Some(viewer) = self.post_people_viewer.as_ref() else { return };
        let mut open = true;
        let mut show_profile: Option<String> = None;
        egui::Window::new(viewer.snapshot.kind.title())
            .id(egui::Id::new("post_people_dialog_v048"))
            .open(&mut open).collapsible(false).resizable(true)
            .default_width(440.0).max_height(520.0)
            .show(ctx, |ui| {
                ui.weak(format!("Участники из метаданных сообщения: {}",
                    viewer.snapshot.total));
                if viewer.snapshot.total > viewer.snapshot.rows.len() {
                    ui.small(format!("Показаны первые {} записей, чтобы не перегружать приложение.",
                        viewer.snapshot.rows.len()));
                }
                if viewer.snapshot.has_unresolved_rows() {
                    ui.small("Для части участников отображаются ID вместо имён (лимит 64 профиля).");
                }
                if viewer.loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Загружаем имена участников…");
                    });
                }
                if !viewer.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(211, 99, 75), &viewer.error);
                    ui.small("Доступные локально имена и ID остаются видимыми.");
                }
                ui.separator();
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    if viewer.snapshot.rows.is_empty() {
                        ui.weak("Пока никто не отреагировал или не подтвердил.");
                    }
                    let requested = viewer.snapshot.visible_user_ids();
                    for row in &viewer.snapshot.rows {
                        ui.horizontal_wrapped(|ui| {
                            let can_resolve = requested.contains(&row.user_id);
                            let display = viewer.names.get(&row.user_id)
                                .cloned().unwrap_or_else(|| if can_resolve && viewer.loading {
                                    "Загрузка имени…".into()
                                } else { format!("Участник ({})", row.user_id) });
                            if ui.link(display)
                                .on_hover_text("Открыть профиль пользователя")
                                .clicked() {
                                show_profile = Some(row.user_id.clone());
                            }
                            if !row.emoji_name.is_empty() {
                                ui.monospace(format!(":{}:", row.emoji_name));
                            }
                            if row.at > 0 {
                                ui.weak(format_time(row.at, self.clock_24h));
                            }
                            if ui.small_button("ID").on_hover_text("Скопировать Mattermost User ID")
                                .clicked() {
                                ui.ctx().copy_text(row.user_id.clone());
                            }
                        });
                    }
                });
            });
        if !open { self.post_people_viewer = None; }
        if let Some(id) = show_profile {
            self.command(Command::LoadUserProfile(id));
        }
    }

    fn overlays(&mut self, ctx: &egui::Context) {
        self.broadcast_confirmation_dialog(ctx);
        self.post_people_dialog(ctx);
        self.user_settings_dialog(ctx);
        self.draft_browser(ctx);
        // An image from the previous conversation must not survive navigation.
        if !self.image_view_id.is_empty() && self.image_view_scope.as_ref()
            .is_none_or(|(channel, thread)|
                channel != &self.channel_id || thread != &self.thread_id) {
            self.close_image_viewer();
        }
        if !self.image_view_id.is_empty() {
            let gallery_ids = crate::image_gallery::visible_images(
                &self.channel_id, &self.thread_id, &self.posts,
                &self.thread_posts, &self.file_infos, &self.image_view_id);
            let gallery_position = gallery_ids.iter().position(|id|
                id == &self.image_view_id);
            let mut gallery_direction = 0;
            let mut open = true;
            egui::Window::new("Просмотр изображения")
                .id(egui::Id::new("image_viewer"))
                .open(&mut open).resizable(true).default_width(860.0)
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if gallery_ids.len() > 1 {
                            if ui.add_enabled(!self.image_view_loading,
                                egui::Button::new("Назад"))
                                .on_hover_text("Стрелка влево")
                                .clicked() { gallery_direction = -1; }
                            if let Some(index) = gallery_position {
                                ui.weak(format!("{} / {} · загружено", index + 1,
                                    gallery_ids.len()));
                            }
                            if ui.add_enabled(!self.image_view_loading,
                                egui::Button::new("Далее"))
                                .on_hover_text("Стрелка вправо")
                                .clicked() { gallery_direction = 1; }
                            ui.separator();
                        }
                        ui.label("Масштаб от размера окна:");
                        if ui.small_button("−").on_hover_text("Уменьшить").clicked() {
                            self.image_view_zoom = (self.image_view_zoom / 1.25).max(0.5);
                        }
                        ui.add(egui::Slider::new(&mut self.image_view_zoom, 0.5..=4.0)
                            .step_by(0.25).show_value(false));
                        ui.label(format!("{}%", (self.image_view_zoom * 100.0).round() as i32));
                        if ui.small_button("100%").on_hover_text("Вписать изображение по ширине").clicked() {
                            self.image_view_zoom = 1.0;
                        }
                        if ui.small_button("+").on_hover_text("Увеличить").clicked() {
                            self.image_view_zoom = (self.image_view_zoom * 1.25).min(4.0);
                        }
                        if ui.small_button("Скачать").clicked() {
                            self.command(Command::FileName(self.image_view_id.clone()));
                        }
                    });
                    if self.image_view_loading {
                        ui.horizontal(|ui| { ui.spinner(); ui.label("Загружаем оригинал…"); });
                    }
                    let texture = self.image_view_texture.as_ref()
                        .filter(|(id, _)| id == &self.image_view_id)
                        .map(|(_, texture)| texture)
                        .or_else(|| self.previews.get(&self.image_view_id));
                    if let Some(texture) = texture {
                        egui::ScrollArea::both().max_height(760.0).show(ui, |ui| {
                            let size = texture.size_vec2();
                            let scale = (ui.available_width().max(180.0).min(1050.0)
                                / size.x.max(1.0)).min(1.0);
                            ui.image((texture.id(), size * scale * self.image_view_zoom));
                        });
                    }
                    if self.image_view_failed {
                        ui.small("Оригинал недоступен. Показана миниатюра, если она загружена.");
                    }
                });
            if gallery_direction == 0 {
                gallery_direction = ctx.input(|input| {
                    if input.key_pressed(egui::Key::ArrowRight) { 1 }
                    else if input.key_pressed(egui::Key::ArrowLeft) { -1 }
                    else { 0 }
                });
            }
            if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
                open = false;
            }
            if open {
                if !self.image_view_loading {
                    if let Some(id) = crate::image_gallery::step(
                        &gallery_ids, &self.image_view_id, gallery_direction) {
                        self.open_image_viewer(id);
                        ctx.request_repaint();
                    }
                }
            } else {
                self.close_image_viewer();
            }
        }
        if !self.forward_source_id.is_empty() {
            let mut open = true;
            egui::Window::new("Переслать сообщение")
                .id(egui::Id::new("forward_message_window"))
                .open(&mut open).default_width(480.0)
                .min_width(340.0).resizable(true)
                .collapsible(false).show(ctx, |ui| {
                    ui.strong("Исходное сообщение");
                    ui.group(|ui| {
                        ui.label(&self.forward_excerpt)
                            .on_hover_text("Краткий предпросмотр. Пересылается полный текст.");
                    });
                    ui.weak("Текст будет отправлен как цитата от вашего имени.");
                    if let Some(selection) = self.forward_selection.as_mut() {
                        let count = selection.file_ids.len();
                        if count > 0 {
                            ui.label(format!("Вложений в исходном сообщении: {count}"));
                            if ui.add_enabled(!self.forward_busy && count <= crate::message_forward::MAX_FORWARD_FILES,
                                egui::Checkbox::new(&mut selection.include_files, "Переслать также вложения")).changed() {
                                self.forward_confirmed = false;
                            }
                            if count > crate::message_forward::MAX_FORWARD_FILES {
                                ui.weak("Более 5 вложений: доступна только пересылка текста.");
                            } else if selection.include_files {
                                for id in &selection.file_ids {
                                    if let Some(info) = self.file_infos.get(id) {
                                        ui.small(format!("{} · {}", info.display_name(), info.display_size()));
                                    } else {
                                        ui.small("Вложение (сведения проверит сервер)");
                                    }
                                }
                                ui.weak("До 5 файлов, не более 200 МиБ суммарно. Создаются новые копии файлов в выбранном канале.");
                            }
                        }
                    }
                    ui.separator();
                    ui.strong("Получатель · канал или личная переписка");
                    ui.add_enabled(!self.forward_busy,
                        egui::TextEdit::singleline(&mut self.forward_filter)
                            .hint_text("Найти канал…")
                            .desired_width(f32::INFINITY));
                    let term = self.forward_filter.trim().to_lowercase();
                    let mut candidates: Vec<(String, String)> = self.channels.iter()
                        .filter(|ch| matches!(ch.kind.as_str(), "O" | "P" | "D" | "G")
                            && ch.id != self.forward_source_channel && self.membership.contains_key(&ch.id))
                        .map(|ch| {
                            let kind = match ch.kind.as_str() {
                                "O" => "Канал", "P" => "Закрытый", "D" => "ЛС", _ => "Группа",
                            };
                            let team = self.teams.iter().find(|team| team.id == ch.team_id)
                                .map(|team| team.label()).unwrap_or("");
                            let label = ch.label(&self.users, &self.my_id);
                            (ch.id.clone(), if team.is_empty() { format!("{label} · {kind}") }
                                else { format!("{label} · {kind} · {team}") })
                        })
                        .filter(|(_, label)| term.is_empty()
                            || label.to_lowercase().contains(&term))
                        .collect();
                    candidates.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
                    candidates.truncate(60);
                    if let Some(ch) = self.channels.iter().find(|ch| ch.id == self.forward_target_id) {
                        ui.strong(format!("Выбрано: {}", ch.label(&self.users, &self.my_id)));
                    } else { ui.weak("Выбери получателя"); }
                    egui::ScrollArea::vertical().max_height(175.0)
                        .id_salt("forward_destination_list")
                        .show(ui, |ui| {
                            for (id, label) in &candidates {
                                ui.add_enabled(!self.forward_busy,
                                    egui::RadioButton::new(self.forward_target_id == *id, label))
                                    .on_hover_text("Выбрать канал для пересылки")
                                    .clicked()
                                    .then(|| {
                                        if self.forward_target_id != *id {
                                            self.forward_target_id = id.clone();
                                            self.forward_confirmed = false;
                                        }
                                    });
                            }
                            if candidates.is_empty() {
                                ui.weak("Подходящих каналов и диалогов не найдено.");
                            }
                        });
                    ui.separator();
                    ui.label("Комментарий (необязательно)");
                    if ui.add_enabled(!self.forward_busy,
                        egui::TextEdit::multiline(&mut self.forward_comment)
                            .desired_rows(3).desired_width(f32::INFINITY)
                            .hint_text("Добавить контекст к пересылаемому сообщению…")).changed() {
                        self.forward_confirmed = false;
                    }
                    ui.small(format!("Комментарий: {} / {} байт",
                        self.forward_comment.len(),
                        crate::message_forward::MAX_FORWARD_COMMENT_BYTES));
                    if !self.forward_error.is_empty() {
                        ui.colored_label(Color32::YELLOW, &self.forward_error);
                    }
                    if self.forward_busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.weak("Проверяем права, копируем выбранные вложения и публикуем…");
                        });
                    }
                    ui.add_enabled(!self.forward_busy && !self.forward_target_id.is_empty(),
                        egui::Checkbox::new(&mut self.forward_confirmed,
                            "Подтверждаю передачу текста и выбранных файлов получателю"));
                    ui.weak("Содержимое закрытых каналов и личных диалогов станет "
                        .to_owned() + "видно участникам выбранной переписки.");
                    let valid_target = self.channels.iter().any(|ch|
                        ch.id == self.forward_target_id
                            && matches!(ch.kind.as_str(), "O" | "P" | "D" | "G")
                            && ch.id != self.forward_source_channel && self.membership.contains_key(&ch.id));
                    let valid_content = self.forward_selection.as_ref().is_some_and(|selection|
                        !selection.message.trim().is_empty() || (selection.include_files && !selection.file_ids.is_empty()));
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!self.forward_busy && valid_target && valid_content && self.forward_confirmed
                            && self.forward_comment.len()
                                <= crate::message_forward::MAX_FORWARD_COMMENT_BYTES,
                            egui::Button::new("Переслать"))
                            .on_hover_text("Переслать текст и выбранные вложения")
                            .clicked() {
                            if let Some(selection) = self.forward_selection.clone() {
                                self.forward_busy = true;
                                self.forward_error.clear();
                                self.command(Command::ForwardPost {
                                    source_post_id: self.forward_source_id.clone(),
                                    source_channel_id: self.forward_source_channel.clone(),
                                    target_channel_id: self.forward_target_id.clone(),
                                    comment: self.forward_comment.clone(),
                                    confirmed: self.forward_confirmed,
                                    selection,
                                });
                            }
                        }
                        if ui.add_enabled(!self.forward_busy,
                            egui::Button::new("Отмена")).clicked() {
                            self.forward_source_id.clear();
                            self.forward_comment.clear();
                            self.forward_error.clear();
                            self.forward_selection = None;
                            self.forward_confirmed = false;
                        }
                    });
                    ui.weak("Доступны публичные и закрытые каналы, личные и групповые "
                        .to_owned() + "диалоги, включая другие команды. Права проверяет сервер.");
                });
            if !open && !self.forward_busy {
                self.forward_source_id.clear();
                self.forward_comment.clear();
                self.forward_error.clear();
                self.forward_confirmed = false;
                self.forward_selection = None;
            }
        }
        if !self.reminder_post_id.is_empty() {
            let mut open = true;
            egui::Window::new("Напомнить об этом сообщении")
                .open(&mut open).default_width(435.0)
                .resizable(false).collapsible(false)
                .show(ctx, |ui| {
                    ui.strong("Когда напомнить?");
                    ui.weak("Mattermost отправит личное сообщение с исходным постом. "
                        .to_owned() + "Не требуется держать Lite запущенным.");
                    if self.reminder_busy {
                        ui.horizontal(|ui| { ui.spinner(); ui.weak("Устанавливаем на сервере…"); });
                    }
                    ui.add_enabled_ui(!self.reminder_busy, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (label, minutes) in [
                                ("30 минут", 30_i64), ("1 час", 60),
                                ("2 часа", 120), ("Завтра", 1440)
                            ] {
                                if ui.small_button(label).clicked() {
                                    match crate::post_reminders::preset_target(
                                        Utc::now().timestamp_millis(), minutes) {
                                        Ok(at) => {
                                            self.reminder_busy = true;
                                            self.reminder_error.clear();
                                            self.command(Command::SetPostReminder {
                                                post_id: self.reminder_post_id.clone(), at
                                            });
                                        }
                                        Err(error) => {
                                            self.reminder_error = error.into();
                                        }
                                    }
                                }
                            }
                        });
                        ui.separator();
                        ui.small("Или выбери местную дату и время:");
                        ui.horizontal(|ui| {
                            ui.label("Дата");
                            ui.add(egui::TextEdit::singleline(&mut self.reminder_date)
                                .desired_width(130.0).hint_text("ГГГГ-ММ-ДД"));
                            ui.label("Время");
                            ui.add(egui::TextEdit::singleline(&mut self.reminder_time)
                                .desired_width(80.0).hint_text("ЧЧ:ММ"));
                        });
                        if ui.button("Напомнить в выбранное время").clicked() {
                            match parse_schedule_local(&self.reminder_date,
                                &self.reminder_time, Utc::now().timestamp_millis()) {
                                Ok(at) => {
                                    self.reminder_busy = true;
                                    self.reminder_error.clear();
                                    self.command(Command::SetPostReminder {
                                        post_id: self.reminder_post_id.clone(), at
                                    });
                                }
                                Err(error) => {
                                    self.reminder_error = error.to_owned();
                                }
                            }
                        }
                    });
                    if !self.reminder_error.is_empty() {
                        ui.colored_label(Color32::YELLOW, &self.reminder_error);
                    }
                    ui.small("Одно напоминание на сообщение. Доступность зависит от "
                        .to_owned() + "версии, тарифного плана и прав на сервере Mattermost.");
                });
            if !open && !self.reminder_busy {
                self.reminder_post_id.clear();
                self.reminder_error.clear();
            }
        }
        if self.schedule_compose_open {
            let mut open = true;
            egui::Window::new(if self.schedule_edit_post.is_some() {
                "Изменить запланированное сообщение"
            } else { "Запланировать отправку" })
                .open(&mut open).default_width(480.0).show(ctx, |ui| {
                    let destination = self.channels.iter()
                        .find(|ch| ch.id == self.schedule_channel)
                        .map(|ch| ch.label(&self.users, &self.my_id))
                        .unwrap_or_else(|| "Выбранный канал".to_owned());
                    ui.label(format!("Куда: {destination}"));
                    if !self.schedule_root.is_empty() {
                        ui.weak("Ответ в треде");
                    }
                    ui.label("Текст сообщения");
                    ui.add_enabled(!self.schedule_creating,
                        egui::TextEdit::multiline(&mut self.schedule_message)
                            .desired_rows(5).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        ui.label("Дата");
                        ui.add_enabled(!self.schedule_creating,
                            egui::TextEdit::singleline(&mut self.schedule_date)
                                .hint_text("ГГГГ-ММ-ДД").desired_width(120.0));
                        ui.label("Время");
                        ui.add_enabled(!self.schedule_creating,
                            egui::TextEdit::singleline(&mut self.schedule_time)
                                .hint_text("ЧЧ:ММ").desired_width(72.0));
                    });
                    ui.small("Используется местный часовой пояс Windows. После создания отправкой управляет Mattermost.");
                    if !self.schedule_error.is_empty() {
                        ui.colored_label(Color32::YELLOW, &self.schedule_error);
                    }
                    if self.schedule_creating { ui.spinner(); }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!self.schedule_creating && !self.schedule_message.trim().is_empty(),
                            egui::Button::new(if self.schedule_edit_post.is_some() {
                                "Сохранить изменения"
                            } else { "Запланировать" })).clicked() {
                            match parse_schedule_local(&self.schedule_date, &self.schedule_time,
                                Utc::now().timestamp_millis()) {
                                Ok(at) => {
                                    self.schedule_error.clear();
                                    self.schedule_creating = true;
                                    if let Some(post) = self.schedule_edit_post.clone() {
                                        self.command(Command::UpdateScheduledPost {
                                            post, message: self.schedule_message.trim().to_owned(), at
                                        });
                                    } else {
                                        self.command(Command::CreateScheduledPost {
                                            channel_id: self.schedule_channel.clone(),
                                            message: self.schedule_message.trim().to_owned(),
                                            root_id: if self.schedule_root.is_empty() {
                                                None
                                            } else { Some(self.schedule_root.clone()) },
                                            at
                                        });
                                    }
                                }
                                Err(err) => { self.schedule_error = err.to_owned(); }
                            }
                        }
                        if ui.add_enabled(!self.schedule_creating, egui::Button::new("Отмена")).clicked() {
                            self.schedule_compose_open = false;
                        }
                    });
                    if self.schedule_edit_post.is_some() {
                        ui.weak("Изменяются только текст и время. Канал, обсуждение и остальные параметры сохраняются.");
                    }
                    ui.weak("Возможность зависит от версии Mattermost (10.3+), настроек и лицензии сервера.");
                });
            if !open && !self.schedule_creating {
                self.schedule_compose_open = false;
                self.schedule_edit_post = None;
            }
        }
        if self.schedule_list_open {
            let mut open = true;
            egui::Window::new("Отложенные сообщения")
                .open(&mut open).default_width(570.0).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(format!("Запланировано: {}", self.scheduled_posts.len()));
                        if ui.small_button("Обновить").clicked() {
                            self.scheduled_loading = true;
                            self.schedule_error.clear();
                            self.command(Command::LoadScheduledPosts(self.scheduled_team.clone()));
                        }
                    });
                    if self.scheduled_loading { ui.spinner(); }
                    if !self.schedule_error.is_empty() {
                        ui.colored_label(Color32::YELLOW, &self.schedule_error);
                    }
                    let mut cancel = None;
                    let mut edit = None;
                    let mut go = None;
                    egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                        if self.scheduled_posts.is_empty() && !self.scheduled_loading {
                            ui.weak("Нет ожидающих сообщений или список недоступен на сервере.");
                        }
                        for item in &self.scheduled_posts {
                            let label = self.channels.iter().find(|ch| ch.id == item.channel_id)
                                .map(|ch| ch.label(&self.users, &self.my_id))
                                .unwrap_or_else(|| "Канал".to_owned());
                            let time = DateTime::<Utc>::from_timestamp_millis(item.scheduled_at)
                                .map(|at| at.with_timezone(&Local)
                                    .format("%d.%m.%Y %H:%M").to_string())
                                .unwrap_or_else(|| "Время неизвестно".into());
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(format!("{label} · {time}"));
                                if !item.root_id.is_empty() { ui.weak("Тред"); }
                            });
                            ui.label(item.message.chars().take(200).collect::<String>());
                            if !item.error_code.is_empty() {
                                ui.colored_label(Color32::YELLOW, "Сообщение требует внимания на сервере");
                            }
                            ui.horizontal(|ui| {
                                if self.channels.iter().any(|ch| ch.id == item.channel_id)
                                    && ui.small_button("К каналу").clicked() {
                                    go = Some(item.channel_id.clone());
                                }
                                if item.can_edit_as_text() && item.user_id == self.my_id
                                    && ui.small_button("Изменить").clicked() {
                                    edit = Some(item.clone());
                                }
                                if ui.small_button("Отменить отправку").clicked() {
                                    cancel = Some((item.id.clone(),
                                        item.message.chars().take(80).collect::<String>()));
                                }
                            });
                            ui.separator();
                        }
                    });
                    if let Some(id) = go { self.open_channel(id); }
                    if let Some(item) = edit { self.open_schedule_editor(item); }
                    if let Some(item) = cancel { self.scheduled_delete_confirm = Some(item); }
                    ui.small("Показаны первые 80 сообщений; история не хранится в оперативной памяти клиента.");
                });
            self.schedule_list_open = open;
        }
        if let Some((id, preview)) = self.scheduled_delete_confirm.clone() {
            let mut open = true;
            egui::Window::new("Отменить запланированное сообщение?")
                .open(&mut open).collapsible(false).show(ctx, |ui| {
                    ui.label("Сообщение не будет отправлено в запланированное время:");
                    ui.label(preview);
                    ui.horizontal(|ui| {
                        if ui.button("Отменить отправку").clicked() {
                            self.command(Command::DeleteScheduledPost(id.clone()));
                            self.scheduled_delete_confirm = None;
                        }
                        if ui.button("Назад").clicked() {
                            self.scheduled_delete_confirm = None;
                        }
                    });
                });
            if !open { self.scheduled_delete_confirm = None; }
        }

        if self.shortcuts_open {
            let mut open = true;
            egui::Window::new("Горячие клавиши")
                .open(&mut open).default_width(390.0).show(ctx, |ui| {
                    for (keys, action) in [
                        ("Ctrl+K", "Быстрый переход по каналам и диалогам"),
                        ("Ctrl+F", "Поиск сообщений"),
                        ("Alt+← / Alt+→", "Назад / вперёд по каналам"),
                        ("Alt+Shift+↓ / ↑", "Следующий / предыдущий непрочитанный канал"),
                        ("Alt+↓ / Ctrl+Tab", "Следующий канал в боковой панели"),
                        ("Alt+↑ / Ctrl+Shift+Tab", "Предыдущий канал в боковой панели"),
                        ("Ctrl+Alt+↑ / ↓", "Предыдущая / следующая команда"),
                        ("Ctrl+Shift+U", "Переключить фильтр непрочитанных"),
                        ("Ctrl+Shift+A", "Открыть настройки пользователя"),
                        ("Ctrl+J", "Открыть черновики"),
                        ("Ctrl+Shift+D", "Новое личное сообщение"),
                        ("Ctrl+Enter", "Отправить сообщение (всегда)"),
                        ("Enter / Shift+Enter", "Отправка по настройке / новая строка"),
                        ("↑ в пустом редакторе", "Редактировать последнее своё сообщение"),
                        ("Ctrl+B / Ctrl+I", "Жирный / курсив"),
                        ("Ctrl+U", "Прикрепить файлы к сообщению или ответу"),
                        ("Ctrl+Alt+K / C / P", "Ссылка / встроенный код / предпросмотр"),
                        ("Shift+Alt+X", "Зачёркнутый текст"),
                        ("Shift+Alt+7 / 8 / 9", "Нумерованный список / маркеры / цитата"),
                        ("Ctrl+R", "Обновить сообщения"),
                        ("Ctrl+/ или F1", "Показать горячие клавиши"),
                        ("Esc", "Закрыть текущую панель")
                    ] {
                        ui.horizontal(|ui| {
                            ui.monospace(keys);
                            ui.label(action);
                        });
                    }
                });
            self.shortcuts_open = open;
        }
        if self.bookmarks_open {
            let mut open = true;
            egui::Window::new("Закладки канала")
                .open(&mut open).default_width(520.0).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.heading("Закладки");
                        if native_icons::button(ui, UiIcon::Refresh).on_hover_text("Обновить").clicked() {
                            self.command(Command::LoadBookmarks(self.channel_id.clone()));
                        }
                    });
                    if !self.bookmarks_error.is_empty() {
                        ui.colored_label(Color32::YELLOW, &self.bookmarks_error);
                    }
                    let mut edit = None;
                    let mut delete = None;
                    let mut download = None;
                    let mut reorder = None;
                    egui::ScrollArea::vertical().max_height(290.0).show(ui, |ui| {
                        for (position, bookmark) in self.bookmarks.iter().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                let label = format!("{} {}", match bookmark.kind.as_str() {
                                    "file" => "Файл", "board" => "▦", _ => "🔗"
                                }, bookmark.display_name);
                                if bookmark.kind == "file" && !bookmark.file_id.is_empty() {
                                    if ui.link(label).clicked() {
                                        download = Some(bookmark.file_id.clone());
                                    }
                                } else if let Some(url) = safe_bookmark_target(bookmark, &self.server) {
                                    ui.hyperlink_to(label, url);
                                } else {
                                    ui.label(label);
                                }
                                if bookmark.kind == "link"
                                    && ui.small_button("Ред.").on_hover_text("Изменить").clicked() {
                                    edit = Some(bookmark.clone());
                                }
                                if bookmark.kind != "board"
                                    && ui.small_button("×").on_hover_text("Удалить закладку").clicked() {
                                    delete = Some((bookmark.id.clone(), bookmark.display_name.clone()));
                                }
                                if position > 0 && ui.small_button("↑").on_hover_text("Переместить выше").clicked() {
                                    reorder = Some((bookmark.id.clone(), (position - 1) as i64));
                                }
                                if position + 1 < self.bookmarks.len()
                                    && ui.small_button("↓").on_hover_text("Переместить ниже").clicked() {
                                    reorder = Some((bookmark.id.clone(), (position + 1) as i64));
                                }
                            });
                            ui.separator();
                        }
                    });
                    if let Some(bookmark) = edit {
                        self.bookmark_edit_id = Some(bookmark.id);
                        self.bookmark_name = bookmark.display_name;
                        self.bookmark_link = bookmark.link_url;
                    }
                    if let Some(item) = delete { self.bookmark_delete_confirm = Some(item); }
                    if let Some(file_id) = download {
                        self.command(Command::FileName(file_id));
                    }
                    if let Some((bookmark_id, order)) = reorder {
                        self.command(Command::ReorderBookmark {
                            channel_id: self.channel_id.clone(), bookmark_id, order
                        });
                    }
                    ui.separator();
                    ui.label(RichText::new(if self.bookmark_edit_id.is_some() {
                        "Изменить ссылку" } else { "Добавить ссылку" }).strong());
                    ui.label("Название");
                    ui.add(egui::TextEdit::singleline(&mut self.bookmark_name)
                        .hint_text("Полезный ресурс").desired_width(f32::INFINITY));
                    ui.label("Адрес HTTP(S)");
                    ui.add(egui::TextEdit::singleline(&mut self.bookmark_link)
                        .hint_text("https://example.com").desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        if ui.button(if self.bookmark_edit_id.is_some() { "Сохранить" } else { "Добавить" }).clicked() {
                            let name = self.bookmark_name.trim().to_owned();
                            let link = self.bookmark_link.trim().to_owned();
                            if name.is_empty() || link.is_empty() {
                                self.bookmarks_error = "Заполните название и адрес".into();
                            } else if let Some(bookmark_id) = self.bookmark_edit_id.clone() {
                                self.command(Command::UpdateLinkBookmark {
                                    channel_id: self.channel_id.clone(), bookmark_id, name, link
                                });
                            } else {
                                self.command(Command::CreateLinkBookmark {
                                    channel_id: self.channel_id.clone(), name, link
                                });
                            }
                        }
                        if self.bookmark_edit_id.is_some() && ui.small_button("Отменить правку").clicked() {
                            self.bookmark_edit_id = None;
                            self.bookmark_name.clear();
                            self.bookmark_link.clear();
                        }
                    });
                });
            self.bookmarks_open = open;
        }
        if let Some((id, name)) = self.bookmark_delete_confirm.clone() {
            let mut open = true;
            egui::Window::new("Удалить закладку?")
                .open(&mut open).collapsible(false).show(ctx, |ui| {
                    ui.label(format!("Удалить «{}» из текущего канала?", name));
                    ui.horizontal(|ui| {
                        if ui.button("Удалить").clicked() {
                            self.command(Command::DeleteBookmark {
                                channel_id: self.channel_id.clone(), bookmark_id: id.clone()
                            });
                            self.bookmark_delete_confirm = None;
                        }
                        if ui.button("Отмена").clicked() {
                            self.bookmark_delete_confirm = None;
                        }
                    });
                });
            if !open { self.bookmark_delete_confirm = None; }
        }
        if let Some(post_id) = self.emoji_picker_post.clone() {
            let mut open = true;
            egui::Window::new(if post_id.starts_with("compose@") { "Вставить эмодзи" } else { "Выбрать реакцию" })
                .id(egui::Id::new("emoji_picker_window"))
                .open(&mut open).default_width(500.0).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.emoji_tab, 0, "Все эмодзи");
                        ui.selectable_value(&mut self.emoji_tab, 1, "Корпоративные");
                        if ui.small_button("Управление").clicked() {
                            self.custom_gallery_open = true;
                            self.custom_emoji_page = 0;
                            self.command(Command::LoadCustomEmojis(0));
                        }
                    });
                    ui.separator();
                    let mut selected: Option<String> = None;
                    let mut load_ids: Vec<String> = vec![];
                    if self.emoji_tab == 0 {
                        const CATEGORIES: [(&str, Option<emojis::Group>); 10] = [
                            ("Все", None),
                            ("Лица", Some(emojis::Group::SmileysAndEmotion)),
                            ("Люди", Some(emojis::Group::PeopleAndBody)),
                            ("Природа", Some(emojis::Group::AnimalsAndNature)),
                            ("Еда", Some(emojis::Group::FoodAndDrink)),
                            ("Поездки", Some(emojis::Group::TravelAndPlaces)),
                            ("Спорт", Some(emojis::Group::Activities)),
                            ("Вещи", Some(emojis::Group::Objects)),
                            ("Символы", Some(emojis::Group::Symbols)),
                            ("Флаги", Some(emojis::Group::Flags))
                        ];
                        let previous_category = self.emoji_category;
                        ui.horizontal_wrapped(|ui| {
                            for (i, (title, _)) in CATEGORIES.iter().enumerate() {
                                if ui.selectable_label(self.emoji_category == i, *title).clicked() {
                                    self.emoji_category = i;
                                    
                                }
                            }
                        });
                        let changed = ui.add(egui::TextEdit::singleline(&mut self.emoji_query)
                            .hint_text("Название, :код: или эмодзи")
                            .desired_width(f32::INFINITY)).changed();
                        let category = CATEGORIES[self.emoji_category.min(9)].1;
                        let needle = emoji_search_term(&self.emoji_query);
                        // One Unicode metadata iterator; only a small visible window is rendered.
                        let matches: Vec<_> = emojis::iter().filter(|emoji| {
                            picker_emoji_matches(emoji, category, &needle)
                        }).collect();
                        if matches.is_empty() { ui.label("Эмодзи не найдены"); }
                        let step = 41.0 + ui.spacing().item_spacing.x;
                        let columns = ((ui.available_width() - ui.spacing().scroll.bar_width) / step).floor().max(1.0) as usize;
                        let mut scroll = egui::ScrollArea::vertical().id_salt("unicode_picker").max_height(330.0);
                        if changed || previous_category != self.emoji_category { scroll = scroll.vertical_scroll_offset(0.0); }
                        scroll.show_rows(ui, 39.0, matches.len().div_ceil(columns), |ui, rows| {
                            for row in rows {
                            ui.horizontal(|ui| {
                                for emoji in matches.iter().skip(row * columns).take(columns) {
                                    let Some(shortcode) = emoji.shortcode() else { continue; };
                                    let icon = self.color_emojis.texture(ui.ctx(), emoji.as_str());
                                    let supported = font_support::emoji_supported(ui.ctx(), emoji.as_str());
                                    let caption = if supported {
                                        emoji.as_str().to_owned()
                                    } else {
                                        shortcode.chars().take(4).collect::<String>().to_uppercase()
                                    };
                                    let size = if supported { 23.0 } else { 11.0 };
                                    let response = ui.add_sized([41.0, 39.0],
                                        egui::Button::new(RichText::new(
                                            if icon.is_some() { String::new() } else { caption }).size(size)));
                                    if let Some(id) = icon {
                                        ui.painter().image(id,
                                            egui::Rect::from_center_size(
                                                response.rect.center(), egui::vec2(27.0, 27.0)),
                                            egui::Rect::from_min_max(
                                                egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                            Color32::WHITE);
                                    }
                                    if response.on_hover_text(format!(":{}: — {}",
                                        shortcode, emoji.name())).clicked() {
                                        selected = Some(shortcode.to_owned());
                                    }
                                }
                            });
                            }
                        });
                    } else {
                        ui.label("Эмодзи, добавленные сотрудниками");
                        ui.horizontal(|ui| {
                            if ui.add(egui::TextEdit::singleline(&mut self.emoji_query)
                                .hint_text("Поиск корпоративных эмодзи")
                                .desired_width(230.0)).changed() { self.emoji_results.clear(); }
                            let term = emoji_search_term(&self.emoji_query);
                            if ui.add_enabled(term.chars().count() >= 2, egui::Button::new("Найти")).clicked() {
                                self.command(Command::SearchEmoji(term));
                            }
                        });
                        let searching = emoji_search_term(&self.emoji_query).chars().count() >= 2;
                        let items = if searching { &self.emoji_results } else { &self.picker_items };
                        let mut near_end = items.is_empty();
                        egui::ScrollArea::vertical().id_salt(("custom_picker", searching)).max_height(300.0)
                            .show_rows(ui, 32.0, items.len(), |ui, rows| {
                            near_end |= rows.end.saturating_add(4) >= items.len();
                            for emoji in &items[rows] {
                                ui.horizontal(|ui| {
                                    let size = egui::vec2(29.0, 29.0);
                                    if let Some(texture) = self.emoji_texture(&emoji.id, ui.ctx()) {
                                        ui.image((texture.id(), size));
                                    } else {
                                        ui.allocate_space(size);
                                        if self.emoji_image_requested.len() + load_ids.len() < 32
                                            && self.emoji_needs_asset(&emoji.id) { load_ids.push(emoji.id.clone()); }
                                    }
                                    if ui.button(format!(":{}:", emoji.name)).clicked() {
                                        selected = Some(emoji.name.clone());
                                    }
                                    if let Some(author) = self.emoji_creators.get(&emoji.creator_id) {
                                        ui.small(author);
                                    }
                                });
                            }
                        });
                        if !searching {
                            if let Some(error) = &self.picker_error {
                                ui.label(error);
                                if ui.small_button("Повторить загрузку").clicked() { self.picker_error = None; }
                            }
                            if near_end && !self.picker_done && !self.picker_loading && self.picker_error.is_none() {
                                self.picker_loading = true;
                                self.command(Command::PickerPage(self.picker_page));
                            }
                        }
                    }
                    for id in load_ids {
                        self.queue_emoji_asset(id);
                    }
                    if let Some(name) = selected {
                        if post_id.starts_with("compose@") {
                            if !self.insert_composer_emoji(ctx, &post_id, &name) {
                                self.notice = "Переписка изменилась: выбери эмодзи заново".into();
                            }
                        } else {
                            self.command(Command::React { post_id: post_id.clone(), emoji: name });
                        }
                        self.emoji_picker_post = None;
                    }
                });
            if !open { self.emoji_picker_post = None; }
        }
        if self.custom_gallery_open {
            self.render_custom_emoji_gallery(ctx);
        }
        if self.custom_open {
            let mut open = true;
            egui::Window::new("Пользовательский статус")
                .open(&mut open).default_width(390.0).show(ctx, |ui| {
                    ui.label("Текст (до 100 символов)");
                    ui.add(egui::TextEdit::singleline(&mut self.custom_text)
                        .desired_width(f32::INFINITY).hint_text("На совещании"));
                    ui.label("Имя эмодзи");
                    ui.add(egui::TextEdit::singleline(&mut self.custom_emoji)
                        .hint_text("speech_balloon"));
                    egui::ComboBox::from_id_salt("custom_status_duration")
                        .selected_text(match self.custom_duration.as_str() {
                            "thirty_minutes" => "30 минут",
                            "one_hour" => "1 час",
                            "four_hours" => "4 часа",
                            "this_week" => "Эта неделя",
                            _ => "Сегодня",
                        }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.custom_duration, "thirty_minutes".into(), "30 минут");
                            ui.selectable_value(&mut self.custom_duration, "one_hour".into(), "1 час");
                            ui.selectable_value(&mut self.custom_duration, "four_hours".into(), "4 часа");
                            ui.selectable_value(&mut self.custom_duration, "today".into(), "Сегодня");
                            ui.selectable_value(&mut self.custom_duration, "this_week".into(), "Эта неделя");
                        });
                    if ui.button("Сохранить статус").clicked() {
                        self.command(Command::SetCustomStatus {
                            text: self.custom_text.clone(),
                            emoji: self.custom_emoji.clone(),
                            duration: self.custom_duration.clone(),
                        });
                    }
                });
            self.custom_open = open;
        }
        if self.followed_open {
            let mut open = true;
            egui::Window::new("Отслеживаемые обсуждения")
                .open(&mut open).default_width(470.0).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let loaded = self.followed_threads.len();
                        if self.followed_total > 0 {
                            ui.label(format!("Загружено: {loaded} из {}", self.followed_total));
                        } else {
                            ui.label(format!("Загружено: {loaded}"));
                        }
                        if ui.add_enabled_ui(!self.followed_loading, |ui| native_icons::button(ui, UiIcon::Refresh).on_hover_text("Обновить").clicked()).inner {
                            self.followed_loading = true;
                            self.command(Command::LoadFollowedThreads {
                                team_id: self.followed_team.clone(), page: 0
                            });
                        }
                    });
                    let unread = self.followed_threads.iter()
                        .filter(|thread| thread.unread_replies > 0 || thread.unread_mentions > 0).count();
                    ui.checkbox(&mut self.followed_unread_only,
                        format!("Только непрочитанные ({unread})"));
                    ui.separator();
                    let mut selected: Option<(String, String)> = None;
                    let mut unfollow: Option<String> = None;
                    let mut unread: Option<(String, String)> = None;
                    egui::ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
                        for thread in &self.followed_threads {
                            if self.followed_unread_only
                                && thread.unread_replies <= 0 && thread.unread_mentions <= 0 {
                                continue;
                            }
                            let Some(post) = &thread.post else { continue; };
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(post.message.chars().take(140).collect::<String>());
                                    ui.small(format!("Ответов: {} · непрочитано: {}",
                                        thread.reply_count, thread.unread_replies));
                                });
                                if ui.button("Открыть").clicked() {
                                    selected = Some((post.channel_id.clone(), thread.id.clone()));
                                }
                                if ui.small_button("Не следить").clicked() {
                                    unfollow = Some(thread.id.clone());
                                }
                                if ui.small_button("Непрочит.").clicked() {
                                    unread = Some((thread.id.clone(), post.id.clone()));
                                }
                            });
                            ui.separator();
                        }
                    });
                    if self.followed_loading {
                        ui.horizontal(|ui| { ui.spinner(); ui.weak("Загрузка обсуждений…"); });
                    } else if self.followed_has_more {
                        if ui.button("Загрузить ещё 40 обсуждений").clicked() {
                            self.followed_loading = true;
                            self.command(Command::LoadFollowedThreads {
                                team_id: self.followed_team.clone(), page: self.followed_page
                            });
                        }
                    } else if self.followed_page >= FOLLOWED_THREADS_MAX_PAGES
                        && self.followed_total > self.followed_threads.len() as i64 {
                        ui.weak("Показаны первые 240 обсуждений — лимит памяти клиента");
                    }
                    if let Some(root_id) = unfollow {
                        self.command(Command::SetThreadFollowing {
                            team_id: self.followed_team.clone(),
                            root_id, follow: false
                        });
                    }
                    if let Some((root_id, post_id)) = unread {
                        self.command(Command::MarkThreadUnread {
                            team_id: self.followed_team.clone(), root_id, post_id
                        });
                    }
                    if let Some((channel_id, root_id)) = selected {
                        if !channel_id.is_empty() {
                            self.open_channel(channel_id);
                            self.switch_thread(root_id.clone());
                            self.thread_posts.clear();
                            self.command(Command::OpenThread(root_id));
                            self.followed_open = false;
                        }
                    }
                });
            self.followed_open &= open;
        }
        if let Some((user_id, display_name)) = self.remove_member_confirm.clone() {
            let mut open = true;
            egui::Window::new("Удаление участника")
                .open(&mut open).collapsible(false).show(ctx, |ui| {
                    ui.label(format!("Удалить {} из текущего канала?", display_name));
                    ui.small("Требуются соответствующие права в Mattermost.");
                    ui.horizontal(|ui| {
                        if ui.button("Удалить участника").clicked() {
                            self.command(Command::RemoveMember {
                                channel_id: self.channel_id.clone(), user_id: user_id.clone()
                            });
                            self.remove_member_confirm = None;
                        }
                        if ui.button("Отмена").clicked() {
                            self.remove_member_confirm = None;
                        }
                    });
                });
            if !open { self.remove_member_confirm = None; }
        }
        if self.settings_open {
            let mut opened = true;
            egui::Window::new("Настройки канала")
                .open(&mut opened).default_width(450.0).show(ctx, |ui| {
                    if self.settings_kind == "O" || self.settings_kind == "P" {
                        ui.label("Название канала");
                        ui.add(egui::TextEdit::singleline(&mut self.settings_title)
                            .desired_width(f32::INFINITY));
                        ui.label("Описание");
                        ui.add(egui::TextEdit::multiline(&mut self.settings_purpose)
                            .desired_rows(2).desired_width(f32::INFINITY));
                    }
                    ui.label("Заголовок канала (Markdown)");
                    ui.add(egui::TextEdit::multiline(&mut self.settings_header)
                        .desired_rows(4).desired_width(f32::INFINITY));
                    if ui.button("Сохранить свойства").clicked() {
                        self.command(Command::PatchChannel {
                            channel_id: self.settings_id.clone(),
                            title: self.settings_title.clone(),
                            purpose: self.settings_purpose.clone(),
                            header: self.settings_header.clone(),
                            kind: self.settings_kind.clone(),
                        });
                    }
                    ui.separator();
                    ui.label("Уведомления рабочего стола в этом канале");
                    egui::ComboBox::from_id_salt("channel_desktop_notifications")
                        .selected_text(match self.settings_desktop.as_str() {
                            "all" => "Все сообщения",
                            "mention" => "Только упоминания",
                            "none" => "Отключены",
                            _ => "Как в настройках аккаунта",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.settings_desktop, "default".into(), "По умолчанию");
                            ui.selectable_value(&mut self.settings_desktop, "all".into(), "Все сообщения");
                            ui.selectable_value(&mut self.settings_desktop, "mention".into(), "Только упоминания");
                            ui.selectable_value(&mut self.settings_desktop, "none".into(), "Отключены");
                        });
                    ui.separator();
                    ui.label("Почтовые уведомления канала");
                    egui::ComboBox::from_id_salt("channel_email_notifications")
                        .selected_text(match self.settings_email.as_str() {
                            "true" => "Включены", "false" => "Выключены",
                            _ => "Как в настройках аккаунта"
                        }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.settings_email, "default".into(), "По умолчанию");
                            ui.selectable_value(&mut self.settings_email, "true".into(), "Включены");
                            ui.selectable_value(&mut self.settings_email, "false".into(), "Выключены");
                        });
                    ui.label("Мобильные push-уведомления канала");
                    egui::ComboBox::from_id_salt("channel_push_notifications")
                        .selected_text(match self.settings_push.as_str() {
                            "all" => "Все", "mention" => "Упоминания и ЛС",
                            "none" => "Выключены",
                            _ => "Как в настройках аккаунта"
                        }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.settings_push, "default".into(), "По умолчанию");
                            ui.selectable_value(&mut self.settings_push, "all".into(), "Все");
                            ui.selectable_value(&mut self.settings_push, "mention".into(), "Упоминания и ЛС");
                            ui.selectable_value(&mut self.settings_push, "none".into(), "Выключены");
                        });
                    ui.label("Упоминания всего канала (@channel / @all / @here)");
                    egui::ComboBox::from_id_salt("channel_ignore_mentions")
                        .selected_text(match self.settings_ignore_mentions.as_str() {
                            "true" => "Игнорировать упоминания канала",
                            "false" => "Не игнорировать",
                            _ => "Как в настройках аккаунта"
                        }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.settings_ignore_mentions,
                                "default".into(), "По умолчанию");
                            ui.selectable_value(&mut self.settings_ignore_mentions,
                                "true".into(), "Игнорировать");
                            ui.selectable_value(&mut self.settings_ignore_mentions,
                                "false".into(), "Не игнорировать");
                        });
                    if ui.button("Сохранить уведомления канала").clicked() {
                        self.command(Command::SetChannelNotify {
                            channel_id: self.settings_id.clone(),
                            desktop: self.settings_desktop.clone(),
                            email: self.settings_email.clone(),
                            push: self.settings_push.clone(),
                            ignore_mentions: self.settings_ignore_mentions.clone(),
                        });
                    }
                    ui.small("Изменяются только твои уведомления в этом канале. Если сервер запрещает изменение, появится ошибка.");
                    ui.small("Локальные Windows-уведомления Lite отдельно включаются кнопкой колокольчика.");
                });
            self.settings_open = opened;
        }
        if self.directory_open {
            let mut open = true;
            egui::Window::new("Каталог каналов")
                .open(&mut open).default_width(460.0).resizable(true).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Публичные каналы выбранной команды");
                        if ui.button("Создать канал").clicked() {
                            self.create_open = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        let response = ui.add(egui::TextEdit::singleline(&mut self.directory_query)
                            .hint_text("Поиск по названию канала").desired_width(310.0));
                        let enter = response.lost_focus() &&
                            ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui.button("Найти").clicked() || enter {
                            self.command(Command::ExploreChannels {
                                team_id: self.directory_team.clone(),
                                search: self.directory_query.clone()
                            });
                        }
                    });
                    ui.separator();
                    let mut join = None;
                    egui::ScrollArea::vertical().max_height(390.0).show(ui, |ui| {
                        for ch in &self.directory {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.strong(format!("# {}", ch.display_name));
                                    if !ch.purpose.is_empty() {
                                        ui.small(ch.purpose.chars().take(125).collect::<String>());
                                    }
                                });
                                let is_member = self.channels.iter().any(|c| c.id == ch.id);
                                if is_member {
                                    ui.label(RichText::new("Вы состоите").color(self.theme_palette.role(MUTED)));
                                } else if ui.button("Вступить").clicked() {
                                    join = Some(ch.id.clone());
                                }
                            });
                            ui.separator();
                        }
                    });
                    if let Some(id) = join { self.command(Command::JoinChannel(id)); }
                });
            self.directory_open = open;
        }
        if self.category_edit_open {
            let mut open = true;
            egui::Window::new(if self.category_edit_id.is_empty() {
                "Создать категорию"
            } else { "Переименовать категорию" })
                .open(&mut open).default_width(390.0).collapsible(false)
                .show(ctx, |ui| {
                    ui.label("Имя личной категории (до 64 символов)");
                    ui.add_enabled(!self.category_edit_busy,
                        egui::TextEdit::singleline(&mut self.category_title_input)
                            .hint_text("Например, Мои проекты")
                            .desired_width(310.0));
                    let name = self.category_title_input.trim();
                    let valid = !name.is_empty() && name.chars().count() <= 64
                        && !name.chars().any(char::is_control);
                    if ui.add_enabled(valid && !self.category_edit_busy,
                        egui::Button::new("Сохранить на сервере")).clicked() {
                        if self.category_edit_id.is_empty() {
                            self.command(Command::CreateSidebarCategory {
                                team_id: self.category_edit_team.clone(), title: name.to_owned()
                            });
                        } else {
                            self.command(Command::RenameSidebarCategory {
                                team_id: self.category_edit_team.clone(),
                                category_id: self.category_edit_id.clone(), title: name.to_owned()
                            });
                        }
                        self.category_edit_busy = true;
                    }
                    if self.category_edit_busy {
                        ui.horizontal(|ui| { ui.spinner(); ui.weak("Сохраняем…"); });
                        ui.ctx().request_repaint_after(Duration::from_millis(250));
                    }
                });
            self.category_edit_open &= open;
        }
        if let Some((team_id, category_id, title)) = self.category_delete_confirm.clone() {
            let mut open = true;
            egui::Window::new("Удалить категорию?")
                .open(&mut open).collapsible(false).default_width(390.0)
                .show(ctx, |ui| {
                    ui.label(format!("Удалить личную категорию «{title}»?"));
                    ui.small("Сообщения и каналы не удаляются. Сервер Mattermost изменит их расположение в боковой панели.");
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!self.category_edit_busy,
                            egui::Button::new("Удалить категорию")).clicked() {
                            self.command(Command::DeleteSidebarCategory {
                                team_id: team_id.clone(), category_id: category_id.clone()
                            });
                            self.category_edit_busy = true;
                        }
                        if ui.add_enabled(!self.category_edit_busy,
                            egui::Button::new("Отмена")).clicked() {
                            self.category_delete_confirm = None;
                        }
                    });
                    if self.category_edit_busy {
                        ui.spinner();
                        ui.ctx().request_repaint_after(Duration::from_millis(250));
                    }
                });
            if !open { self.category_delete_confirm = None; }
        }
        if self.create_open {
            let mut open = true;
            egui::Window::new("Создать канал")
                .open(&mut open).default_width(430.0).show(ctx, |ui| {
                    ui.label("Отображаемое имя");
                    ui.add(egui::TextEdit::singleline(&mut self.new_channel_title)
                        .hint_text("Название нового канала").desired_width(320.0));
                    ui.label("Уникальный идентификатор — латиница и дефисы");
                    ui.add(egui::TextEdit::singleline(&mut self.new_channel_slug)
                        .hint_text("new-channel").desired_width(320.0));
                    ui.checkbox(&mut self.new_channel_private, "Приватный канал");
                    if ui.button("Создать").clicked() {
                        let team_id = if self.team_id.is_empty() {
                            self.teams.first().map(|t| t.id.clone()).unwrap_or_default()
                        } else { self.team_id.clone() };
                        if !team_id.is_empty() {
                            self.command(Command::CreateChannel {
                                team_id,
                                name: self.new_channel_slug.clone(),
                                display_name: self.new_channel_title.clone(),
                                private: self.new_channel_private,
                            });
                        } else {
                            self.notice = "Выбери команду перед созданием канала".into();
                        }
                    }
                });
            self.create_open = open;
        }
        if self.members_open {
            let mut open = true;
            egui::Window::new("Участники канала")
                .open(&mut open).default_width(370.0).show(ctx, |ui| {
                    ui.label(format!("Показаны первые {} участников", self.member_users.len()));
                    ui.horizontal(|ui| {
                        let field = ui.add(egui::TextEdit::singleline(&mut self.invite_query)
                            .hint_text("Найти пользователя для приглашения"));
                        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (enter || ui.button("Найти").clicked()) &&
                            self.invite_query.chars().count() >= 2 {
                            self.command(Command::SearchInvite(self.invite_query.clone()));
                        }
                    });
                    let mut invite = None;
                    for user in &self.invite_users {
                        if !self.member_users.iter().any(|u| u.id == user.id) {
                            if ui.button(format!("Пригласить @{}", user.username)).clicked() {
                                invite = Some(user.id.clone());
                            }
                        }
                    }
                    if let Some(user_id) = invite {
                        self.command(Command::InviteMember {
                            channel_id: self.channel_id.clone(), user_id
                        });
                    }
                    ui.separator();
                    let mut selected = None;
                    let mut removal = None;
                    let removable = self.channels.iter()
                        .find(|ch| ch.id == self.channel_id)
                        .is_some_and(|ch| ch.kind == "O" || ch.kind == "P");
                    egui::ScrollArea::vertical().max_height(370.0).show(ui, |ui| {
                        for user in &self.member_users {
                            ui.horizontal(|ui| {
                                if ui.button(format!("{}  @{}", user.label(), user.username)).clicked() {
                                    selected = Some(user.id.clone());
                                }
                                if removable && user.id != self.my_id &&
                                    ui.small_button("Удалить").clicked() {
                                    removal = Some((user.id.clone(), user.label()));
                                }
                            });
                        }
                    });
                    if let Some(id) = selected {
                        self.command(Command::LoadUserProfile(id));
                    }
                    if let Some(pending) = removal {
                        self.remove_member_confirm = Some(pending);
                    }
                });
            self.members_open = open;
        }
        if let Some((user, status)) = self.profile.clone() {
            let mut open = true;
            egui::Window::new("Профиль пользователя")
                .open(&mut open).default_width(360.0).show(ctx, |ui| {
                    ui.heading(user.label());
                    ui.label(format!("@{}", user.username));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("User ID:").color(self.theme_palette.role(MUTED)));
                        ui.monospace(&user.id);
                        if ui.small_button("Скопировать ID").clicked() {
                            ui.ctx().copy_text(user.id.clone());
                        }
                    });
                    ui.colored_label(presence_color(&status), presence_label(&status));
                    if let Some(custom) = user.custom_status.as_ref().filter(|s| s.active()) {
                        ui.label(custom_status_label(custom));
                    }
                    if !user.position.is_empty() {
                        ui.label(format!("Должность: {}", user.position));
                    }
                    if !user.nickname.is_empty() {
                        ui.label(format!("Ник: {}", user.nickname));
                    }
                    // Email may be hidden by the server's privacy policy.
                    if !user.email.is_empty() {
                        ui.label(&user.email);
                    }
                    if user.id != self.my_id && ui.button("Написать сообщение").clicked() {
                        self.command(Command::OpenDirect(vec![user.id.clone()]));
                        self.profile = None;
                    }
                });
            if !open { self.profile = None; }
        }
        if self.leave_confirm {
            let mut open = true;
            egui::Window::new("Покинуть канал?")
                .open(&mut open).collapsible(false).show(ctx, |ui| {
                    ui.label("Вы больше не будете видеть канал в списке. Вернуться в публичный канал можно через каталог.");
                    ui.horizontal(|ui| {
                        if ui.button("Да, выйти").clicked() {
                            self.command(Command::LeaveChannel(self.channel_id.clone()));
                            self.leave_confirm = false;
                        }
                        if ui.button("Отмена").clicked() {
                            self.leave_confirm = false;
                        }
                    });
                });
            self.leave_confirm &= open;
        }
    }
}

impl Drop for LiteApp {
    fn drop(&mut self) {
        self.persist_preferences(true);
        self.persist_drafts(true);
        self.draft_store.flush();
    }
}

impl eframe::App for LiteApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll_tray(ctx, frame);
        if self.tray_quitting { return; }
        if self.close_to_tray && self.tray.as_ref().is_some_and(SystemTray::can_hide)
            && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_to_tray(ctx);
        }
        self.sync_notification_policy();
        self.events(ctx);
        self.poll_clipboard_images(ctx);
        self.poll_local_previews(ctx);
        self.typing_users.retain(|_, (_, _, at)|
            at.elapsed() < Duration::from_secs(6));
        self.handle_draft_events();
        self.persist_drafts(false);
        if self.connected { self.refresh_dm_identities(false); }
        if self.tray_hidden {
            // The native tray timer drives this state-only pass. No chat rows,
            // image layouts, menus or editor widgets are constructed in the tray.
            self.persist_preferences(false);
            return;
        }
        self.color_emojis.begin_frame();
        if self.connected && !self.channel_id.is_empty() {
            // Drag-and-drop queues paths in the current channel; it never posts automatically.
            let dropped: Vec<PathBuf> = ctx.input(|input| {
                input.raw.dropped_files.iter()
                    .filter_map(|file| file.path.clone()).take(10).collect()
            });
            if !dropped.is_empty() { self.queue_attachments(false, dropped); }
        }
        let mut cycle_reverse = None;
        if self.connected {
            let (channels, search, dm, reload, escape, drafts, help, back, forward, unread_next, unread_prev) = ctx.input(|i| {
                let ctrl = i.modifiers.ctrl;
                (
                    i.modifiers.matches_exact(egui::Modifiers::CTRL) && i.key_pressed(egui::Key::K),
                    ctrl && i.key_pressed(egui::Key::F),
                    ctrl && i.modifiers.shift && i.key_pressed(egui::Key::D),
                    ctrl && i.key_pressed(egui::Key::R),
                    i.key_pressed(egui::Key::Escape),
                    ctrl && i.key_pressed(egui::Key::J),
                    i.key_pressed(egui::Key::F1),
                    i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft),
                    i.modifiers.alt && i.key_pressed(egui::Key::ArrowRight),
                    i.modifiers.alt && i.modifiers.shift && i.key_pressed(egui::Key::ArrowDown),
                    i.modifiers.alt && i.modifiers.shift && i.key_pressed(egui::Key::ArrowUp),
                )
            });
            if back { self.go_back(); }
            if forward { self.go_forward(); }
            if unread_next { self.jump_unread_channel(false); }
            if unread_prev { self.jump_unread_channel(true); }
            if !self.quick_switch_open && !self.user_settings_open && self.open_post_menu.is_none() {
                use egui::{Key, Modifiers};
                // Consume these before TextEdit and the quick switcher see the same keys.
                let pressed = |mods: Modifiers, key| ctx.input_mut(|i| {
                    let mut pressed = false;
                    i.events.retain(|event| {
                        if let egui::Event::Key { key: actual, pressed: true, repeat, modifiers, .. } = event {
                            if *actual == key && modifiers.matches_exact(mods) {
                                pressed |= !*repeat;
                                return false;
                            }
                        }
                        true
                    });
                    pressed
                });
                if pressed(Modifiers::ALT, Key::ArrowDown) || pressed(Modifiers::CTRL, Key::Tab) {
                    cycle_reverse = Some(false);
                } else if pressed(Modifiers::ALT, Key::ArrowUp)
                    || pressed(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) {
                    cycle_reverse = Some(true);
                }
                let team_keys = Modifiers::CTRL | Modifiers::ALT;
                let team_reverse = if pressed(team_keys, Key::ArrowUp) { Some(true) }
                    else if pressed(team_keys, Key::ArrowDown) { Some(false) } else { None };
                if let Some(reverse) = team_reverse {
                    let current = self.teams.iter().position(|t| t.id == self.team_id);
                    if let Some(index) = adjacent_index(self.teams.len(), current, reverse) {
                        self.select_sidebar_team(self.teams[index].id.clone());
                    }
                }
                if pressed(Modifiers::CTRL | Modifiers::SHIFT, Key::U) {
                    self.unread_only = !self.unread_only;
                }
                if pressed(Modifiers::CTRL | Modifiers::SHIFT, Key::A) { self.open_user_settings(); }
                if pressed(Modifiers::CTRL, Key::Slash) { self.shortcuts_open = !self.shortcuts_open; }
            }
            if drafts { self.draft_browser_open = true; }
            if help { self.shortcuts_open = !self.shortcuts_open; }
            if channels {
                self.quick_switch_open = true;
                self.quick_switch_query.clear();
                self.quick_switch_selected = 0;
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("quick_switch_query")));
            }
            if search {
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("global_search")));
            }
            if dm {
                self.new_dm = true;
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("dm_search")));
            }
            if reload {
                self.command(Command::RefreshChannels);
                if !self.channel_id.is_empty() {
                    self.command(Command::SelectChannel(self.channel_id.clone()));
                }
            }
            if escape {
                if self.quick_switch_open {
                    self.quick_switch_open = false;
                    self.quick_switch_query.clear();
                } else {
                    self.new_dm = false;
                    self.close_search_results();
                    self.switch_thread(String::new());
                    self.thread_posts.clear();
                    self.command(Command::CloseThread);
                }
            }
        }
        let requested_zoom = ctx.input(|i| {
            if !i.modifiers.ctrl { return 0; }
            if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) { 1 }
            else if i.key_pressed(egui::Key::Minus) { -1 }
            else if i.key_pressed(egui::Key::Num0) { 100 }
            else { 0 }
        });
        if requested_zoom != 0 {
            self.zoom_factor = if requested_zoom == 100 { 1.0 }
                else { next_zoom(self.zoom_factor, requested_zoom) };
            ctx.set_zoom_factor(self.zoom_factor);
        }
        self.theme_palette = theme_parity::choose(&self.theme_mode,
            &self.server_theme_preferences, &self.team_id, self.dark);
        self.dark = self.theme_palette.dark;
        let mut visuals = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        visuals.panel_fill = self.theme_palette.surface;
        visuals.window_fill = self.theme_palette.surface;
        visuals.hyperlink_color = self.theme_palette.link;
        visuals.override_text_color = Some(self.theme_palette.text);
        ctx.set_visuals(visuals);
        if self.active_upload.is_some() {
            egui::TopBottomPanel::bottom("notification")
                .frame(egui::Frame::default().inner_margin(egui::Margin::symmetric(8, 4)))
                .show(ctx, |ui| {
                if let Some(upload) = self.active_upload.as_mut() {
                    ui.horizontal(|ui| {
                        let fraction = if upload.total == 0 { 0.0 } else {
                            (upload.bytes as f32 / upload.total as f32).clamp(0.0, 1.0)
                        };
                        ui.add(egui::ProgressBar::new(fraction).show_percentage()
                            .desired_width(150.0));
                        let status = if upload.publishing {
                            "Файлы переданы, публикуем сообщение…".into()
                        } else if upload.cancelling {
                            "Отменяем загрузку…".into()
                        } else {
                            format!("Подготовлено к передаче: {} из {}",
                                attachment_display_size(upload.bytes),
                                attachment_display_size(upload.total))
                        };
                        ui.label(status);
                        if ui.add_enabled(!upload.publishing && !upload.cancelling,
                            egui::Button::new("Отменить загрузку")).clicked() {
                            upload.cancelling = true;
                            upload.cancel.store(true, Ordering::Release);
                        }
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                }
            });
        }
        if self.notice != self.displayed_notice {
            self.displayed_notice = self.notice.clone();
            self.notice_at = Instant::now();
        }
        if !self.notice.is_empty() && self.notice_at.elapsed() < Duration::from_secs(6) {
            let mut dismiss = false;
            egui::Area::new(egui::Id::new("status_toast_v052"))
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-14.0, 50.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::default().fill(self.theme_palette.role(SURFACE))
                        .stroke(egui::Stroke::new(1.0, self.theme_palette.role(BORDER)))
                        .inner_margin(egui::Margin::symmetric(9, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(self.notice.chars().take(180)
                                    .collect::<String>()).size(11.0));
                                if ui.small_button("×").clicked() { dismiss = true; }
                            });
                        });
                });
            ctx.request_repaint_after(Duration::from_millis(300));
            if dismiss { self.notice.clear(); }
        }
        if self.connected {
            self.top_bar(ctx);
            self.sidebar(ctx, cycle_reverse);
            self.right(ctx);
            self.center(ctx);
            self.overlays(ctx);
            self.quick_switch_dialog(ctx);
        } else {
            self.quick_switch_open = false;
            self.login_screen(ctx);
        }
        self.sync_notification_policy();
        self.update_notification_badge();
        self.persist_preferences(false);
        if !self.tray_hidden {
            ctx.request_repaint_after(Duration::from_millis(750));
        }
    }
}

pub fn launch(tray_activation: usize, notification_identity_ready: bool) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 790.0]).with_min_inner_size([850.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native("Mattermost Lite — Rust", options,
        Box::new(move |cc| {
            let report = font_support::install(&cc.egui_ctx);
            let mut app = LiteApp::default();
            app.font_status = report;
            // Optional startup mode for a shortcut or Windows Task Scheduler.
            // Never hide when the system tray cannot be initialized.
            app.tray_activation = tray_activation;
            app.notification_identity_ready = notification_identity_ready;
            app.start_hidden = app.start_in_tray || std::env::args().any(|arg| arg == "--tray");
            cc.egui_ctx.set_zoom_factor(app.zoom_factor);
            Ok(Box::new(app))
        }))
}

#[cfg(test)]
mod tests {
    use super::{initials, is_visible};
    use std::collections::HashMap;
    use crate::model::Channel;

    #[test]
    fn unsupported_pasted_emoji_are_readable_and_code_is_preserved() {
        let text = "Привет 🚀! `🚀`";
        let converted = super::readable_literal_emojis(text, |_| false);
        assert!(converted.starts_with("Привет :rocket:! "));
        assert!(converted.ends_with("`🚀`"));
        let block = "```\n🚀\n```";
        assert_eq!(super::readable_literal_emojis(block, |_| false), block);
        assert_eq!(super::readable_literal_emojis("Русский текст", |_| false),
            "Русский текст");
    }

    #[test]
    fn unsupported_emoji_remain_readable() {
        let original = "Нужно :rocket: :thumbsup:";
        let output = super::render_standard_emoji_shortcodes_with_fallback(
            original, |_| false);
        assert_eq!(output, original);
        let original = "Готово :rocket:";
        let display = super::render_standard_emoji_shortcodes_with_fallback(
            original, |_| true);
        assert!(display.contains('🚀'));
    }

    #[test]
    fn direct_peers_are_unique_and_bounded() {
        let channel = |name: &str| crate::model::Channel {
            id: name.to_owned(), name: name.to_owned(),
            display_name: "".into(), team_id: "".into(), total_msg_count: 0, last_post_at: 0,
            header: "".into(), purpose: "".into(), kind: "D".into()
        };
        let list = vec![channel("me__alice"), channel("alice__me"), channel("me__bob")];
        let ids = super::direct_peer_ids(&list, "me", 1);
        assert_eq!(ids, vec!["alice"]);
        assert!(super::direct_peer_id(&list[0], "me").is_some());
    }

    #[test]
    fn reactions_keep_stable_order_and_selection() {
        let items = vec![
            crate::model::PostReaction { emoji_name: "rocket".into(), user_id: "other".into() },
            crate::model::PostReaction { emoji_name: "heart".into(), user_id: "me".into() },
            crate::model::PostReaction { emoji_name: "rocket".into(), user_id: "me".into() },
        ];
        assert_eq!(super::grouped_reactions(&items, "me"), vec![
            ("heart".into(), 1, true), ("rocket".into(), 2, true)
        ]);
    }
    #[test]
    fn light_and_dark_palettes_have_distinct_backgrounds_and_text_contrast() {
        let dark_bg = super::theme_color(true, super::SURFACE);
        let light_bg = super::theme_color(false, super::SURFACE);
        let light_text = super::theme_color(false, super::WHITE);
        assert_ne!(dark_bg, light_bg);
        assert_eq!(light_bg, eframe::egui::Color32::WHITE);
        assert!(light_text.r() < 100);
        let light_nav = super::theme_color(false, super::NAV);
        assert!(light_nav.r() > 225);
    }

    #[test]
    fn counts_replies_with_russian_pluralization() {
        assert_eq!(super::reply_count_label(1), "1 ответ");
        assert_eq!(super::reply_count_label(2), "2 ответа");
        assert_eq!(super::reply_count_label(5), "5 ответов");
        assert_eq!(super::reply_count_label(21), "21 ответ");
        assert_eq!(super::reply_count_label(12), "12 ответов");
    }

    #[test]
    fn ui_zoom_is_bounded() {
        assert_eq!(super::next_zoom(1.0, 1), 1.1);
        assert_eq!(super::next_zoom(0.8, -1), 0.8);
        assert_eq!(super::next_zoom(1.6, 1), 1.6);
    }

    #[test]
    fn schedule_parser_rejects_invalid_local_date_or_clock() {
        let now = chrono::Local::now().timestamp_millis();
        assert!(super::parse_schedule_local("not-a-date", "12:00", now).is_err());
        assert!(super::parse_schedule_local("2026-13-55", "12:00", now).is_err());
        assert!(super::parse_schedule_local("2026-12-01", "25:99", now).is_err());
    }

    #[test]
    fn schedule_parser_accepts_local_time_in_two_days() {
        let now = chrono::Local::now();
        let day = now.date_naive() + chrono::Days::new(2);
        let date = day.format("%Y-%m-%d").to_string();
        let scheduled = super::parse_schedule_local(&date, "12:00", now.timestamp_millis())
            .expect("local noon in two days should exist");
        assert!(scheduled > now.timestamp_millis() + 60_000);
    }

    #[test]
    fn markdown_formats_unicode_selection_and_can_toggle_off() {
        use eframe::egui::text::{CCursor, CCursorRange};
        let mut draft = String::from("Привет мир");
        let mut range = CCursorRange::two(CCursor::new(0), CCursor::new(6));
        assert!(super::toggle_markdown_selection(&mut draft, &mut range, "**"));
        assert_eq!(draft, "**Привет** мир");
        let [start, end] = range.sorted();
        assert_eq!((start.index, end.index), (2, 8));
        assert!(super::toggle_markdown_selection(&mut draft, &mut range, "**"));
        assert_eq!(draft, "Привет мир");
        let [start, end] = range.sorted();
        assert_eq!((start.index, end.index), (0, 6));
    }
    #[test]
    fn sidebar_alpha_recent_and_manual_render_correct_order() {
        let channels: Vec<Channel> = serde_json::from_value(serde_json::json!([
            {"id":"a","display_name":"Zulu","type":"O","last_post_at":50},
            {"id":"b","display_name":"Alpha","type":"O","last_post_at":200},
            {"id":"c","display_name":"Bravo","type":"O","last_post_at":200}
        ])).unwrap();
        let mut cat: crate::model::SidebarCategory = serde_json::from_value(
            serde_json::json!({"id":"cat","type":"custom",
                "channel_ids":["a","c","b"],"sorting":"manual"})).unwrap();
        let users = HashMap::new();
        assert_eq!(super::sidebar_sort_mode(&cat), "manual");
        assert_eq!(super::sidebar_display_ids(&cat,&channels,&users,"me"),
            ["a","c","b"]);
        cat.sorting = "alpha".into();
        assert_eq!(super::sidebar_display_ids(&cat,&channels,&users,"me"),
            ["b","c","a"]);
        cat.sorting = "recent".into();
        assert_eq!(super::sidebar_display_ids(&cat,&channels,&users,"me"),
            ["c","b","a"]);
        cat.sorting.clear();
        cat.kind = "channels".into();
        assert_eq!(super::sidebar_sort_mode(&cat), "alpha");
        cat.kind = "direct_messages".into();
        assert_eq!(super::sidebar_sort_mode(&cat), "recent");
    }

    #[test]
    fn formatting_inserts_at_caret_with_unicode_and_uses_selection() {
        let mut text = "Начало конец".to_owned();
        let cursor = super::insert_markdown_at_selection(&mut text, 7, 7,
            "**жирный текст**").unwrap();
        assert_eq!(text, "Начало ****конец");
        assert_eq!(cursor, 9..9);
        let mut text = "Привет мир".to_owned();
        let url = super::insert_markdown_at_selection(&mut text, 7, 10,
            "[ссылка](https://)").unwrap();
        assert_eq!(text.chars().skip(url.start).take(url.len()).collect::<String>(), "https://");
        assert_eq!(text, "Привет [мир](https://)");
        let mut text = "🚀первый\nвторой".to_owned();
        let len = text.chars().count();
        super::insert_markdown_at_selection(&mut text, 0, len,
            "\n> цитата").unwrap();
        assert_eq!(text, "> 🚀первый\n> второй");
        let mut text = "А Б".to_owned();
        assert!(super::insert_markdown_at_selection(&mut text, 100, 101, "*x*").is_none());
    }

    #[test]
    fn heading_toggles_and_editor_shortcuts_require_exact_modifiers() {
        use eframe::egui::{Key, Modifiers};
        use super::{editor_binding, EditorShortcut};
        let mut text = "до\n🚀тема\nпункт".to_owned();
        let end = text.chars().count();
        let range = super::insert_markdown_at_selection(&mut text, 3, end, "### ").unwrap();
        assert_eq!(text, "до\n### 🚀тема\n### пункт");
        super::insert_markdown_at_selection(&mut text, range.start, range.end, "### ").unwrap();
        assert_eq!(text, "до\n🚀тема\nпункт");
        assert_eq!(editor_binding(Key::K, Modifiers::CTRL), None);
        assert_eq!(editor_binding(Key::K, Modifiers::CTRL | Modifiers::ALT),
            Some(EditorShortcut::Format("[ссылка](https://)")));
        assert_eq!(editor_binding(Key::P, Modifiers::CTRL | Modifiers::ALT), Some(EditorShortcut::Preview));
        assert_eq!(editor_binding(Key::Num7, Modifiers::SHIFT | Modifiers::ALT),
            Some(EditorShortcut::Format("\n1. пункт списка")));
    }

    #[test]
    fn composer_keeps_send_below_wrapped_controls_in_both_panes() {
        use eframe::egui::{self, pos2, vec2};
        for (width, thread) in [(230.0, true), (320.0, true), (630.0, false)] {
            let ctx = egui::Context::default();
            let mut rects = None;
            for _ in 0..4 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 600.0))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let panel = ui.available_rect_before_wrap();
                        super::composer_dock(ui, thread, |ui| {
                            let editor = ui.text_edit_multiline(&mut String::new()).rect;
                            let tools = ui.horizontal_wrapped(|ui| {
                                for label in ["B", "I", "S", "{}", "1.", "Цитата", "Ссылка",
                                    "Блок кода", "Предпросмотр", "Скриншот", "Эмодзи"] {
                                    let _ = ui.small_button(label);
                                }
                            }).response.rect;
                            let send = super::send_button(ui, true, egui::Color32::GRAY, true).rect;
                            rects = Some((panel, editor, tools, send));
                        });
                    });
                });
            }
            let (panel, editor, tools, send) = rects.unwrap();
            assert!(editor.bottom() <= tools.top() && tools.bottom() <= send.top());
            assert!(panel.contains_rect(send), "{width}: {send:?} outside {panel:?}");
        }
    }

    #[test]
    fn lists_toggle_whole_lines_and_preserve_unicode_selection() {
        let mut text = "до\n  🚀раз\n  два\nпосле".to_owned();
        let before = text.clone();
        let selected = 6..16;
        let formatted = super::insert_markdown_at_selection(&mut text, selected.start, selected.end,
            "\n1. пункт списка").unwrap();
        assert_eq!(text, "до\n  1. 🚀раз\n  2. два\nпосле");
        let restored = super::insert_markdown_at_selection(&mut text, formatted.start, formatted.end,
            "\n1. пункт списка").unwrap();
        assert_eq!(text, before);
        assert_eq!(restored, selected);

        let mut text = "тест\n- один\n- два".to_string();
        super::insert_markdown_at_selection(&mut text, 5, 17, "\n1. пункт списка").unwrap();
        assert_eq!(text, "тест\n1. один\n2. два");
        let mut text = String::new();
        let caret = super::insert_markdown_at_selection(&mut text, 0, 0, "\n1. пункт списка").unwrap();
        assert_eq!((text.as_str(), caret), ("1. ", 3..3));
    }

    #[test]
    fn sidebar_drag_drop_skips_noop_and_handles_before_after() {
        assert_eq!(super::sidebar_drop_index(0, 1, true), None);
        assert_eq!(super::sidebar_drop_index(1, 0, false), None);
        assert_eq!(super::sidebar_drop_index(0, 1, false), Some(1));
        assert_eq!(super::sidebar_drop_index(2, 0, true), Some(0));
        assert_eq!(super::sidebar_drop_index(0, 3, true), Some(2));
        assert_eq!(super::sidebar_drop_index(0, 0, false), None);
    }

    #[test]
    fn markdown_selection_with_empty_range_keeps_draft() {
        use eframe::egui::text::{CCursor, CCursorRange};
        let mut draft = String::from("hello");
        let mut range = CCursorRange::one(CCursor::new(5));
        assert!(!super::toggle_markdown_selection(&mut draft, &mut range, "*"));
        assert_eq!(draft, "hello");
    }

    #[test]
    fn picker_search_uses_aliases_and_searches_across_categories() {
        let thumb = emojis::get("👍").unwrap();
        let flags = Some(emojis::Group::Flags);
        for query in [" :Thumbsup: ", ":+1:", "👍"] {
            assert!(super::picker_emoji_matches(thumb, flags, &super::emoji_search_term(query)));
        }
        assert!(!super::picker_emoji_matches(thumb, flags, ""));
        assert!(!super::picker_emoji_matches(thumb, flags, "rocket"));
    }

    #[test]
    fn picker_emoji_replaces_selection_and_keeps_typing_position() {
        use eframe::egui;
        use egui::text::{CCursor, CCursorRange};
        let ctx = egui::Context::default();
        let id = super::composer_editor_id(true);
        let mut draft = String::from("Я🙂тут!");
        let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(5), CCursor::new(2))));
        state.store(&ctx, id);
        super::format_editor_markdown(&ctx, id, &mut draft, &super::emoji_for_message("rocket"));
        assert_eq!(draft, "Я🙂🚀!");
        super::format_editor_markdown(&ctx, id, &mut draft, &super::emoji_for_message("team_wave"));
        assert_eq!(draft, "Я🙂🚀:team_wave:!");
        let mut channel = String::from("Канал");
        super::format_editor_markdown(&ctx, super::composer_editor_id(false), &mut channel, "🚀");
        assert_eq!(channel, "Канал🚀");
    }

    #[test]
    fn mention_prefix_and_completion_work_with_single_at_sign() {
        assert_eq!(super::active_mention("@"), Some(String::new()));
        assert_eq!(super::active_mention("привет @a"), Some("a".into()));
        assert_eq!(super::active_mention("строка\n@user_name"), Some("user_name".into()));
        assert_eq!(super::active_mention("строка\n@user "), None);
        assert_eq!(super::active_mention("mail@example.org"), None);
        let mut draft = "Привет @a".to_string();
        assert!(super::insert_mention(&mut draft, "alice"));
        assert_eq!(draft, "Привет @alice ");
        assert!(!super::insert_mention(&mut draft, "foo"));
        assert!(!super::insert_mention(&mut draft, "../invalid"));
    }

    #[test]
    fn history_scroll_pagination_triggers_only_for_upward_visible_near_top() {
        assert!(super::should_request_older_history(42.0, 2.0, true, false, false));
        assert!(!super::should_request_older_history(150.0, 2.0, true, false, false));
        assert!(!super::should_request_older_history(42.0, -2.0, true, false, false));
        assert!(!super::should_request_older_history(42.0, 2.0, false, false, false));
        assert!(!super::should_request_older_history(42.0, 2.0, true, true, false));
        assert!(!super::should_request_older_history(42.0, 2.0, true, false, true));
    }

    #[test]
    fn toast_excerpt_truncates_multiline_and_protects_empty_message() {
        assert_eq!(super::toast_excerpt("Привет!\n\tВажный вопрос"),
            "Привет! Важный вопрос");
        assert_eq!(super::toast_excerpt("   "),
            "Новое сообщение (без текста или с вложением)");
        assert!(super::toast_excerpt(&"а".repeat(300)).chars().count() <= 180);
    }

    #[test]
    fn emoji_picker_inserts_into_correct_draft_scope() {
        let channel = super::composer_emoji_target("channel", "");
        assert_eq!(super::picker_target_thread(&channel, "channel", ""), Some(false));
        let reply = super::composer_emoji_target("channel", "root");
        assert_eq!(super::picker_target_thread(&reply, "channel", "root"), Some(true));
        assert_eq!(super::picker_target_thread(&reply, "channel", "other"), None);
        assert_eq!(super::picker_target_thread(&channel, "other", ""), None);
        assert_eq!(super::picker_target_thread("post123", "channel", ""), None);
        assert_eq!(super::emoji_for_message("rocket"), "🚀");
        assert_eq!(super::emoji_for_message("corp_custom"), ":corp_custom:");
    }

    #[test]
    fn diagnostics_include_counts_without_addresses_ids_or_user_data() {
        let report = super::safe_diagnostic_report(
            true, 7, 22, 3, 4, 2, 1, false, true);
        assert!(report.contains(env!("CARGO_PKG_VERSION")));
        assert!(report.contains("Channel count: 7"));
        assert!(report.contains("Image previews cached: 4"));
        assert!(!report.contains("https://"));
        assert!(!report.contains("token="));
        assert!(report.len() < 1000);
    }

    #[test]
    fn notification_rules_respect_account_channel_overrides_and_dnd() {
        assert!(!super::may_notify("none", "all", true, true, false));
        assert!(!super::may_notify("default", "none", true, true, false));
        assert!(!super::may_notify("default", "mention", false, false, false));
        assert!(super::may_notify("default", "mention", true, false, false));
        assert!(super::may_notify("default", "mention", false, true, false));
        assert!(super::may_notify("all", "none", false, false, false));
        assert!(super::may_notify("mention", "none", false, true, false));
        assert!(!super::may_notify("all", "all", true, true, true));
    }

    #[test]
    fn highlights_search_terms_in_plain_message_snippet() {
        let job = super::highlighted_snippet("тест события тест", "тест from:alice");
        assert!(job.sections.len() > 2);
        let safe = super::highlighted_snippet("ok", "from:alice");
        assert_eq!(safe.sections.len(), 1);
    }

    #[test]
    fn does_not_open_unsafe_bookmark_schemes() {
        let mut link = crate::model::ChannelBookmark {
            id: "id".into(), channel_id: String::new(), display_name: "Example".into(),
            link_url: "javascript:alert(1)".into(), file_id: String::new(),
            target_id: String::new(), emoji: String::new(), sort_order: 0,
            delete_at: 0, kind: "link".into()
        };
        assert!(super::safe_bookmark_target(&link, "https://example.com").is_none());
        link.link_url = "https://example.org/path".into();
        assert_eq!(super::safe_bookmark_target(&link, "https://example.com").as_deref(),
            Some("https://example.org/path"));
        link.kind = "board".into();
        link.link_url = "/boards/abc".into();
        assert_eq!(super::safe_bookmark_target(&link, "https://example.com").as_deref(),
            Some("https://example.com/boards/abc"));
        link.link_url = "//evil.example".into();
        assert!(super::safe_bookmark_target(&link, "https://example.com").is_none());
    }

    #[test]
    fn quote_limits_length_and_formats_multiline() {
        assert_eq!(super::quote_message("один\nдва"), "> один\n> два");
        assert!(super::quote_message(&"a".repeat(300)).len() <= 242);
    }

    #[test]
    fn search_filters_accept_only_valid_channel_and_user_tokens() {
        assert_eq!(super::build_search_query("report", Some("alice"), Some("sec-alerts"), true),
            "report from:alice in:sec-alerts has:files");
        assert_eq!(super::build_search_query("a", Some("bad name"), Some("../etc"), false), "a");
        assert_eq!(super::build_search_query("", None, None, false), "");
    }

    #[test]
    fn mention_parsing_respects_word_boundaries() {
        assert_eq!(super::active_mention("Hi @alice"), Some("alice".into()));
        assert_eq!(super::active_mention("Hi @alice "), None);
        assert_eq!(super::active_mention("a@alice"), None);
        assert_eq!(super::active_mention("test @"), Some(String::new()));
    }

    #[test]
    fn shortcode_display_preserves_code_and_unknown_custom_names() {
        assert_eq!(super::render_standard_emoji_shortcodes(
            "Привет :rocket: `лог :rocket:` :my_company_emoji:"),
            "Привет 🚀 `лог :rocket:` :my_company_emoji:");
        assert_eq!(super::emoji_symbol("rocket"), "🚀");
        assert_eq!(super::emoji_symbol("nonexistent_custom"), ":nonexistent_custom:");
    }

    #[test]
    fn dm_sidebar_limits_old_conversations_and_preserves_unread() {
        let now = 1_796_000_000_000i64;
        let make = |id: &str, at: i64| Channel {
            id: id.into(), name: String::new(), display_name: String::new(),
            team_id: String::new(), total_msg_count: 0, last_post_at: at,
            header: String::new(), purpose: String::new(), kind: "D".into()
        };
        let channels = vec![make("recent", now - 1000),
            make("old", now - 70 * 86_400_000)];
        let unread = ["old".to_string()].into_iter().collect();
        let filtered = super::visible_dm_ids(&channels, &std::collections::HashSet::new(), &std::collections::HashSet::new(), &unread, "", 20, now);
        assert_eq!(filtered.len(), 2);
        let hidden = super::visible_dm_ids(&channels, &std::collections::HashSet::new(), &std::collections::HashSet::new(), &std::collections::HashSet::new(), "", 20, now);
        assert_eq!(hidden.len(), 1);
        assert!(hidden.contains("recent"));
    }

    #[test]
    fn category_assigned_dms_ignore_recency_limit() {
        let old = 1_796_000_000_000 - 100 * 86_400_000;
        let make = |id: &str, kind: &str| Channel {
            id: id.into(), name: String::new(), display_name: String::new(),
            team_id: String::new(), total_msg_count: 0, last_post_at: old,
            header: String::new(), purpose: String::new(), kind: kind.into()
        };
        let channels = vec![make("assigned", "D"), make("grouped", "G"),
            make("other", "D")];
        let grouped = ["assigned".to_string(), "grouped".to_string()]
            .into_iter().collect();
        let ids = super::visible_dm_ids(&channels, &Default::default(),
            &grouped, &Default::default(), "", 0, 1_796_000_000_000);
        assert_eq!(ids.len(), 2);
        assert!(ids.contains("assigned"));
        assert!(ids.contains("grouped"));
        assert!(!ids.contains("other"));
    }

    #[test]
    fn grouped_conversations_do_not_consume_recent_slots() {
        let now = 1_796_000_000_000i64;
        let mk = |id: &str| Channel {
            id: id.into(), name: String::new(), display_name: String::new(),
            team_id: String::new(), total_msg_count: 0, last_post_at: now - 1_000,
            header: String::new(), purpose: String::new(), kind: "D".into()
        };
        let channels = vec![mk("assigned1"), mk("assigned2"), mk("recent")];
        let grouped = ["assigned1".into(), "assigned2".into()]
            .into_iter().collect();
        let ids = super::visible_dm_ids(&channels, &Default::default(),
            &grouped, &Default::default(), "", 1, now);
        assert_eq!(ids.len(), 3);
        assert!(ids.contains("recent"));
    }

    #[test]
    fn attachment_context_is_separate_for_channel_and_thread() {
        assert_eq!(super::attachment_context("channel", None), "c:channel");
        assert_eq!(super::attachment_context("channel", Some("")), "c:channel");
        assert_eq!(super::attachment_context("channel", Some("root")), "t:channel:root");
        assert_eq!(super::attachment_display_size(1024), "1.0 КБ");
    }

    #[test]
    fn sidebar_navigation_wraps_and_handles_a_hidden_selection() {
        use super::adjacent_index;
        assert_eq!(adjacent_index(0, None, false), None);
        assert_eq!(adjacent_index(3, None, false), Some(0));
        assert_eq!(adjacent_index(3, None, true), Some(2));
        assert_eq!(adjacent_index(3, Some(2), false), Some(0));
        assert_eq!(adjacent_index(3, Some(0), true), Some(2));
        assert_eq!(adjacent_index(3, Some(2), true), Some(1));
        assert_eq!(adjacent_index(1, Some(0), false), Some(0));
    }

    #[test]
    fn unread_channel_navigation_wraps_and_skips_read_channels() {
        let order = vec!["alpha".to_string(), "bravo".to_string(),
            "charlie".to_string(), "delta".to_string()];
        let unread: std::collections::HashSet<String> =
            ["bravo".to_string(), "delta".to_string()].into_iter().collect();
        assert_eq!(super::next_unread_id(&order, "alpha", &unread, false), Some("bravo".into()));
        assert_eq!(super::next_unread_id(&order, "bravo", &unread, false), Some("delta".into()));
        assert_eq!(super::next_unread_id(&order, "alpha", &unread, true), Some("delta".into()));
        assert_eq!(super::next_unread_id(&order, "delta", &unread, false), Some("bravo".into()));
        assert_eq!(super::next_unread_id(&order, "bravo",
            &["bravo".to_string()].into_iter().collect(), false), None);
    }

    #[test]
    fn channel_history_is_bounded_and_avoids_consecutive_duplicates() {
        let mut history = vec![];
        for i in 0..50 { super::remember_channel(&mut history, &i.to_string()); }
        super::remember_channel(&mut history, "49");
        assert_eq!(history.len(), 32);
        assert_eq!(history.first().unwrap(), "18");
        assert_eq!(history.last().unwrap(), "49");
    }

    #[test]
    fn avatar_uses_first_character_of_actual_display_name() {
        assert_eq!(super::initials("Александр Смирнов"), "А");
        assert_eq!(super::initials("@павел"), "П");
        assert_eq!(super::initials("Sidorov"), "S");
        assert_eq!(super::initials(""), "?");
        assert_eq!(super::initials("!!"), "?");
    }

    #[test]
    fn thread_quote_keeps_previous_text_and_bounds_length() {
        let mut draft = "Previously typed".to_string();
        super::append_quoted_reply(&mut draft, "First\nSecond");
        assert_eq!(draft, "Previously typed\n> First\n> Second\n\n");
        let current = draft.clone();
        super::append_quoted_reply(&mut draft, "   ");
        assert_eq!(draft, current);
        let mut long = String::new();
        super::append_quoted_reply(&mut long, &"x".repeat(10000));
        assert!(long.len() <= 250);
    }

    #[test]
    fn unicode_initials() { assert_eq!(initials("Иван Сидоров"), "И"); }

    #[test]
    fn channel_team_filter() {
        let ch = Channel { id: "c".into(), name: "general".into(),
            display_name: "General".into(), team_id: "a".into(), total_msg_count: 0, last_post_at: 0,
            header: String::new(), purpose: String::new(), kind: "O".into() };
        assert!(!is_visible(&ch, "b", "", false, false, &HashMap::new(), "me"));
        assert!(is_visible(&ch, "a", "gen", false, false, &HashMap::new(), "me"));
    }
}

