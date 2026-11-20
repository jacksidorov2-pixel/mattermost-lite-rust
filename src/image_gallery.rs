//! Bounded, local image gallery for the active channel and open thread.
//! No search over hidden channels and no additional attachment enumeration.
use std::collections::{HashMap, HashSet};
use crate::model::{FileInfo, Post};

pub const MAX_GALLERY_IMAGES: usize = 96;

fn raster_image(info: &FileInfo) -> bool {
    let mime = info.mime_type.to_ascii_lowercase();
    let extension = info.extension.to_ascii_lowercase();
    matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp")
        || matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp")
}

/// Chronological images from the current root timeline and the open thread.
/// Only server-provided, already loaded posts/files are considered.
pub fn visible_images(
    channel_id: &str, thread_root_id: &str,
    posts: &[Post], thread_posts: &[Post],
    infos: &HashMap<String, FileInfo>, selected: &str,
) -> Vec<String> {
    if channel_id.is_empty() { return Vec::new(); }
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    let mut add_post = |post: &Post| {
        if post.channel_id != channel_id || post.delete_at != 0 || post.is_system() {
            return;
        }
        for id in post.file_ids.iter().take(8) {
            // A selected image may outlive its metadata cache entry.
            if !id.is_empty() && (id == selected
                || infos.get(id).is_some_and(raster_image))
                && seen.insert(id.clone()) {
                ids.push(id.clone());
            }
        }
    };
    for post in posts.iter().filter(|p| p.is_channel_root()) {
        add_post(post);
    }
    if !thread_root_id.is_empty() {
        for post in thread_posts.iter().filter(|p|
            p.id == thread_root_id || p.root_id == thread_root_id) {
            add_post(post);
        }
    }
    // Limit the list around the selected image; otherwise prefer recent files.
    if ids.len() > MAX_GALLERY_IMAGES {
        let latest_start = ids.len() - MAX_GALLERY_IMAGES;
        let start = ids.iter().position(|id| id == selected)
            .map(|index| index.saturating_sub(MAX_GALLERY_IMAGES / 2).min(latest_start))
            .unwrap_or(latest_start);
        ids = ids.into_iter().skip(start).take(MAX_GALLERY_IMAGES).collect();
    }
    ids
}

/// Navigation wraps within the already loaded subset, never loading other channels.
pub fn step(ids: &[String], current: &str, direction: i32) -> Option<String> {
    if ids.len() < 2 || direction == 0 { return None; }
    let index = ids.iter().position(|id| id == current)?;
    let next = if direction < 0 {
        (index + ids.len() - 1) % ids.len()
    } else {
        (index + 1) % ids.len()
    };
    Some(ids[next].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(id: &str, channel_id: &str, root_id: &str, files: &[&str]) -> Post {
        serde_json::from_value(serde_json::json!({
            "id":id, "channel_id":channel_id, "user_id":"member",
            "root_id":root_id, "file_ids":files
        })).unwrap()
    }
    fn file(id: &str, extension: &str) -> FileInfo {
        serde_json::from_value(serde_json::json!({
            "id":id, "extension":extension, "mime_type":"application/octet-stream"
        })).unwrap()
    }
    #[test]
    fn gallery_is_scoped_to_current_channel_and_open_thread() {
        let root = post("root", "channel", "", &["a","b"]);
        let other = post("other", "other_channel", "", &["secret"]);
        let reply = post("reply", "channel", "root", &["c"]);
        let unrelated = post("reply2", "channel", "different_root", &["d"]);
        let infos = HashMap::from([
            ("a".into(), file("a","png")), ("b".into(),file("b","pdf")),
            ("c".into(),file("c","gif")), ("d".into(),file("d","png")),
            ("secret".into(),file("secret","png")),
        ]);
        assert_eq!(visible_images("channel", "", &[root.clone(),other.clone()],
            &[reply.clone()], &infos, ""), vec!["a"]);
        assert_eq!(visible_images("channel", "root", &[root,other],
            &[reply,unrelated], &infos, ""), vec!["a","c"]);
    }

    #[test]
    fn gallery_deduplicates_and_excludes_deleted_and_system_posts() {
        let root = post("root","channel","",&["a"]);
        let mut deleted = post("deleted","channel","",&["c"]);
        deleted.delete_at = 1;
        let mut system = post("system","channel","",&["c"]);
        system.kind = "system_join_channel".into();
        let infos = HashMap::from([
            ("a".into(), file("a","webp")),
            ("c".into(), file("c","png")),
        ]);
        assert_eq!(visible_images("channel","root",
            &[root.clone(),deleted,system], &[root], &infos,""), vec!["a"]);
    }

    #[test]
    fn next_previous_wrap_and_selected_image_survives_cache_eviction() {
        let posts: Vec<Post> = (0..130).map(|i|
            post(&format!("post{i}"),"channel","", &[&format!("file{i}")])).collect();
        let infos: HashMap<String, FileInfo> = (0..130).map(|i|
            (format!("file{i}"),file(&format!("file{i}"),"png"))).collect();
        let ids = visible_images("channel","",&posts,&[],&infos,"file3");
        assert_eq!(ids.len(),MAX_GALLERY_IMAGES);
        assert!(ids.contains(&"file3".to_owned()));
        assert_eq!(step(&ids,&ids[0],-1),ids.last().cloned());
        assert_eq!(step(&ids,ids.last().unwrap(),1),Some(ids[0].clone()));
        assert_eq!(step(&ids,"missing",1),None);
        assert_eq!(step(&ids,&ids[0],0),None);
        let remaining = HashMap::new();
        assert_eq!(visible_images("channel","",&posts[..1],&[],
            &remaining,"file0"), vec!["file0"]);
    }
}
