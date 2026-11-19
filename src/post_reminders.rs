//! Server-backed one-time reminders for Mattermost messages.
//! No local scheduler, background timer, credentials, or message copies.

/// Mattermost uses Unix milliseconds for target_time.
pub const MAX_REMINDER_DAYS: i64 = 365;
const DAY_MS: i64 = 86_400_000;

pub fn validate_target(now_ms: i64, target_ms: i64) -> Result<(), &'static str> {
    if target_ms <= now_ms.saturating_add(60_000) {
        return Err("Напоминание должно быть позже текущего времени хотя бы на минуту");
    }
    if target_ms > now_ms.saturating_add(MAX_REMINDER_DAYS * DAY_MS) {
        return Err("Напоминание нельзя установить дальше чем на год");
    }
    Ok(())
}

/// Quick presets avoid local clock ambiguities and DST transitions: we send
/// exact future instants in UTC milliseconds, the server delivers a DM.
pub fn preset_target(now_ms: i64, minutes: i64) -> Result<i64, &'static str> {
    let add = minutes.checked_mul(60_000).ok_or("Некорректный интервал")?;
    let target = now_ms.checked_add(add).ok_or("Некорректное время")?;
    validate_target(now_ms, target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_quick_intervals_are_valid_unix_milliseconds() {
        let now = 1_800_000_000_000_i64;
        assert_eq!(preset_target(now, 30).unwrap(), now + 1_800_000);
        assert_eq!(preset_target(now, 60).unwrap(), now + 3_600_000);
        assert_eq!(preset_target(now, 120).unwrap(), now + 7_200_000);
        assert_eq!(preset_target(now, 1440).unwrap(), now + DAY_MS);
    }

    #[test]
    fn refuse_past_too_close_oversized_or_overflowed_times() {
        let now = 1_800_000_000_000_i64;
        for minutes in [-10, 0, 1, 1_000_000] {
            assert!(preset_target(now, minutes).is_err());
        }
        assert!(preset_target(i64::MAX - 20, 120).is_err());
        assert!(validate_target(now, now - 10).is_err());
        assert!(validate_target(i64::MAX - 20, i64::MAX).is_err());
        assert!(validate_target(now, now + MAX_REMINDER_DAYS * DAY_MS + 1).is_err());
    }
}
