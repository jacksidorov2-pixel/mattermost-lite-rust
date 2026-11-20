//! Native "New messages" divider, based on Mattermost channel member
//! last_viewed_at (not local read receipts or wall-clock guesses).
use crate::model::{Channel, ChannelMember, Post};

/// Take the unread cutoff only when the server reports an unread channel.
/// This snapshot survives the view/mark-read REST request.
pub fn on_open(channel: &Channel, member: &ChannelMember) -> Option<i64> {
    if channel.id != member.channel_id
        || member.last_viewed_at <= 0
        || (channel.total_msg_count <= member.msg_count && member.mention_count <= 0) {
        return None;
    }
    Some(member.last_viewed_at)
}

/// Only root user messages appear in the channel timeline. Thread replies
/// and system events cannot become the first "New messages" marker row.
pub fn first_unread_post_id(posts: &[Post], cutoff: i64) -> Option<&str> {
    if cutoff <= 0 { return None; }
    posts.iter().find(|p| p.delete_at == 0 && p.is_channel_root()
        && !p.is_system() && p.create_at > cutoff).map(|p| p.id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn channel() -> Channel {
        Channel { id:"abc".into(), name:"general".into(),display_name:"General".into(),
            team_id:"team".into(),kind:"O".into(),total_msg_count:25,last_post_at:0,
            header:String::new(),purpose:String::new() }
    }
    fn member() -> ChannelMember {
        ChannelMember {channel_id:"abc".into(),user_id:"me".into(),
            msg_count:20,mention_count:2,last_viewed_at:150,
            notify_props:Default::default()}
    }
    fn post(id:&str,at:i64,root:&str,kind:&str)->Post {
        serde_json::from_value(serde_json::json!({
            "id":id,"channel_id":"abc","user_id":"user",
            "create_at":at,"root_id":root,"type":kind,"message":"Hello"
        })).unwrap()
    }
    #[test]
    fn only_unread_channel_with_valid_last_view_is_marked(){
        assert_eq!(on_open(&channel(),&member()),Some(150));
        let mut m=member();m.msg_count=25;m.mention_count=0;
        assert_eq!(on_open(&channel(),&m),None);
        m.last_viewed_at=0;assert_eq!(on_open(&channel(),&m),None);
        m.channel_id="other".into();assert_eq!(on_open(&channel(),&m),None);
    }
    #[test]
    fn only_first_unread_root_user_post_gets_divider(){
        let posts=vec![
            post("old",100,"",""),
            post("reply",153,"root",""),
            post("system",160,"","system_join_channel"),
            post("new",170,"",""),
            post("latest",180,"","")
        ];
        assert_eq!(first_unread_post_id(&posts,150),Some("new"));
        assert_eq!(first_unread_post_id(&posts,300),None);
        assert_eq!(first_unread_post_id(&posts,0),None);
    }
}
