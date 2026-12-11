//! Small local UI-only preferences. Never stores tokens, passwords, server
//! addresses, user IDs, post bodies or attachment paths.
use std::{fs, io::{self, Read}, path::PathBuf};
use serde::{Deserialize, Serialize};

const MAX_SETTINGS_BYTES: u64 = 4096;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UiPreferences {
    pub dark: bool,
    /// server / classic / official Mattermost color preset.
    pub theme_mode: String,
    pub dm_limit: usize,
    pub notifications_enabled: bool,
    pub notifications_show_previews: bool,
    pub notifications_sound: bool,
    pub notifications_badge: bool,
    pub close_to_tray: bool,
    pub start_in_tray: bool,
    pub send_typing_enabled: bool,
    pub zoom_factor: f32,
    pub compact_messages: bool,
    /// Hide verbose per-post buttons until hover; menus remain visible.
    pub compact_post_actions: bool,
    pub one_click_reactions: bool,
    /// Fold unusually long message bodies until explicitly expanded.
    pub collapse_long_messages: bool,
    /// Enter sends by default; Shift+Enter inserts newline.
    pub enter_to_send: bool,
    /// True after migration from the old default-off policy.
    pub enter_behavior_v052: bool,
    pub show_image_previews: bool,
    pub show_system_messages: bool,
    pub show_avatars: bool,
    pub clock_24h: bool,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            dark: true,
            theme_mode: "server".into(),
            dm_limit: 20,
            notifications_enabled: true,
            notifications_show_previews: false,
            notifications_sound: true,
            notifications_badge: true,
            close_to_tray: true,
            start_in_tray: false,
            send_typing_enabled: true,
            zoom_factor: 1.15,
            compact_messages: false,
            compact_post_actions: true,
            one_click_reactions: true,
            collapse_long_messages: true,
            enter_to_send: true,
            enter_behavior_v052: true,
            show_image_previews: true,
            show_system_messages: true,
            show_avatars: true,
            clock_24h: true,
        }
    }
}

impl UiPreferences {
    pub fn normalized(mut self) -> Self {
        if !matches!(self.theme_mode.as_str(),
            "server" | "classic" | "denim" | "sapphire" | "quartz" | "indigo" | "onyx") {
            self.theme_mode = "server".into();
        }
        if !matches!(self.dm_limit, 10 | 20 | 40 | 100) { self.dm_limit = 20; }
        if !self.zoom_factor.is_finite() {
            self.zoom_factor = 1.15;
        } else {
            self.zoom_factor = self.zoom_factor.clamp(0.8, 1.6);
        }
        self
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_SETTINGS_BYTES as usize { return None; }
        let raw: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let mut prefs: Self = serde_json::from_value(raw.clone()).ok()?;
        if raw.get("enter_behavior_v052") != Some(&serde_json::Value::Bool(true)) {
            // Old versions saved false as the default on every startup.
            prefs.enter_to_send = true;
            prefs.compact_post_actions = true;
            prefs.enter_behavior_v052 = true;
        }
        Some(prefs.normalized())
    }
}

fn preferences_path() -> Option<PathBuf> {
    let directory = std::env::var_os("APPDATA").map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(".config")))?;
    Some(directory.join("MattermostLite").join("preferences.json"))
}

pub fn load() -> UiPreferences {
    let Some(path) = preferences_path() else { return UiPreferences::default(); };
    let Ok(file) = fs::File::open(path) else { return UiPreferences::default(); };
    // Bound bytes even when content_length/metadata is stale or the file
    // changes concurrently; a corrupt file never prevents application login.
    let mut bytes = Vec::new();
    if file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes).is_err() {
        return UiPreferences::default();
    }
    UiPreferences::from_bytes(&bytes).unwrap_or_default()
}

pub fn save(preferences: &UiPreferences) -> io::Result<()> {
    let path = preferences_path().ok_or_else(||
        io::Error::new(io::ErrorKind::NotFound, "No per-user configuration directory"))?;
    let parent = path.parent().ok_or_else(||
        io::Error::new(io::ErrorKind::InvalidInput, "Invalid preferences path"))?;
    fs::create_dir_all(parent)?;
    let bytes = serde_json::to_vec(&preferences.clone().normalized())
        .map_err(io::Error::other)?;
    // Same-directory rename minimizes partial writes after power loss.
    // Nothing sensitive is written, and the file remains bounded in size.
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, bytes)?;
    if let Err(err) = fs::rename(&temp, &path) {
        // Some Windows filesystem/AV combinations deny replace-existing.
        if path.exists() {
            fs::remove_file(&path)?;
            fs::rename(&temp, &path)?;
        } else {
            let _ = fs::remove_file(&temp);
            return Err(err);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_older_partial_settings_are_supported() {
        let prefs = UiPreferences::from_bytes(br#"{"dark":false,"dm_limit":40}"#).unwrap();
        assert!(!prefs.dark);
        assert_eq!(prefs.dm_limit, 40);
        assert!(prefs.notifications_enabled);
        assert_eq!(prefs.theme_mode, "server");
        assert!(!prefs.notifications_show_previews);
        assert!(prefs.notifications_sound);
        assert!(prefs.notifications_badge);
        assert_eq!(prefs.zoom_factor, 1.15);
        assert!(!prefs.compact_messages);
        assert!(prefs.compact_post_actions);
        assert!(prefs.collapse_long_messages);
        assert!(prefs.enter_to_send);
        assert!(prefs.show_image_previews);
        assert!(prefs.show_system_messages);
        assert!(prefs.show_avatars);
        assert!(prefs.clock_24h);
    }

    #[test]
    fn persisted_display_flags_round_trip_and_older_files_have_defaults() {
        let prefs = UiPreferences {
            compact_messages: true, compact_post_actions: false,
            collapse_long_messages: false,
            enter_to_send: true, show_image_previews: false,
            show_system_messages: false, show_avatars: false,
            clock_24h: false, ..UiPreferences::default()
        };
        let text = serde_json::to_vec(&prefs).unwrap();
        assert_eq!(UiPreferences::from_bytes(&text), Some(prefs));
        assert!(UiPreferences::from_bytes(b"{}").unwrap().show_image_previews);
        assert!(UiPreferences::from_bytes(b"{}").unwrap().compact_post_actions);
        assert!(UiPreferences::from_bytes(b"{}").unwrap().collapse_long_messages);
        assert!(UiPreferences::from_bytes(b"{}").unwrap().enter_to_send);
    }

    #[test]
    fn old_default_is_migrated_but_new_explicit_opt_out_is_respected() {
        let old = UiPreferences::from_bytes(br#"{"enter_to_send":false,"compact_post_actions":false}"#).unwrap();
        assert!(old.enter_to_send);
        assert!(old.compact_post_actions);
        let new = UiPreferences::from_bytes(br#"{"enter_behavior_v052":true,"enter_to_send":false}"#).unwrap();
        assert!(!new.enter_to_send);
    }

    #[test]
    fn notification_privacy_and_sound_flags_roundtrip() {
        let old = UiPreferences::from_bytes(br#"{"notifications_show_previews":true}"#).unwrap();
        assert!(old.notifications_show_previews);
        let prefs = UiPreferences { notifications_sound: false, notifications_badge: false,
            ..UiPreferences::default() };
        assert_eq!(UiPreferences::from_bytes(&serde_json::to_vec(&prefs).unwrap()), Some(prefs));
    }

    #[test]
    fn tray_start_preference_round_trips_and_defaults_to_visible() {
        let old = UiPreferences::from_bytes(b"{}").unwrap();
        assert!(!old.start_in_tray);
        let prefs = UiPreferences { start_in_tray: true, close_to_tray: false,
            ..UiPreferences::default() };
        assert_eq!(UiPreferences::from_bytes(&serde_json::to_vec(&prefs).unwrap()), Some(prefs));
    }

    #[test]
    fn theme_mode_preferences_roundtrip_and_validation() {
        let pref = UiPreferences { theme_mode: "indigo".into(), ..UiPreferences::default() };
        let data = serde_json::to_vec(&pref).unwrap();
        assert_eq!(UiPreferences::from_bytes(&data).unwrap().theme_mode, "indigo");
        let invalid = UiPreferences::from_bytes(br#"{"theme_mode":"arbitrary"}"#).unwrap();
        assert_eq!(invalid.theme_mode, "server");
    }
    #[test]
    fn malicious_or_corrupt_preference_values_are_rejected_or_bounded() {
        let prefs = UiPreferences::from_bytes(br#"{"dm_limit":999999,"zoom_factor":100.0}"#).unwrap();
        assert_eq!(prefs.dm_limit, 20);
        assert_eq!(prefs.zoom_factor, 1.6);
        assert!(UiPreferences::from_bytes(b"corrupt json").is_none());
        assert!(UiPreferences::from_bytes(&vec![b'x'; MAX_SETTINGS_BYTES as usize + 1]).is_none());
    }

    #[test]
    fn serialized_preference_keys_never_include_account_data() {
        let bytes = serde_json::to_string(&UiPreferences::default()).unwrap();
        assert!(!bytes.contains("token"));
        assert!(!bytes.contains("password"));
        assert!(!bytes.contains(r#""server":"#));
        assert!(!bytes.contains(r#""message":"#));
        assert!(!bytes.contains(r#""content":"#));
        assert!(!bytes.contains("user_id"));
        let restored = UiPreferences::from_bytes(bytes.as_bytes()).unwrap();
        assert_eq!(restored, UiPreferences::default());
    }
}
