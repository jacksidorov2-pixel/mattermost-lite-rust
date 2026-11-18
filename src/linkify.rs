//! Linkify ordinary Mattermost post URLs without altering code or unsafe schemes.
//! The Markdown renderer already handles [caption](url) links, but plain
//! HTTPS URLs are not CommonMark links unless wrapped in angle brackets.
use reqwest::Url;

fn safe_http_url(candidate: &str) -> bool {
    let Ok(url) = Url::parse(candidate) else { return false };
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
        && url.username().is_empty() && url.password().is_none()
}

fn autolink_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 16);
    let mut rest = line;
    let mut code_span = false;
    while !rest.is_empty() {
        let ch = rest.chars().next().unwrap();
        if ch == '`' {
            code_span = !code_span;
            out.push(ch);
            rest = &rest[1..];
            continue;
        }
        let link = !code_span
            && (rest.starts_with("https://") || rest.starts_with("http://"));
        let boundary = out.chars().last().is_none_or(|prev| {
            prev.is_whitespace() || matches!(prev, '(' | '[' | '{' | '<' | '"' | '\'')
        });
        if link && boundary {
            let candidate_end = rest.find(|c: char| c.is_whitespace()
                || matches!(c, '<' | '>' | '`' | '"'))
                .unwrap_or(rest.len());
            let candidate = &rest[..candidate_end];
            let trimmed = candidate.trim_end_matches(|c: char|
                matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ')' | ']' | '}'));
            if safe_http_url(trimmed) && out.chars().last() != Some('<') {
                out.push('<');
                out.push_str(trimmed);
                out.push('>');
                rest = &rest[trimmed.len()..];
                continue;
            }
        }
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

/// Convert plain HTTP(S) URLs into Markdown/CommonMark autolinks; keep fenced
/// and inline code untouched, and preserve existing angle-bracket links.
pub fn autolink_plain_urls(input: &str) -> String {
    let mut fenced = false;
    let mut out = String::with_capacity(input.len());
    for line in input.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            out.push_str(line);
            continue;
        }
        if fenced { out.push_str(line); }
        else { out.push_str(&autolink_line(line)); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain_urls_become_real_commonmark_links() {
        assert_eq!(autolink_plain_urls("Смотри https://example.org/a?x=1, потом."),
            "Смотри <https://example.org/a?x=1>, потом.");
        assert_eq!(autolink_plain_urls("http://example.org/ok"), "<http://example.org/ok>");
        assert_eq!(autolink_plain_urls("[пример](https://example.org/a)"),
            "[пример](<https://example.org/a>)");
    }
    #[test]
    fn existing_autolinks_code_spans_and_fences_are_preserved() {
        assert_eq!(autolink_plain_urls("<https://example.org>"), "<https://example.org>");
        assert_eq!(autolink_plain_urls("`https://example.org`"), "`https://example.org`");
        assert_eq!(autolink_plain_urls("```\nhttps://example.org\n```"),
            "```\nhttps://example.org\n```");
    }
    #[test]
    fn refuses_unsafe_schemes_and_userinfo() {
        assert_eq!(autolink_plain_urls("javascript:alert(1)"), "javascript:alert(1)");
        assert_eq!(autolink_plain_urls("https://user:secret@example.org"),
            "https://user:secret@example.org");
        assert_eq!(autolink_plain_urls("ftp://example.org"), "ftp://example.org");
    }
}
