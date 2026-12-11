//! WebSocket change notifications. REST remains the source of truth and polling is the fallback.
use std::{
    sync::{mpsc::Sender, Arc, atomic::{AtomicBool, Ordering}},
    thread,
    time::{Duration, Instant},
};
use serde_json::{json, Value};
use tungstenite::{connect, Message, Error};
use tungstenite::stream::MaybeTlsStream;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signal {
    ChangedChannel(String),
    Typing { channel_id: String, user_id: String, parent_id: String },
    NewPost { channel_id: String, user_id: String, mentions: Vec<String>,
        direct: bool, post_id: String, root_id: String, message: String },
    RefreshSidebar,
}

fn valid_socket_id(value: &str) -> bool {
    value.len() >= 4 && value.len() <= 128 &&
        value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn signal_from_message(raw: &str) -> Option<Signal> {
    let v: Value = serde_json::from_str(raw).ok()?;
    let event = v.get("event")?.as_str()?;
    match event {
        "posted" => {
            let channel_id = v.pointer("/broadcast/channel_id")
                .and_then(Value::as_str).unwrap_or_default().to_owned();
            let post = v.pointer("/data/post").and_then(Value::as_str)
                .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
            let channel_id = if channel_id.is_empty() {
                post.as_ref().and_then(|p| p.get("channel_id").and_then(Value::as_str))
                    .unwrap_or_default().to_string()
            } else { channel_id };
            if channel_id.is_empty() { return None; }
            if post.as_ref().and_then(|p| p.get("type")).and_then(Value::as_str)
                .is_some_and(|kind| kind.starts_with("system_")) {
                return Some(Signal::ChangedChannel(channel_id));
            }
            let user_id = post.as_ref().and_then(|p| p.get("user_id").and_then(Value::as_str))
                .unwrap_or_default().to_owned();
            // The posted event carries an optional JSON-encoded array of user IDs.
            // Do not inspect message text to guess whether somebody is mentioned.
            let mentions = v.pointer("/data/mentions")
                .and_then(Value::as_str)
                .filter(|raw| raw.len() <= 8192)
                .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok())
                .unwrap_or_default()
                .into_iter().take(100).collect();
            let direct = matches!(
                v.pointer("/data/channel_type").and_then(Value::as_str), Some("D" | "G")
            );
            let post_id = post.as_ref().and_then(|p| p.get("id"))
                .and_then(Value::as_str).unwrap_or_default().to_owned();
            let root_id = post.as_ref().and_then(|p| p.get("root_id"))
                .and_then(Value::as_str).unwrap_or_default().to_owned();
            let message = post.as_ref().and_then(|p| p.get("message"))
                .and_then(Value::as_str).unwrap_or_default()
                .chars().take(2048).collect();
            Some(Signal::NewPost {
                channel_id, user_id, mentions, direct, post_id, root_id, message
            })
        }
        "typing" => {
            let channel_id = v.pointer("/broadcast/channel_id")
                .and_then(Value::as_str).unwrap_or_default();
            let user_id = v.pointer("/data/user_id")
                .and_then(Value::as_str).unwrap_or_default();
            let parent_id = v.pointer("/data/parent_id")
                .and_then(Value::as_str).unwrap_or_default();
            if !valid_socket_id(channel_id) || !valid_socket_id(user_id) ||
                (!parent_id.is_empty() && !valid_socket_id(parent_id)) {
                return None;
            }
            Some(Signal::Typing {
                channel_id: channel_id.to_owned(),
                user_id: user_id.to_owned(),
                parent_id: parent_id.to_owned()
            })
        }
        "post_edited" | "post_deleted" | "reaction_added" |
        "reaction_removed" | "thread_updated" | "post_unread" => {
            let direct = v.pointer("/broadcast/channel_id")
                .and_then(Value::as_str).unwrap_or_default();
            if !direct.is_empty() { return Some(Signal::ChangedChannel(direct.to_string())); }
            // Mattermost sometimes only includes the serialized post in data.post.
            let serialized = v.pointer("/data/post").and_then(Value::as_str)?;
            let post: Value = serde_json::from_str(serialized).ok()?;
            post.get("channel_id").and_then(Value::as_str)
                .map(|id| Signal::ChangedChannel(id.to_string()))
        }
        "channel_created" | "channel_deleted" | "direct_added" |
        "group_added" | "channel_updated" | "channel_member_updated" |
        "user_added" | "user_removed" => Some(Signal::RefreshSidebar),
        _ => None,
    }
}

pub fn start(url: String, token: String, events: Sender<Signal>, stop: Arc<AtomicBool>) {
    thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            if let Ok((mut socket, _)) = connect(url.as_str()) {
                // Prevent read() from holding the thread after logout.
                match socket.get_mut() {
                    MaybeTlsStream::Plain(stream) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                    }
                    MaybeTlsStream::Rustls(stream) => {
                        let _ = stream.sock.set_read_timeout(Some(Duration::from_secs(1)));
                    }
                    _ => {}
                }
                let auth = json!({"seq":1, "action":"authentication_challenge", "data":{"token":token}});
                if socket.send(Message::Text(auth.to_string().into())).is_ok() {
                    let mut last_ping = Instant::now();
                    while !stop.load(Ordering::Relaxed) {
                        if last_ping.elapsed() > Duration::from_secs(30) {
                            if socket.send(Message::Ping(Vec::new().into())).is_err() { break; }
                            last_ping = Instant::now();
                        }
                        match socket.read() {
                            Ok(Message::Text(text)) => {
                                if let Some(event) = signal_from_message(&text) {
                                    if events.send(event).is_err() { break; }
                                }
                            }
                            Ok(Message::Close(_)) => break,
                            Ok(_) => {}
                            Err(Error::Io(err))
                                if err.kind() == std::io::ErrorKind::TimedOut ||
                                   err.kind() == std::io::ErrorKind::WouldBlock => {}
                            Err(_) => break,
                        }
                    }
                }
                let _ = socket.close(None);
            }
            // Reconnect on transient network errors; polling still works if WS is disabled.
            for _ in 0..30 {
                if stop.load(Ordering::Relaxed) { break; }
                thread::sleep(Duration::from_millis(100));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notification_contains_post_context_without_extra_rest_calls() {
        let sample = r#"{"event":"posted","broadcast":{"channel_id":"channel1"},"data":{"post":"{\"id\":\"post123\",\"channel_id\":\"channel1\",\"user_id\":\"alice\",\"message\":\"Привет!\",\"root_id\":\"thread456\"}","channel_type":"D"}}"#;
        assert_eq!(signal_from_message(sample), Some(Signal::NewPost {
            channel_id: "channel1".into(), user_id: "alice".into(), mentions: vec![],
            direct: true, post_id: "post123".into(), root_id: "thread456".into(),
            message: "Привет!".into()
        }));
    }

    #[test]
    fn system_posts_refresh_without_toast() {
        let sample = r#"{"event":"posted","broadcast":{"channel_id":"chan"},"data":{"post":"{\"id\":\"p\",\"user_id\":\"u\",\"type\":\"system_join_channel\"}"}}"#;
        assert_eq!(signal_from_message(sample), Some(Signal::ChangedChannel("chan".into())));
    }

    #[test]
    fn processes_post_notifications() {
        let data = r#"{"event":"posted","broadcast":{"channel_id":"channelA"},"data":{}}"#;
        assert_eq!(signal_from_message(data), Some(Signal::NewPost { channel_id: "channelA".into(), user_id: String::new(), mentions: vec![], direct: false, post_id: String::new(), root_id: String::new(), message: String::new() }));
    }
    #[test]
    fn preserves_post_author() {
        let sample = r#"{"event":"posted","data":{"post":"{\"channel_id\":\"abc\",\"user_id\":\"u1\"}"}}"#;
        assert_eq!(
            signal_from_message(sample),
            Some(Signal::NewPost { channel_id: "abc".into(), user_id: "u1".into(), mentions: vec![], direct: false, post_id: String::new(), root_id: String::new(), message: String::new() })
        );
    }
    #[test]
    fn decodes_mention_ids_and_direct_channel_type() {
        let sample = r#"{"event":"posted","broadcast":{"channel_id":"chan"},"data":{"post":"{\"user_id\":\"sender\"}","mentions":"[\"alice\",\"bob\"]","channel_type":"D"}}"#;
        assert_eq!(signal_from_message(sample), Some(Signal::NewPost {
            channel_id: "chan".into(), user_id: "sender".into(),
            mentions: vec!["alice".into(), "bob".into()], direct: true,
            post_id: String::new(), root_id: String::new(), message: String::new()
        }));
    }
    #[test]
    fn rejects_malformed_mention_payload_without_losing_post() {
        let sample = r#"{"event":"posted","broadcast":{"channel_id":"chan"},"data":{"mentions":"not json"}}"#;
        assert_eq!(signal_from_message(sample), Some(Signal::NewPost {
            channel_id: "chan".into(), user_id: String::new(),
            mentions: vec![], direct: false,
            post_id: String::new(), root_id: String::new(), message: String::new()
        }));
    }

    #[test]
    fn rejects_invalid_json() {
        assert_eq!(signal_from_message("not a json object"), None);
    }
    #[test]
    fn parses_channel_and_thread_typing_events() {
        let message = r#"{"event":"typing","broadcast":{"channel_id":"channel123"},"data":{"user_id":"user123","parent_id":"thread123"}}"#;
        assert_eq!(signal_from_message(message), Some(Signal::Typing {
            channel_id: "channel123".into(), user_id: "user123".into(),
            parent_id: "thread123".into()
        }));
        assert_eq!(signal_from_message(
            r#"{"event":"typing","broadcast":{"channel_id":"chan"},"data":{"user_id":""}}"#),
            None);
    }
    #[test]
    fn refreshes_sidebar_for_new_direct() {
        assert_eq!(signal_from_message(r#"{"event":"direct_added"}"#), Some(Signal::RefreshSidebar));
    }
}
