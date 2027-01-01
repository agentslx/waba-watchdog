//! Sanitized Meta webhook body (`sanitize_webhook`: recipient numbers are
//! already replaced by `recipient_country` + `recipient_hash`) ->
//! Observations. Pure: no I/O.
//!
//! Lenient by design: a webhook is never failed because of its content.
//! Unknown `object`s, change fields, statuses, or values we cannot read
//! are reported in [`Normalized::skipped`] (the caller logs them) and the
//! rest of the payload is still used. Unknown JSON keys are ignored.
//!
//! Meta ids may arrive as JSON numbers (template ids exceed 2^53): they are
//! read as exact integers and kept as strings, never as floats.

use serde_json::Value;
use shared_entities::observation::{
    MessageError, MessageStatus, MessageStatusKind, Observation, PhoneQualityUpdate, Pricing,
    Reclassification, TemplateCategoryUpdate, TemplateQualityUpdate, TemplateRef,
};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Normalized {
    pub observations: Vec<Observation>,
    /// One line per ignored part (no payload values beyond ids/field names).
    pub skipped: Vec<String>,
}

/// `received_at` (Unix secs) dates facts whose entry has no `time`.
pub fn normalize(body: &str, received_at: i64) -> Normalized {
    let mut out = Normalized::default();
    let root: Value = match serde_json::from_str(body) {
        Ok(root) => root,
        Err(_) => {
            out.skipped.push("body is not JSON".into());
            return out;
        }
    };
    if root["object"] != "whatsapp_business_account" {
        out.skipped
            .push(format!("unknown object {}", short(&root["object"])));
        return out;
    }
    let Some(entries) = root["entry"].as_array() else {
        out.skipped.push("no entry array".into());
        return out;
    };
    for entry in entries {
        let Some(waba_id) = text_or_int(&entry["id"]) else {
            out.skipped.push("entry without WABA id".into());
            continue;
        };
        let time = unix_secs(&entry["time"]).unwrap_or(received_at);
        for change in entry["changes"].as_array().into_iter().flatten() {
            let value = &change["value"];
            match change["field"].as_str().unwrap_or_default() {
                "messages" => statuses(&waba_id, value, &mut out),
                "template_category_update" => push(
                    &mut out,
                    "template_category_update",
                    category(&waba_id, time, value),
                ),
                "phone_number_quality_update" => push(
                    &mut out,
                    "phone_number_quality_update",
                    phone_quality(&waba_id, time, value),
                ),
                "message_template_quality_update" => push(
                    &mut out,
                    "message_template_quality_update",
                    template_quality(&waba_id, time, value),
                ),
                other => out.skipped.push(format!("unknown field {other:?}")),
            }
        }
    }
    out
}

fn push(out: &mut Normalized, field: &str, observation: Option<Observation>) {
    match observation {
        Some(o) => out.observations.push(o),
        None => out.skipped.push(format!("unreadable {field} value")),
    }
}

/// `messages` change: only `statuses[]` are Observations here; inbound
/// `messages`/`contacts` are not used (yet) and ignored silently.
fn statuses(waba_id: &str, value: &Value, out: &mut Normalized) {
    let phone_number_id = text_or_int(&value["metadata"]["phone_number_id"]);
    for status in value["statuses"].as_array().into_iter().flatten() {
        let raw_status = status["status"].as_str().unwrap_or_default();
        let Some(kind) = MessageStatusKind::parse(raw_status) else {
            out.skipped.push(format!("unknown status {raw_status:?}"));
            continue;
        };
        let (Some(wamid), Some(timestamp)) =
            (text_or_int(&status["id"]), unix_secs(&status["timestamp"]))
        else {
            out.skipped.push("status without id or timestamp".into());
            continue;
        };
        out.observations
            .push(Observation::MessageStatus(MessageStatus {
                waba_id: waba_id.to_owned(),
                phone_number_id: phone_number_id.clone(),
                wamid,
                status: kind,
                timestamp,
                recipient_country: text_or_int(&status["recipient_country"]),
                recipient_hash: text_or_int(&status["recipient_hash"]),
                pricing: pricing(&status["pricing"]),
                errors: status["errors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(error)
                    .collect(),
                template_id: text_or_int(&status["message_template_id"])
                    .or_else(|| text_or_int(&status["template_id"])),
            }));
    }
}

fn pricing(v: &Value) -> Option<Pricing> {
    v.is_object().then(|| Pricing {
        pricing_model: text_or_int(&v["pricing_model"]),
        category: text_or_int(&v["category"]),
        pricing_type: text_or_int(&v["type"]),
        subtype: text_or_int(&v["subtype"]),
        billable: v["billable"].as_bool(),
    })
}

fn error(v: &Value) -> Option<MessageError> {
    Some(MessageError {
        code: v["code"].as_i64()?,
        title: text_or_int(&v["title"]),
        message: text_or_int(&v["message"]),
        details: text_or_int(&v["error_data"]["details"]),
    })
}

fn template(waba_id: &str, v: &Value) -> Option<TemplateRef> {
    Some(TemplateRef {
        waba_id: waba_id.to_owned(),
        template_id: text_or_int(&v["message_template_id"])?,
        name: text_or_int(&v["message_template_name"]),
        language: text_or_int(&v["message_template_language"]),
    })
}

/// Impending if `correct_category` is present (then `new_category` is the
/// current one), else Applied (`previous_category` may be missing).
fn category(waba_id: &str, time: i64, v: &Value) -> Option<Observation> {
    let new_category = text_or_int(&v["new_category"])?;
    let reclassification = match text_or_int(&v["correct_category"]) {
        Some(correct_category) => Reclassification::Impending {
            current_category: new_category,
            correct_category,
            applies_at: unix_secs(&v["category_update_timestamp"]),
        },
        None => Reclassification::Applied {
            previous_category: text_or_int(&v["previous_category"]),
            new_category,
        },
    };
    Some(Observation::TemplateCategoryUpdate(
        TemplateCategoryUpdate {
            template: template(waba_id, v)?,
            observed_at: time,
            reclassification,
        },
    ))
}

fn phone_quality(waba_id: &str, time: i64, v: &Value) -> Option<Observation> {
    Some(Observation::PhoneQualityUpdate(PhoneQualityUpdate {
        waba_id: waba_id.to_owned(),
        display_phone_number: text_or_int(&v["display_phone_number"])?,
        event: text_or_int(&v["event"])?,
        current_limit: text_or_int(&v["current_limit"]),
        old_limit: text_or_int(&v["old_limit"]),
        max_daily_conversations_per_business: text_or_int(
            &v["max_daily_conversations_per_business"],
        ),
        observed_at: time,
    }))
}

fn template_quality(waba_id: &str, time: i64, v: &Value) -> Option<Observation> {
    Some(Observation::TemplateQualityUpdate(TemplateQualityUpdate {
        template: template(waba_id, v)?,
        previous_quality_score: text_or_int(&v["previous_quality_score"]),
        new_quality_score: text_or_int(&v["new_quality_score"])?,
        observed_at: time,
    }))
}

/// A non-empty string, or an exact integer as text (Meta mixes both, also
/// for ids). Never a float, which would have lost digits.
fn text_or_int(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) if n.is_u64() || n.is_i64() => Some(n.to_string()),
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

/// Unix seconds as a JSON integer or a decimal string.
fn unix_secs(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    s.chars().take(40).collect()
}
