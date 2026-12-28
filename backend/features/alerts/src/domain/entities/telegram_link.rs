//! Telegram chat linking: the app shows a link to the product bot with a
//! one-time code (`https://t.me/<bot>?start=<code>`, or `?startgroup=` for
//! a group); Telegram then sends `/start <code>` (in groups `/start@<bot>
//! <code>`) to the bot, and the chat that sent it becomes the Channel's
//! chat. No chat id typing, and nobody can link a chat they are not in.

/// How long a link code stays valid.
pub const LINK_TTL_SECS: i64 = 30 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelegramLink {
    pub code: String,
    /// Deep link for a private chat with the bot.
    pub chat_url: String,
    /// Deep link that adds the bot to a group.
    pub group_url: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    /// No chat sent the code yet.
    Pending,
    Linked {
        chat_id: String,
        chat_title: String,
    },
    /// Unknown, expired, or another Workspace's code.
    NotFound,
}

/// The code of a `/start <code>` (or `/start@bot <code>`) message.
pub fn start_code(text: &str) -> Option<&str> {
    let mut parts = text.split_whitespace();
    let command = parts.next()?;
    let ok = command == "/start" || command.starts_with("/start@");
    let code = parts.next()?;
    (ok && parts.next().is_none() && valid_code(code)).then_some(code)
}

/// Codes are what we hand out: 16..=64 chars of `[A-Za-z0-9_-]`.
pub fn valid_code(code: &str) -> bool {
    (16..=64).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
