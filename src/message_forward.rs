//! Explicit forwarding by attributed copy, including optional re-upload of
//! attachments. The server authenticates source access and target write permissions.
//! Unlike upstream's private-conversation restriction, Lite supports cross-chat
//! copying only with explicit user confirmation.
use crate::model::{Channel, Post};

pub const MAX_FORWARD_COMMENT_BYTES: usize = 8192;
pub const MAX_FORWARD_FILES: usize = 5;
pub const MAX_FORWARD_FILE_BYTES: u64 = 200 * 1024 * 1024;

/// Consent is tied to the exact visible source revision and attachment list.
/// Edits or newly added/removed files require reopening the forwarding dialog.
#[derive(Clone, Debug)]
pub struct ForwardSelection {
    pub edit_at: i64,
    pub message: String,
    pub file_ids: Vec<String>,
    pub include_files: bool,
}

impl ForwardSelection {
    pub fn validate(&self, post: &Post) -> Result<(), &'static str> {
        if self.edit_at != post.edit_at || self.message != post.message
            || self.file_ids != post.file_ids {
            return Err("Исходное сообщение изменилось. Открой пересылку заново.");
        }
        if self.include_files {
            if self.file_ids.is_empty() || self.file_ids.len() > MAX_FORWARD_FILES {
                return Err("Для пересылки выбери сообщение с 1–5 вложениями");
            }
            let mut seen = std::collections::HashSet::new();
            if self.file_ids.iter().any(|id| !valid_id(id) || !seen.insert(id.as_str())) {
                return Err("Некорректный список вложений");
            }
        } else if post.message.trim().is_empty() {
            return Err("Сообщение без текста: включи пересылку вложений");
        }
        Ok(())
    }
}

/// A server filename is a multipart label, never a local filesystem path.
pub fn safe_attachment_name(name: &str) -> Result<&str, &'static str> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.len() > 255
        || name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':')) {
        return Err("Некорректное имя вложения");
    }
    Ok(name)
}

pub fn checked_file_total(total: u64, size: i64) -> Result<u64, &'static str> {
    if size < 0 { return Err("Некорректный размер вложения"); }
    let next = total.checked_add(size as u64).ok_or("Превышен размер вложений")?;
    if next > MAX_FORWARD_FILE_BYTES {
        return Err("Общий размер вложений превышает 200 МиБ");
    }
    Ok(next)
}

/// Require exactly one unique new server file ID per original file. Never
/// attach an original ID directly to another post.
pub fn valid_uploaded_ids(original: &[String], uploaded: &[String]) -> bool {
    let mut seen = std::collections::HashSet::new();
    original.len() == uploaded.len() && uploaded.iter().all(|id|
        valid_id(id) && !original.contains(id) && seen.insert(id.as_str()))
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64
        && value.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Only real, non-system posts belonging to the authenticated source channel.
pub fn forwardable_source(post: &Post, source: &Channel) -> bool {
    matches!(source.kind.as_str(), "O" | "P" | "D" | "G")
        && source.id == post.channel_id
        && valid_id(&post.id)
        && post.delete_at == 0
        && !post.is_system()
        && (!post.message.trim().is_empty() || !post.file_ids.is_empty())
}

/// Other ordinary conversation types qualify; caller must also check membership.
/// The server still decides who can post and access source content.
pub fn forwardable_target(source: &Channel, target: &Channel) -> bool {
    matches!(source.kind.as_str(), "O" | "P" | "D" | "G")
        && matches!(target.kind.as_str(), "O" | "P" | "D" | "G")
        && valid_id(&target.id) && source.id != target.id
}

pub fn forwarded_message(base: &str, post_id: &str, comment: &str)
    -> Result<String, &'static str> {
    if !valid_id(post_id) { return Err("Некорректный ID сообщения"); }
    let base = base.trim_end_matches('/');
    let url = reqwest::Url::parse(base).map_err(|_| "Некорректный адрес сервера")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none()
        || !url.username().is_empty() || url.password().is_some()
        || url.query().is_some() || url.fragment().is_some() {
        return Err("Некорректный адрес сервера");
    }
    let comment = comment.trim();
    if comment.len() > MAX_FORWARD_COMMENT_BYTES {
        return Err("Комментарий слишком длинный (максимум 8 КиБ)");
    }
    let permalink = format!("{base}/_redirect/pl/{post_id}");
    let text = if comment.is_empty() {
        permalink
    } else {
        format!("{comment}\n\n{permalink}")
    };
    Ok(text)
}

/// Forward as an attributed quotation. The file-only path needs explicit
/// attachment consent and produces a short attributed caption.
pub fn forwarded_copy(post: &Post, comment: &str, author: Option<&str>)
    -> Result<String, &'static str> {
    forwarded_copy_with_files(post, comment, author, false)
}

pub fn forwarded_copy_with_files(post: &Post, comment: &str, author: Option<&str>,
    include_files: bool) -> Result<String, &'static str> {
    if !valid_id(&post.id) || post.delete_at != 0 || post.is_system()
        || (post.message.trim().is_empty() && (!include_files || post.file_ids.is_empty())) {
        return Err("Сообщение без текста или недоступно для пересылки");
    }
    if post.message.len() > 24 * 1024 {
        return Err("Сообщение слишком длинное для пересылки");
    }
    if comment.len() > MAX_FORWARD_COMMENT_BYTES {
        return Err("Комментарий слишком длинный");
    }
    // Forwarded text is a quotation, not a new notification. Break mention
    // triggers so @channel/@here and user handles are not pinged a second time.
    let quoted = post.message.lines()
        .map(|line| format!("> {}", line.replace('@', "@\u{200B}")))
        .collect::<Vec<_>>().join("\n");
    // Author is read from the authenticated server. Avoid introducing
    // new Markdown syntax or mention notifications through a display name.
    let safe_author = author.unwrap_or_default().chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace() || matches!(c, '.' | '_' | '-'))
        .take(80).collect::<String>();
    let author_line = if safe_author.trim().is_empty() { String::new() }
        else { format!("Автор: {}\n\n", safe_author.trim()) };
    let quoted = if post.message.trim().is_empty() { "Вложения из исходного сообщения".to_owned() } else { quoted };
    let content = format!("**Пересланное сообщение**\n\n{author_line}{quoted}");
    Ok(if comment.trim().is_empty() { content }
        else { format!("{}\n\n{content}", comment.trim()) })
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
    fn post(channel_id: &str) -> Post {
        serde_json::from_value(serde_json::json!({
            "id":"forwardpost1", "channel_id":channel_id,
            "user_id":"member1","message":"A message", "create_at":123456789
        })).unwrap()
    }
    #[test]
    fn attachment_only_forward_requires_explicit_consent() {
        let mut p = post("alpha1");
        p.message.clear();
        p.file_ids = vec!["file1".into()];
        let mut choice = ForwardSelection { edit_at: p.edit_at, message: p.message.clone(),
            file_ids: p.file_ids.clone(), include_files: false };
        assert!(choice.validate(&p).is_err());
        assert!(forwarded_copy(&p, "", None).is_err());
        choice.include_files = true;
        assert!(choice.validate(&p).is_ok());
        assert!(forwarded_copy_with_files(&p, "", Some("Иван"), true).unwrap().contains("Вложения"));
        p.file_ids.push("file2".into());
        assert!(choice.validate(&p).is_err());
    }

    #[test]
    fn consent_rejects_changed_text_and_duplicate_file_ids() {
        let mut p = post("alpha1");
        p.file_ids = vec!["file1".into(), "file1".into()];
        let mut choice = ForwardSelection { edit_at: p.edit_at, message: p.message.clone(),
            file_ids: p.file_ids.clone(), include_files: true };
        assert!(choice.validate(&p).is_err());
        choice.include_files = false;
        assert!(choice.validate(&p).is_ok());
        p.message.push('!');
        assert!(choice.validate(&p).is_err());
    }

    #[test]
    fn rejects_unsafe_filenames_and_oversized_total() {
        assert_eq!(safe_attachment_name("отчёт.xlsx"), Ok("отчёт.xlsx"));
        for bad in ["", ".", "..", "../file", "a\\b", "C:foo", "a\nfile"] {
            assert!(safe_attachment_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(checked_file_total(MAX_FORWARD_FILE_BYTES - 1, 1), Ok(MAX_FORWARD_FILE_BYTES));
        assert!(checked_file_total(MAX_FORWARD_FILE_BYTES, 1).is_err());
        assert!(checked_file_total(0, -1).is_err());
    }

    #[test]
    fn uploaded_ids_must_be_unique_and_new() {
        let originals = vec!["file1".into(), "file2".into()];
        assert!(valid_uploaded_ids(&originals, &["new1".into(), "new2".into()]));
        assert!(!valid_uploaded_ids(&originals, &["new1".into(), "new1".into()]));
        assert!(!valid_uploaded_ids(&originals, &["file1".into(), "new2".into()]));
        assert!(!valid_uploaded_ids(&originals, &["new1".into()]));
    }

    #[test]
    fn only_public_source_posts_can_be_forwarded() {
        let p = post("alpha1");
        assert!(forwardable_source(&p, &channel("alpha1","team1","O")));
        for kind in ["P","D","G"] {
            assert!(forwardable_source(&p,&channel("alpha1","team1",kind)));
        }
        assert!(!forwardable_source(&p,&channel("other1","team1","O")));
        assert!(forwardable_source(&p,&channel("alpha1","","O")));
        let mut deleted = p.clone();
        deleted.delete_at = 1;
        assert!(!forwardable_source(&deleted,&channel("alpha1","team1","O")));
        let mut system = p;
        system.kind = "system_join_channel".into();
        assert!(!forwardable_source(&system,&channel("alpha1","team1","O")));
    }
    #[test]
    fn target_must_be_a_distinct_public_channel_in_same_team() {
        let source = channel("alpha1","team1","O");
        assert!(forwardable_target(&source,&channel("beta1","team1","O")));
        assert!(forwardable_target(&source,&channel("beta1","team2","O")));
        assert!(forwardable_target(&source,&channel("beta1","team1","P")));
        assert!(!forwardable_target(&source,&channel("alpha1","team1","O")));
        assert!(forwardable_target(&channel("alpha1","team1","D"),
            &channel("beta1","team1","O")));
    }
    #[test]
    fn forwards_link_without_copying_original_message_or_attachments() {
        let message = forwarded_message("https://mattermost.example", "forwardpost1",
            "Review this alert").unwrap();
        assert_eq!(message,"Review this alert\n\nhttps://mattermost.example/_redirect/pl/forwardpost1");
        assert!(!message.contains("secret source post"));
        assert_eq!(forwarded_message("https://mattermost.example/","forwardpost1","").unwrap(),
            "https://mattermost.example/_redirect/pl/forwardpost1");
    }
    #[test]
    fn quoted_forward_preserves_original_lines_and_rejects_unsafe_content() {
        let mut p = post("alpha1");
        p.message = "первая\n**вторая**".into();
        assert_eq!(forwarded_copy(&p, "контекст", None).unwrap(),
            "контекст\n\n**Пересланное сообщение**\n\n> первая\n> **вторая**");
        assert!(forwarded_copy(&p, "контекст", Some("Иван **Петров**"))
            .unwrap().contains("Автор: Иван Петров"));
        p.message = "Пингуем @channel и @user".into();
        let copy = forwarded_copy(&p, "", None).unwrap();
        assert!(!copy.contains("@channel"));
        assert!(copy.contains("@\u{200B}channel"));
        assert!(forwarded_copy(&p, &"x".repeat(MAX_FORWARD_COMMENT_BYTES+1), None).is_err());
        p.message.clear();
        assert!(forwarded_copy(&p, "", None).is_err());
    }
    #[test]
    fn rejects_unsafe_ids_urls_and_large_comments() {
        assert!(forwarded_message("https://mattermost.example","../oops","").is_err());
        assert!(forwarded_message("https://user:password@mattermost.example",
            "forwardpost1","").is_err());
        assert!(forwarded_message("file:///private","forwardpost1","").is_err());
        assert!(forwarded_message("https://mattermost.example","forwardpost1",
            &"x".repeat(MAX_FORWARD_COMMENT_BYTES+1)).is_err());
    }
}