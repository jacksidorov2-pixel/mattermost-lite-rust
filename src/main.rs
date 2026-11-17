#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod api;
mod model;
mod worker;
mod realtime;
mod ui;
mod emoji_media;

fn main() -> eframe::Result<()> { ui::launch() }
