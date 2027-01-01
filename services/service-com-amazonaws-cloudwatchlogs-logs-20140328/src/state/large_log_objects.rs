// SPDX-License-Identifier: CC0-1.0

//! LARGE LOG OBJECTS: the parts of an ingested log event that did not fit the event, what
//! stands in their place, and what a reader fetches them back by.
//!
//! The rule is the one `GetLogObject` documents for the OpenTelemetry ingestion it serves
//! pointers for: "when log events contain fields that would cause the total event size to
//! exceed 1MB […] the excess portions are stored as Large Log Objects (LLOs) and these fields
//! are processed separately and LLO reference system fields (in the format
//! `@ptr.$[path.to.field]`) are added". So an ingested record past that ceiling is neither
//! refused nor stored whole:
//!
//! * the fields that take it past the ceiling KEEP what fits, closed by the marker that says
//!   so ([`TRUNCATION_MARK`], [`split`]), so the stored event is a log event of the size the
//!   service holds and a reader of the stream sees the leading part of each one and that it
//!   is not the whole;
//! * each of those fields is stored WHOLE as one large log object, under a pointer this
//!   service minted ([`Store::put`]) — a read of the object answers the field as the client
//!   logged it rather than the remainder the stored event does not carry;
//! * a reference field named for that field's path ([`reference_field`]) carries that pointer,
//!   which is the `logObjectPointer` `GetLogObject` resolves ([`Store::get`]) — so every part
//!   of the record is still reachable, and a client only ever round-trips a token.
//!
//! An object belongs to the LOG GROUP the record was ingested into, so a `DeleteLogGroup` takes
//! that group's objects with it ([`Store::remove_group`]): the objects are parts of that group's
//! events, and deleting a group removes its events. A pointer to one then addresses nothing,
//! exactly as a pointer past its validity does.
//!
//! EMULATOR POLICY, stated here because it is visible to a client: this store holds at most
//! [`MAX_OBJECTS`] objects and [`MAX_STORED_BYTES`] of their bytes, and the OLDEST objects are
//! dropped to stay inside that ceiling — the same thing a caller observes when a pointer has
//! passed its validity on the real service, where a pointer "past its validity" no longer
//! resolves. Only the dropped objects become unreachable; the events that reference them keep
//! the part that was stored in them.

use std::collections::BTreeMap;

use ::serde_json::{Map, Value};

/// What a TRUNCATED field closes with: the marker CloudWatch Logs leaves in place of the
/// portion it moved into a large log object, so a reader of the stored event can tell a field
/// that was cut from one a caller logged whole.
pub const TRUNCATION_MARK: &str = "...[TRUNCATED]";

/// What a reference field's NAME opens with: `@ptr.` and the SELECTOR of the field it stands
/// for, as `GetLogObject` publishes the format — "LLO reference system fields (in the format
/// `@ptr.$[path.to.field]`)", where `$` is the record the path is read from and each segment of
/// that path is named in brackets.
const REFERENCE_FIELD_PREFIX: &str = "@ptr.$";

/// What a large log object's pointer is written as: the pointer's own payload in base64 and
/// nothing else, the form CloudWatch Logs hands one out in — so nothing of this service's
/// internal structure is readable on the wire, a client only ever round-trips the token, and
/// the value a reference field carries decodes as the base64 a reader of one expects.
///
/// What that payload STATES it addresses is [`POINTER_KIND`], so a token minted for something
/// else does not resolve here.
const POINTER_KIND: &str = "logObject";

/// How many bytes a reference field's VALUE is allowed to take, which is what [`split`]
/// reserves for each pointer it does not know the length of yet: `LogObjectPointer` is
/// `@length(min: 1, max: 512)`, so no pointer this service may hand out is longer.
const MAX_POINTER_BYTES: usize = 512;

/// How many large log objects this store holds at once (see the module docs).
pub const MAX_OBJECTS: usize = 1_000;

/// How many bytes of large log objects it holds at once (see the module docs).
pub const MAX_STORED_BYTES: usize = 256 * 1_024 * 1_024;

/// The reference field that carries the pointer to the field at `path`: `@ptr.` and that
/// field's own selector, the format `GetLogObject` publishes — each SEGMENT of the path named in
/// brackets, so the field a reference stands for is read off its name whatever the segment
/// itself spells (`["body"]` is `@ptr.$['body']`, and one attribute of a record is
/// `@ptr.$['attributes']['<key>']`).
///
/// The path is the LIST of the members that reach the field, not a joined string: an OTLP
/// attribute's key carries dots of its own (`http.request.method`), so a joined form could not
/// be read back as the members it names.
#[must_use]
pub fn reference_field(path: &[String]) -> String {
    let selected: String = path
        .iter()
        .map(|segment| format!("['{segment}']"))
        .collect();
    format!("{REFERENCE_FIELD_PREFIX}{selected}")
}

/// Whether `field` is one of the reference fields above — a field this service ADDED to the
/// record it stored, rather than a key the client's own payload carried.
///
/// Discovery reads a stored record's members as the fields a query sees, and a key of the
/// payload that opens with the prefix of a generated field is discovered with a further one
/// in front of it; a reference field is already a field CloudWatch Logs generates ("LLO
/// reference system fields … are added"), so it is reported under the very name
/// [`reference_field`] gave it and `GetLogObject` resolves its value through.
#[must_use]
pub fn is_reference_field(field: &str) -> bool {
    field.starts_with(REFERENCE_FIELD_PREFIX)
}

/// One stored large log object: the log group whose event it is part of, and the field's own
/// text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StoredObject {
    /// The log group the record carrying this field was ingested into, so the object goes when
    /// that group does ([`Store::remove_group`]).
    log_group: String,
    /// The field's text, as the client logged it.
    content: String,
}

/// The large log objects this account holds, each under the pointer it was minted with.
#[derive(Debug, Default)]
pub struct Store {
    /// The objects, keyed by the id the pointer carries. A `BTreeMap` keyed by the minting
    /// sequence, so the OLDEST object is the first entry and eviction is a lookup rather than
    /// a scan.
    objects: BTreeMap<u64, StoredObject>,
    /// The bytes `objects` holds, so the byte ceiling is enforced without re-summing it.
    stored_bytes: usize,
    /// Monotonic counter behind the pointers this store mints, so no object ever takes an id
    /// an earlier one used — including after that earlier object has been evicted.
    next_seq: u64,
}

impl Store {
    /// Whether `pointer` is a pointer THIS SERVICE mints for a large log object at all — the
    /// token's own form, read without asking whether the object it addresses is still held.
    ///
    /// It is what tells a pointer addressing an object this account no longer holds (a log
    /// group that has been deleted, an object evicted past the store's ceiling) from a value
    /// that is no log object pointer of this service's: the first is a read of something that
    /// is not there, the second a parameter in no form this operation takes
    /// (`crate::ops::get_log_object`).
    #[must_use]
    pub fn is_pointer(pointer: &str) -> bool {
        pointer_id(pointer).is_some()
    }

    /// Store `content` as one large log object of the log group `log_group` and mint the
    /// pointer that addresses it, dropping the OLDEST objects to stay inside the store's
    /// ceilings (see the module docs).
    pub fn put(&mut self, log_group: &str, content: String) -> String {
        let id = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.stored_bytes = self.stored_bytes.saturating_add(content.len());
        self.objects.insert(
            id,
            StoredObject {
                log_group: log_group.to_string(),
                content,
            },
        );
        while self.objects.len() > MAX_OBJECTS || self.stored_bytes > MAX_STORED_BYTES {
            let Some(oldest) = self.objects.keys().next().copied() else {
                break;
            };
            // The object just stored is the newest, so it is evicted only when it alone is
            // past the byte ceiling — in which case nothing smaller would fit either.
            if let Some(dropped) = self.objects.remove(&oldest) {
                self.stored_bytes = self.stored_bytes.saturating_sub(dropped.content.len());
            }
        }
        pointer_for(id)
    }

    /// The object `pointer` addresses and the LOG GROUP whose event it is part of, or `None`
    /// for a pointer this store did not mint, one whose object it no longer holds, and one
    /// minted for something other than a large log object.
    ///
    /// The group is what a READ of the object is decided against: the object is part of one of
    /// that group's events, so the permission to read it is the permission on that group
    /// (`crate::ops::get_log_object`).
    #[must_use]
    pub fn object(&self, pointer: &str) -> Option<(&str, &str)> {
        let object = self.objects.get(&pointer_id(pointer)?)?;
        Some((object.log_group.as_str(), object.content.as_str()))
    }

    /// The object `pointer` addresses, without the log group it belongs to
    /// ([`Store::object`]).
    #[must_use]
    pub fn get(&self, pointer: &str) -> Option<&str> {
        self.object(pointer).map(|(_, content)| content)
    }

    /// Drop every object of the log group `log_group`, so the pointers its events carried
    /// address nothing once that group is gone.
    pub fn remove_group(&mut self, log_group: &str) {
        let mut freed = 0usize;
        self.objects.retain(|_, object| {
            let kept = object.log_group != log_group;
            if !kept {
                freed = freed.saturating_add(object.content.len());
            }
            kept
        });
        self.stored_bytes = self.stored_bytes.saturating_sub(freed);
    }
}

/// The pointer addressing the object held under `id`.
fn pointer_for(id: u64) -> String {
    let payload = ::serde_json::json!({ "kind": POINTER_KIND, "id": id });
    ::aws_smithy_types::base64::encode(
        ::serde_json::to_vec(&payload).expect("a log object pointer's payload serialises"),
    )
}

/// The object id `pointer` carries. `None` for anything else — a token that is not base64 at
/// all, and a payload that states another kind of pointer, such as the `@ptr` of a log RECORD
/// ([`super::insights::log_record_pointer`]).
fn pointer_id(pointer: &str) -> Option<u64> {
    let bytes = ::aws_smithy_types::base64::decode(pointer).ok()?;
    let payload: Value = ::serde_json::from_slice(&bytes).ok()?;
    if payload.get("kind")?.as_str()? != POINTER_KIND {
        return None;
    }
    payload.get("id")?.as_u64()
}

/// A record whose oversized fields have been moved out, and the fields to store as objects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    /// The record as it is STORED: the oversized fields keeping what fits, and one reference
    /// field per moved field carrying an EMPTY pointer for the caller to fill in with the one
    /// it got back from [`Store::put`].
    pub document: Value,
    /// Each moved field, with the path it came from — in the order the reference fields were
    /// added, which is the order the caller stores them in.
    pub excesses: Vec<Excess>,
}

/// One moved field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excess {
    /// The members that reach the field it came from, as its reference field names them
    /// ([`reference_field`]) — a LIST, because a member's own name may carry the character a
    /// joined path would separate them with.
    pub path: Vec<String>,
    /// The WHOLE text of that field, as the client logged it: the object a reader fetches by
    /// the pointer answers the field itself, of which the stored event carries the leading
    /// part alone (see the module docs).
    pub content: String,
}

/// Move the oversized fields out of `document` so the record fits `limit` bytes, as the module
/// docs state the rule.
///
/// WHICH fields are moved: the fields of the record that carry TEXT, wherever they sit in it
/// ([`widest_content_fields`]), taken WIDEST first — so the fewest fields are split and a record
/// whose size is one big field keeps every other field whole. A record already inside the limit
/// is returned untouched and owes no object, and so is one that cannot be brought inside it by
/// splitting at most [`MAX_SPLIT_FIELDS`] fields: such a record is a log event larger than the
/// service stores, which the ingestion refuses as one.
///
/// HOW MUCH each moved field keeps: what is left of the limit once the rest of the record, the
/// reference fields and the truncation markers are counted, shared equally between the moved
/// fields, cut at a character boundary. The budget counts [`MAX_POINTER_BYTES`] for every
/// reference field, because the pointers are minted after the split, so the stored record is
/// inside the limit whatever pointer the caller fills in.
///
/// WHAT IT COSTS is bounded by the record and not by what the record carries: the document is
/// serialised ONCE to measure it, the widest fields are selected in one pass holding at most
/// [`MAX_SPLIT_FIELDS`] of them, and the built record is measured again at most
/// [`MAX_BUDGET_PASSES`] times — so a record of many small attributes drives a constant number
/// of serialisations rather than one per attribute.
#[must_use]
pub fn split(document: &Value, limit: usize) -> Split {
    let untouched = Split {
        document: document.clone(),
        excesses: Vec::new(),
    };
    let serialised = document.to_string().len();
    if serialised <= limit {
        return untouched;
    }
    let Some(object) = document.as_object() else {
        return untouched;
    };
    // The fields that carry content, widest first and at most as many as a record is split at.
    let widest = widest_content_fields(object);
    if widest.is_empty() {
        return untouched;
    }
    // How many of them have to move, counted from the ONE measurement above: moving a field
    // frees what its value costs in the serialised record, and costs the reference field and
    // the marker that stand in for it. The reference fields are counted for the whole cap up
    // front, so the test gets easier with every field moved and the search terminates.
    let overhead = reserved(widest.len());
    let mut freed = 0usize;
    let mut moving = 0usize;
    for (_, cost) in &widest {
        freed = freed.saturating_add(*cost);
        moving += 1;
        if serialised.saturating_sub(freed).saturating_add(overhead) <= limit {
            break;
        }
    }
    // What is left of the limit for the values that move, shared between them. A record the
    // cap cannot bring inside the limit is left whole.
    let kept = serialised.saturating_sub(freed).saturating_add(overhead);
    if kept > limit {
        return untouched;
    }
    let mut budget = (limit - kept) / moving;
    // The kept prefix is measured as it is STORED: a character a JSON string escapes costs
    // more serialised than it does in bytes, so the built record is measured and the budget
    // halved until it fits — which it does by the test above once the budget reaches zero.
    for _ in 0..MAX_BUDGET_PASSES {
        let Some(split) = stored_record(object, &widest[..moving], budget) else {
            // A field the walk selected that cannot be written back addresses nothing to
            // truncate, so there is no split of this record to make: it is left WHOLE rather
            // than stored with a reference field standing for a field nothing moved.
            return untouched;
        };
        if split.document.to_string().len() <= limit {
            return split;
        }
        if budget == 0 {
            break;
        }
        budget /= 2;
    }
    // A record even the zero budget leaves over the ceiling — one whose reference fields alone
    // cost more than the limit has left — is left WHOLE, as the rule above states: the
    // ingestion then refuses it as the oversized log event it is, rather than storing a
    // "split" record that is still past the ceiling.
    untouched
}

/// `object` with each field of `moving` truncated to `budget` bytes, closed by the truncation
/// marker and followed by the reference field that stands for it — which the caller fills in
/// with the pointer the field was stored under. `None` when a field of `moving` cannot be read
/// back out of the record, so there is nothing of it to truncate.
///
/// What MOVES is the field's whole text: the object a pointer resolves to answers the field as
/// the client logged it (see the module docs), and the stored record keeps its leading part.
fn stored_record(
    object: &Map<String, Value>,
    moving: &[(Vec<String>, usize)],
    budget: usize,
) -> Option<Split> {
    let kept_bytes = budget.saturating_sub(TRUNCATION_MARK.len());
    let mut stored = object.clone();
    let mut excesses = Vec::new();
    for (path, _) in moving {
        let value = field_at(object, path)?.to_string();
        let at = floor_boundary(&value, kept_bytes);
        let keep = value.get(..at)?;
        if !set_field(&mut stored, path, &format!("{keep}{TRUNCATION_MARK}")) {
            return None;
        }
        stored.insert(reference_field(path), Value::String(String::new()));
        excesses.push(Excess {
            path: path.clone(),
            content: value.clone(),
        });
    }
    Some(Split {
        document: Value::Object(stored),
        excesses,
    })
}

/// How many fields one record is split at, at most.
///
/// A record is split at as few fields as it takes ([`split`]), and never at more than this:
/// what one request may drive has to be bounded by the SERVICE rather than by how many fields a
/// caller wrote, so the work a split costs is bounded by a constant. A record the widest this
/// many fields cannot bring inside the ceiling is a log event larger than the service stores,
/// which the ingestion refuses as one.
pub const MAX_SPLIT_FIELDS: usize = 32;

/// How many times the built record is measured before the budget is taken to zero
/// ([`split`]): each pass halves the budget, so a handful of passes reaches it.
const MAX_BUDGET_PASSES: usize = 8;

/// How many bytes the reference fields of `moved` fields take at most: the member name of each
/// one plus the longest pointer that may fill it, the JSON punctuation around both, and the
/// marker the truncated field closes with.
fn reserved(moved: usize) -> usize {
    /// The quotes, the colon and the comma one member of a JSON object is written with.
    const MEMBER_PUNCTUATION_BYTES: usize = 6;
    /// The longest path a reference field may name, which bounds its member name.
    const MAX_PATH_BYTES: usize = 256;
    moved.saturating_mul(
        REFERENCE_FIELD_PREFIX.len()
            + MAX_PATH_BYTES
            + MAX_POINTER_BYTES
            + MEMBER_PUNCTUATION_BYTES
            + TRUNCATION_MARK.len(),
    )
}

/// The WIDEST fields of a stored record that carry TEXT, widest first: every string value the
/// record holds at a member of its own or at a member of an object nested under one, each with
/// the members that reach it and what its value costs in the serialised record.
///
/// WHICH fields these are is read off the record rather than named: what takes a record past
/// the ceiling is the text a caller logged, and a client logs text wherever its instrumentation
/// puts it — the record's own value, one of its attributes, a value nested inside either. A
/// field whose value is not text carries no portion to move: a number or a flag is a handful of
/// bytes whatever it states, and an element of a LIST is not a member a reference field can name.
///
/// The path is the LIST of those members rather than a joined string, because a member's own
/// name may carry any character at all — an OTLP attribute's key is written `http.request.method`
/// — so only the list says which members a field sits under ([`reference_field`]).
///
/// At most [`MAX_SPLIT_FIELDS`] of them are held, and at most [`MAX_VISITED_VALUES`] values are
/// looked at, so a record carrying many fields costs this one bounded walk and nothing per
/// field beyond it.
fn widest_content_fields(object: &Map<String, Value>) -> Vec<(Vec<String>, usize)> {
    let mut widest: Vec<(Vec<String>, usize)> = Vec::with_capacity(MAX_SPLIT_FIELDS);
    let mut pending: Vec<(Vec<String>, &Value)> = object
        .iter()
        .map(|(key, value)| (vec![key.clone()], value))
        .collect();
    let mut visited = 0usize;
    while let Some((path, value)) = pending.pop() {
        visited += 1;
        if visited > MAX_VISITED_VALUES {
            break;
        }
        match value {
            // A nested object's members are fields of the record too, each named by the members
            // that reach it ([`reference_field`] spells every one of them).
            Value::Object(members) => {
                for (key, nested) in members {
                    let mut deeper = path.clone();
                    deeper.push(key.clone());
                    pending.push((deeper, nested));
                }
            }
            Value::String(text) => {
                // What the value costs in the serialised record: its own bytes and the quotes
                // around them, which is what moving it frees.
                let cost = text.len().saturating_add(2);
                let at = widest
                    .iter()
                    .position(|(held, held_cost)| (*held_cost, held) < (cost, &path));
                match at {
                    Some(at) => widest.insert(at, (path, cost)),
                    None if widest.len() < MAX_SPLIT_FIELDS => widest.push((path, cost)),
                    None => continue,
                }
                widest.truncate(MAX_SPLIT_FIELDS);
            }
            _ => {}
        }
    }
    widest
}

/// How many values one split looks at, at most: the walk is over a record a client wrote, so
/// what it costs is bounded by the service rather than by how many values that record nests.
const MAX_VISITED_VALUES: usize = 10_000;

/// The text the record holds at `path`, for a path [`widest_content_fields`] produced: each
/// member of the list names a member of the object the one before it reached.
fn field_at<'a>(object: &'a Map<String, Value>, path: &[String]) -> Option<&'a str> {
    let (first, nested) = path.split_first()?;
    let mut value = object.get(first)?;
    for member in nested {
        value = value.as_object()?.get(member)?;
    }
    value.as_str()
}

/// Set the field at `path` to `value`, for a path [`widest_content_fields`] produced, and answer
/// whether it was set: a path whose members the record does not hold addresses no field, and
/// nothing is written for it.
fn set_field(object: &mut Map<String, Value>, path: &[String], value: &str) -> bool {
    let Some((last, holders)) = path.split_last() else {
        return false;
    };
    let mut holder = object;
    for member in holders {
        let Some(nested) = holder.get_mut(member).and_then(Value::as_object_mut) else {
            return false;
        };
        holder = nested;
    }
    holder.insert(last.clone(), Value::String(value.to_string()));
    true
}

/// The largest index at or below `at` that is a character boundary of `text`, so a field is
/// never cut through the middle of a character. `text.len()` when `at` is past its end.
fn floor_boundary(text: &str, at: usize) -> usize {
    if at >= text.len() {
        return text.len();
    }
    let mut at = at;
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One stored record: a body, and the attributes stored beside it — the map
    /// [`super::super::open_telemetry::stored_record_document`] stores them as.
    fn record(body: &str, attributes: &[(&str, &str)]) -> Value {
        let mut document = Map::new();
        document.insert("body".to_string(), Value::String(body.to_string()));
        if !attributes.is_empty() {
            document.insert(
                "attributes".to_string(),
                Value::Object(
                    attributes
                        .iter()
                        .map(|(key, value)| {
                            ((*key).to_string(), Value::String((*value).to_string()))
                        })
                        .collect(),
                ),
            );
        }
        Value::Object(document)
    }

    /// RULE: a record inside the limit is stored whole and owes no object; one past it keeps
    /// what fits, owes the WHOLE text of each field that moved, and carries a reference field
    /// for each.
    #[test]
    fn a_record_past_the_limit_keeps_what_fits() {
        let limit = 4_096;
        // (case, the record, how many fields move)
        let rows: Vec<(&str, Value, usize)> = vec![
            ("a small record", record("hello", &[("Host", "i-0")]), 0),
            (
                "a record at the limit",
                record(&"b".repeat(limit - 64), &[]),
                0,
            ),
            ("one oversized body", record(&"b".repeat(limit * 4), &[]), 1),
            (
                "one oversized attribute",
                record("hello", &[("big", &"a".repeat(limit * 4))]),
                1,
            ),
            (
                "two fields that together pass the limit",
                record(
                    &"b".repeat(limit),
                    &[("big", &"a".repeat(limit)), ("Host", "i-0")],
                ),
                2,
            ),
            (
                "an oversized field nested under members of its own",
                ::serde_json::json!({
                    "body": "hello",
                    "resource": {"attributes": {"payload": "n".repeat(limit * 4)}},
                }),
                1,
            ),
            // An attribute's key carries dots of its own, which is how instrumentation names
            // one: the member is `http.request.body`, not three members.
            (
                "an oversized attribute whose key carries the path separator",
                record(
                    "hello",
                    &[("http.request.body", &"h".repeat(limit * 4))],
                ),
                1,
            ),
            (
                "an oversized field under a nested member whose key carries it too",
                ::serde_json::json!({
                    "body": "hello",
                    "resource": {"attributes": {"db.statement": "s".repeat(limit * 4)}},
                }),
                1,
            ),
        ];
        for (case, document, moved) in rows {
            let split = split(&document, limit);
            assert_eq!(
                split.excesses.len(),
                moved,
                "case {case:?}: expected {moved} field(s) to move, got {:?}",
                split
                    .excesses
                    .iter()
                    .map(|excess| excess.path.clone())
                    .collect::<Vec<Vec<String>>>()
            );
            let stored = split.document.to_string().len();
            assert!(
                stored <= limit,
                "case {case:?}: the stored record must fit {limit}, got {stored}"
            );
            if moved == 0 {
                assert_eq!(
                    split.document, document,
                    "case {case:?}: a record inside the limit is stored whole"
                );
                continue;
            }
            for excess in &split.excesses {
                let reference = split
                    .document
                    .get(reference_field(&excess.path))
                    .and_then(Value::as_str);
                assert_eq!(
                    reference,
                    Some(""),
                    "case {case:?}: expected a reference field for {:?}, got {reference:?}",
                    excess.path
                );
                assert!(
                    !excess.content.is_empty(),
                    "case {case:?}: the field at {:?} owes its text",
                    excess.path
                );
                // The field the path names is the one that moved: the stored record keeps its
                // leading part, said to be cut, under the very members it sat at.
                let kept = field_at(
                    split.document.as_object().expect("the record is an object"),
                    &excess.path,
                )
                .unwrap_or_default();
                assert!(
                    kept.ends_with(TRUNCATION_MARK)
                        && excess
                            .content
                            .starts_with(kept.strip_suffix(TRUNCATION_MARK).unwrap_or_default()),
                    "case {case:?}: the field at {:?} keeps the leading part of its text, got \
                     {} bytes",
                    excess.path,
                    kept.len()
                );
            }
        }
    }

    /// RULE: the object holds the WHOLE field and the stored record keeps its leading part,
    /// said to be cut — nothing of what a caller logged is lost and nothing is invented.
    #[test]
    fn the_object_holds_the_whole_field_the_record_keeps_the_leading_part() {
        let limit = 2_048;
        let body: String = ('a'..='z').cycle().take(limit * 3).collect();
        let split = split(&record(&body, &[]), limit);
        let kept = split
            .document
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let moved = &split.excesses.first().expect("the body moved").content;
        assert!(
            kept.ends_with(TRUNCATION_MARK),
            "case \"one oversized body\": the stored field says it was cut, got {:?}",
            &kept[kept.len().saturating_sub(32)..]
        );
        let stored = kept.strip_suffix(TRUNCATION_MARK).unwrap_or_default();
        assert_eq!(
            moved, &body,
            "case \"one oversized body\": the object holds the whole field, got {} bytes \
             against {}",
            moved.len(),
            body.len()
        );
        assert!(
            !stored.is_empty() && body.starts_with(stored),
            "case \"one oversized body\": the stored event keeps the leading part, got {:?}",
            &stored[..stored.len().min(32)]
        );
    }

    /// RULE: a pointer resolves to the object it was minted for, and nothing else resolves —
    /// and an object resolves only while the log group whose event it is part of is held.
    #[test]
    fn a_pointer_resolves_only_to_the_object_it_was_minted_for() {
        let mut store = Store::default();
        let first = store.put("/objects/one", "first".to_string());
        let second = store.put("/objects/two", "second".to_string());
        for (case, pointer, expected) in [
            ("the first object", first.clone(), Some("first")),
            ("the second object", second.clone(), Some("second")),
            ("a token in no scheme", "not-a-pointer".to_string(), None),
            (
                "a pointer of another kind",
                super::super::insights::log_record_pointer("group", "stream", 1, 2),
                None,
            ),
            (
                "a pointer whose payload is not base64",
                "!!!".to_string(),
                None,
            ),
        ] {
            let resolved = store.get(&pointer);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
        assert_ne!(
            first, second,
            "case \"two objects\": each object takes a pointer of its own"
        );
        // Every pointer fits the member a caller presents it in (`LogObjectPointer`, 1..512).
        for (case, pointer) in [("the first", &first), ("the second", &second)] {
            assert!(
                (1..=MAX_POINTER_BYTES).contains(&pointer.len()),
                "case {case:?}: a pointer must fit the modelled bound, got {} bytes",
                pointer.len()
            );
        }
        // Taking one group's objects away leaves every other group's resolving.
        store.remove_group("/objects/one");
        for (case, pointer, expected) in [
            ("the deleted group's object", &first, None),
            ("another group's object", &second, Some("second")),
        ] {
            let resolved = store.get(pointer);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }
}
