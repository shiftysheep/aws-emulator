// SPDX-License-Identifier: CC0-1.0

//! What a TRANSACTION whose `TransactItems` list is past the 100-action cap is refused
//! with, driven end to end.
//!
//! RULE under test: a transactional action list past the `@length` maximum the model declares
//! for it is refused 400 `ValidationException` whose message is the constraint envelope over
//! ONE clause that QUOTES THE REJECTED LIST — in the object form this service's request
//! validator renders a structure in, every value of it taken from the request as the request
//! sent it — names the member by the path that validator builds, and states the bound that was
//! broken. Nothing the emulator COMPUTED about the request reaches the clause: not the element
//! count, not a summary of the collection, no byte total and not the operation that refused
//! it.
//!
//! It is the form the one other capped list of structures this service quotes takes
//! (`tests/all/partiql_transaction_statement_cap.rs` drives the PartiQL transaction's statement
//! list, and `tests/all/capped_list_refusal_forms.rs` stands every capped list side by side),
//! while the other END of the same bound — where there is no element to quote — keeps the
//! member-and-bound form (`tests/all/collection_cap_constraint_reports.rs` pins both ends).
//!
//! Both transaction operations declare that bound on the same member
//! (`smithy_query(query="operation", operation="TransactGetItems,TransactWriteItems")`:
//! `TransactItems` is `@required`, and `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TransactGetItemList")` and `TransactWriteItemList` are both
//! `@length{min:1,max:100}`), so both state the same member and the same bound, each over its
//! own elements.
//!
//! The rows differ along what the rule generalises over: the operation (the transactional
//! read and the transactional write), the ACTION its elements state (`Get`, `Put`, `Delete`,
//! `Update`, `ConditionCheck`, and a list mixing two of them), how far past the bound the
//! list went (one past it and half again as many), how many tables the actions name, and what
//! the items carry (a bare key, attributes of several datatypes, substitution tables). The
//! bound itself is driven AT the bound, where the call is served, and one past it.
//!
//! Every call goes over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<Operation>`) through the same `MultiServiceRouter` the
//! emulator's front doors use.

use serde_json::{json, Map, Value};

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The tables the rows address, each keyed on one string attribute.
const TABLE: &str = "TransactCap";

/// The second table, so a list naming two tables is refused the same way.
const OTHER: &str = "TransactCapOther";

/// That key attribute.
const KEY: &str = "pk";

/// The cap both transactional lists declare.
const CAP: usize = 100;

/// The member path the request validator reports that list under, as it builds a member path
/// (lowerCamel) — the path the clause that quotes the list names.
const MEMBER_PATH: &str = "transactItems";

/// The fields the service's own attribute-value object states, in the order it states them,
/// as the refusals that quote a submitted collection render them — six of them belong to no
/// member this model declares (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#AttributeValue")` gives `S N B SS NS BS M L NULL BOOL`), and
/// they are part of the frame all the same. Written out here so this suite pins the rendering
/// rather than the crate's own copy of it.
const CORAL_FIELDS: [&str; 16] = [
    "s", "n", "b", "iNT", "dECIMAL", "dOUBLE", "sS", "nS", "bS", "iNTSET", "dECIMALSET",
    "dOUBLESET", "m", "l", "nULL", "bOOL",
];

/// The field a request's attribute value renders under, for every datatype the model declares
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#AttributeValue")`).
fn coral_field(datatype: &str) -> &'static str {
    match datatype {
        "S" => "s",
        "N" => "n",
        "B" => "b",
        "SS" => "sS",
        "NS" => "nS",
        "BS" => "bS",
        "M" => "m",
        "L" => "l",
        "NULL" => "nULL",
        "BOOL" => "bOOL",
        other => panic!("the model declares no attribute datatype {other:?}"),
    }
}

/// One attribute value in that rendering: every field of the frame, with `field` carrying
/// `value` and every other one unset.
fn coral_frame(field: &str, value: &str) -> String {
    let fields: Vec<String> = CORAL_FIELDS
        .iter()
        .map(|declared| {
            if *declared == field {
                format!("{declared}={value}")
            } else {
                format!("{declared}=null")
            }
        })
        .collect();
    format!("AttributeValue({})", fields.join(", "))
}

/// One attribute value as the request sent it, rendered in that frame — a composite over the
/// rendering of its own children.
pub fn coral_value(value: &Value) -> String {
    let (datatype, carried) = value
        .as_object()
        .and_then(|members| members.iter().next())
        .unwrap_or_else(|| panic!("an attribute value states its datatype, got {value}"));
    let field = coral_field(datatype);
    let rendered = match datatype.as_str() {
        "S" | "N" | "B" => carried.as_str().unwrap_or_default().to_string(),
        "SS" | "NS" | "BS" => format!(
            "[{}]",
            carried
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .map(|text| text.as_str().unwrap_or_default().to_string())
                .collect::<Vec<String>>()
                .join(", ")
        ),
        "M" => coral_item(carried),
        "L" => format!(
            "[{}]",
            carried
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .map(coral_value)
                .collect::<Vec<String>>()
                .join(", ")
        ),
        _ => carried.to_string(),
    };
    coral_frame(field, &rendered)
}

/// An item or a key map in that rendering: `{<attribute>=<value>}`, the attributes in name
/// order, each value in the attribute-value frame.
pub fn coral_item(item: &Value) -> String {
    let entries: Vec<String> = ordered(item)
        .into_iter()
        .map(|(name, value)| format!("{name}={}", coral_value(&value)))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// A map of substitution names in that rendering: `{<token>=<name>}`, in name order.
fn coral_name_map(names: &Value) -> String {
    let entries: Vec<String> = ordered(names)
        .into_iter()
        .map(|(token, name)| format!("{token}={}", name.as_str().unwrap_or_default()))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// One JSON object's members in name order, which is the order every map of this rendering is
/// written in.
fn ordered(value: &Value) -> Vec<(String, Value)> {
    let mut entries: Vec<(String, Value)> = value
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new)
        .into_iter()
        .collect();
    entries.sort_by(|(left, _), (right, _)| left.cmp(right));
    entries
}

/// How one member of an action renders its value.
#[derive(Clone, Copy)]
enum Carried {
    /// A map of attribute values: an item, a key, or a substitution table of values.
    AttributeValues,
    /// A string the request sent as it stands.
    Text,
    /// A map of substitution names.
    Names,
}

/// One member of an action: the name the request spells it under on the wire, the field the
/// rendering writes it as, and what it carries.
type Member = (&'static str, &'static str, Carried);

/// The field the service's own request objects carry beside the members this model declares,
/// which no request of this emulator can set, so it renders unset.
const TRAILING_FIELD: &str = "workloadProfileName=null";

/// One action of a transaction as the quoted list renders it: `<Name>(<field>=<value>, …)`,
/// its members in the order the model declares them and each member the request left out
/// rendered as the unset field it is.
fn rendered_action(name: &str, action: &Value, members: &[Member]) -> String {
    let mut fields: Vec<String> = members
        .iter()
        .map(|(wire, field, carried)| {
            let rendered = match (action.get(*wire), carried) {
                (None, _) | (Some(Value::Null), _) => "null".to_string(),
                (Some(value), Carried::AttributeValues) => coral_item(value),
                (Some(value), Carried::Text) => value.as_str().unwrap_or_default().to_string(),
                (Some(value), Carried::Names) => coral_name_map(value),
            };
            format!("{field}={rendered}")
        })
        .collect();
    fields.push(TRAILING_FIELD.to_string());
    format!("{name}({})", fields.join(", "))
}

/// The members of a `Get` (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#Get")`
/// gives `Key TableName ProjectionExpression ExpressionAttributeNames`).
const GET_MEMBERS: &[Member] = &[
    ("Key", "key", Carried::AttributeValues),
    ("TableName", "tableName", Carried::Text),
    ("ProjectionExpression", "projectionExpression", Carried::Text),
    (
        "ExpressionAttributeNames",
        "expressionAttributeNames",
        Carried::Names,
    ),
];

/// The members every action of a transactional WRITE carries after the value it addresses:
/// the condition it states, its two substitution tables and the report it asks for on a
/// failed condition (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#Put")` and
/// its three siblings declare them in this order).
const CONDITION_MEMBERS: &[Member] = &[
    ("ConditionExpression", "conditionExpression", Carried::Text),
    (
        "ExpressionAttributeNames",
        "expressionAttributeNames",
        Carried::Names,
    ),
    (
        "ExpressionAttributeValues",
        "expressionAttributeValues",
        Carried::AttributeValues,
    ),
    (
        "ReturnValuesOnConditionCheckFailure",
        "returnValuesOnConditionCheckFailure",
        Carried::Text,
    ),
];

/// The members of one write action, for the member that carries the value it addresses:
/// `Item` for a put, `Key` for the other three, with the update's own expression between its
/// key and the table it names (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#Update")` gives `Key UpdateExpression TableName …`).
fn write_members(addressed: &'static str, field: &'static str, update: bool) -> Vec<Member> {
    let mut members: Vec<Member> = vec![(addressed, field, Carried::AttributeValues)];
    if update {
        members.push(("UpdateExpression", "updateExpression", Carried::Text));
    }
    members.push(("TableName", "tableName", Carried::Text));
    members.extend_from_slice(CONDITION_MEMBERS);
    members
}

/// One element of the submitted list as the clause quotes it: the element's own frame over the
/// action it states, with the actions it does not state rendered as the unset fields they are.
pub fn rendered_element(element: &Value) -> String {
    if let Some(get) = element.get("Get") {
        return format!(
            "TransactGetItem(get={})",
            rendered_action("Get", get, GET_MEMBERS)
        );
    }
    // The four actions a transactional write's element may state, in the order the model
    // declares them (`smithy_query(query="shape",
    // shape="com.amazonaws.dynamodb#TransactWriteItem")` gives `ConditionCheck Put Delete
    // Update`).
    let actions: [(&str, &str, Vec<Member>); 4] = [
        (
            "ConditionCheck",
            "conditionCheck",
            write_members("Key", "key", false),
        ),
        ("Put", "put", write_members("Item", "item", false)),
        ("Delete", "delete", write_members("Key", "key", false)),
        ("Update", "update", write_members("Key", "key", true)),
    ];
    let fields: Vec<String> = actions
        .iter()
        .map(|(wire, field, members)| match element.get(*wire) {
            Some(action) => format!("{field}={}", rendered_action(wire, action, members)),
            None => format!("{field}=null"),
        })
        .collect();
    format!("TransactWriteItem({})", fields.join(", "))
}

/// The WHOLE message a `TransactItems` list past the cap earns, on either transaction
/// operation: the envelope over one clause quoting the submitted list at the member path the
/// request validator reports it under, and the bound it broke.
///
/// Shared with the sibling suites that drive the same refusal from their own tables, so the
/// wording is stated once.
pub fn expected_cap_message(elements: &[Value]) -> String {
    format!(
        "1 validation error detected: Value '{}' at '{MEMBER_PATH}' failed to satisfy \
         constraint: Member must have length less than or equal to {CAP}",
        quoted_actions(elements)
    )
}

/// The submitted list as the clause quotes it: the rendered elements, bracketed and joined
/// the way the clause joins them, held to the ceiling the crate publishes for a quoted
/// collection.
///
/// `pub` so the sibling suites that assert the same quoting from their own rows state it from
/// here rather than keeping a second copy of the ceiling.
pub fn quoted_actions(elements: &[Value]) -> String {
    let rendered: Vec<String> = elements.iter().map(rendered_element).collect();
    quoted_up_to_the_ceiling(&format!("[{}]", rendered.join(", "))).to_string()
}

/// How much of a refused collection one clause quotes: the ceiling the crate publishes for a
/// quoted collection, read from it rather than restated here, because what it bounds is how
/// far one request can size the response rather than any part of the wording.
const QUOTED_CEILING: usize =
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_RENDERED_VALUE_BYTES;

/// `rendering` as the clause carries it: whole while it is inside that ceiling, and cut at it
/// — on a character boundary, so the message stays valid text — for a list past it.
fn quoted_up_to_the_ceiling(rendering: &str) -> &str {
    if rendering.len() <= QUOTED_CEILING {
        return rendering;
    }
    let mut end = QUOTED_CEILING;
    while !rendering.is_char_boundary(end) {
        end -= 1;
    }
    &rendering[..end]
}

/// The key of element `index` of this row's table, as a `Key` map.
fn key(index: usize) -> Value {
    json!({KEY: {"S": format!("k{index}")}})
}

/// The table element `index` names: every third one addresses the second table, so a list
/// spanning two tables is driven too.
fn table_of(index: usize) -> &'static str {
    if index.is_multiple_of(3) {
        OTHER
    } else {
        TABLE
    }
}

/// An item carrying the key of `index` and one further attribute.
fn item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "tally": {"N": index.to_string()},
    })
}

/// An item carrying attributes of several datatypes, so the refusal is driven over every
/// shape a value comes in rather than over one string.
fn wide_item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "note": {"S": format!("note {index}")},
        "tally": {"N": index.to_string()},
        "flag": {"BOOL": index.is_multiple_of(2)},
        "tags": {"SS": ["a", "b"]},
        "scores": {"NS": ["1", "2"]},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "listed": {"L": [{"S": "one"}, {"N": "2"}]},
        "nothing": {"NULL": true},
    })
}

/// The action kinds a row's elements state, each as it builds element `index`.
#[derive(Clone, Copy)]
enum Action {
    Get,
    Put,
    WidePut,
    Delete,
    Update,
    ConditionCheck,
    /// A `Put` at an even position and a `Delete` at an odd one.
    PutAndDelete,
}

impl Action {
    /// Element `index` of a list of this kind.
    fn element(self, index: usize) -> Value {
        let table = table_of(index);
        match self {
            Self::Get => json!({"Get": {"TableName": table, "Key": key(index)}}),
            Self::Put => json!({"Put": {"TableName": table, "Item": item(index)}}),
            Self::WidePut => json!({"Put": {"TableName": table, "Item": wide_item(index)}}),
            Self::Delete => json!({"Delete": {"TableName": table, "Key": key(index)}}),
            Self::Update => json!({"Update": {
                "TableName": table,
                "Key": key(index),
                "UpdateExpression": "SET tally = :n",
                "ExpressionAttributeValues": {":n": {"N": index.to_string()}},
            }}),
            Self::ConditionCheck => json!({"ConditionCheck": {
                "TableName": table,
                "Key": key(index),
                "ConditionExpression": "attribute_not_exists(#n)",
                "ExpressionAttributeNames": {"#n": "note"},
            }}),
            Self::PutAndDelete => {
                if index.is_multiple_of(2) {
                    Self::Put.element(index)
                } else {
                    Self::Delete.element(index)
                }
            }
        }
    }

    /// `count` elements of this kind.
    fn elements(self, count: usize) -> Vec<Value> {
        (0..count).map(|index| self.element(index)).collect()
    }

    /// The operation a list of actions of this kind belongs to.
    fn operation(self) -> &'static str {
        match self {
            Self::Get => "TransactGetItems",
            _ => "TransactWriteItems",
        }
    }
}

/// The rows: the case, the action its elements state, and the element count.
fn rows() -> Vec<(String, Action, usize)> {
    let actions: [(&str, Action); 7] = [
        ("gets", Action::Get),
        ("puts", Action::Put),
        ("wide puts", Action::WidePut),
        ("deletes", Action::Delete),
        ("updates", Action::Update),
        ("condition checks", Action::ConditionCheck),
        ("puts and deletes", Action::PutAndDelete),
    ];
    let counts = [CAP + 1, CAP + CAP / 2];
    actions
        .into_iter()
        .flat_map(|(named, action)| {
            counts
                .into_iter()
                .map(move |count| (format!("{count} {named}"), action, count))
        })
        .collect()
}

#[tokio::test]
async fn a_transaction_past_the_action_cap_quotes_the_list_at_its_member_and_bound() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    for (case, action, count) in rows() {
        let operation = action.operation();
        let elements = action.elements(count);
        let (status, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(elements.clone())}),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
             {answered}"
        );
        let expected = expected_cap_message(&elements);
        let stated = message(&answered);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn the_clause_states_nothing_the_emulator_computed_about_the_collection() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // What the REQUEST carried is quoted; what the EMULATOR counted about it is not: no
    // element count, no summary of the collection, no byte total and not the operation that
    // refused it. So the refusal a request earns is sized by the request itself, and the
    // clause carries nothing a caller did not send.
    let withheld = [" items", " entries", " bytes", "emulator", "TransactGetItems",
        "TransactWriteItems"];
    for (case, action, count) in rows() {
        let operation = action.operation();
        let elements = action.elements(count);
        let (_, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(elements.clone())}),
        )
        .await;
        let stated = message(&answered);
        for leaked in withheld {
            assert!(
                !stated.contains(leaked),
                "case {case:?} ({operation}): the clause must not state {leaked:?}, got {stated:?}"
            );
        }
        assert_eq!(
            stated,
            expected_cap_message(&elements),
            "case {case:?} ({operation}): expected the quoted list at its member and bound, got \
             {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_refused_transaction_writes_nothing_and_the_list_at_the_cap_is_applied() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // One past the cap: refused, and no item of either table was written.
    let (status, answered) = call(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(Action::Put.elements(CAP + 1))}),
    )
    .await;
    assert_eq!(
        status, 400,
        "a list past the cap is refused, got {status} with {answered}"
    );
    for table in [TABLE, OTHER] {
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": table, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            scanned["Count"], json!(0),
            "the refused transaction must write nothing to {table}, got {scanned}"
        );
    }

    // AT the cap the transaction is served and applied in full, which is what makes the
    // rows above about the bound and not an off-by-one.
    ok(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(Action::Put.elements(CAP))}),
    )
    .await;
    let mut written = 0_i64;
    for table in [TABLE, OTHER] {
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": table, "ConsistentRead": true}),
        )
        .await;
        written += scanned["Count"].as_i64().unwrap_or_default();
    }
    assert_eq!(
        written,
        i64::try_from(CAP).unwrap_or_default(),
        "a transaction at the cap must apply every one of its actions, got {written} items"
    );

    // And the transactional READ at the cap is served too, over the items just written.
    let read = ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": Value::Array(Action::Get.elements(CAP))}),
    )
    .await;
    assert_eq!(
        read["Responses"].as_array().map(Vec::len),
        Some(CAP),
        "a read transaction at the cap reports one ItemResponse per element, got {read}"
    );
}
