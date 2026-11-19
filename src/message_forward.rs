//! User-initiated text forwarding between ANY accessible Mattermost channels.
//! The authenticated server rechecks both the source post and destination.
//! Private/DM source text is copied only after explicit user confirmation.
//! Files are never silently copied; mentions cannot generate new notifications.
use crate::model::{Channel, Post};

pub const MAX_FORWARD_COMMENT_BYTES: usize = 4096;
pub const MAX_FORWARDED_POST_BYTES: usize = 16384;

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64
        && value.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Server-read posts from public/private channels and DMs are eligible
/// if they are live, ordinary posts belonging to the claimed source channel.
pub fn forwardable_source(post: &Post, source: &Channel) -> bool {
    matches!(source.kind.as_str(), "O" | "P" | "D" | "G")
        && valid_id(&source.id) && valid_id(&post.id)
        && source.id == post.channel_id
        && post.delete_at == 0 && !post.is_system()
        && !post.message.trim().is_empty()
}

/// Other joined/accessible public/private channels or DMs, even on other
/// teams, are potential destinations. Server write permission remains final.
pub fn forwardable_target(source: &Channel, target: &Channel) -> bool {
    matches!(source.kind.as_str(), "O" | "P" | "D" | "G")
        && matches!(target.kind.as_str(), "O" | "P" | "D" | "G")
        && valid_id(&target.id) && source.id != target.id
}

pub fn needs_privacy_confirmation(source: &Channel) -> bool {
    source.kind != "O"
}

fn sanitized_attribution(author: &str) -> String {
    author.chars().take(75)
        .map(|ch| if ch.is_control() || matches!(ch,
            '*' | '_' | '[' | ']' | '(' | ')' | '#' | '>' | '<' | '\u{60}' | '@') {
            ' '
        } else { ch })
        .collect::<String>().trim().to_owned()
}

/// Copy textual content and preserve Markdown inside a blockquote.
/// Inserting a zero-width space immediately after @ prevents forwarded
/// user and broadcast mentions from causing notifications to recipients.
fn neutralize_mentions(value: &str) -> String {
    value.replace('@', "@\u{200B}")
}

pub fn copied_forward_message(post: &Post, author: &str,
    comment: &str) -> Result<String, &'static str> {
    if !valid_id(&post.id) || post.is_system() || post.delete_at != 0 {
        return Err("Нельзя переслать системное или удалённое сообщение");
    }
    if post.message.trim().is_empty() {
        return Err("В сообщении нет текста. Автоматическая пересылка вложений недоступна");
    }
    if comment.len() > MAX_FORWARD_COMMENT_BYTES {
        return Err("Комментарий слишком длинный (не более 4 КиБ)");
    }
    let name = sanitized_attribution(author);
    let name = if name.is_empty() { "участник".to_owned() } else { name };
    let quote = neutralize_mentions(&post.message).lines()
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>().join("\n");
    let mut outgoing = format!("**Переслано от {name}**\n\n{quote}");
    if !comment.trim().is_empty() {
        outgoing.push_str("\n\n");
        outgoing.push_str(&neutralize_mentions(comment.trim()));
    }
    if outgoing.len() > MAX_FORWARDED_POST_BYTES {
        return Err("Пересылаемый текст слишком длинный для одного сообщения");
    }
    Ok(outgoing)
}

pub fn snippet(message: &str) -> String {
    let preview: String = message.chars().take(240).collect();
    if message.chars().count() > 240 {
        format!("{preview}…")
    } else if preview.trim().is_empty() {
        "Сообщение с вложением".into()
    } else { preview }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(id: &str, team: &str, kind: &str) -> Channel {
        Channel { id: id.into(), name: "chat".into(), display_name: "Chat".into(),
            team_id: team.into(), kind: kind.into(), total_msg_count: 0,
            last_post_at: 0, header: String::new(), purpose: String::new() }
    }
    fn post(id: &str) -> Post {
        serde_json::from_value(serde_json::json!({
            "id":"original1", "channel_id":id,
            "user_id":"someone1","message":"A message", "create_at":123456789
        })).unwrap()
    }
    #[test]
    fn ordinary_posts_from_any_accessible_channel_are_candidates() {
        for kind in ["O","P","D","G"] {
            assert!(forwardable_source(&post("alpha1"),&channel("alpha1","",kind)));
        }
        assert!(!forwardable_source(&post("alpha1"),&channel("other1","","O")));
        let mut deleted=post("alpha1");
        deleted.delete_at=1;
        assert!(!forwardable_source(&deleted,&channel("alpha1","","P")));
        let mut system=post("alpha1");
        system.kind="system_join_channel".into();
        assert!(!forwardable_source(&system,&channel("alpha1","","O")));
    }
    #[test]
    fn target_across_teams_and_dms_requires_distinct_id() {
        let from=channel("alpha1","team1","D");
        for kind in ["O","P","D","G"] {
            assert!(forwardable_target(&from,&channel("beta1","team2",kind)));
        }
        assert!(!forwardable_target(&from,&channel("alpha1","","P")));
        assert!(needs_privacy_confirmation(&from));
        assert!(!needs_privacy_confirmation(&channel("alpha1","team1","O")));
    }
    #[test]
    fn copy_preserves_text_but_disables_repeat_mentions() {
        let mut source=post("dm1");
        source.message="Здравствуйте @all\n**важно** для @user.name".into();
        let forwarded=copied_forward_message(&source,"Alice (@alice)","См. @here").unwrap();
        assert!(forwarded.contains("Переслано от Alice"));
        assert!(forwarded.contains("> **важно**"));
        assert!(forwarded.contains("@\u{200B}all"));
        assert!(forwarded.contains("@\u{200B}user.name"));
        assert!(forwarded.contains("@\u{200B}here"));
        assert!(!forwarded.contains("@all"));
        assert!(!forwarded.contains("@here"));
        assert!(!forwarded.contains("https://"));
    }
    #[test]
    fn rejects_empty_and_too_long_messages() {
        let mut source=post("dm1");
        source.message.clear();
        assert!(copied_forward_message(&source,"User","").is_err());
        source.message="ok".into();
        assert!(copied_forward_message(&source,"User",&"x".repeat(4097)).is_err());
        source.message="x".repeat(16384);
        assert!(copied_forward_message(&source,"User","").is_err());
    }
}
