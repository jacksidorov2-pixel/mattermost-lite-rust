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
mod system_tray;

fn main() -> eframe::Result<()> { ui::launch() }
