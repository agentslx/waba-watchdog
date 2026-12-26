//! Accepted Meta webhook body -> the same body with only metadata left.
//! Pure: no I/O.
//!
//! The Privacy Policy promises we never store message content. This is an
//! allow-list: a key is kept only if it is named below for its place in
//! the payload; everything else (inbound message bodies, media, captions,
//! locations, shared contacts, interactive replies, reactions, referrals,
//! profile names, `biz_opaque_callback_data`, unknown keys, the value of
//! unknown change fields) is dropped. Kept values are copied as they are
//! (ids stay strings or exact integers).
//!
//! Applied after the signature check and before the payload is stored or
//! normalized; the dedupe hash is taken on the original body.

use serde_json::{Map, Value};

/// How to keep one key: copy its value, or keep the listed children of an
/// object, or of each object in an array.
enum Keep {
    Value,
    Object(&'static [(&'static str, Keep)]),
    Each(&'static [(&'static str, Keep)]),
}

use Keep::{Each, Object, Value as Leaf};

const ERROR: &[(&str, Keep)] = &[
    ("code", Leaf),
    ("title", Leaf),
    ("message", Leaf),
    ("href", Leaf),
    ("error_data", Object(&[("details", Leaf)])),
];

const STATUS: &[(&str, Keep)] = &[
    ("id", Leaf),
    ("status", Leaf),
    ("timestamp", Leaf),
    ("recipient_id", Leaf),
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

/// `messages` change value: statuses in full, inbound messages reduced to
/// id/from/timestamp/type, contacts to `wa_id`.
const MESSAGES: &[(&str, Keep)] = &[
    ("messaging_product", Leaf),
    (
        "metadata",
        Object(&[("display_phone_number", Leaf), ("phone_number_id", Leaf)]),
    ),
    ("statuses", Each(STATUS)),
    (
        "messages",
        Each(&[
            ("id", Leaf),
            ("from", Leaf),
            ("timestamp", Leaf),
            ("type", Leaf),
        ]),
    ),
    ("contacts", Each(&[("wa_id", Leaf)])),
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
pub fn sanitize(body: &str) -> String {
    let kept = match serde_json::from_str::<Value>(body) {
        Ok(root) => sanitize_root(&root),
        Err(_) => Value::Null,
    };
    kept.to_string()
}

fn sanitize_root(root: &Value) -> Value {
    let Some(root) = root.as_object() else {
        return Value::Null;
    };
    let mut out = Map::new();
    copy_scalar(root, "object", &mut out);
    if let Some(entries) = root.get("entry").and_then(Value::as_array) {
        let entries = entries
            .iter()
            .filter_map(Value::as_object)
            .map(sanitize_entry)
            .collect();
        out.insert("entry".into(), Value::Array(entries));
    }
    Value::Object(out)
}

fn sanitize_entry(entry: &Map<String, Value>) -> Value {
    let mut out = Map::new();
    copy_scalar(entry, "id", &mut out);
    copy_scalar(entry, "time", &mut out);
    if let Some(changes) = entry.get("changes").and_then(Value::as_array) {
        let changes = changes
            .iter()
            .filter_map(Value::as_object)
            .map(sanitize_change)
            .collect();
        out.insert("changes".into(), Value::Array(changes));
    }
    Value::Object(out)
}

fn sanitize_change(change: &Map<String, Value>) -> Value {
    let mut out = Map::new();
    copy_scalar(change, "field", &mut out);
    let keys = change
        .get("field")
        .and_then(Value::as_str)
        .and_then(value_keys);
    if let (Some(keys), Some(value)) = (keys, change.get("value"))
        && let Some(value) = keep(value, &Object(keys))
    {
        out.insert("value".into(), value);
    }
    Value::Object(out)
}

/// Kept part of `value` under `rule`; `None` if nothing fits the rule.
fn keep(value: &Value, rule: &Keep) -> Option<Value> {
    match rule {
        Keep::Value => is_scalar(value).then(|| value.clone()),
        Keep::Object(keys) => value.as_object().map(|v| Value::Object(object(v, keys))),
        Keep::Each(keys) => value.as_array().map(|items| {
            Value::Array(
                items
                    .iter()
                    .filter_map(Value::as_object)
                    .map(|item| Value::Object(object(item, keys)))
                    .collect(),
            )
        }),
    }
}

fn object(value: &Map<String, Value>, keys: &[(&str, Keep)]) -> Map<String, Value> {
    keys.iter()
        .filter_map(|(key, rule)| {
            let kept = keep(value.get(*key)?, rule)?;
            Some(((*key).to_owned(), kept))
        })
        .collect()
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
