//! Compose-time priority options for Mattermost root posts. No notification
//! timers are run in the client: all delivery is controlled by the server.
use anyhow::{bail, Result};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PriorityLevel {
    #[default]
    Normal,
    Important,
    Urgent,
}

impl PriorityLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Обычное",
            Self::Important => "Важное",
            Self::Urgent => "Срочное",
        }
    }
    fn api_value(self) -> &'static str {
        match self {
            Self::Normal => "",
            Self::Important => "important",
            Self::Urgent => "urgent",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ComposePriority {
    pub level: PriorityLevel,
    pub requested_ack: bool,
    pub persistent_notifications: bool,
}

impl ComposePriority {
    pub fn metadata(self, root_id: Option<&str>) -> Result<Option<Value>> {
        if self.level == PriorityLevel::Normal {
            if self.requested_ack || self.persistent_notifications {
                bail!("Подтверждение и повторные уведомления требуют приоритета");
            }
            return Ok(None);
        }
        // Mattermost priority labels are supported on root posts only.
        if root_id.is_some_and(|id| !id.is_empty()) {
            bail!("Приоритет поддерживается только для новых сообщений, не ответов в треде");
        }
        if self.persistent_notifications {
            if self.level != PriorityLevel::Urgent {
                bail!("Повторные уведомления доступны только для срочных сообщений");
            }
            if !self.requested_ack {
                bail!("Для повторных уведомлений требуется подтверждение ознакомления");
            }
        }
        Ok(Some(json!({"priority": {
            "priority": self.level.api_value(),
            "requested_ack": self.requested_ack,
            "persistent_notifications": self.persistent_notifications
        }})))
    }
}

/// Assemble the same payload for plain and multi-attachment posts.
/// Omit metadata on normal messages for compatibility with older servers.
pub fn create_post_payload(
    channel_id: &str, message: &str, root_id: Option<&str>,
    file_ids: &[String], priority: ComposePriority,
) -> Result<Value> {
    if message.len() > 16 * 1024 {
        bail!("Текст сообщения должен быть не длиннее 16 КиБ");
    }
    let mut body = json!({
        "channel_id": channel_id,
        "message": message,
        "root_id": root_id.unwrap_or("")
    });
    if !file_ids.is_empty() {
        body["file_ids"] = json!(file_ids);
    }
    if let Some(metadata) = priority.metadata(root_id)? {
        body["metadata"] = metadata;
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_post_does_not_send_priority_metadata() {
        let payload = create_post_payload("channel", "hello", None, &[],
            ComposePriority::default()).unwrap();
        assert!(payload.get("metadata").is_none());
        assert_eq!(payload["root_id"], "");
    }

    #[test]
    fn important_acknowledgement_with_files_is_one_post() {
        let options = ComposePriority {
            level: PriorityLevel::Important,
            requested_ack: true,
            persistent_notifications: false,
        };
        let payload = create_post_payload("channel", "Please review", None,
            &["file-id".into()], options).unwrap();
        assert_eq!(payload["file_ids"], json!(["file-id"]));
        assert_eq!(payload["metadata"]["priority"]["priority"], "important");
        assert_eq!(payload["metadata"]["priority"]["requested_ack"], true);
        assert_eq!(payload["metadata"]["priority"]["persistent_notifications"], false);
    }

    #[test]
    fn urgent_persistent_notifications_require_acknowledgement() {
        let mut options = ComposePriority {
            level: PriorityLevel::Urgent,
            requested_ack: false,
            persistent_notifications: true,
        };
        assert!(options.metadata(None).is_err());
        options.requested_ack = true;
        let meta = options.metadata(None).unwrap().unwrap();
        assert_eq!(meta["priority"]["priority"], "urgent");
        assert_eq!(meta["priority"]["persistent_notifications"], true);
    }

    #[test]
    fn prohibit_invalid_priority_combinations_and_thread_replies() {
        let important = ComposePriority {
            level: PriorityLevel::Important,
            requested_ack: true,
            persistent_notifications: true,
        };
        assert!(important.metadata(None).is_err());
        assert!(ComposePriority {
            level: PriorityLevel::Normal,
            requested_ack: true,
            persistent_notifications: false,
        }.metadata(None).is_err());
        assert!(ComposePriority {
            level: PriorityLevel::Urgent,
            requested_ack: true,
            persistent_notifications: false,
        }.metadata(Some("thread-root")).is_err());
        assert!(ComposePriority::default().metadata(Some("thread-root")).is_ok());
    }

    #[test]
    fn overlong_message_is_rejected_before_posting() {
        assert!(create_post_payload("channel", &"x".repeat(16*1024+1),
            None, &[], ComposePriority::default()).is_err());
    }
}
