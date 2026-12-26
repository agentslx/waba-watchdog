//! Backend texts (Alerts, notifications, emails), localized with Fluent.
//!
//! Catalogs are `locales/<tag>.ftl`, embedded at build time. `en` is the source
//! of truth; every other catalog must hold exactly the same keys (checked by
//! `tests/catalog_parity.rs`, run by `make test`).
//!
//! ```
//! use infra_i18n::{Args, Catalog, Locale};
//! let catalog = Catalog::embedded().unwrap();
//! let locale = Locale::from_tag("pt-BR");
//! let title = catalog.render(locale, "test-notification-title", &Args::new());
//! assert!(title.contains("WABA Watchdog"));
//! ```
//!
//! Fallback: unknown locale tag -> `en` ([`Locale::from_tag`]); key missing in a
//! locale -> `en` text; key missing in `en` too -> the key itself (logged).

use std::collections::BTreeSet;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use fluent_syntax::ast;
use unic_langid::LanguageIdentifier;

/// The launch locales. Add a variant + a `locales/<tag>.ftl` file to add one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Locale {
    En,
    Es419,
    PtBr,
    Id,
    ZhCn,
    Vi,
}

impl Locale {
    pub const ALL: [Locale; 6] = [
        Locale::En,
        Locale::Es419,
        Locale::PtBr,
        Locale::Id,
        Locale::ZhCn,
        Locale::Vi,
    ];

    /// BCP 47 tag, as used in the frontend and stored in user settings.
    pub fn tag(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Es419 => "es-419",
            Locale::PtBr => "pt-BR",
            Locale::Id => "id",
            Locale::ZhCn => "zh-CN",
            Locale::Vi => "vi",
        }
    }

    /// Best launch locale for a BCP 47 tag (case-insensitive). Matches the
    /// exact tag first, then the language alone (`es-MX` -> `es-419`,
    /// `pt-PT` -> `pt-BR`, `zh` -> `zh-CN`). Anything else -> `en`.
    pub fn from_tag(tag: &str) -> Locale {
        let tag = tag.trim().replace('_', "-").to_ascii_lowercase();
        if let Some(exact) = Locale::ALL
            .into_iter()
            .find(|l| l.tag().eq_ignore_ascii_case(&tag))
        {
            return exact;
        }
        match tag.split('-').next().unwrap_or_default() {
            "es" => Locale::Es419,
            "pt" => Locale::PtBr,
            "id" | "in" => Locale::Id,
            "zh" => Locale::ZhCn,
            "vi" => Locale::Vi,
            _ => Locale::En,
        }
    }

    fn source(self) -> &'static str {
        match self {
            Locale::En => include_str!("../locales/en.ftl"),
            Locale::Es419 => include_str!("../locales/es-419.ftl"),
            Locale::PtBr => include_str!("../locales/pt-BR.ftl"),
            Locale::Id => include_str!("../locales/id.ftl"),
            Locale::ZhCn => include_str!("../locales/zh-CN.ftl"),
            Locale::Vi => include_str!("../locales/vi.ftl"),
        }
    }
}

/// Named arguments for a message (`{ $name }` in the catalog).
#[derive(Default)]
pub struct Args(FluentArgs<'static>);

impl Args {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn str(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.0.set(name, FluentValue::from(value.into()));
        self
    }

    /// Numbers drive plural selection (`[one]` / `[other]`).
    pub fn num(mut self, name: &'static str, value: f64) -> Self {
        self.0.set(name, FluentValue::from(value));
        self
    }
}

#[derive(Debug, thiserror::Error)]
pub enum I18nError {
    #[error("catalog {locale} is invalid: {detail}")]
    InvalidCatalog {
        locale: &'static str,
        detail: String,
    },
}

/// One locale out of sync with `en`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyMismatch {
    pub locale: Locale,
    /// Keys in `en` but not in this locale (sorted).
    pub missing: Vec<String>,
    /// Keys in this locale but not in `en` (sorted).
    pub extra: Vec<String>,
}

impl std::fmt::Display for KeyMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: missing {:?}, extra {:?}",
            self.locale.tag(),
            self.missing,
            self.extra
        )
    }
}

struct Entry {
    bundle: FluentBundle<FluentResource>,
    keys: BTreeSet<String>,
}

/// All locale catalogs. Build once (cold start) and share; it is `Send + Sync`.
pub struct Catalog {
    entries: Vec<(Locale, Entry)>,
}

impl Catalog {
    /// Loads the catalogs embedded in this crate.
    pub fn embedded() -> Result<Self, I18nError> {
        let sources: Vec<_> = Locale::ALL.into_iter().map(|l| (l, l.source())).collect();
        Self::from_sources(&sources)
    }

    /// Builds a catalog from Fluent sources. `en` is required; a locale left
    /// out renders `en`. Used by tests and by [`Catalog::embedded`].
    pub fn from_sources(sources: &[(Locale, &str)]) -> Result<Self, I18nError> {
        let entries: Vec<_> = sources
            .iter()
            .map(|&(locale, source)| Ok((locale, load(locale, source)?)))
            .collect::<Result<_, I18nError>>()?;
        if !entries.iter().any(|(l, _)| *l == Locale::En) {
            return Err(I18nError::InvalidCatalog {
                locale: "en",
                detail: "en catalog is required".to_owned(),
            });
        }
        Ok(Self { entries })
    }

    /// Renders `key` (`message` or `message.attribute`) in `locale`, falling
    /// back to `en`, then to the key itself.
    pub fn render(&self, locale: Locale, key: &str, args: &Args) -> String {
        if let Some(text) = self.try_render(locale, key, args) {
            return text;
        }
        tracing::warn!(locale = locale.tag(), key, "i18n key missing, using en");
        self.try_render(Locale::En, key, args).unwrap_or_else(|| {
            tracing::error!(key, "i18n key missing in en");
            key.to_owned()
        })
    }

    /// Keys defined by one locale's catalog (`message` and `message.attribute`);
    /// empty when the locale has no catalog.
    pub fn keys(&self, locale: Locale) -> BTreeSet<String> {
        self.entry(locale)
            .map(|e| e.keys.clone())
            .unwrap_or_default()
    }

    /// Locales whose keys differ from `en` (missing or extra). Empty = in sync.
    pub fn key_mismatches(&self) -> Vec<KeyMismatch> {
        let en = self.keys(Locale::En);
        Locale::ALL
            .into_iter()
            .filter(|l| *l != Locale::En)
            .filter_map(|locale| {
                let keys = self.keys(locale);
                let missing: Vec<String> = en.difference(&keys).cloned().collect();
                let extra: Vec<String> = keys.difference(&en).cloned().collect();
                (!missing.is_empty() || !extra.is_empty()).then_some(KeyMismatch {
                    locale,
                    missing,
                    extra,
                })
            })
            .collect()
    }

    fn entry(&self, locale: Locale) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|(l, _)| *l == locale)
            .map(|(_, e)| e)
    }

    fn try_render(&self, locale: Locale, key: &str, args: &Args) -> Option<String> {
        let bundle = &self.entry(locale)?.bundle;
        let (id, attr) = match key.split_once('.') {
            Some((id, attr)) => (id, Some(attr)),
            None => (key, None),
        };
        let message = bundle.get_message(id)?;
        let pattern = match attr {
            Some(attr) => message.get_attribute(attr)?.value(),
            None => message.value()?,
        };
        let mut errors = Vec::new();
        let text = bundle.format_pattern(pattern, Some(&args.0), &mut errors);
        if !errors.is_empty() {
            tracing::warn!(locale = locale.tag(), key, ?errors, "i18n format errors");
        }
        Some(text.into_owned())
    }
}

fn load(locale: Locale, source: &str) -> Result<Entry, I18nError> {
    let invalid = |detail: String| I18nError::InvalidCatalog {
        locale: locale.tag(),
        detail,
    };
    let resource = FluentResource::try_new(source.to_owned())
        .map_err(|(_, errors)| invalid(format!("{errors:?}")))?;
    let keys = keys_of(&resource);
    let langid: LanguageIdentifier = locale
        .tag()
        .parse()
        .map_err(|e| invalid(format!("{e:?}")))?;
    let mut bundle = FluentBundle::new_concurrent(vec![langid]);
    // No Unicode isolation marks: output goes to Slack, email, Telegram, not a DOM.
    bundle.set_use_isolating(false);
    bundle
        .add_resource(resource)
        .map_err(|errors| invalid(format!("{errors:?}")))?;
    Ok(Entry { bundle, keys })
}

fn keys_of(resource: &FluentResource) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for entry in resource.entries() {
        if let ast::Entry::Message(message) = entry {
            let id = message.id.name;
            if message.value.is_some() {
                keys.insert(id.to_owned());
            }
            for attr in &message.attributes {
                keys.insert(format!("{id}.{}", attr.id.name));
            }
        }
    }
    keys
}
