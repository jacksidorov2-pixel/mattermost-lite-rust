#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod api;
mod model;
mod worker;
mod realtime;
mod ui;

fn main() -> eframe::Result<()> { ui::launch() }
