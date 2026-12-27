//! Accepted Meta webhook body -> the same body with only metadata left.
//! Pure: no I/O.
//!
//! The Privacy Policy promises we never store message content, and uses
//! the recipient's phone number only for its country. This is an
//! allow-list: a key is kept only if it is named below for its place in
//! the payload; everything else (inbound message bodies, media, captions,
//! locations, shared contacts, interactive replies, reactions, referrals,
//! profile names, `biz_opaque_callback_data`, unknown keys, the value of
//! unknown change fields) is dropped. Kept values are copied as they are
//! (ids stay strings or exact integers).
//!
//! End-user phone numbers never pass: inbound `messages[].from` and
//! `contacts[].wa_id` are dropped (so are Meta's business-scoped user ids,
//! not on the list), and `statuses[].recipient_id` becomes
//! `recipient_country` (ISO 3166 alpha-2, left out when unknown) plus
//! `recipient_hash` (keyed, per Workspace; see `entities::recipient`).
//! Incoming keys with those two names are dropped like any unknown key.
//! The business's own `display_phone_number` is kept.
//!
//! Meta's message ids (`statuses[].id`, `messages[].id`; a `wamid` is
//! base64 that often embeds the recipient's number) are replaced by a
//! stable keyed pseudonym (`PhoneHashKey::message_id_hash`, per
//! Workspace), so dedupe by `(wamid, status)` and per-message billing
//! still work. Other places that carry one (`context`, reactions) are not
//! on the list.
//!
//! Applied after the signature check and before the payload is stored or
//! normalized; the dedupe hash is taken on the original body.

use serde_json::{Map, Value};

use crate::domain::entities::recipient::{PhoneHashKey, recipient_country};

/// How to keep one key: copy its value, or keep the listed children of an
/// object, or of each object in an array.
enum Keep {
    Value,
    Object(&'static [(&'static str, Keep)]),
    Each(&'static [(&'static str, Keep)]),
    /// A recipient phone number: replaced by `recipient_country` and
    /// `recipient_hash`, never copied.
    Recipient,
    /// A Meta message id: replaced by its pseudonym under the same key.
    MessageId,
}

use Keep::{Each, MessageId, Object, Recipient, Value as Leaf};

/// Who the payload belongs to: the Recipient Hash is keyed per Workspace.
pub struct Pseudonymize<'a> {
    pub key: &'a PhoneHashKey,
    pub workspace_id: &'a str,
}

const ERROR: &[(&str, Keep)] = &[
    ("code", Leaf),
    ("title", Leaf),
    ("message", Leaf),
    ("href", Leaf),
    ("error_data", Object(&[("details", Leaf)])),
];

const STATUS: &[(&str, Keep)] = &[
    ("id", MessageId),
    ("status", Leaf),
    ("timestamp", Leaf),
    ("recipient_id", Recipient),
    ("recipient_type", Leaf),
    (
        "conversation",
        Object(&[
            ("id", Leaf),
            ("expiration_timestamp", Leaf),
            ("origin", Object(&[("type", Leaf)])),
        ]),
    ),
    (
        "pricing",
        Object(&[
            ("billable", Leaf),
            ("pricing_model", Leaf),
            ("category", Leaf),
            ("type", Leaf),
            ("subtype", Leaf),
        ]),
    ),
    ("errors", Each(ERROR)),
];

/// `messages` change value: statuses in full (recipient pseudonymized),
/// inbound messages reduced to id/timestamp/type, contacts dropped (only
/// profile name and number).
const MESSAGES: &[(&str, Keep)] = &[
    ("messaging_product", Leaf),
    (
        "metadata",
        Object(&[("display_phone_number", Leaf), ("phone_number_id", Leaf)]),
    ),
    ("statuses", Each(STATUS)),
    (
        "messages",
        Each(&[("id", MessageId), ("timestamp", Leaf), ("type", Leaf)]),
    ),
    ("errors", Each(ERROR)),
];

const TEMPLATE_CATEGORY_UPDATE: &[(&str, Keep)] = &[
    ("message_template_id", Leaf),
    ("message_template_name", Leaf),
    ("message_template_language", Leaf),
    ("previous_category", Leaf),
    ("new_category", Leaf),
    ("correct_category", Leaf),
    ("category_update_timestamp", Leaf),
];

const TEMPLATE_QUALITY_UPDATE: &[(&str, Keep)] = &[
    ("message_template_id", Leaf),
    ("message_template_name", Leaf),
    ("message_template_language", Leaf),
    ("previous_quality_score", Leaf),
    ("new_quality_score", Leaf),
];

const TEMPLATE_STATUS_UPDATE: &[(&str, Keep)] = &[
    ("event", Leaf),
    ("message_template_id", Leaf),
    ("message_template_name", Leaf),
    ("message_template_language", Leaf),
    ("message_template_category", Leaf),
    ("reason", Leaf),
    ("disable_info", Object(&[("disable_date", Leaf)])),
    (
        "other_info",
        Object(&[("title", Leaf), ("description", Leaf)]),
    ),
    (
        "rejection_info",
        Object(&[("reason", Leaf), ("recommendation", Leaf)]),
    ),
];

const PHONE_QUALITY_UPDATE: &[(&str, Keep)] = &[
    ("display_phone_number", Leaf),
    ("event", Leaf),
    ("current_limit", Leaf),
    ("old_limit", Leaf),
    ("max_daily_conversations_per_business", Leaf),
];

const BUSINESS_CAPABILITY_UPDATE: &[(&str, Keep)] = &[
    ("max_daily_conversations_per_business", Leaf),
    ("max_daily_conversation_per_phone", Leaf),
    ("max_phone_numbers_per_business", Leaf),
    ("max_phone_numbers_per_waba", Leaf),
];

/// Allowed keys of a change `value`, by change `field`. Unknown fields keep
/// only their name.
fn value_keys(field: &str) -> Option<&'static [(&'static str, Keep)]> {
    Some(match field {
        "messages" => MESSAGES,
        "template_category_update" => TEMPLATE_CATEGORY_UPDATE,
        "message_template_quality_update" => TEMPLATE_QUALITY_UPDATE,
        "message_template_status_update" => TEMPLATE_STATUS_UPDATE,
        "phone_number_quality_update" => PHONE_QUALITY_UPDATE,
        "business_capability_update" => BUSINESS_CAPABILITY_UPDATE,
        _ => return None,
    })
}

/// The body with only allowed metadata. A body that is not JSON keeps
/// nothing (`null`).
pub fn sanitize(body: &str, pseudonymize: &Pseudonymize<'_>) -> String {
    let kept = match serde_json::from_str::<Value>(body) {
        Ok(root) => sanitize_root(&root, pseudonymize),
        Err(_) => Value::Null,
    };
    kept.to_string()
}

fn sanitize_root(root: &Value, p: &Pseudonymize<'_>) -> Value {
    let Some(root) = root.as_object() else {
        return Value::Null;
    };
    let mut out = Map::new();
    copy_scalar(root, "object", &mut out);
    if let Some(entries) = root.get("entry").and_then(Value::as_array) {
        let entries = entries
            .iter()
            .filter_map(Value::as_object)
            .map(|e| sanitize_entry(e, p))
            .collect();
        out.insert("entry".into(), Value::Array(entries));
    }
    Value::Object(out)
}

fn sanitize_entry(entry: &Map<String, Value>, p: &Pseudonymize<'_>) -> Value {
    let mut out = Map::new();
    copy_scalar(entry, "id", &mut out);
    copy_scalar(entry, "time", &mut out);
    if let Some(changes) = entry.get("changes").and_then(Value::as_array) {
        let changes = changes
            .iter()
            .filter_map(Value::as_object)
            .map(|c| sanitize_change(c, p))
            .collect();
        out.insert("changes".into(), Value::Array(changes));
    }
    Value::Object(out)
}

fn sanitize_change(change: &Map<String, Value>, p: &Pseudonymize<'_>) -> Value {
    let mut out = Map::new();
    copy_scalar(change, "field", &mut out);
    let keys = change
        .get("field")
        .and_then(Value::as_str)
        .and_then(value_keys);
    if let (Some(keys), Some(value)) = (keys, change.get("value"))
        && let Some(value) = keep(value, &Object(keys), p)
    {
        out.insert("value".into(), value);
    }
    Value::Object(out)
}

/// Kept part of `value` under `rule`; `None` if nothing fits the rule.
/// `Recipient` is handled in [`object`] (it writes other keys).
fn keep(value: &Value, rule: &Keep, p: &Pseudonymize<'_>) -> Option<Value> {
    match rule {
        Keep::Value => is_scalar(value).then(|| value.clone()),
        Keep::Recipient => None,
        Keep::MessageId => {
            id_text(value).map(|id| Value::String(p.key.message_id_hash(p.workspace_id, &id)))
        }
        Keep::Object(keys) => value.as_object().map(|v| Value::Object(object(v, keys, p))),
        Keep::Each(keys) => value.as_array().map(|items| {
            Value::Array(
                items
                    .iter()
                    .filter_map(Value::as_object)
                    .map(|item| Value::Object(object(item, keys, p)))
                    .collect(),
            )
        }),
    }
}

fn object(
    value: &Map<String, Value>,
    keys: &[(&str, Keep)],
    p: &Pseudonymize<'_>,
) -> Map<String, Value> {
    let mut out = Map::new();
    for (key, rule) in keys {
        let Some(v) = value.get(*key) else { continue };
        if let Keep::Recipient = rule {
            pseudonymize_recipient(v, p, &mut out);
        } else if let Some(kept) = keep(v, rule, p) {
            out.insert((*key).to_owned(), kept);
        }
    }
    out
}

/// A non-empty string, or an integer as text.
fn id_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Number(n) if n.is_u64() || n.is_i64() => Some(n.to_string()),
        _ => None,
    }
}

/// `recipient_id` -> `recipient_country` (if known) + `recipient_hash`.
/// The number itself is never written.
fn pseudonymize_recipient(v: &Value, p: &Pseudonymize<'_>, out: &mut Map<String, Value>) {
    let number = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) if n.is_u64() => n.to_string(),
        _ => return,
    };
    if number.trim().is_empty() {
        return;
    }
    if let Some(country) = recipient_country(&number) {
        out.insert("recipient_country".into(), Value::String(country));
    }
    let hash = p.key.recipient_hash(p.workspace_id, &number);
    out.insert("recipient_hash".into(), Value::String(hash));
}

fn copy_scalar(from: &Map<String, Value>, key: &str, to: &mut Map<String, Value>) {
    if let Some(v) = from.get(key).filter(|v| is_scalar(v)) {
        to.insert(key.to_owned(), v.clone());
    }
}

/// Leaves keep only scalars: an allowed key never smuggles a nested object.
fn is_scalar(v: &Value) -> bool {
    !(v.is_object() || v.is_array())
}
