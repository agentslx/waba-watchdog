//! Seam 3: the i18n module contract (render + fallback), via the public API only.

use infra_i18n::{Args, Catalog, Locale};

fn catalog() -> Catalog {
    Catalog::embedded().expect("embedded catalogs must load")
}

#[test]
fn renders_english_message_with_args() {
    let text = catalog().render(
        Locale::En,
        "test-notification-body",
        &Args::new().str("workspace", "Acme"),
    );
    assert_eq!(
        text,
        "This is a test notification for the Acme workspace. Notifications for this workspace will arrive in this channel."
    );
}

#[test]
fn renders_each_launch_locale_in_its_own_language() {
    let catalog = catalog();
    let title = |l| catalog.render(l, "test-notification-title", &Args::new());
    assert_eq!(title(Locale::Vi), "Thông báo thử nghiệm từ SaaS Template");
    assert_eq!(title(Locale::ZhCn), "来自 SaaS Template 的测试通知");
    assert_eq!(title(Locale::PtBr), "Notificação de teste do SaaS Template");
}

#[test]
fn plural_selection_follows_the_number() {
    let catalog = catalog();
    let count = |n| {
        catalog.render(
            Locale::En,
            "unread-notification-count",
            &Args::new().num("count", n),
        )
    };
    assert_eq!(count(1.0), "1 unread notification");
    assert_eq!(count(3.0), "3 unread notifications");
}

#[test]
fn locale_tags_map_to_launch_locales_with_en_fallback() {
    assert_eq!(Locale::from_tag("pt-BR"), Locale::PtBr);
    assert_eq!(Locale::from_tag("pt_br"), Locale::PtBr);
    assert_eq!(Locale::from_tag("es-MX"), Locale::Es419);
    assert_eq!(Locale::from_tag("zh"), Locale::ZhCn);
    assert_eq!(Locale::from_tag("vi-VN"), Locale::Vi);
    assert_eq!(Locale::from_tag("de-DE"), Locale::En);
    assert_eq!(Locale::from_tag(""), Locale::En);
}

#[test]
fn key_missing_in_a_locale_falls_back_to_en() {
    let catalog = Catalog::from_sources(&[
        (Locale::En, "greeting = Hello\nfarewell = Bye\n"),
        (Locale::Vi, "greeting = Xin chào\n"),
    ])
    .unwrap();
    assert_eq!(
        catalog.render(Locale::Vi, "greeting", &Args::new()),
        "Xin chào"
    );
    assert_eq!(catalog.render(Locale::Vi, "farewell", &Args::new()), "Bye");
    // A locale with no catalog at all also gets en.
    assert_eq!(
        catalog.render(Locale::Id, "greeting", &Args::new()),
        "Hello"
    );
}

#[test]
fn key_missing_everywhere_renders_the_key() {
    assert_eq!(
        catalog().render(Locale::Vi, "no-such-key", &Args::new()),
        "no-such-key"
    );
}

#[test]
fn invalid_catalog_is_an_error() {
    assert!(Catalog::from_sources(&[(Locale::En, "broken = { $\n")]).is_err());
}
