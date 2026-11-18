//! Windows notification-area integration. Small fixed-size icon, no extra runtime.
use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Hide,
    OpenLastAlert,
    ToggleNotifications,
    Quit,
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::sync::mpsc::{self, Receiver};
    use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent, MouseButton, MouseButtonState, Icon};
    use tray_icon::menu::{Menu, MenuItem, MenuEvent};

    pub struct SystemTray {
        _icon: TrayIcon,
        rx: Receiver<TrayAction>,
    }

    fn icon_pixels() -> Vec<u8> {
        const W: usize = 32;
        let mut rgba = vec![0u8; W * W * 4];
        for y in 0..W {
            for x in 0..W {
                let idx = 4 * (y * W + x);
                let edge = x < 2 || y < 2 || x >= W - 2 || y >= W - 2;
                let is_m = (6..=25).contains(&y)
                    && ((5..=7).contains(&x) || (24..=26).contains(&x)
                        || (x >= 8 && x <= 15 && (x as i32 - 7 - (y as i32 - 6) / 2).abs() <= 1)
                        || (x >= 16 && x <= 23 && (x as i32 - 24 + (y as i32 - 6) / 2).abs() <= 1));
                let (r,g,b) = if edge { (18, 44, 59) }
                    else if is_m { (97, 217, 237) }
                    else { (31, 76, 99) };
                rgba[idx..idx+4].copy_from_slice(&[r,g,b,255]);
            }
        }
        rgba
    }

    impl SystemTray {
        pub fn new(ctx: egui::Context) -> Result<Self, String> {
            let menu = Menu::new();
            let show = MenuItem::new("Открыть Mattermost Lite", true, None);
            let last = MenuItem::new("Перейти к последнему уведомлению", true, None);
            let toggle = MenuItem::new("Включить / выключить уведомления", true, None);
            let hide = MenuItem::new("Свернуть в трей", true, None);
            let quit = MenuItem::new("Выйти из приложения", true, None);
            menu.append_items(&[&show, &last, &toggle, &hide, &quit])
                .map_err(|e| e.to_string())?;
            let show_id = show.id().clone();
            let last_id = last.id().clone();
            let toggle_id = toggle.id().clone();
            let hide_id = hide.id().clone();
            let quit_id = quit.id().clone();
            let icon = Icon::from_rgba(icon_pixels(), 32, 32)
                .map_err(|e| e.to_string())?;
            // Must be initialized from the egui/eframe UI thread with an active Win32 loop.
            let tray = TrayIconBuilder::new()
                .with_icon(icon)
                .with_tooltip("Mattermost Lite")
                .with_menu(Box::new(menu))
                .build().map_err(|e| e.to_string())?;
            let (tx, rx) = mpsc::sync_channel(32);
            let menu_tx = tx.clone();
            let menu_ctx = ctx.clone();
            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                let action = if event.id == show_id { Some(TrayAction::Show) }
                    else if event.id == last_id { Some(TrayAction::OpenLastAlert) }
                    else if event.id == toggle_id { Some(TrayAction::ToggleNotifications) }
                    else if event.id == hide_id { Some(TrayAction::Hide) }
                    else if event.id == quit_id { Some(TrayAction::Quit) }
                    else { None };
                if let Some(action) = action {
                    if matches!(action, TrayAction::Show | TrayAction::OpenLastAlert) {
                        // Restore directly from the native Windows callback: when
                        // eframe is invisible it may not poll the menu queue.
                        menu_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        menu_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        menu_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    let _ = menu_tx.try_send(action);
                    menu_ctx.request_repaint();
                }
            }));
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if matches!(event,
                    TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
                    | TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up, ..
                    }
                ) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    let _ = tx.try_send(TrayAction::Show);
                    ctx.request_repaint();
                }
            }));
            Ok(Self { _icon: tray, rx })
        }

        pub fn next_action(&self) -> Option<TrayAction> {
            self.rx.try_recv().ok()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn icon_is_an_opaque_bounded_rgba_bitmap() {
            let rgba = icon_pixels();
            assert_eq!(rgba.len(), 32 * 32 * 4);
            assert!(rgba.chunks_exact(4).all(|px| px[3] == 255));
            assert!(rgba.chunks_exact(4).any(|px| px[1] > 200));
        }
    }
}

#[cfg(windows)]
pub use platform::SystemTray;

#[cfg(not(windows))]
pub struct SystemTray;

#[cfg(not(windows))]
impl SystemTray {
    pub fn new(_: egui::Context) -> Result<Self, String> {
        Err("Windows notification area is unavailable on this OS".into())
    }
    pub fn next_action(&self) -> Option<TrayAction> { None }
}