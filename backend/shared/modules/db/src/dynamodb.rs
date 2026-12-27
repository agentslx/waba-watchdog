//! Single-table DynamoDB impl (ADR-0002). The physical key layout lives only
//! in this file, except one fact: every `PK` and `GSI<n>PK` starts with
//! `<table>#`, which the per-Lambda IAM grant relies on
//! (`dynamodb:LeadingKeys`, `deployment/src/backend.ts`). Keep that prefix.
//!
//! | attribute          | value                                    |
//! |--------------------|------------------------------------------|
//! | `PK`               | `<table>#<partition>`                    |
//! | `SK`               | `<table>#<sort>`                         |
//! | `GSI<n>PK`         | `<table>#<n-1>#<index partition>`        |
//! | `GSI<n>SK`         | `<table>#<index sort>`                   |
//! | `_v`               | version token                            |
//! | `_ttl`             | expiry, Unix seconds (DynamoDB TTL attr) |
//!
//! Index `n` is the entity's `n`-th declared index (GSI1, GSI2), so
//! `Entity::INDEXES` is append-only once data exists. Entity fields
//! are stored as top-level attributes next to these. DynamoDB deletes expired
//! items lazily, so every read and condition also treats `_ttl <= now` as gone.

use std::collections::HashMap;

use async_trait::async_trait;
use aws_sdk_dynamodb::Client;
use aws_sdk_dynamodb::error::DisplayErrorContext;
use aws_sdk_dynamodb::types::{
    AttributeDefinition, AttributeValue, BillingMode, Delete, GlobalSecondaryIndex,
    KeySchemaElement, KeyType, Projection, ProjectionType, Put, ReturnValue, ScalarAttributeType,
    TimeToLiveSpecification, TransactWriteItem, Update,
};
use serde_json::{Map, Number, Value};

use crate::backend::{
    Backend, Condition, Item, RawPage, RawQuery, Row, Stored, Write, decode_cursor, encode_cursor,
};
use crate::{Cursor, Db, Error, Key, MAX_INDEXES, Range, Version};
use aws_sdk_dynamodb::error::ProvideErrorMetadata;

const PK: &str = "PK";
const SK: &str = "SK";
const VERSION: &str = "_v";
const TTL: &str = "_ttl";

fn gsi_name(slot: usize) -> String {
    format!("GSI{}", slot + 1)
}
fn gsi_pk(slot: usize) -> String {
    format!("GSI{}PK", slot + 1)
}
fn gsi_sk(slot: usize) -> String {
    format!("GSI{}SK", slot + 1)
}

fn is_reserved(attr: &str) -> bool {
    let layout = attr == PK
        || attr == SK
        || attr == VERSION
        || attr == TTL
        || (0..MAX_INDEXES).any(|i| attr == gsi_pk(i) || attr == gsi_sk(i));
    debug_assert!(
        !layout || crate::backend::is_reserved_field(attr),
        "{attr} must be in backend::RESERVED_FIELDS"
    );
    layout
}

/// Reads AWS config from the environment (region, credentials, and
/// `AWS_ENDPOINT_URL_DYNAMODB` for DynamoDB Local) and uses `table_name`.
pub async fn from_env(table_name: impl Into<String>) -> Db {
    let config = infra_aws::sdk_config().await;
    from_client(Client::new(&config), table_name)
}

/// Uses an existing client and physical table.
pub fn from_client(client: Client, table_name: impl Into<String>) -> Db {
    Db::new(std::sync::Arc::new(Dynamo {
        client,
        table: table_name.into(),
    }))
}

/// DynamoDB Local at `endpoint` (dummy credentials). Creates `table_name` if
/// missing. For local dev and the contract suite.
pub async fn local(endpoint: &str, table_name: &str) -> Result<Db, Error> {
    let config = aws_sdk_dynamodb::Config::builder()
        .behavior_version(aws_sdk_dynamodb::config::BehaviorVersion::latest())
        .endpoint_url(endpoint)
        .region(aws_sdk_dynamodb::config::Region::new("us-east-1"))
        .credentials_provider(aws_sdk_dynamodb::config::Credentials::new(
            "local", "local", None, None, "static",
        ))
        .timeout_config(infra_aws::timeouts())
        .retry_config(infra_aws::retries())
        .build();
    let client = Client::from_conf(config);
    create_table(&client, table_name).await?;
    Ok(from_client(client, table_name))
}

/// Contract suites only: a fresh, empty table in DynamoDB Local at
/// `DYNAMODB_ENDPOINT`, or `None` when that is unset (see
/// [`contract_suite!`](crate::contract_suite)).
pub async fn fresh_local_table() -> Option<Db> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let endpoint = std::env::var("DYNAMODB_ENDPOINT")
        .ok()
        .filter(|e| !e.is_empty())?;
    let table = format!(
        "contract-{}-{}",
        uuid::Uuid::new_v4().simple(),
        N.fetch_add(1, Ordering::Relaxed)
    );
    Some(
        local(&endpoint, &table)
            .await
            .expect("create table in DynamoDB Local"),
    )
}

/// Creates the physical table (keys, GSIs, TTL) unless it exists. In AWS the
/// table comes from Pulumi with the same schema; this is for local use.
pub async fn create_table(client: &Client, table_name: &str) -> Result<(), Error> {
    let exists = client.describe_table().table_name(table_name).send().await;
    if exists.is_ok() {
        return Ok(());
    }
    let s = |name: &str| {
        AttributeDefinition::builder()
            .attribute_name(name)
            .attribute_type(ScalarAttributeType::S)
            .build()
            .map_err(backend_err)
    };
    let key = |name: &str, kind: KeyType| {
        KeySchemaElement::builder()
            .attribute_name(name)
            .key_type(kind)
            .build()
            .map_err(backend_err)
    };
    let mut req = client
        .create_table()
        .table_name(table_name)
        .billing_mode(BillingMode::PayPerRequest)
        .attribute_definitions(s(PK)?)
        .attribute_definitions(s(SK)?)
        .key_schema(key(PK, KeyType::Hash)?)
        .key_schema(key(SK, KeyType::Range)?);
    for slot in 0..MAX_INDEXES {
        req = req
            .attribute_definitions(s(&gsi_pk(slot))?)
            .attribute_definitions(s(&gsi_sk(slot))?)
            .global_secondary_indexes(
                GlobalSecondaryIndex::builder()
                    .index_name(gsi_name(slot))
                    .key_schema(key(&gsi_pk(slot), KeyType::Hash)?)
                    .key_schema(key(&gsi_sk(slot), KeyType::Range)?)
                    .projection(
                        Projection::builder()
                            .projection_type(ProjectionType::All)
                            .build(),
                    )
                    .build()
                    .map_err(backend_err)?,
            );
    }
    req.send().await.map_err(backend_err)?;
    client
        .update_time_to_live()
        .table_name(table_name)
        .time_to_live_specification(
            TimeToLiveSpecification::builder()
                .enabled(true)
                .attribute_name(TTL)
                .build()
                .map_err(backend_err)?,
        )
        .send()
        .await
        .map_err(backend_err)?;
    Ok(())
}

struct Dynamo {
    client: Client,
    table: String,
}

fn backend_err<E: std::error::Error>(e: E) -> Error {
    Error::Backend(DisplayErrorContext(e).to_string())
}

fn s(v: impl Into<String>) -> AttributeValue {
    AttributeValue::S(v.into())
}

fn pk(table: &str, partition: &str) -> String {
    format!("{table}#{partition}")
}
fn sk(table: &str, sort: &str) -> String {
    format!("{table}#{sort}")
}

fn primary_key(table: &str, key: &Key) -> HashMap<String, AttributeValue> {
    HashMap::from([
        (PK.to_string(), s(pk(table, &key.partition))),
        (SK.to_string(), s(sk(table, &key.sort))),
    ])
}

// ---- JSON <-> AttributeValue ----

fn to_attr(v: &Value) -> AttributeValue {
    match v {
        Value::Null => AttributeValue::Null(true),
        Value::Bool(b) => AttributeValue::Bool(*b),
        Value::Number(n) => AttributeValue::N(n.to_string()),
        Value::String(x) => AttributeValue::S(x.clone()),
        Value::Array(a) => AttributeValue::L(a.iter().map(to_attr).collect()),
        Value::Object(m) => AttributeValue::M(to_attrs(m)),
    }
}

fn to_attrs(m: &Item) -> HashMap<String, AttributeValue> {
    m.iter().map(|(k, v)| (k.clone(), to_attr(v))).collect()
}

fn from_attr(a: &AttributeValue) -> Result<Value, Error> {
    Ok(match a {
        AttributeValue::Null(_) => Value::Null,
        AttributeValue::Bool(b) => Value::Bool(*b),
        AttributeValue::S(x) => Value::String(x.clone()),
        AttributeValue::N(n) => Value::Number(parse_number(n)?),
        AttributeValue::L(l) => Value::Array(l.iter().map(from_attr).collect::<Result<_, _>>()?),
        AttributeValue::M(m) => Value::Object(from_attrs(m)?),
        other => {
            return Err(Error::Backend(format!(
                "unsupported attribute type {other:?}"
            )));
        }
    })
}

fn parse_number(n: &str) -> Result<Number, Error> {
    if let Ok(i) = n.parse::<i64>() {
        return Ok(i.into());
    }
    if let Ok(u) = n.parse::<u64>() {
        return Ok(u.into());
    }
    n.parse::<f64>()
        .ok()
        .and_then(Number::from_f64)
        .ok_or_else(|| Error::Backend(format!("bad number {n:?}")))
}

fn from_attrs(m: &HashMap<String, AttributeValue>) -> Result<Item, Error> {
    m.iter()
        .map(|(k, v)| Ok((k.clone(), from_attr(v)?)))
        .collect::<Result<Map<_, _>, Error>>()
}

fn expired(m: &HashMap<String, AttributeValue>, now: i64) -> bool {
    match m.get(TTL) {
        Some(AttributeValue::N(n)) => n.parse::<i64>().is_ok_and(|t| t <= now),
        _ => false,
    }
}

/// Stored item -> entity fields + version (drops the layout attributes).
fn decode(m: &HashMap<String, AttributeValue>) -> Result<Stored, Error> {
    let version = match m.get(VERSION) {
        Some(AttributeValue::S(v)) => Version(v.clone()),
        _ => Version(String::new()),
    };
    let fields: HashMap<String, AttributeValue> = m
        .iter()
        .filter(|(k, _)| !is_reserved(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    Ok(Stored {
        item: from_attrs(&fields)?,
        version,
    })
}

/// Full physical item for a row.
fn encode(row: &Row) -> Result<HashMap<String, AttributeValue>, Error> {
    if let Some(k) = row.item.keys().find(|k| is_reserved(k)) {
        return Err(Error::Invalid(format!(
            "{}: field name {k:?} is reserved by the store",
            row.table
        )));
    }
    let mut m = to_attrs(&row.item);
    m.extend(primary_key(row.table, &row.key));
    for (slot, key) in row.indexes.iter().enumerate() {
        if let Some(key) = key {
            m.insert(gsi_pk(slot), s(index_pk(row.table, slot, &key.partition)));
            m.insert(gsi_sk(slot), s(sk(row.table, &key.sort)));
        }
    }
    m.insert(VERSION.into(), s(row.version.0.clone()));
    if let Some(t) = row.expires_at {
        m.insert(TTL.into(), AttributeValue::N(t.to_string()));
    }
    Ok(m)
}

fn index_pk(table: &str, slot: usize, partition: &str) -> String {
    format!("{table}#{slot}#{partition}")
}

/// Collects `#name` / `:value` placeholders for one expression.
#[derive(Default)]
struct Expr {
    names: HashMap<String, String>,
    values: HashMap<String, AttributeValue>,
}

impl Expr {
    fn name(&mut self, n: &str) -> String {
        let p = format!("#n{}", self.names.len());
        self.names.insert(p.clone(), n.to_string());
        p
    }
    fn value(&mut self, v: AttributeValue) -> String {
        let p = format!(":v{}", self.values.len());
        self.values.insert(p.clone(), v);
        p
    }
    fn names(&self) -> Option<HashMap<String, String>> {
        (!self.names.is_empty()).then(|| self.names.clone())
    }
    fn values(&self) -> Option<HashMap<String, AttributeValue>> {
        (!self.values.is_empty()).then(|| self.values.clone())
    }
}

fn now_attr(now: i64) -> AttributeValue {
    AttributeValue::N(now.to_string())
}

/// Condition expression for a put, if any.
fn put_condition(condition: &Condition, e: &mut Expr, now: i64) -> Option<String> {
    match condition {
        Condition::Always => None,
        Condition::IfAbsent => {
            let (pk, ttl, now) = (e.name(PK), e.name(TTL), e.value(now_attr(now)));
            Some(format!("attribute_not_exists({pk}) OR {ttl} <= {now}"))
        }
        Condition::IfVersion(v) => {
            let (ver, val) = (e.name(VERSION), e.value(s(v.0.clone())));
            let (ttl, now) = (e.name(TTL), e.value(now_attr(now)));
            Some(format!(
                "{ver} = {val} AND (attribute_not_exists({ttl}) OR {ttl} > {now})"
            ))
        }
    }
}

/// Update for an add: keep existing fields (`if_not_exists`), add to `attr`,
/// set a fresh version. Only on a live (not expired) item or a missing one.
struct AddUpdate {
    key: HashMap<String, AttributeValue>,
    update: String,
    condition: String,
    expr: Expr,
}

fn add_update(seed: &Row, attr: &str, delta: i64, now: i64) -> Result<AddUpdate, Error> {
    let full = encode(seed)?;
    let mut e = Expr::default();
    let mut sets = Vec::new();
    for (k, v) in &full {
        if k == PK || k == SK || k == attr || k == VERSION {
            continue;
        }
        let (n, val) = (e.name(k), e.value(v.clone()));
        sets.push(format!("{n} = if_not_exists({n}, {val})"));
    }
    let (ver, ver_val) = (e.name(VERSION), e.value(s(seed.version.0.clone())));
    sets.push(format!("{ver} = {ver_val}"));
    let (a, d) = (e.name(attr), e.value(AttributeValue::N(delta.to_string())));
    let (ttl, now) = (e.name(TTL), e.value(now_attr(now)));
    Ok(AddUpdate {
        key: primary_key(seed.table, &seed.key),
        update: format!("SET {} ADD {a} {d}", sets.join(", ")),
        condition: format!("attribute_not_exists({ttl}) OR {ttl} > {now}"),
        expr: e,
    })
}

impl Dynamo {
    async fn put(&self, row: &Row, condition: &Condition, now: i64) -> Result<(), Error> {
        let mut e = Expr::default();
        let cond = put_condition(condition, &mut e, now);
        let res = self
            .client
            .put_item()
            .table_name(&self.table)
            .set_item(Some(encode(row)?))
            .set_condition_expression(cond)
            .set_expression_attribute_names(e.names())
            .set_expression_attribute_values(e.values())
            .send()
            .await;
        match res {
            Ok(_) => Ok(()),
            Err(err) => match err.into_service_error() {
                e if e.is_conditional_check_failed_exception() => Err(Error::ConditionFailed),
                e => Err(backend_err(e)),
            },
        }
    }

    async fn add(&self, seed: &Row, attr: &str, delta: i64, now: i64) -> Result<Stored, Error> {
        // Usually one round trip. If an expired (not yet deleted) item is in
        // the way, replace it with the seed and try again.
        for _ in 0..3 {
            let u = add_update(seed, attr, delta, now)?;
            let res = self
                .client
                .update_item()
                .table_name(&self.table)
                .set_key(Some(u.key))
                .update_expression(u.update)
                .condition_expression(u.condition)
                .set_expression_attribute_names(u.expr.names())
                .set_expression_attribute_values(u.expr.values())
                .return_values(ReturnValue::AllNew)
                .send()
                .await;
            match res {
                Ok(out) => return decode(out.attributes().unwrap_or(&HashMap::new())),
                Err(err) => match err.into_service_error() {
                    e if e.is_conditional_check_failed_exception() => {
                        match self.put(seed, &Condition::IfAbsent, now).await {
                            Ok(()) => return self.read(seed.table, &seed.key, now).await,
                            Err(Error::ConditionFailed) => continue,
                            Err(e) => return Err(e),
                        }
                    }
                    e => return Err(backend_err(e)),
                },
            }
        }
        Err(Error::Backend("add kept racing an expiring item".into()))
    }

    /// Deletes the item only if it is expired at `now` (else leaves it).
    async fn delete_expired(&self, table: &'static str, key: &Key, now: i64) -> Result<(), Error> {
        let mut e = Expr::default();
        let (ttl, now) = (e.name(TTL), e.value(now_attr(now)));
        let res = self
            .client
            .delete_item()
            .table_name(&self.table)
            .set_key(Some(primary_key(table, key)))
            .condition_expression(format!("{ttl} <= {now}"))
            .set_expression_attribute_names(e.names())
            .set_expression_attribute_values(e.values())
            .send()
            .await;
        match res {
            Ok(_) => Ok(()),
            Err(err) => match err.into_service_error() {
                e if e.is_conditional_check_failed_exception() => Ok(()),
                e => Err(backend_err(e)),
            },
        }
    }

    /// Physical `ExclusiveStartKey` for a logical cursor `(sort, primary key)`.
    fn start_key(
        &self,
        q: &RawQuery,
        (sort, key): &(String, Key),
    ) -> HashMap<String, AttributeValue> {
        match q.index {
            None => primary_key(q.table, &Key::new(&q.partition, sort)),
            Some(slot) => {
                let mut m = primary_key(q.table, key);
                m.insert(gsi_pk(slot), s(index_pk(q.table, slot, &q.partition)));
                m.insert(gsi_sk(slot), s(sk(q.table, sort)));
                m
            }
        }
    }

    /// Logical cursor for a `LastEvaluatedKey`.
    fn cursor(&self, q: &RawQuery, k: &HashMap<String, AttributeValue>) -> Result<Cursor, Error> {
        let prefix = format!("{}#", q.table);
        let attr = |name: &str| {
            k.get(name)
                .and_then(|v| v.as_s().ok())
                .and_then(|v| v.strip_prefix(&prefix))
                .map(str::to_owned)
                .ok_or_else(|| Error::Backend(format!("unexpected last key attribute {name}")))
        };
        let key = Key::new(attr(PK)?, attr(SK)?);
        let sort = match q.index {
            None => key.sort.clone(),
            Some(slot) => attr(&gsi_sk(slot))?,
        };
        encode_cursor(&sort, &key)
    }

    async fn read(&self, table: &'static str, key: &Key, now: i64) -> Result<Stored, Error> {
        self.get(table, key, now)
            .await?
            .ok_or_else(|| Error::Backend("item vanished after write".into()))
    }

    fn transact_item(&self, w: &Write, now: i64) -> Result<TransactWriteItem, Error> {
        Ok(match w {
            Write::Put { row, condition } => {
                let mut e = Expr::default();
                let cond = put_condition(condition, &mut e, now);
                TransactWriteItem::builder()
                    .put(
                        Put::builder()
                            .table_name(&self.table)
                            .set_item(Some(encode(row)?))
                            .set_condition_expression(cond)
                            .set_expression_attribute_names(e.names())
                            .set_expression_attribute_values(e.values())
                            .build()
                            .map_err(backend_err)?,
                    )
                    .build()
            }
            Write::Add { seed, attr, delta } => {
                let u = add_update(seed, attr, *delta, now)?;
                TransactWriteItem::builder()
                    .update(
                        Update::builder()
                            .table_name(&self.table)
                            .set_key(Some(u.key))
                            .update_expression(u.update)
                            .condition_expression(u.condition)
                            .set_expression_attribute_names(u.expr.names())
                            .set_expression_attribute_values(u.expr.values())
                            .build()
                            .map_err(backend_err)?,
                    )
                    .build()
            }
            Write::Delete { table, key } => TransactWriteItem::builder()
                .delete(
                    Delete::builder()
                        .table_name(&self.table)
                        .set_key(Some(primary_key(table, key)))
                        .build()
                        .map_err(backend_err)?,
                )
                .build(),
        })
    }
}

#[async_trait]
impl Backend for Dynamo {
    async fn get(&self, table: &'static str, key: &Key, now: i64) -> Result<Option<Stored>, Error> {
        let out = self
            .client
            .get_item()
            .table_name(&self.table)
            .set_key(Some(primary_key(table, key)))
            .consistent_read(true)
            .send()
            .await
            .map_err(backend_err)?;
        match out.item() {
            Some(m) if !expired(m, now) => Ok(Some(decode(m)?)),
            _ => Ok(None),
        }
    }

    async fn query(&self, q: RawQuery, now: i64) -> Result<RawPage, Error> {
        let mut e = Expr::default();
        let (pk_attr, sk_attr, partition) = match q.index {
            None => (PK.to_string(), SK.to_string(), pk(q.table, &q.partition)),
            Some(slot) => (
                gsi_pk(slot),
                gsi_sk(slot),
                index_pk(q.table, slot, &q.partition),
            ),
        };
        let (pn, pv) = (e.name(&pk_attr), e.value(s(partition)));
        let mut cond = format!("{pn} = {pv}");
        let sort = |e: &mut Expr, v: &str| e.value(s(sk(q.table, v)));
        let skn = e.name(&sk_attr);
        match &q.range {
            Range::All => {
                // Every sort key of the table starts with `<table>#`.
                let p = sort(&mut e, "");
                cond.push_str(&format!(" AND begins_with({skn}, {p})"));
            }
            Range::Prefix(p) => {
                let p = sort(&mut e, p);
                cond.push_str(&format!(" AND begins_with({skn}, {p})"));
            }
            Range::Between(a, b) => {
                let (a, b) = (sort(&mut e, a), sort(&mut e, b));
                cond.push_str(&format!(" AND {skn} BETWEEN {a} AND {b}"));
            }
            Range::AtLeast(a) => {
                let a = sort(&mut e, a);
                cond.push_str(&format!(" AND {skn} >= {a}"));
            }
            Range::AtMost(b) => {
                let b = sort(&mut e, b);
                cond.push_str(&format!(" AND {skn} <= {b}"));
            }
        }
        // The cursor is logical (`backend::encode_cursor`); the physical start
        // key is rebuilt here, always inside the queried partition.
        let mut start = match &q.after {
            None => None,
            Some(c) => Some(self.start_key(&q, &decode_cursor(c)?)),
        };
        // DynamoDB applies `Limit` before the expiry filter, so keep reading
        // until the page is full (or the partition ends), like the memory impl.
        let mut items: Vec<Stored> = Vec::new();
        let next = loop {
            let limit = q
                .limit
                .map(|l| i32::try_from(l.max(1) - items.len()).unwrap_or(i32::MAX));
            let out = self
                .client
                .query()
                .table_name(&self.table)
                .set_index_name(q.index.map(gsi_name))
                .set_consistent_read(q.index.is_none().then_some(true))
                .key_condition_expression(cond.clone())
                .set_expression_attribute_names(e.names())
                .set_expression_attribute_values(e.values())
                .scan_index_forward(!q.reverse)
                .set_limit(limit)
                .set_exclusive_start_key(start.take())
                .send()
                .await
                .map_err(|err| {
                    let validation = err
                        .as_service_error()
                        .and_then(|e| e.code())
                        .is_some_and(|c| c == "ValidationException");
                    if validation && q.after.is_some() {
                        Error::Invalid("bad cursor".into())
                    } else {
                        backend_err(err)
                    }
                })?;
            for m in out.items().iter().filter(|m| !expired(m, now)) {
                items.push(decode(m)?);
            }
            match out.last_evaluated_key() {
                None => break None,
                Some(k) if q.limit.is_some_and(|l| items.len() < l.max(1)) => {
                    start = Some(k.clone());
                }
                Some(k) => break Some(self.cursor(&q, k)?),
            }
        };
        Ok(RawPage { items, next })
    }

    async fn write(&self, write: Write, now: i64) -> Result<Option<Stored>, Error> {
        match &write {
            Write::Put { row, condition } => {
                self.put(row, condition, now).await?;
                Ok(Some(Stored {
                    item: row.item.clone(),
                    version: row.version.clone(),
                }))
            }
            Write::Add { seed, attr, delta } => self.add(seed, attr, *delta, now).await.map(Some),
            Write::Delete { table, key } => {
                self.client
                    .delete_item()
                    .table_name(&self.table)
                    .set_key(Some(primary_key(table, key)))
                    .send()
                    .await
                    .map_err(backend_err)?;
                Ok(None)
            }
        }
    }

    async fn transact(&self, writes: Vec<Write>, now: i64) -> Result<(), Error> {
        // An add fails its condition only when an expired (not yet deleted)
        // item is in the way. Then drop those items and try again, so a
        // transaction add on an expired item starts from the seed, the same
        // as `Table::add` and the memory impl.
        for _ in 0..3 {
            let items = writes
                .iter()
                .map(|w| self.transact_item(w, now))
                .collect::<Result<Vec<_>, _>>()?;
            let res = self
                .client
                .transact_write_items()
                .set_transact_items(Some(items))
                .send()
                .await;
            let reasons = match res {
                Ok(_) => return Ok(()),
                Err(err) => match err.into_service_error() {
                    aws_sdk_dynamodb::operation::transact_write_items::TransactWriteItemsError::TransactionCanceledException(e)
                        if e
                            .cancellation_reasons()
                            .iter()
                            .any(|r| r.code() == Some("ConditionalCheckFailed")) =>
                    {
                        e.cancellation_reasons().to_vec()
                    }
                    e => return Err(backend_err(e)),
                },
            };
            let failed = |i: usize| {
                reasons
                    .get(i)
                    .is_some_and(|r| r.code() == Some("ConditionalCheckFailed"))
            };
            let expired_adds: Vec<&Row> = writes
                .iter()
                .enumerate()
                .filter_map(|(i, w)| match w {
                    Write::Add { seed, .. } if failed(i) => Some(seed),
                    _ => None,
                })
                .collect();
            let other_failed = writes
                .iter()
                .enumerate()
                .any(|(i, w)| failed(i) && !matches!(w, Write::Add { .. }));
            if expired_adds.is_empty() || other_failed {
                return Err(Error::ConditionFailed);
            }
            for seed in expired_adds {
                self.delete_expired(seed.table, &seed.key, now).await?;
            }
        }
        Err(Error::Backend(
            "transaction kept racing an expiring item".into(),
        ))
    }
}
