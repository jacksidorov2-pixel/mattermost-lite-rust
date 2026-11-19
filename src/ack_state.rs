//! Apply a server-confirmed acknowledgment to already loaded post metadata.
//! This is only called after a successful HTTP result. It never initiates
//! notifications, stores message content, or alters another user's status.
use crate::model::{Post, PostAcknowledgement};

pub fn apply_ack(post: &mut Post, post_id: &str, user_id: &str,
    acknowledged: bool, acknowledged_at: i64) {
    if post.id != post_id || user_id.is_empty() { return; }
    let Some(priority) = post.metadata.priority.as_mut()
        .filter(|p| p.requested_ack) else { return; };
    priority.acknowledgements.retain(|a| a.user_id != user_id);
    if acknowledged {
        priority.acknowledgements.push(PostAcknowledgement {
            post_id: post_id.into(), user_id: user_id.into(),
            acknowledged_at,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn post(id: &str, requested: bool) -> Post {
        serde_json::from_value(serde_json::json!({
            "id":id,"user_id":"other","message":"Review",
            "metadata":{"priority":{"priority":"important",
                "requested_ack":requested,
                "acknowledgements":[{"user_id":"someone_else","post_id":id,
                    "acknowledged_at":100}]}}
        })).unwrap()
    }

    #[test]
    fn ack_and_unack_are_idempotent_and_preserve_others() {
        let mut p=post("post1",true);
        apply_ack(&mut p,"post1","me",true,500);
        apply_ack(&mut p,"post1","me",true,501);
        let priority=p.metadata.priority.as_ref().unwrap();
        assert_eq!(priority.acknowledgements.len(),2);
        assert!(priority.acknowledgements.iter()
            .any(|a|a.user_id=="me" && a.acknowledged_at==501));
        assert!(priority.acknowledgements.iter()
            .any(|a|a.user_id=="someone_else"));
        apply_ack(&mut p,"post1","me",false,502);
        let priority=p.metadata.priority.as_ref().unwrap();
        assert_eq!(priority.acknowledgements.len(),1);
        assert_eq!(priority.acknowledgements[0].user_id,"someone_else");
    }

    #[test]
    fn refuses_unrelated_posts_missing_users_or_no_ack_request() {
        let mut p=post("post1",true);
        apply_ack(&mut p,"post2","me",true,200);
        apply_ack(&mut p,"post1","",true,200);
        assert_eq!(p.metadata.priority.as_ref().unwrap()
            .acknowledgements.len(),1);
        let mut without_request=post("post1",false);
        apply_ack(&mut without_request,"post1","me",true,300);
        assert_eq!(without_request.metadata.priority.as_ref().unwrap()
            .acknowledgements.len(),1);
    }
}