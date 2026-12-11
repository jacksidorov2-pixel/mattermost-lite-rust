//! Native tray lifecycle. The icon lives on a dedicated Win32 message pump;
//! restoration never depends on a hidden eframe viewport processing a command.
//! eframe 0.31.1 has a known hidden-window redraw defect (upstream #5229).
use eframe::egui;
use std::collections::VecDeque;
use std::sync::Mutex;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Badge { pub unread: u32, pub mentions: u32 }
impl Badge {
    fn packed(self) -> u32 { self.unread.min(999) | (self.mentions.min(999) << 16) }
    fn unpack(value: u32) -> Self {
        Self { unread: value & 0xffff, mentions: value >> 16 }
    }
    fn tooltip(self) -> String {
        if self.unread == 0 && self.mentions == 0 { return "Mattermost Lite".into(); }
        format!("Mattermost Lite · Каналы: {} · Упоминания: {}", self.unread, self.mentions)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Hide,
    OpenLastAlert,
    ToggleNotifications,
    Quit,
}

const QUEUE_LIMIT: usize = 32;

/// Bounded, ordered mailbox. A quit cannot be lost to a saturated queue;
/// double-click Show events can be collapsed without changing the outcome.
#[derive(Default)]
struct TrayMailbox {
    pending: Mutex<VecDeque<TrayAction>>,
}

impl TrayMailbox {
    fn push(&self, action: TrayAction) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if pending.contains(&TrayAction::Quit) {
            return;
        }
        if action == TrayAction::Quit {
            pending.clear();
        } else if action == TrayAction::Show && pending.back() == Some(&action) {
            return;
        } else if pending.len() >= QUEUE_LIMIT {
            pending.pop_front();
        }
        pending.push_back(action);
    }

    fn pop(&self) -> Option<TrayAction> {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{
        ptr::null_mut,
        sync::{
            atomic::{AtomicBool, AtomicU32, Ordering},
            mpsc, Arc,
        },
        thread::{self, JoinHandle},
        time::{Duration, Instant},
    };
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, WAIT_OBJECT_0},
        System::Threading::{
            CreateEventW, CreateMutexW, GetCurrentThreadId, SetEvent, WaitForSingleObject,
        },
        UI::WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, IsIconic, IsWindow, IsWindowVisible, KillTimer,
            MessageBoxW, PostMessageW, PostThreadMessageW, SetForegroundWindow, SetTimer,
            ShowWindow, ShowWindowAsync, TranslateMessage, MB_ICONERROR, MB_OK, MSG, SW_HIDE,
            SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, WM_PAINT, WM_QUIT, WM_TIMER,
        },
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct OwnedHandle(HANDLE);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0); }
        }
    }

    /// The named mutex is scoped to the Windows logon session. The auto-reset
    /// event carries only an activation signal, not command lines or credentials.
    /// Create the event first so a second startup can signal before the UI exists.
    pub struct Instance {
        _mutex: OwnedHandle,
        activation: OwnedHandle,
    }

    impl Instance {
        pub fn acquire() -> Result<Option<Self>, String> {
            Self::acquire_named("Local\\MattermostLite.NativeChat.v1")
        }

        fn acquire_named(base: &str) -> Result<Option<Self>, String> {
            let event_name = wide(&format!("{base}.activate"));
            let mutex_name = wide(&format!("{base}.instance"));
            unsafe {
                let event = CreateEventW(null_mut(), 0, 0, event_name.as_ptr());
                if event.is_null() {
                    return Err("Не удалось создать событие активации Mattermost Lite".into());
                }
                let activation = OwnedHandle(event);
                let mutex = CreateMutexW(null_mut(), 0, mutex_name.as_ptr());
                let already_exists = GetLastError() == ERROR_ALREADY_EXISTS;
                if mutex.is_null() {
                    return Err("Не удалось проверить единственный экземпляр Mattermost Lite".into());
                }
                let mutex = OwnedHandle(mutex);
                if already_exists {
                    if SetEvent(activation.0) == 0 {
                        return Err("Не удалось активировать уже запущенный Mattermost Lite".into());
                    }
                    return Ok(None);
                }
                Ok(Some(Self { _mutex: mutex, activation }))
            }
        }

        pub fn activation_handle(&self) -> usize {
            self.activation.0 as usize
        }
    }

    pub fn startup_error(message: &str) {
        let title = wide("Mattermost Lite");
        let body = wide(message);
        unsafe {
            MessageBoxW(null_mut(), body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }

    pub fn take_activation(handle: usize) -> bool {
        handle != 0 && unsafe { WaitForSingleObject(handle as HANDLE, 0) == WAIT_OBJECT_0 }
    }

    fn hwnd_from_frame(frame: &eframe::Frame) -> Result<usize, String> {
        match frame.window_handle().map_err(|e| e.to_string())?.as_raw() {
            RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get() as usize),
            _ => Err("Не найдено нативное окно Windows".into()),
        }
    }

    fn window_exists(hwnd: usize) -> bool {
        hwnd != 0 && unsafe { IsWindow(hwnd as HWND) != 0 }
    }

    fn window_hidden(hwnd: usize) -> bool {
        window_exists(hwnd) && unsafe { IsWindowVisible(hwnd as HWND) == 0 }
    }

    /// Explicit Win32 wakeup is needed because eframe 0.31.1 can stop requesting
    /// redraw events for an invisible window. The UI pass processes state and
    /// returns before drawing chat panels when it is hidden.
    fn wake(hwnd: usize, ctx: &egui::Context) {
        if window_exists(hwnd) {
            unsafe { PostMessageW(hwnd as HWND, WM_PAINT, 0, 0); }
        }
        ctx.request_repaint();
    }

    fn native_show_async(hwnd: usize, activate: bool) {
        if !window_exists(hwnd) { return; }
        unsafe {
            let handle = hwnd as HWND;
            let command = if !activate { SW_SHOWNOACTIVATE }
                else if IsIconic(handle) != 0 { SW_RESTORE } else { SW_SHOW };
            ShowWindowAsync(handle, command);
            if activate { SetForegroundWindow(handle); }
        }
    }

    fn dispatch(mailbox: &TrayMailbox, hwnd: usize, ctx: &egui::Context, action: TrayAction) {
        mailbox.push(action);
        // Show before waiting for an egui pass. Quit also wakes the hidden
        // viewport (without activation) so the normal app Drop can save data.
        match action {
            TrayAction::Show | TrayAction::OpenLastAlert => native_show_async(hwnd, true),
            TrayAction::Quit if window_hidden(hwnd) => native_show_async(hwnd, false),
            _ => {}
        }
        wake(hwnd, ctx);
    }

    pub struct SystemTray {
        hwnd: usize,
        thread_id: u32,
        thread: Option<JoinHandle<()>>,
        mailbox: Arc<TrayMailbox>,
        healthy: Arc<AtomicBool>,
        stopping: Arc<AtomicBool>,
        badge: Arc<AtomicU32>,
    }

    fn icon_pixels(badge: Badge) -> Vec<u8> {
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
        if badge.unread > 0 || badge.mentions > 0 {
            let color = if badge.mentions > 0 { [224, 61, 64, 255] } else { [247, 185, 71, 255] };
            for y in 0..W { for x in 0..W {
                let dx = x as i32 - 24; let dy = y as i32 - 24;
                if dx * dx + dy * dy <= 36 {
                    let idx = 4 * (y * W + x);
                    rgba[idx..idx+4].copy_from_slice(&color);
                }
            }}
        }
        rgba
    }


    fn make_icon(ctx: egui::Context, hwnd: usize, mailbox: Arc<TrayMailbox>)
        -> Result<TrayIcon, String> {
        let menu = Menu::new();
        let show = MenuItem::new("Открыть Mattermost Lite", true, None);
        let last = MenuItem::new("Перейти к последнему уведомлению", true, None);
        let toggle = MenuItem::new("Включить / выключить уведомления", true, None);
        let hide = MenuItem::new("Свернуть в трей", true, None);
        let quit = MenuItem::new("Выйти из приложения", true, None);
        menu.append_items(&[&show, &last, &toggle, &hide, &quit])
            .map_err(|e| e.to_string())?;
        let ids = [show.id().clone(), last.id().clone(), toggle.id().clone(),
            hide.id().clone(), quit.id().clone()];
        let icon = Icon::from_rgba(icon_pixels(Badge::default()), 32, 32).map_err(|e| e.to_string())?;
        let tray = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("Mattermost Lite")
            .with_menu_on_left_click(false)
            .with_menu(Box::new(menu))
            .build().map_err(|e| e.to_string())?;
        let menu_ctx = ctx.clone();
        let menu_mailbox = Arc::clone(&mailbox);
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = if event.id == ids[0] { Some(TrayAction::Show) }
                else if event.id == ids[1] { Some(TrayAction::OpenLastAlert) }
                else if event.id == ids[2] { Some(TrayAction::ToggleNotifications) }
                else if event.id == ids[3] { Some(TrayAction::Hide) }
                else if event.id == ids[4] { Some(TrayAction::Quit) }
                else { None };
            if let Some(action) = action {
                dispatch(&menu_mailbox, hwnd, &menu_ctx, action);
            }
        }));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if matches!(event,
                TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
                | TrayIconEvent::Click { button: MouseButton::Left,
                    button_state: MouseButtonState::Up, .. }) {
                dispatch(&mailbox, hwnd, &ctx, TrayAction::Show);
            }
        }));
        Ok(tray)
    }

    /// A tray icon in Windows' overflow menu may have no usable rect.
    /// A successful NIM_MODIFY (via set_tooltip) verifies its registration
    /// without requiring it to be pinned to the visible notification area.
    fn registration_ok(icon: &TrayIcon, badge: Badge) -> bool {
        icon.rect().is_some() || icon.set_tooltip(Some(badge.tooltip())).is_ok()
    }

    impl SystemTray {
        pub fn new(ctx: egui::Context, frame: &eframe::Frame, activation: usize)
            -> Result<Self, String> {
            let hwnd = hwnd_from_frame(frame)?;
            let mailbox = Arc::new(TrayMailbox::default());
            let healthy = Arc::new(AtomicBool::new(false));
            let stopping = Arc::new(AtomicBool::new(false));
            let badge = Arc::new(AtomicU32::new(0));
            let thread_badge = Arc::clone(&badge);
            let (started_tx, started_rx) = mpsc::sync_channel(1);
            let thread_mailbox = Arc::clone(&mailbox);
            let thread_healthy = Arc::clone(&healthy);
            let thread_stopping = Arc::clone(&stopping);
            let worker = thread::Builder::new().name("mattermost-tray".into()).spawn(move || {
                let icon = match make_icon(ctx.clone(), hwnd, Arc::clone(&thread_mailbox)) {
                    Ok(icon) => icon,
                    Err(error) => {
                        let _ = started_tx.send(Err(error));
                        return;
                    }
                };
                // tray-icon may return Ok before Explorer accepts the icon.
                // Account for icons in the overflow menu as well as pinned icons.
                thread_healthy.store(registration_ok(&icon, Badge::default()), Ordering::Release);
                let timer = unsafe { SetTimer(null_mut(), 0, 1000, None) };
                if timer == 0 {
                    let _ = started_tx.send(Err("Не удалось запустить Win32-таймер трея".into()));
                    return;
                }
                let thread_id = unsafe { GetCurrentThreadId() };
                if started_tx.send(Ok(thread_id)).is_err()
                    || thread_stopping.load(Ordering::Acquire) {
                    unsafe { KillTimer(null_mut(), timer); }
                    return;
                }
                let mut missing = 0u8;
                let mut applied_badge = Badge::default();
                let mut message: MSG = unsafe { std::mem::zeroed() };
                while !thread_stopping.load(Ordering::Acquire) {
                    let result = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
                    if result <= 0 { break; }
                    if message.hwnd.is_null() && message.message == WM_TIMER
                        && message.wParam == timer {
                        if !window_exists(hwnd) { break; }
                        if take_activation(activation) {
                            dispatch(&thread_mailbox, hwnd, &ctx, TrayAction::Show);
                        }
                        let desired = Badge::unpack(thread_badge.load(Ordering::Acquire));
                        if desired != applied_badge {
                            if let Ok(image) = Icon::from_rgba(icon_pixels(desired), 32, 32) {
                                if icon.set_icon(Some(image)).is_ok() && icon.set_tooltip(Some(desired.tooltip())).is_ok() {
                                    applied_badge = desired;
                                }
                            }
                        }
                        if registration_ok(&icon, applied_badge) { missing = 0; }
                        else { missing = missing.saturating_add(1); }
                        let available = missing < 2;
                        // Never hide while the registration probe is failing.
                        thread_healthy.store(missing == 0, Ordering::Release);
                        if !available && window_hidden(hwnd) {
                            dispatch(&thread_mailbox, hwnd, &ctx, TrayAction::Show);
                        } else if window_hidden(hwnd) {
                            // Poll worker/draft/notification events at most once per second
                            // while hidden, independent of eframe's repaint scheduler.
                            wake(hwnd, &ctx);
                        }
                    } else {
                        unsafe {
                            TranslateMessage(&message);
                            DispatchMessageW(&message);
                        }
                    }
                }
                unsafe { KillTimer(null_mut(), timer); }
                thread_healthy.store(false, Ordering::Release);
                if !thread_stopping.load(Ordering::Acquire) && window_hidden(hwnd) {
                    native_show_async(hwnd, true);
                    wake(hwnd, &ctx);
                }
                drop(icon);
            }).map_err(|e| e.to_string())?;
            match started_rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Ok(thread_id)) => Ok(Self { hwnd, thread_id, thread: Some(worker),
                    mailbox, healthy, stopping, badge }),
                Ok(Err(error)) => { let _ = worker.join(); Err(error) }
                Err(_) => {
                    stopping.store(true, Ordering::Release);
                    Err("Трей Windows не ответил при запуске — окно остаётся доступным".into())
                }
            }
        }

        pub fn is_alive(&self) -> bool {
            self.thread.as_ref().is_some_and(|thread| !thread.is_finished())
        }

        pub fn can_hide(&self) -> bool {
            self.is_alive() && self.healthy.load(Ordering::Acquire) && window_exists(self.hwnd)
        }

        pub fn hide(&self) -> bool {
            if !self.can_hide() { return false; }
            unsafe { ShowWindow(self.hwnd as HWND, SW_HIDE); }
            window_hidden(self.hwnd)
        }

        pub fn restore(&self) {
            if !window_exists(self.hwnd) { return; }
            unsafe {
                let hwnd = self.hwnd as HWND;
                ShowWindow(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
                SetForegroundWindow(hwnd);
            }
        }

        pub fn is_hidden(&self) -> bool { window_hidden(self.hwnd) }

        pub fn set_badge(&self, badge: Badge) {
            self.badge.store(badge.packed(), Ordering::Release);
        }

        pub fn notification_waker(&self, ctx: egui::Context) -> crate::notifications::Wake {
            let hwnd = self.hwnd;
            let stopping = Arc::clone(&self.stopping);
            Arc::new(move || {
                if !stopping.load(Ordering::Acquire) {
                    native_show_async(hwnd, true);
                    wake(hwnd, &ctx);
                }
            })
        }

        pub fn next_action(&self) -> Option<TrayAction> { self.mailbox.pop() }
    }

    impl Drop for SystemTray {
        fn drop(&mut self) {
            self.stopping.store(true, Ordering::Release);
            unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0); }
            if let Some(thread) = self.thread.take() {
                // A native context menu may briefly own its modal loop. Never
                // hang application shutdown waiting indefinitely on the shell.
                let deadline = Instant::now() + Duration::from_millis(500);
                while !thread.is_finished() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(10));
                }
                if thread.is_finished() { let _ = thread.join(); }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn icon_is_an_opaque_bounded_rgba_bitmap() {
            let rgba = icon_pixels(Badge::default());
            assert_eq!(rgba.len(), 32 * 32 * 4);
            assert!(rgba.chunks_exact(4).all(|px| px[3] == 255));
            assert!(rgba.chunks_exact(4).any(|px| px[1] > 200));
        }

        // Exercises real Win32 HWND visibility and an independent message
        // producer; it does not simulate clicks in Explorer or an eframe UI.
        #[test]
        fn native_show_restores_hidden_hwnd_from_another_thread_100_times() {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, PeekMessageW, PM_REMOVE, WS_OVERLAPPEDWINDOW,
            };
            struct TestWindow(HWND);
            impl Drop for TestWindow {
                fn drop(&mut self) {
                    unsafe { DestroyWindow(self.0); }
                }
            }
            let class = wide("STATIC");
            let title = wide("Mattermost Lite tray smoke test");
            let window = TestWindow(unsafe {
                CreateWindowExW(0, class.as_ptr(), title.as_ptr(), WS_OVERLAPPEDWINDOW,
                    0, 0, 120, 80, null_mut(), null_mut(), null_mut(), null_mut())
            });
            assert!(!window.0.is_null(), "Unable to create Win32 smoke-test window");
            let handle = window.0 as usize;
            let (tx, rx) = mpsc::channel::<()>();
            let sender = thread::spawn(move || {
                while rx.recv().is_ok() {
                    native_show_async(handle, false);
                }
            });
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            for _ in 0..100 {
                unsafe { ShowWindow(window.0, SW_HIDE); }
                assert!(window_hidden(handle));
                tx.send(()).unwrap();
                let deadline = Instant::now() + Duration::from_secs(2);
                while window_hidden(handle) && Instant::now() < deadline {
                    unsafe {
                        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                assert!(!window_hidden(handle), "Native asynchronous show did not restore HWND");
            }
            drop(tx);
            sender.join().unwrap();
        }

        #[test]
        fn second_instance_signals_primary_and_releases_kernel_handles() {
            let name = format!("Local\\MattermostLite.test.{}", std::process::id());
            let first = Instance::acquire_named(&name).unwrap().unwrap();
            assert!(!take_activation(first.activation_handle()));
            assert!(Instance::acquire_named(&name).unwrap().is_none());
            assert!(take_activation(first.activation_handle()));
            assert!(!take_activation(first.activation_handle()));
            drop(first);
            assert!(Instance::acquire_named(&name).unwrap().is_some());
        }
    }
}

#[cfg(windows)]
pub use platform::{startup_error, take_activation, Instance, SystemTray};

#[cfg(not(windows))]
pub struct Instance;
#[cfg(not(windows))]
impl Instance {
    pub fn acquire() -> Result<Option<Self>, String> { Ok(Some(Self)) }
    pub fn activation_handle(&self) -> usize { 0 }
}
#[cfg(not(windows))]
pub fn take_activation(_: usize) -> bool { false }
#[cfg(not(windows))]
pub fn startup_error(message: &str) { eprintln!("{message}"); }

#[cfg(not(windows))]
pub struct SystemTray;
#[cfg(not(windows))]
impl SystemTray {
    pub fn new(_: egui::Context, _: &eframe::Frame, _: usize) -> Result<Self, String> {
        Err("Windows notification area is unavailable on this OS".into())
    }
    pub fn is_alive(&self) -> bool { false }
    pub fn can_hide(&self) -> bool { false }
    pub fn hide(&self) -> bool { false }
    pub fn restore(&self) {}
    pub fn is_hidden(&self) -> bool { false }
    pub fn set_badge(&self, _: Badge) {}
    pub fn notification_waker(&self, ctx: egui::Context) -> crate::notifications::Wake {
        std::sync::Arc::new(move || ctx.request_repaint())
    }
    pub fn next_action(&self) -> Option<TrayAction> { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_counts_are_bounded_and_roundtrip() {
        let badge = Badge::unpack(Badge { unread: u32::MAX, mentions: 2 }.packed());
        assert_eq!(badge.unread, 999);
        assert_eq!(badge.mentions, 2);
        assert!(badge.tooltip().contains("999"));
        assert_eq!(Badge::default().tooltip(), "Mattermost Lite");
    }

    #[test]
    fn double_click_does_not_duplicate_show_and_preserves_order() {
        let mailbox = TrayMailbox::default();
        for _ in 0..100 {
            mailbox.push(TrayAction::Hide);
            mailbox.push(TrayAction::Show);
            mailbox.push(TrayAction::Show);
            assert_eq!(mailbox.pop(), Some(TrayAction::Hide));
            assert_eq!(mailbox.pop(), Some(TrayAction::Show));
            assert_eq!(mailbox.pop(), None);
        }
    }

    #[test]
    fn saturated_mailbox_retains_quit_and_rejects_later_actions() {
        let mailbox = TrayMailbox::default();
        for _ in 0..100 { mailbox.push(TrayAction::ToggleNotifications); }
        assert_eq!(mailbox.pending.lock().unwrap().len(), QUEUE_LIMIT);
        mailbox.push(TrayAction::Quit);
        mailbox.push(TrayAction::Show);
        assert_eq!(mailbox.pop(), Some(TrayAction::Quit));
        assert_eq!(mailbox.pop(), None);
    }

    #[test]
    fn menu_actions_are_ordered_and_not_confused_with_visibility() {
        let mailbox = TrayMailbox::default();
        for action in [TrayAction::ToggleNotifications, TrayAction::OpenLastAlert, TrayAction::Hide] {
            mailbox.push(action);
        }
        assert_eq!(mailbox.pop(), Some(TrayAction::ToggleNotifications));
        assert_eq!(mailbox.pop(), Some(TrayAction::OpenLastAlert));
        assert_eq!(mailbox.pop(), Some(TrayAction::Hide));
    }
}
