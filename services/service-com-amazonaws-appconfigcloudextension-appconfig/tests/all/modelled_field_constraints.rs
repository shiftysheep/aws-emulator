// SPDX-License-Identifier: CC0-1.0

//! How the Extension's local interface refuses a request whose MEMBERS are outside the bounds
//! the model declares, over the real `awsJson1_1` request path.
//!
//! RULE: a request member outside what its target declares is refused HTTP 400
//! `ValidationException` carrying the two members a client of this interface is documented to act
//! on — "The message describes every failure and may change; read reason and errors to act on
//! them" (`smithy_query(query="shape",shape="ValidationException")`) — with `reason`
//! `FIELD_VALIDATION_FAILED`, one `fieldConstraint` per constraint broken naming the member and
//! the constraint, and a message stating every one of them.
//!
//! What grounds each bound is the model itself
//! (`smithy_query(query="closure",operation="GetConfiguration,GetFlag")`): `application` and
//! `environment` target `Identifier` (length 1..64), `configuration` targets
//! `ConfigurationIdentifier` (1..128), `flag` targets `FlagKey` (1..64 and the expression
//! `^[a-z][a-zA-Z\d_-]{0,63}$`), and `context` targets `RequestContext`, a map of at most 100
//! entries whose keys and values are each at most 1024 characters. A member the request leaves
//! out is the `@required` refusal.
//!
//! The rows differ along what the rule generalises over: WHICH member is at fault, which
//! operation takes it, which constraint it breaks (a length, an expression, a type, the
//! requirement itself), whether the value sits AT the published bound or one past it, and how
//! many members are at fault at once.

use serde_json::{json, Value};

use service_com_amazonaws_appconfigcloudextension_appconfig::ops::types::
    VALIDATION_EXCEPTION_REASON_VALUES;

use super::extension_cache::{Emulator, Reply};

/// The reason every refusal below carries, and the status and shape it is answered as.
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";
const REFUSED: u16 = 400;
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A request whose every member is inside the bounds the model declares.
fn within_bounds() -> Value {
    json!({
        "application": "my-app",
        "environment": "prod",
        "configuration": "my-flags",
        "flag": "enable_checkout",
    })
}

/// One row: the operation called, the body it carries, and the `field` of each constraint the
/// refusal must name — empty for a request the interface must NOT refuse on its members.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    fields: Vec<String>,
}

/// The `field` of each `fieldConstraint` the reply names, in the order it names them.
fn named_fields(reply: &Reply) -> Vec<String> {
    reply.body["errors"]
        .as_array()
        .map(|errors| {
            errors
                .iter()
                .filter_map(|error| {
                    error["fieldConstraint"]["field"]
                        .as_str()
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every row of the table: a member at fault in each of the ways the model can declare one.
fn rows() -> Vec<Row> {
    let longest_context_value = "v".repeat(1024);
    let one_too_long_context_value = "v".repeat(1025);
    let mut at_the_entry_count = serde_json::Map::new();
    for entry in 0..100 {
        at_the_entry_count.insert(format!("k{entry}"), json!("v"));
    }
    let mut past_the_entry_count = at_the_entry_count.clone();
    past_the_entry_count.insert("one-too-many".to_string(), json!("v"));
    let mut rows = vec![
        Row {
            case: "every member inside its bounds",
            operation: "GetFlag",
            body: within_bounds(),
            fields: Vec::new(),
        },
        Row {
            case: "the three identifiers GetConfiguration takes",
            operation: "GetConfiguration",
            body: json!({
                "application": "my-app",
                "environment": "prod",
                "configuration": "my-flags",
            }),
            fields: Vec::new(),
        },
        Row {
            case: "an application GetConfiguration does not carry",
            operation: "GetConfiguration",
            body: json!({ "environment": "prod", "configuration": "my-flags" }),
            fields: vec!["application".to_string()],
        },
        Row {
            case: "a configuration that is not text",
            operation: "GetConfiguration",
            body: json!({
                "application": "my-app",
                "environment": "prod",
                "configuration": 7,
            }),
            fields: vec!["configuration".to_string()],
        },
        Row {
            case: "a flag key outside the expression its target declares",
            operation: "GetFlag",
            body: {
                let mut body = within_bounds();
                body["flag"] = json!("Enable");
                body
            },
            fields: vec!["flag".to_string()],
        },
        Row {
            case: "a flag key past its length, which is outside the expression as well",
            operation: "GetFlag",
            body: {
                let mut body = within_bounds();
                body["flag"] = json!("a".repeat(65));
                body
            },
            fields: vec!["flag".to_string(), "flag".to_string()],
        },
        Row {
            case: "the longest context value the bound admits",
            operation: "GetFlag",
            body: {
                let mut body = within_bounds();
                body["context"] = json!({ "tier": longest_context_value });
                body
            },
            fields: Vec::new(),
        },
        Row {
            case: "a context value one character past the bound",
            operation: "GetFlag",
            body: {
                let mut body = within_bounds();
                body["context"] = json!({ "tier": one_too_long_context_value });
                body
            },
            fields: vec!["context[tier]".to_string()],
        },
        Row {
            case: "as many context entries as the bound admits",
            operation: "GetFlag",
            body: {
                let mut body = within_bounds();
                body["context"] = Value::Object(at_the_entry_count);
                body
            },
            fields: Vec::new(),
        },
        Row {
            case: "one context entry past the bound",
            operation: "GetFlag",
            body: {
                let mut body = within_bounds();
                body["context"] = Value::Object(past_the_entry_count);
                body
            },
            fields: vec!["context".to_string()],
        },
        Row {
            case: "two identifiers at fault at once",
            operation: "GetConfiguration",
            body: json!({
                "application": "",
                "environment": "prod",
                "configuration": "c".repeat(129),
            }),
            fields: vec!["application".to_string(), "configuration".to_string()],
        },
    ];
    // Each identifier of each operation, at the bound its own target declares and one past it.
    for (member, max) in [
        ("application", 64usize),
        ("environment", 64),
        ("configuration", 128),
    ] {
        for (at, refused) in [(max, false), (max + 1, true)] {
            let mut body = within_bounds();
            body[member] = json!("a".repeat(at));
            rows.push(Row {
                case: "an identifier at or past the length its target declares",
                operation: "GetFlag",
                body,
                fields: if refused {
                    vec![member.to_string()]
                } else {
                    Vec::new()
                },
            });
        }
    }
    rows
}

/// A member outside what the model declares is refused in the modelled `ValidationException`,
/// and a member inside it is not refused on its members at all.
#[tokio::test]
async fn a_member_outside_its_declared_bounds_is_refused_in_the_modelled_exception() {
    let emulator = Emulator::new();
    for row in rows() {
        let case = row.case;
        let reply = emulator.call(row.operation, &row.body).await;
        if row.fields.is_empty() {
            // The request's MEMBERS are admitted: what it is then answered is the read's own
            // answer — a cache this suite seeded nothing into holds no configuration for the
            // triple, which is the semantic refusal rather than a field constraint.
            assert!(
                named_fields(&reply).is_empty(),
                "case {case} ({}): expected no field constraint, got {}",
                row.operation,
                reply.body
            );
            continue;
        }
        assert_eq!(
            reply.status, REFUSED,
            "case {case} ({}): expected {REFUSED}, got {} body {}",
            row.operation, reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            VALIDATION_EXCEPTION,
            "case {case} ({}): expected {VALIDATION_EXCEPTION}, got {}",
            row.operation,
            reply.body
        );
        assert_eq!(
            reply.text("reason"),
            FIELD_VALIDATION_FAILED,
            "case {case} ({}): expected the field-validation reason, got {}",
            row.operation,
            reply.body
        );
        assert!(
            VALIDATION_EXCEPTION_REASON_VALUES.contains(&reply.text("reason").as_str()),
            "case {case} ({}): the reason must be one the model declares \
             ({VALIDATION_EXCEPTION_REASON_VALUES:?}), got {}",
            row.operation,
            reply.body
        );
        assert_eq!(
            named_fields(&reply),
            row.fields,
            "case {case} ({}): expected the members at fault, got {}",
            row.operation,
            reply.body
        );
        // The message counts the clauses and states each of them, so a caller reading only the
        // prose still learns every member it has to put right.
        let message = reply.text("message");
        assert!(
            message.starts_with(&format!("{} validation error", row.fields.len())),
            "case {case} ({}): expected the message to count the clauses, got {message:?}",
            row.operation
        );
        for field in &row.fields {
            assert!(
                message.contains(field.as_str()),
                "case {case} ({}): expected the message to name {field:?}, got {message:?}",
                row.operation
            );
        }
        assert!(
            reply.body.get("content").is_none() && reply.body.get("enabled").is_none(),
            "case {case} ({}): a refused request is served nothing, got {}",
            row.operation,
            reply.body
        );
    }
}

/// A length failure carries the whole declared range and the length tested against it, and no
/// echo of the value; an expression failure carries the expression and the value as sent.
#[tokio::test]
async fn each_constraint_states_what_the_model_declares_and_what_was_tested() {
    let emulator = Emulator::new();
    // (the member, the operation, the value sent, its declared maximum)
    let lengths: Vec<(&str, &str, String, i64)> = vec![
        ("application", "GetConfiguration", "a".repeat(65), 64),
        ("environment", "GetConfiguration", "a".repeat(65), 64),
        ("configuration", "GetConfiguration", "a".repeat(129), 128),
        ("flag", "GetFlag", "a".repeat(0), 64),
    ];
    for (member, operation, value, max) in lengths {
        let mut body = within_bounds();
        body[member] = json!(value);
        let reply = emulator.call(operation, &body).await;
        let constraint = reply.body["errors"]
            .as_array()
            .and_then(|errors| {
                errors
                    .iter()
                    .find(|error| !error["fieldConstraint"]["constraint"]["length"].is_null())
                    .cloned()
            })
            .unwrap_or_else(|| panic!("case {member}: expected a length constraint, got {}", reply.body));
        assert_eq!(
            constraint["fieldConstraint"]["constraint"]["length"],
            json!({ "min": 1, "max": max, "tested": value.chars().count() }),
            "case {member}: expected the declared range and the length tested, got {constraint}"
        );
        assert!(
            constraint["fieldConstraint"]["value"].is_null(),
            "case {member}: a length failure carries no echo of the value, got {constraint}"
        );
    }

    // The expression failure: the one member whose target declares one.
    let mut body = within_bounds();
    body["flag"] = json!("Enable");
    let reply = emulator.call("GetFlag", &body).await;
    let constraint = &reply.body["errors"][0]["fieldConstraint"];
    assert_eq!(
        (
            constraint["constraint"]["pattern"]["pattern"].clone(),
            constraint["value"].clone(),
        ),
        (json!(r"^[a-z][a-zA-Z\d_-]{0,63}$"), json!("Enable")),
        "expected the expression the model declares and the value as sent, got {}",
        reply.body
    );
}
