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

/// Checks the address shape loosely (`local@domain.tld`) and the domain and
/// each parent domain against the disposable list.
pub fn check_email(email: &str) -> EmailVerdict {
    let email = email.trim().to_ascii_lowercase();
    let Some((local, domain)) = email.rsplit_once('@') else {
        return EmailVerdict::Malformed;
    };
    if local.is_empty() || !domain.contains('.') || domain.starts_with('.') || domain.ends_with('.')
    {
        return EmailVerdict::Malformed;
    }
    if is_disposable_domain(domain) {
        EmailVerdict::Disposable
    } else {
        EmailVerdict::Allowed
    }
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
