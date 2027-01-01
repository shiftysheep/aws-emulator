// SPDX-License-Identifier: CC0-1.0

//! WHEN the VALUES a filtered export's criteria compare against are read: before the source
//! table's point-in-time-recovery state is consulted.
//!
//! THE RULE: an attribute name a request carries INSIDE a value — the key of a map that value
//! holds — names a member of the value itself, so it is held to the bound on an attribute name
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#AttributeName")` gives `@length`
//! 0..65535) by reading the value alone. That is a fault of the REQUEST and names nothing of
//! any table's continuous backups, so an export carrying such a name is refused
//! `ValidationException` — HTTP 400, with the bound's own sentence under the opening this
//! surface states its request refusals with — whatever the addressed table's recovery state is;
//! the recovery state answers only a request whose own values are ones a criterion could
//! compare against.
//!
//! The rows span what the rule generalises over: WHERE inside the bound value the name sits (a
//! map key, a map key inside a list, a map key nested one map deeper) crossed with HOW far past
//! the bound it is (at the bound, one byte past it, one byte past it in two-byte characters, far
//! past it). Each row is driven against a table whose recovery is OFF and against one whose
//! recovery is ON: a name past the bound earns the SAME refusal either way, while a name inside
//! it is read on, so the table with no point in time to export from answers with the modelled
//! `PointInTimeRecoveryUnavailableException` and the exportable one is SERVED — which is what
//! keeps this about precedence rather than about a surface that refuses everything.
//!
//! The BOUNDARY of the rule is a name of NO bytes, which the same rows drive: the model's bound
//! admits it (`@length` 0..65535), and what it cannot do is hold the member standing at it — a
//! rule about the VALUE rather than about the name — so it is read with the criteria's own
//! languages, once the recovery precondition is met, and a table with no point in time to export
//! from is refused by that precondition instead.
//!
//! The rules the criteria's own LANGUAGES settle — an expression that does not parse, a
//! substitution key of no characters, a token no expression references — are read once that
//! precondition is met (`tests/all/export_precondition_precedes_filter_criteria.rs` pins that
//! order), and the SIZE of an entry of the substitution map is settled ahead of the table
//! lookup itself (`tests/all/request_facts_before_resource_lookup.rs`). The SENTENCE a compared
//! name earns on this surface is pinned by `tests/all/compared_attribute_name_bounds.rs`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state;

use crate::emulator::{call, describe_when_active, error_code, message, ok, REGION};

/// The longest an attribute NAME may be, in bytes: the maximum the shape every member that
/// carries one targets declares (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#AttributeName")` gives `@length` 0..65535). Spelled out here
/// rather than read off the crate, so a change to the bound fails this suite.
const MAX_ATTRIBUTE_NAME_BYTES: usize = 65535;

/// The table whose point-in-time recovery stays OFF: it has no point in time to export from.
const WITHOUT_RECOVERY: &str = "ExportValueNamesOff";

/// The table whose recovery is ON, which the same criteria are driven against.
const WITH_RECOVERY: &str = "ExportValueNamesOn";

/// The destination the rows name. The rows that are refused write nothing to it.
const BUCKET: &str = "export-value-names-before-recovery";

/// AWS's sentence for a name past the bound as THIS surface states it: the opening this surface
/// states its own request refusals under, then the bound's own sentence, which states the first
/// size that is too large and nothing of the name it refused.
fn name_too_large() -> String {
    format!(
        "Invalid Request: Attribute name is too large, must be less than {} bytes",
        MAX_ATTRIBUTE_NAME_BYTES + 1
    )
}

/// The refusal a table with no point in time to export from earns.
fn recovery_unavailable(table: &str) -> String {
    format!("Point in time recovery is not enabled for table '{table}'")
}

/// The sentence a name of NO bytes earns once the criteria are read, under the same opening:
/// a name of no bytes names no member anything can be held at.
fn empty_name() -> String {
    "Invalid Request: Empty attribute name".to_string()
}

/// The head of a text: a message or a body that echoed a 65 KB name back is no text to print
/// whole.
fn head_of(text: &str) -> String {
    let head: String = text.chars().take(160).collect();
    if head.len() < text.len() {
        format!("{head}… [{} bytes]", text.len())
    } else {
        head
    }
}

/// One on-demand table with one item in it, ready to be exported.
async fn table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
    ok(
        router,
        "PutItem",
        json!({"TableName": name, "Item": {"Part": {"S": "only"}}}),
    )
    .await;
}

/// One token no other call of this suite uses, so no row is a replay of the row before it.
fn fresh_token() -> String {
    static NEXT: ::std::sync::atomic::AtomicUsize = ::std::sync::atomic::AtomicUsize::new(0);
    format!(
        "export-value-names-{}",
        NEXT.fetch_add(1, ::std::sync::atomic::Ordering::Relaxed)
    )
}

/// WHERE inside the bound value the attribute name sits: the value one row binds to the token
/// its filter dereferences, carrying `name` as a map key.
fn inside_a_map(name: &str) -> Value {
    json!({"M": {name: {"S": "v"}}})
}

fn inside_a_list(name: &str) -> Value {
    json!({"L": [{"M": {name: {"S": "v"}}}]})
}

fn inside_a_nested_map(name: &str) -> Value {
    json!({"M": {"held": {"M": {name: {"BOOL": true}}}}})
}

/// The criteria one row carries: a filter comparing an attribute against the value above, so
/// the token the request defines is one the expression really uses.
fn criteria(value: Value) -> Value {
    json!({
        "FilterExpression": "doc = :compared",
        "ExpressionAttributeValues": {":compared": value},
    })
}

/// What one row's criteria earn, which is WHERE the rule that settles them is asked.
enum Earns {
    /// A name past the bound: the same `ValidationException` whatever the table's recovery
    /// state is, because reading the name needs nothing of the table.
    BoundRefusal,
    /// A name the bound admits, read with the criteria's own languages: what answers it is the
    /// state of the table it addressed, and then this sentence.
    Languages(String),
    /// Criteria every rule admits: the export the row asked for.
    Export,
}

/// One row: the case it names, the criteria it sends, and what those criteria earn.
struct Row {
    case: String,
    filter: Value,
    earns: Earns,
}

/// One place a name can sit inside a bound value: the case it names, and the value it builds
/// around that name.
type Place = (&'static str, fn(&str) -> Value);

/// Every place a name can sit inside a bound value, crossed with every way it can fall outside
/// the bound, the bound itself, and the name of no bytes the bound admits.
fn rows() -> Vec<Row> {
    let places: Vec<Place> = vec![
        ("a map key", inside_a_map),
        ("a map key inside a list", inside_a_list),
        ("a map key nested one map deeper", inside_a_nested_map),
    ];
    // 'é' is two bytes in UTF-8, so half as many characters reach the same byte count: the
    // bound is counted in BYTES.
    let sizes: Vec<(&str, String, bool)> = vec![
        (
            "at the bound",
            "m".repeat(MAX_ATTRIBUTE_NAME_BYTES),
            false,
        ),
        (
            "one byte past the bound",
            "m".repeat(MAX_ATTRIBUTE_NAME_BYTES + 1),
            true,
        ),
        (
            "one byte past the bound in two-byte characters",
            "é".repeat(MAX_ATTRIBUTE_NAME_BYTES / 2 + 1),
            true,
        ),
        (
            "far past the bound",
            "m".repeat(4 * (MAX_ATTRIBUTE_NAME_BYTES + 1)),
            true,
        ),
        ("of no bytes", String::new(), false),
    ];
    let mut rows = Vec::new();
    for (place, build) in &places {
        for (size, name, past_the_bound) in &sizes {
            rows.push(Row {
                case: format!("{place} {size}"),
                filter: criteria(build(name)),
                earns: if *past_the_bound {
                    Earns::BoundRefusal
                } else if name.is_empty() {
                    Earns::Languages(empty_name())
                } else {
                    Earns::Export
                },
            });
        }
    }
    // The control: a bound value that carries no attribute name at all, which every rule above
    // admits — so what answers it is the state of the table it addressed.
    rows.push(Row {
        case: "a bound value carrying no name at all".to_string(),
        filter: criteria(json!({"S": "only"})),
        earns: Earns::Export,
    });
    rows
}

#[tokio::test]
async fn a_name_inside_a_compared_value_is_refused_whatever_the_recovery_state_is() {
    let router = crate::emulator::emulator();
    table(&router, WITHOUT_RECOVERY).await;
    table(&router, WITH_RECOVERY).await;
    ok(
        &router,
        "UpdateContinuousBackups",
        json!({
            "TableName": WITH_RECOVERY,
            "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
        }),
    )
    .await;

    let mut served = 0;
    for (name, exportable) in [(WITHOUT_RECOVERY, false), (WITH_RECOVERY, true)] {
        for row in rows() {
            let case = format!("{}: addressing {name}", row.case);
            let (status, answered) = call(
                &router,
                "ExportTableToPointInTime",
                json!({
                    "TableArn": state::table_arn(REGION, name),
                    "S3Bucket": BUCKET,
                    "ClientToken": fresh_token(),
                    "FilterSpecification": row.filter,
                }),
            )
            .await;
            if matches!(row.earns, Earns::BoundRefusal) {
                // The same refusal either way: how long the name is, is what is wrong, and
                // reading it needs nothing of the table.
                assert_eq!(
                    (status, error_code(&answered), message(&answered)),
                    (400, "ValidationException".to_string(), name_too_large()),
                    "case {case:?}: expected 400 ValidationException with {want:?}, got {status} \
                     with {got:?}",
                    want = name_too_large(),
                    got = head_of(&answered.to_string())
                );
            } else if !exportable {
                // Past the name-size stage, a table with no point in time to export from is
                // refused by that precondition — the refusal the rows above must NOT earn, and
                // the one a name the bound admits earns however the criteria then read.
                assert_eq!(
                    (status, error_code(&answered), message(&answered)),
                    (
                        400,
                        "PointInTimeRecoveryUnavailableException".to_string(),
                        recovery_unavailable(name)
                    ),
                    "case {case:?}: expected the recovery precondition, got {status} with {got:?}",
                    got = head_of(&answered.to_string())
                );
            } else if let Earns::Languages(stated) = &row.earns {
                // With that precondition met, the criteria's own languages answer.
                assert_eq!(
                    (status, error_code(&answered), message(&answered)),
                    (400, "ValidationException".to_string(), stated.clone()),
                    "case {case:?}: expected 400 ValidationException with {stated:?}, got \
                     {status} with {got:?}",
                    got = head_of(&answered.to_string())
                );
            } else {
                assert_eq!(
                    (status, answered["ExportDescription"]["TableArn"].clone()),
                    (200, json!(state::table_arn(REGION, name))),
                    "case {case:?}: criteria every rule admits are served, got {status} with \
                     {got:?}",
                    got = head_of(&answered.to_string())
                );
                // The export the admitted row asked for is the catalogue's: its reader reports
                // the very record this call started.
                let arn = answered["ExportDescription"]["ExportArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let read = ok(&router, "DescribeExport", json!({"ExportArn": arn.clone()})).await;
                assert_eq!(
                    (
                        read["ExportDescription"]["ExportArn"].clone(),
                        read["ExportDescription"]["TableArn"].clone(),
                    ),
                    (json!(arn), json!(state::table_arn(REGION, name))),
                    "case {case:?}: the reader reports the export this call started, got \
                     {got:?}",
                    got = head_of(&read.to_string())
                );
                served += 1;
            }
        }
    }

    // Only the admitted rows against the exportable table recorded anything: a refused request
    // starts no export.
    let listed = ok(&router, "ListExports", json!({})).await;
    assert_eq!(
        listed["ExportSummaries"].as_array().map_or(0, Vec::len),
        served,
        "case \"the refused rows recorded nothing\": expected only the {served} served exports, \
         got {got:?}",
        got = head_of(&listed.to_string())
    );
}
