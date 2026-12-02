//! Native search facets backed by standard Mattermost search operators.
//! Constructed queries only contain validated author/channel/date tokens.
//! Raw free text is passed to the server as typed, preserving quotes and
//! exclusions (the server enforces search permissions and membership).
use chrono::NaiveDate;

#[derive(Clone, Copy, Debug, Default)]
pub struct SearchFacets<'a> {
    pub author: Option<&'a str>,
    pub channel: Option<&'a str>,
    pub after: &'a str,
    pub before: &'a str,
    pub on: &'a str,
    pub files: bool,
}

fn safe_name(raw: &str, prefix: char) -> Option<&str> {
    let raw = raw.trim();
    let name = raw.strip_prefix(prefix).unwrap_or(raw).trim();
    (!name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric()
            || matches!(b, b'_' | b'-' | b'.')))
        .then_some(name)
}

fn safe_date(input: &str) -> Result<Option<NaiveDate>, String> {
    let raw = input.trim();
    if raw.is_empty() { return Ok(None); }
    if raw.len() != 10 || raw.as_bytes().iter().enumerate().any(|(i, b)|
        if i == 4 || i == 7 { *b != b'-' } else { !b.is_ascii_digit() }) {
        return Err("Дата должна иметь формат ГГГГ-ММ-ДД".into());
    }
    let date = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| format!("Недопустимая календарная дата: {raw}"))?;
    Ok(Some(date))
}

/// Show a bounded set of unique attachments in each search result.
pub fn result_attachment_ids(file_ids: &[String]) -> Vec<&str> {
    let mut ids = Vec::new();
    for id in file_ids {
        let id = id.as_str();
        if id.is_empty() || ids.contains(&id) { continue; }
        ids.push(id);
        if ids.len() == 8 { break; }
    }
    ids
}

/// Invalid user-controlled facets fail closed rather than being appended raw
/// (which could inject extra operators into an unrelated author/channel).
/// Manually typed advanced search syntax in text is still supported.
pub fn build_search_query(text: &str, facets: SearchFacets<'_>)
    -> Result<String, String> {
    if text.len() > 4096 {
        return Err("Запрос слишком длинный (максимум 4096 байт)".into());
    }
    let author = facets.author.filter(|a| !a.trim().is_empty())
        .map(|s| safe_name(s, '@').ok_or("Некорректное имя автора"))
        .transpose()?;
    let channel = facets.channel.filter(|a| !a.trim().is_empty())
        .map(|s| safe_name(s, '#').ok_or("Некорректное имя канала"))
        .transpose()?;

    let after = safe_date(facets.after)?;
    let before = safe_date(facets.before)?;
    let on = safe_date(facets.on)?;
    if on.is_some() && (after.is_some() || before.is_some()) {
        return Err("Поиск на конкретную дату нельзя совмещать с периодом".into());
    }
    if let (Some(a), Some(b)) = (after, before) {
        if a >= b {
            return Err("Дата «После» должна быть раньше даты «До»".into());
        }
    }
    let mut terms = Vec::with_capacity(7);
    let raw = text.trim();
    if !raw.is_empty() { terms.push(raw.to_owned()); }
    if let Some(name) = author { terms.push(format!("from:{name}")); }
    if let Some(name) = channel { terms.push(format!("in:{name}")); }
    if let Some(d) = on { terms.push(format!("on:{}", d.format("%Y-%m-%d"))); }
    if let Some(d) = after { terms.push(format!("after:{}", d.format("%Y-%m-%d"))); }
    if let Some(d) = before { terms.push(format!("before:{}", d.format("%Y-%m-%d"))); }
    if facets.files { terms.push("has:files".into()); }
    if terms.is_empty() {
        return Err("Введи текст или выбери хотя бы один фильтр".into());
    }
    Ok(terms.join(" "))
}

/// File search has its own server endpoint; has:files belongs to post search.
/// Accept one literal extension, not an arbitrary additional search operator.
pub fn build_file_search_query(text: &str, facets: SearchFacets<'_>, extension: &str)
    -> Result<String, String> {
    if text.len() > 4096 {
        return Err("Запрос слишком длинный (максимум 4096 байт)".into());
    }
    let ext = extension.trim();
    let ext = ext.strip_prefix('.').unwrap_or(ext);
    if !extension.trim().is_empty()
        && (ext.is_empty() || ext.len() > 16 || !ext.bytes().all(|b| b.is_ascii_alphanumeric())) {
        return Err("Укажи одно расширение файла, например pdf или xlsx".into());
    }
    let raw = if ext.is_empty() { text.to_owned() }
        else { format!("{} ext:{}", text.trim(), ext.to_ascii_lowercase()) };
    build_search_query(&raw, SearchFacets { files: false, ..facets })
}

/// Only a response for the still-visible active search may replace its results.
pub fn accept_response(active_id: u64, response_id: u64, visible: bool) -> bool {
    visible && active_id == response_id
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_or_closed_search_responses_are_discarded() {
        assert!(accept_response(9, 9, true));
        assert!(!accept_response(9, 8, true));
        assert!(!accept_response(9, 9, false));
        assert!(!accept_response(10, 9, true));
    }

    #[test]
    fn search_facets_accept_matching_prefixes_not_other_operators() {
        assert_eq!(build_search_query("report", SearchFacets {
            author: Some(" @john "), channel: Some(" #finance "), ..Default::default()
        }).unwrap(), "report from:john in:finance");
        assert!(build_search_query("report", SearchFacets {
            channel: Some("@john"), ..Default::default()
        }).is_err());
    }

    #[test]
    fn file_search_uses_literal_extension_and_not_has_files() {
        let facets = SearchFacets { files: true, ..Default::default() };
        assert_eq!(build_file_search_query("", facets, ".PDF").unwrap(), "ext:pdf");
        assert_eq!(build_file_search_query("отчёт", SearchFacets {
            channel: Some("finance"), ..facets
        }, "xlsx").unwrap(), "отчёт ext:xlsx in:finance");
        assert!(build_file_search_query("", facets, "").is_err());
        for ext in [".", "pdf from:admin", "pdf/docx", "pdf,zip", "12345678901234567"] {
            assert!(build_file_search_query("report", facets, ext).is_err(), "{ext}");
        }
        assert!(build_file_search_query(&"x".repeat(4097), facets, "pdf").is_err());
    }

    #[test]
    fn search_result_attachments_are_unique_and_bounded() {
        let mut files = vec![String::new(), "first".into(), "first".into()];
        files.extend((0..12).map(|i| format!("file-{i}")));
        let ids = result_attachment_ids(&files);
        assert_eq!(ids.len(), 8);
        assert_eq!(ids[0], "first");
        assert_eq!(ids[7], "file-6");
        assert!(result_attachment_ids(&[]).is_empty());
    }
    #[test]
    fn preserves_exact_phrases_and_combines_supported_filters() {
        let query = build_search_query(
            "\"test release\" -beta",
            SearchFacets {
                author: Some("@john.smith"), channel: Some("town-square"),
                after: "2026-01-01", before: "2026-12-01",
                on: "", files: true,
            }
        ).unwrap();
        assert_eq!(query, "\"test release\" -beta from:john.smith in:town-square after:2026-01-01 before:2026-12-01 has:files");
    }
    #[test]
    fn filter_only_query_works_without_raw_text() {
        assert_eq!(build_search_query("", SearchFacets {
            on: "2026-11-19", ..Default::default()
        }).unwrap(), "on:2026-11-19");
        assert!(build_search_query("", SearchFacets::default()).is_err());
    }
    #[test]
    fn date_input_rejects_invalid_calendars_and_reversed_ranges() {
        for invalid in ["2026-02-29", "2026-11-31", "2026/11/19", "2026-1-9"] {
            assert!(build_search_query("alert", SearchFacets {
                on: invalid, ..Default::default()
            }).is_err(), "{invalid}");
        }
        assert!(build_search_query("alert", SearchFacets {
            after: "2026-11-20", before: "2026-11-19", ..Default::default()
        }).is_err());
        assert!(build_search_query("alert", SearchFacets {
            after: "2026-11-19", on: "2026-11-19", ..Default::default()
        }).is_err());
    }
    #[test]
    fn reject_facet_operator_injection_and_long_search_text() {
        assert!(build_search_query("", SearchFacets {
            author: Some("someone from:admin"), ..Default::default()
        }).is_err());
        assert!(build_search_query("", SearchFacets {
            channel: Some("team/../../secret"), ..Default::default()
        }).is_err());
        assert!(build_search_query(&"x".repeat(4097), SearchFacets::default()).is_err());
        assert_eq!(build_search_query("alert", SearchFacets {
            author: Some("e.sidorov"), ..Default::default()
        }).unwrap(), "alert from:e.sidorov");
    }
}
