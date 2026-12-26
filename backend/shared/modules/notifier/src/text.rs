//! Text helpers shared by the Channel formatters.
// Each helper is used by only some impls, so some are unused per feature set.
#![allow(dead_code)]

/// Cuts to at most `max` chars (not bytes), ending with an ellipsis if cut.
pub(crate) fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Escapes `&`, `<`, `>` (Slack mrkdwn, Telegram HTML text).
pub(crate) fn escape_angle(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Escapes for HTML text and double-quoted attribute values.
pub(crate) fn escape_html(text: &str) -> String {
    escape_angle(text).replace('"', "&quot;")
}
