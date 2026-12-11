//! Native WinRT toast service: bounded queue, one worker and retained callbacks.
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const QUEUE_LIMIT: usize = 16;
#[cfg(windows)]
const LIVE_LIMIT: usize = 12;
const RECENT_LIMIT: usize = 128;
const RECENT_TTL: Duration = Duration::from_secs(60);
#[cfg(windows)]
const LIVE_TTL: Duration = Duration::from_secs(15 * 60);

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub channel_id: String,
    pub post_id: String,
    pub root_id: String,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl Target {
    pub fn valid(&self) -> bool {
        valid_id(&self.channel_id) && valid_id(&self.post_id)
            && (self.root_id.is_empty() || (valid_id(&self.root_id) && self.root_id != self.post_id))
    }
}

pub fn already_visible(focused: bool, hidden: bool, current_channel: &str,
    current_thread: &str, target: &Target) -> bool {
    focused && !hidden && current_channel == target.channel_id
        && (target.root_id.is_empty() || current_thread == target.root_id)
}

#[derive(Default)]
pub struct Recent {
    entries: VecDeque<(String, String, Instant)>,
}
impl Recent {
    pub fn allow(&mut self, target: &Target, now: Instant) -> bool {
        self.entries.retain(|entry| now.saturating_duration_since(entry.2) < RECENT_TTL);
        if !target.valid() || self.entries.iter().any(|entry| entry.0 == target.post_id) {
            return false;
        }
        let suppressed = self.entries.iter().any(|entry|
            entry.1 == target.channel_id
                && now.saturating_duration_since(entry.2) < Duration::from_secs(2));
        if self.entries.len() >= RECENT_LIMIT { self.entries.pop_front(); }
        self.entries.push_back((target.post_id.clone(), target.channel_id.clone(), now));
        !suppressed
    }
}

pub fn content(previews: bool, direct_or_mention: bool, channel: &str,
    author: &str, excerpt: &str) -> (String, String) {
    if !previews {
        return ("Mattermost Lite".into(), if direct_or_mention {
            "Новое личное сообщение или упоминание".into()
        } else { "Новое сообщение".into() });
    }
    let title: String = channel.chars().take(65).collect();
    let author: String = author.chars().take(48).collect();
    let excerpt: String = excerpt.chars().take(180).collect();
    (format!("Mattermost Lite · {title}"), format!("{author}: {excerpt}"))
}

fn xml_text(text: &str, limit: usize) -> String {
    let mut out = String::new();
    for ch in text.chars().take(limit) {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn toast_xml(title: &str, body: &str, sound: bool) -> String {
    let audio = if sound { r#"<audio src="ms-winsoundevent:Notification.Default"/>"# }
        else { r#"<audio silent="true"/>"# };
    format!(r#"<toast><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual>{audio}</toast>"#,
        xml_text(title, 100), xml_text(body, 250))
}

struct Request {
    epoch: u64,
    title: String,
    body: String,
    target: Option<Target>,
    test: bool,
    sound: bool,
    wake: Wake,
}

#[derive(Debug)]
pub enum Event {
    Shown { epoch: u64, target: Option<Target>, test: bool },
    Activated { epoch: u64, target: Option<Target> },
    Failed { epoch: u64, test: bool, message: String },
}

pub struct Service {
    tx: SyncSender<Request>,
    rx: Receiver<Event>,
    epoch: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Service {
    pub fn start() -> Self {
        let (tx, requests) = mpsc::sync_channel(QUEUE_LIMIT);
        let (events, rx) = mpsc::sync_channel(32);
        let epoch = Arc::new(AtomicU64::new(1));
        let stop = Arc::new(AtomicBool::new(false));
        let generation = Arc::clone(&epoch);
        let stopping = Arc::clone(&stop);
        let worker = thread::Builder::new().name("mattermost-toast".into())
            .spawn(move || platform::run(requests, events, generation, stopping)).ok();
        Self { tx, rx, epoch, stop, worker }
    }

    pub fn epoch(&self) -> u64 { self.epoch.load(Ordering::Acquire) }
    pub fn reset(&self) { self.epoch.fetch_add(1, Ordering::AcqRel); }

    pub fn send(&self, title: String, body: String, target: Option<Target>,
        test: bool, sound: bool, wake: Wake) -> bool {
        if target.as_ref().is_some_and(|target| !target.valid()) { return false; }
        self.tx.try_send(Request { epoch: self.epoch(), title, body, target, test, sound, wake }).is_ok()
    }
    pub fn next_event(&self) -> Option<Event> { self.rx.try_recv().ok() }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.reset();
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let deadline = Instant::now() + Duration::from_millis(500);
            while !worker.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            if worker.is_finished() { let _ = worker.join(); }
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows::{
        core::{HSTRING, IInspectable},
        Data::Xml::Dom::XmlDocument,
        Foundation::TypedEventHandler,
        UI::Notifications::{NotificationSetting, ToastNotification, ToastNotificationManager},
        Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) { unsafe { RoUninitialize(); } }
    }

    struct Live {
        toast: ToastNotification,
        token: i64,
        tag: HSTRING,
        created: Instant,
    }

    impl Drop for Live {
        fn drop(&mut self) {
            let _ = self.toast.RemoveActivated(self.token);
            if let Ok(history) = ToastNotificationManager::History() {
                let _ = history.RemoveGroupedTagWithId(&self.tag, &HSTRING::from("Lite"),
                    &HSTRING::from(crate::windows_identity::APP_ID));
            }
        }
    }

    fn clear_history() {
        if let Ok(history) = ToastNotificationManager::History() {
            let _ = history.ClearWithId(&HSTRING::from(crate::windows_identity::APP_ID));
        }
    }

    fn show(request: &Request, events: &SyncSender<Event>, epoch: &Arc<AtomicU64>,
        sequence: u64) -> anyhow::Result<Live> {
        let notifier = ToastNotificationManager::CreateToastNotifierWithId(
            &HSTRING::from(crate::windows_identity::APP_ID))?;
        if notifier.Setting()? != NotificationSetting::Enabled {
            anyhow::bail!("Уведомления отключены настройками или политикой Windows");
        }
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(toast_xml(&request.title, &request.body, request.sound)))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        let tag = HSTRING::from(format!("{sequence:016x}"));
        toast.SetTag(&tag)?;
        toast.SetGroup(&HSTRING::from("Lite"))?;
        let callback_tx = events.clone();
        let generation = Arc::clone(epoch);
        let request_epoch = request.epoch;
        let target = request.target.clone();
        let wake = Arc::clone(&request.wake);
        let mut activated = false;
        let handler = TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, _| {
            if !activated && generation.load(Ordering::Acquire) == request_epoch {
                activated = true;
                if callback_tx.try_send(Event::Activated {
                    epoch: request_epoch, target: target.clone(),
                }).is_ok() { wake(); }
            }
            Ok(())
        });
        let token = toast.Activated(&handler)?;
        let live = Live { toast, token, tag, created: Instant::now() };
        if epoch.load(Ordering::Acquire) != request_epoch {
            anyhow::bail!("Сессия уведомления изменилась");
        }
        notifier.Show(&live.toast)?;
        Ok(live)
    }

    pub fn run(requests: Receiver<Request>, events: SyncSender<Event>,
        epoch: Arc<AtomicU64>, stop: Arc<AtomicBool>) {
        let apartment = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let _apartment = apartment.is_ok().then(|| Apartment);
        let mut active_epoch = epoch.load(Ordering::Acquire);
        let mut live: VecDeque<Live> = VecDeque::new();
        let mut sequence = 0u64;
        if apartment.is_ok() { clear_history(); }
        while !stop.load(Ordering::Acquire) {
            let current = epoch.load(Ordering::Acquire);
            if current != active_epoch {
                live.clear();
                if apartment.is_ok() { clear_history(); }
                active_epoch = current;
            }
            while live.front().is_some_and(|item| item.created.elapsed() >= LIVE_TTL) {
                live.pop_front();
            }
            let request = match requests.recv_timeout(Duration::from_millis(250)) {
                Ok(request) => request,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            if request.epoch != epoch.load(Ordering::Acquire) || stop.load(Ordering::Acquire) {
                continue;
            }
            if request.epoch != active_epoch {
                live.clear();
                if apartment.is_ok() { clear_history(); }
                active_epoch = request.epoch;
            }
            if live.len() >= LIVE_LIMIT { live.pop_front(); }
            sequence = sequence.wrapping_add(1);
            let result = if apartment.is_ok() { show(&request, &events, &epoch, sequence) }
                else { Err(anyhow::anyhow!("Не удалось инициализировать WinRT")) };
            let event = match result {
                Ok(item) => {
                    live.push_back(item);
                    Event::Shown { epoch: request.epoch, target: request.target, test: request.test }
                }
                Err(error) => Event::Failed { epoch: request.epoch, test: request.test,
                    message: error.to_string().chars().take(180).collect() },
            };
            let _ = events.try_send(event);
        }
        live.clear();
        if apartment.is_ok() { clear_history(); }
    }

    #[cfg(test)]
    #[test]
    fn native_xml_document_parses_escaped_unicode() {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).unwrap(); }
        let _apartment = Apartment;
        let document = XmlDocument::new().unwrap();
        document.LoadXml(&HSTRING::from(toast_xml("Тест <&>", "Привет 🚀", false))).unwrap();
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;
    pub fn run(requests: Receiver<Request>, events: SyncSender<Event>,
        epoch: Arc<AtomicU64>, stop: Arc<AtomicBool>) {
        while !stop.load(Ordering::Acquire) {
            match requests.recv_timeout(Duration::from_millis(250)) {
                Ok(request) if request.epoch == epoch.load(Ordering::Acquire) => {
                    let _ = events.try_send(Event::Failed { epoch: request.epoch, test: request.test,
                        message: "Нативные уведомления доступны только в Windows".into() });
                }
                Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn target(channel: &str, post: &str, root: &str) -> Target {
        Target { channel_id: channel.into(), post_id: post.into(), root_id: root.into() }
    }

    #[test]
    fn privacy_mode_hides_channel_author_and_body() {
        let (title, body) = content(false, true, "secret-channel", "secret-user", "secret-body");
        assert_eq!(title, "Mattermost Lite");
        assert!(!body.contains("secret"));
        assert!(content(true, false, "channel", "author", "body").1.contains("author: body"));
    }

    #[test]
    fn toast_xml_escapes_markup_and_honors_silent_preference() {
        let xml = toast_xml("<&\"", "a\u{0}b</text>", false);
        assert!(xml.contains("&lt;&amp;&quot;"));
        assert!(xml.contains("a b&lt;/text&gt;"));
        assert!(xml.contains(r#"silent="true""#));
        assert!(toast_xml("a", "b", true).contains("ms-winsoundevent:Notification.Default"));
    }

    #[test]
    fn hidden_or_unfocused_current_channel_can_notify_and_thread_is_exact() {
        let post = target("a", "p", "");
        let reply = target("a", "r", "p");
        assert!(already_visible(true, false, "a", "", &post));
        assert!(!already_visible(true, true, "a", "", &post));
        assert!(!already_visible(false, false, "a", "", &post));
        assert!(!already_visible(true, false, "a", "", &reply));
        assert!(already_visible(true, false, "a", "p", &reply));
    }

    #[test]
    fn rejects_invalid_ids_and_deduplicates_bursts_without_cross_channel_suppression() {
        let mut recent = Recent::default();
        let now = Instant::now();
        assert!(!target("a/b", "x", "").valid());
        assert!(!target("a", "x", "x").valid());
        assert!(recent.allow(&target("a", "p", ""), now));
        assert!(!recent.allow(&target("a", "p", ""), now + Duration::from_secs(3)));
        assert!(!recent.allow(&target("a", "r", ""), now));
        assert!(recent.allow(&target("b", "q", ""), now));
        assert!(recent.allow(&target("a", "s", ""), now + Duration::from_secs(3)));
        for i in 0..200 { recent.allow(&target("b", &format!("z{i}"), ""), now); }
        assert!(recent.entries.len() <= RECENT_LIMIT);
    }
}
