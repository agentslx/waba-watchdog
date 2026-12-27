//! Feature flag catalog: the declared list of known flags and how a flag's
//! effective value is found. Generic mechanism; the product's own list
//! lives in [`crate::flag_catalog`].
//!
//! Effective value: Workspace override > global override > catalog
//! default ([`effective`]). A flag of [`FlagScope::Global`] ignores
//! Workspace values. A read error falls back to the default, except for a
//! [`FlagDef::costly`] flag, which is then off ([`on_read_error`]). Costly
//! flags (LLM or other paid calls) must default off ([`check_catalog`]),
//! so neither a missing value nor a storage error ever starts spending.

/// Where a flag may be overridden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagScope {
    /// One switch for everybody.
    Global,
    /// Global switch plus per-Workspace overrides.
    Workspace,
}

impl FlagScope {
    pub fn as_str(self) -> &'static str {
        match self {
            FlagScope::Global => "global",
            FlagScope::Workspace => "workspace",
        }
    }
}

/// One known flag. Its description is the UI catalog key
/// `flags.catalog.<name>` (admin portal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagDef {
    /// `[a-z][a-z0-9_.-]{0,63}`.
    pub name: &'static str,
    /// Value when nothing is set.
    pub default: bool,
    pub scope: FlagScope,
    /// The app may read it (`GET /workspace/features`) to hide UI.
    pub client_visible: bool,
    /// Calls an LLM or another paid API: must default off, off on read error.
    pub costly: bool,
}

/// Workspace override > global override > default.
pub fn effective(def: &FlagDef, global: Option<bool>, workspace: Option<bool>) -> bool {
    let workspace = match def.scope {
        FlagScope::Workspace => workspace,
        FlagScope::Global => None,
    };
    workspace.or(global).unwrap_or(def.default)
}

/// The value when the stored overrides cannot be read.
pub fn on_read_error(def: &FlagDef) -> bool {
    def.default && !def.costly
}

pub fn find<'a>(catalog: &'a [FlagDef], name: &str) -> Option<&'a FlagDef> {
    catalog.iter().find(|d| d.name == name)
}

/// A name looked up in a catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup<'a> {
    Known(&'a FlagDef),
    Unknown,
}

impl<'a> Lookup<'a> {
    pub fn of(catalog: &'a [FlagDef], name: &str) -> Self {
        find(catalog, name).map_or(Lookup::Unknown, Lookup::Known)
    }
}

/// `[a-z0-9_.-]`, starts with a letter, at most 64 chars.
pub fn valid_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'.' | b'-')
        })
}

/// Valid names, no duplicates, no costly flag on by default.
pub fn check_catalog(catalog: &[FlagDef]) -> Result<(), String> {
    for (i, def) in catalog.iter().enumerate() {
        if !valid_name(def.name) {
            return Err(format!("invalid flag name {:?}", def.name));
        }
        if catalog[..i].iter().any(|d| d.name == def.name) {
            return Err(format!("flag {:?} declared twice", def.name));
        }
        if def.costly && def.default {
            return Err(format!("costly flag {:?} must default off", def.name));
        }
    }
    Ok(())
}
