//! `META_GRAPH_URL`: production default, https only when deployed.
//! `META_APP_ID`: optional (Tech Provider), digits only.

use ingest::config::meta_graph_url_in;

fn vars(url: Option<&'static str>) -> impl Fn(&str) -> Option<String> {
    move |k| {
        (k == "META_GRAPH_URL")
            .then(|| url.map(str::to_owned))
            .flatten()
    }
}

#[test]
fn defaults_to_the_graph_api() {
    assert_eq!(
        meta_graph_url_in(vars(None), true).unwrap(),
        infra_meta_graph::DEFAULT_BASE_URL
    );
    assert_eq!(
        meta_graph_url_in(vars(Some("https://graph.example/v24.0/")), true).unwrap(),
        "https://graph.example/v24.0"
    );
}

#[test]
fn plain_http_only_for_a_local_fake_and_never_when_deployed() {
    assert!(meta_graph_url_in(vars(Some("http://localhost:9090/v24.0")), false).is_ok());
    assert!(meta_graph_url_in(vars(Some("http://localhost:9090/v24.0")), true).is_err());
    assert!(meta_graph_url_in(vars(Some("http://graph.example")), false).is_err());
    assert!(meta_graph_url_in(vars(Some("ftp://x")), false).is_err());
}

#[test]
fn meta_app_id_is_optional_and_digits_only() {
    use ingest::config::meta_app_id_in;
    let app = |v: Option<&'static str>| {
        move |k: &str| (k == "META_APP_ID").then(|| v.map(str::to_owned)).flatten()
    };
    assert_eq!(meta_app_id_in(app(None)).unwrap(), None);
    assert_eq!(meta_app_id_in(app(Some(" "))).unwrap(), None);
    assert_eq!(
        meta_app_id_in(app(Some(" 1234567890 ")))
            .unwrap()
            .as_deref(),
        Some("1234567890")
    );
    assert!(meta_app_id_in(app(Some("app-1"))).is_err());
}
