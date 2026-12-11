#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod api;
mod model;
mod worker;
mod realtime;
mod ui;
mod emoji_media;
mod font_support;
mod native_icons;
mod draft_store;
mod session_store;
mod windows_identity;
mod notifications;
mod system_tray;
mod local_preview;
mod ui_preferences;
mod color_emoji;
mod linkify;
mod quick_switch;
mod upload_stream;
mod clipboard_image;
mod inline_rich;
mod message_presentation;
mod composer_keys;
mod code_blocks;
mod message_actions;
mod long_posts;
mod slash_commands;
mod advanced_search;
mod post_reminders;
mod message_forward;
mod ack_state;
mod post_priority;
mod post_people;
mod broadcast_mentions;
mod theme_parity;
mod new_messages;
mod image_gallery;

fn main() -> eframe::Result<()> {
    let instance = match system_tray::Instance::acquire() {
        Ok(Some(instance)) => instance,
        Ok(None) => return Ok(()),
        Err(message) => {
            system_tray::startup_error(&message);
            return Ok(());
        }
    };
    let notification_identity_ready = windows_identity::register().is_ok();
    // Keep the named handles alive until eframe and its tray thread shut down.
    let result = ui::launch(instance.activation_handle(), notification_identity_ready);
    drop(instance);
    result
}
