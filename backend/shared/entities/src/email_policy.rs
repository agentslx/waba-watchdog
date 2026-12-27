//! Which email addresses may sign up (used by `auth` before sending a code
//! and by `workspace` on provisioning).
//!
//! Disposable domains come from the community list
//! github.com/disposable-email-domains/disposable-email-domains
//! (`disposable_email_blocklist.conf`, commit 5eb01f8b, 2026-12-26), embedded
//! at build time. Update: replace `shared/entities/assets/disposable_email_domains.txt` with
//! the latest file and run `make test`.

use std::collections::HashSet;
use std::sync::LazyLock;

const BLOCKLIST: &str = include_str!("../assets/disposable_email_domains.txt");

static DISPOSABLE: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    BLOCKLIST
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailVerdict {
    Allowed,
    Disposable,
    Malformed,
}

/// Longest address (RFC 5321 path limit minus the brackets).
pub const MAX_EMAIL_LEN: usize = 254;
const MAX_LOCAL_LEN: usize = 64;
const MAX_LABEL_LEN: usize = 63;

/// Checks the address shape strictly (one plain `addr-spec`: no display
/// name, no quotes, no comments, no lists, no whitespace or control
/// characters, ASCII only, at most 254 characters) and the domain and each
/// parent domain against the disposable list. Mail providers (SES) get one
/// recipient, and the address is safe as a stored login identity.
pub fn check_email(email: &str) -> EmailVerdict {
    let email = email.trim().to_ascii_lowercase();
    if !is_plain_address(&email) {
        return EmailVerdict::Malformed;
    }
    let Some((_, domain)) = email.rsplit_once('@') else {
        return EmailVerdict::Malformed;
    };
    if is_disposable_domain(domain) {
        EmailVerdict::Disposable
    } else {
        EmailVerdict::Allowed
    }
}

/// `local@domain`: dot-atom local part (RFC 5322 `atext` without the
/// characters mail clients treat as list or address syntax), domain of
/// 2+ LDH labels (IDNs as `xn--` punycode).
fn is_plain_address(email: &str) -> bool {
    if email.len() > MAX_EMAIL_LEN {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    let local_ok = !local.is_empty()
        && local.len() <= MAX_LOCAL_LEN
        && local.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+/=?^_`{|}~-".contains(&b))
        });
    let labels: Vec<&str> = domain.split('.').collect();
    let domain_ok = labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= MAX_LABEL_LEN
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        });
    local_ok && domain_ok
}

/// `sub.mailinator.com` is disposable because `mailinator.com` is.
pub fn is_disposable_domain(domain: &str) -> bool {
    let mut rest = domain;
    loop {
        if DISPOSABLE.contains(rest) {
            return true;
        }
        match rest.split_once('.') {
            Some((_, parent)) if parent.contains('.') => rest = parent,
            _ => return false,
        }
    }
}

/// The form we store and compare: trimmed, lowercased.
pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}
