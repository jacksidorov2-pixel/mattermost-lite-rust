//! Mattermost /command client plumbing, without server administration.
//! Commands are passed to the native Mattermost API, not posted as chat text.
//! All state is in RAM and bounded; never log command arguments or responses.
use serde::Deserialize;

pub const MAX_SLASH_BYTES: usize = 16 * 1024;
const MAX_RESPONSE_BYTES: usize = 8192;
const MAX_SUGGESTIONS: usize = 100;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SlashCommand {
    #[serde(default)]
    pub trigger: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub auto_complete_desc: String,
    #[serde(default)]
    pub auto_complete_hint: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SlashResponse {
    #[serde(default)]
    pub response_type: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub goto_location: String,
    #[serde(default)]
    pub attachments: Vec<serde_json::Value>,
}

fn valid_trigger(trigger: &str) -> bool {
    !trigger.is_empty() && trigger.len() <= 64 &&
        trigger.bytes().all(|b| b.is_ascii_alphanumeric()
            || matches!(b, b'-' | b'_' | b'.'))
}

/// Match only a genuine slash command at the very beginning of a draft.
/// Reject slash-prefixed URLs, empty slash and multiline text. The original
/// command string is preserved verbatim so integrations receive all args.
pub fn is_command(text: &str) -> bool {
    if text.len() > MAX_SLASH_BYTES || text.contains('\n') || text.contains('\r') {
        return false;
    }
    let Some(tail) = text.strip_prefix('/') else { return false; };
    let trigger = tail.split_whitespace().next().unwrap_or_default();
    valid_trigger(trigger)
}

/// The command selector is shown only while typing the first token.
pub fn typed_trigger(text: &str) -> Option<&str> {
    let tail = text.strip_prefix('/')?;
    if tail.contains(char::is_whitespace) || tail.len() > 64 { return None; }
    if !tail.is_empty() && !valid_trigger(tail) { return None; }
    Some(tail)
}

/// Pick a server-advertised command without modifying any following args.
/// No completion is offered for invalid untrusted trigger names.
pub fn complete_first_token(draft: &mut String, trigger: &str) -> bool {
    if !valid_trigger(trigger) || typed_trigger(draft).is_none() { return false; }
    *draft = format!("/{trigger} ");
    true
}

/// Avoid keeping a full potentially large slash response in the chat UI.
pub fn safe_response_text(response: &SlashResponse) -> Option<String> {
    if response.response_type == "in_channel" { return None; }
    if response.text.is_empty() {
        if response.attachments.is_empty() { return None; }
        return Some("Команда вернула интерактивное вложение. Его полноценное отображение в Lite пока не поддерживается; открой сообщение в обычном Mattermost.".into());
    }
    let mut text = String::new();
    for c in response.text.chars() {
        if text.len() + c.len_utf8() > MAX_RESPONSE_BYTES {
            text.push('…');
            break;
        }
        text.push(c);
    }
    Some(text)
}

pub fn bounded_commands(commands: Vec<SlashCommand>) -> Vec<SlashCommand> {
    let mut filtered: Vec<SlashCommand> = commands.into_iter()
        .filter(|c| valid_trigger(&c.trigger))
        .take(MAX_SUGGESTIONS)
        .map(|mut c| {
            c.display_name = c.display_name.chars().take(100).collect();
            c.auto_complete_desc = c.auto_complete_desc.chars().take(150).collect();
            c.auto_complete_hint = c.auto_complete_hint.chars().take(100).collect();
            c
        }).collect();
    filtered.sort_by(|a, b| a.trigger.cmp(&b.trigger));
    filtered.dedup_by(|a, b| a.trigger == b.trigger);
    filtered
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slash_commands_only_are_sent_as_commands() {
        for input in ["/help", "/giphy ✅", "/my-bot arg1 arg2", "/custom.cmd"] {
            assert!(is_command(input), "{input}");
        }
        for input in ["hello /help", "/", "//https://example.com", "/hello\nWorld",
            " /help", "/x;shutdown", "/😀", ""] {
            assert!(!is_command(input), "{input}");
        }
        assert!(!is_command(&format!("/echo {}", "x".repeat(MAX_SLASH_BYTES))));
        assert_eq!(typed_trigger("/"), Some(""));
        assert_eq!(typed_trigger("/hel"), Some("hel"));
        assert_eq!(typed_trigger("/help argument"), None);
    }
    #[test]
    fn completion_preserves_message_when_not_safe() {
        let mut draft = "/he".to_owned();
        assert!(complete_first_token(&mut draft, "help"));
        assert_eq!(draft, "/help ");
        assert!(!complete_first_token(&mut draft, "giphy"));
        assert_eq!(draft, "/help ");
        let mut other = "hello".to_owned();
        assert!(!complete_first_token(&mut other, "help"));
        assert_eq!(other, "hello");
    }
    #[test]
    fn response_text_is_ephemeral_only_and_bounded() {
        let mut response = SlashResponse {
            response_type: "ephemeral".into(),
            text: "👍".repeat(3000),
            ..Default::default()
        };
        let summary = safe_response_text(&response).unwrap();
        assert!(summary.len() <= MAX_RESPONSE_BYTES + "…".len());
        assert!(summary.ends_with('…'));
        response.response_type = "in_channel".into();
        assert!(safe_response_text(&response).is_none());
    }
    #[test]
    fn autocomplete_catalog_rejects_invalid_records() {
        let entries = vec![
            SlashCommand { trigger: "help".into(), ..Default::default() },
            SlashCommand { trigger: "help".into(), ..Default::default() },
            SlashCommand { trigger: "../not-safe".into(), ..Default::default() },
            SlashCommand { trigger: "status".into(), ..Default::default() }
        ];
        let filtered = bounded_commands(entries);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].trigger, "help");
        assert_eq!(filtered[1].trigger, "status");
    }
}
