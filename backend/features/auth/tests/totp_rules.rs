//! Seam 2: TOTP rules. RFC 6238 test vectors (SHA-1, truncated to 6
//! digits) against the real `Otp` impl, the +-1 step window, and how a
//! typed second-factor code is read.

use auth::data::totp::RealOtp;
use auth::domain::entities::mfa::SecondFactorCode;
use auth::domain::repositories::Otp;

/// RFC 6238 Appendix B secret (ASCII "12345678901234567890").
const RFC_SECRET: &[u8] = b"12345678901234567890";

#[test]
fn rfc_6238_sha1_vectors_match_at_their_step() {
    let otp = RealOtp::new("SaaS Template");
    // (time, 8-digit RFC value) -> the last 6 digits are what apps show.
    for (time, rfc) in [
        (59_i64, "94287082"),
        (1_111_111_109, "07081804"),
        (1_111_111_111, "14050471"),
        (1_234_567_890, "89005924"),
        (2_000_000_000, "69279037"),
    ] {
        let code = &rfc[2..];
        assert_eq!(
            otp.matching_step(RFC_SECRET, code, time),
            Some(time / 30),
            "{time}"
        );
    }
}

#[test]
fn one_step_either_way_is_accepted_two_are_not() {
    let otp = RealOtp::new("SaaS Template");
    let code = "005924"; // valid in step 1234567890 / 30
    let step = 1_234_567_890 / 30;
    assert_eq!(
        otp.matching_step(RFC_SECRET, code, step * 30 + 30),
        Some(step)
    );
    assert_eq!(
        otp.matching_step(RFC_SECRET, code, step * 30 - 30),
        Some(step)
    );
    assert_eq!(otp.matching_step(RFC_SECRET, code, step * 30 + 60), None);
    assert_eq!(otp.matching_step(RFC_SECRET, code, step * 30 - 60), None);
    assert_eq!(otp.matching_step(RFC_SECRET, "005925", step * 30), None);
    assert_eq!(otp.matching_step(RFC_SECRET, "", step * 30), None);
}

#[test]
fn new_secrets_are_160_bit_and_random() {
    let otp = RealOtp::new("SaaS Template");
    let (a, b) = (otp.new_secret(), otp.new_secret());
    assert_eq!(a.len(), 20);
    assert_ne!(a, b);
    assert_eq!(otp.manual_key(&a).len(), 32);
}

#[test]
fn otpauth_uri_names_issuer_and_account() {
    let otp = RealOtp::new("SaaS Template");
    let uri = otp.uri(RFC_SECRET, "ann@acme.example").unwrap();
    assert_eq!(
        uri,
        format!(
            "otpauth://totp/SaaS%20Template:ann%40acme.example?secret={}&issuer=SaaS%20Template",
            otp.manual_key(RFC_SECRET)
        )
    );
}

#[test]
fn typed_codes_are_read_as_totp_or_recovery_code() {
    use SecondFactorCode::{Recovery, Totp};
    assert_eq!(
        SecondFactorCode::parse(" 123 456 "),
        Some(Totp("123456".into()))
    );
    assert_eq!(
        SecondFactorCode::parse("ABCDE-fghjk"),
        Some(Recovery("abcdefghjk".into()))
    );
    assert_eq!(
        SecondFactorCode::parse("12345"),
        Some(Recovery("12345".into()))
    );
    assert_eq!(SecondFactorCode::parse(""), None);
    assert_eq!(SecondFactorCode::parse("abc$def"), None);
    assert_eq!(SecondFactorCode::parse(&"a".repeat(40)), None);
}
