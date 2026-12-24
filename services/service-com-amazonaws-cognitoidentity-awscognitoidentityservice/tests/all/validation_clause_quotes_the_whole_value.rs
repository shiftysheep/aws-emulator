// SPDX-License-Identifier: CC0-1.0

//! What the VALUE half of a constraint clause quotes.
//!
//! RULE: a constraint refusal of this service is the framework's envelope over one clause per
//! violation, and the clause quotes the value the request carried — IN FULL, however long that
//! value was:
//!
//! ```text
//! 1 validation error detected: Value '<the complete rejected value>' at '<member>' failed to
//! satisfy constraint: Member must have length less than or equal to <the modelled maximum>
//! ```
//!
//! That slot is the ONE place a server reports the offending input back, and a client recovers
//! it from between the two fixed halves around it (`Value '` and `' at '`), so a value cut off
//! at a ceiling of the emulator's own — a prefix followed by a marker naming the value's byte
//! count — reports input no caller sent and loses the input it did send.
//!
//! The rows span what the rule generalises over: the MEMBER the clause is stated at (every
//! member of this service that targets `DeveloperUserIdentifier`, `@length 1..1024`
//! — `LookupDeveloperIdentity$DeveloperUserIdentifier`,
//! `MergeDeveloperIdentities$SourceUserIdentifier` and `$DestinationUserIdentifier`, and
//! `UnlinkDeveloperIdentity$DeveloperUserIdentifier`, which the issue did not cite —
//! `smithy_query(query="operation",operation="LookupDeveloperIdentity,MergeDeveloperIdentities,UnlinkDeveloperIdentity")`),
//! the SIZE of the rejected value (one character past the maximum, twice the maximum, and far
//! past the ceiling the framework's own walk quotes up to) and its CHARACTER WIDTH (an
//! ASCII value and a multi-byte one, which `@length` counts in characters while that ceiling
//! counts bytes).
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Map, Value};

use crate::identity_pool_flow::{error_code, Emulator};

/// The error code a constraint refusal of this service carries, and the status it travels
/// with.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const REFUSED_STATUS: u16 = 400;

/// The modelled maximum of `DeveloperUserIdentifier`
/// (`smithy_query(query="shape",shape="DeveloperUserIdentifier")`: `length 1..1024`).
const DEVELOPER_USER_IDENTIFIER_MAX: usize = 1024;

/// The developer provider the merge and the unlink name. Modelled `pattern ^[\w._-]+$`.
const DEVELOPER_PROVIDER: &str = "login.example.backend";

/// The marker the framework's own constraint walk appends to a value it cut off, and the
/// ellipsis in front of it. Neither is text AWS emits, so neither may reach a clause.
const ELISION: [&str; 2] = ["... [", " bytes]"];

/// The `message` member of a refusal body.
fn message(case: &str, body: &Value) -> String {
    body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a refusal carries a message: {body}"))
        .to_string()
}

/// The request one row sends: `operation` with `member` carrying `value`, and every other
/// member of that operation filled with a value the model admits, so the clause under test is
/// the only one the report carries.
fn request(operation: &str, member: &str, value: &str, pool_id: &str, identity_id: &str) -> Value {
    let mut body = Map::new();
    body.insert("IdentityPoolId".to_string(), json!(pool_id));
    match operation {
        "MergeDeveloperIdentities" => {
            body.insert("SourceUserIdentifier".to_string(), json!("source-user"));
            body.insert(
                "DestinationUserIdentifier".to_string(),
                json!("destination-user"),
            );
            body.insert(
                "DeveloperProviderName".to_string(),
                json!(DEVELOPER_PROVIDER),
            );
        }
        "UnlinkDeveloperIdentity" => {
            body.insert("IdentityId".to_string(), json!(identity_id));
            body.insert(
                "DeveloperProviderName".to_string(),
                json!(DEVELOPER_PROVIDER),
            );
            body.insert(
                "DeveloperUserIdentifier".to_string(),
                json!("backend-user-1"),
            );
        }
        _ => {}
    }
    body.insert(member.to_string(), json!(value));
    Value::Object(body)
}

/// RULE: the clause quotes the whole rejected value, for every member that targets
/// `DeveloperUserIdentifier` and whatever that value is.
#[tokio::test]
async fn a_length_clause_quotes_the_whole_submitted_value() {
    let emulator = Emulator::new();
    let pool_id = emulator.pool("whole-value-clause", true).await;
    let identity_id = emulator.identity(&pool_id, None).await;

    // (the operation, the member the clause is owed at, the wire name it is stated under)
    let members: Vec<(&str, &str, &str)> = vec![
        (
            "LookupDeveloperIdentity",
            "DeveloperUserIdentifier",
            "developerUserIdentifier",
        ),
        (
            "MergeDeveloperIdentities",
            "SourceUserIdentifier",
            "sourceUserIdentifier",
        ),
        (
            "MergeDeveloperIdentities",
            "DestinationUserIdentifier",
            "destinationUserIdentifier",
        ),
        (
            "UnlinkDeveloperIdentity",
            "DeveloperUserIdentifier",
            "developerUserIdentifier",
        ),
    ];

    // (case, the rejected value) — sized and spelled so the rule is asserted past the
    // framework's own quoting ceiling and over a multi-byte character width.
    let values: Vec<(&str, String)> = vec![
        (
            "one character past the modelled maximum",
            "u".repeat(DEVELOPER_USER_IDENTIFIER_MAX + 1),
        ),
        (
            "twice the modelled maximum",
            "u".repeat(DEVELOPER_USER_IDENTIFIER_MAX * 2),
        ),
        (
            "a multi-byte value past the modelled maximum",
            "é".repeat(DEVELOPER_USER_IDENTIFIER_MAX + 1),
        ),
        (
            "a value whose characters vary",
            (0..=DEVELOPER_USER_IDENTIFIER_MAX)
                .map(|at| char::from(b'a' + u8::try_from(at % 26).unwrap_or(0)))
                .collect(),
        ),
    ];

    for (operation, member, wire_name) in &members {
        for (value_case, value) in &values {
            let case = format!("{operation}.{member}, {value_case}");
            let (status, body) = emulator
                .call(
                    operation,
                    &request(operation, member, value, &pool_id, &identity_id),
                )
                .await;
            assert_eq!(
                status, REFUSED_STATUS,
                "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                VALIDATION_EXCEPTION,
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {body}"
            );
            let stated = message(&case, &body);
            assert_eq!(
                stated,
                format!(
                    "1 validation error detected: Value '{value}' at '{wire_name}' failed to \
                     satisfy constraint: Member must have length less than or equal to \
                     {DEVELOPER_USER_IDENTIFIER_MAX}"
                ),
                "case {case:?}: expected the whole submitted value quoted at {wire_name:?}, got \
                 a message of {} characters",
                stated.chars().count()
            );
            for marker in ELISION {
                assert!(
                    !stated.contains(marker),
                    "case {case:?}: the clause carries no {marker:?} marker, got a message of {} \
                     characters",
                    stated.chars().count()
                );
            }
        }
    }
}

/// RULE: the same whole-value rule on the longest member this model declares — the
/// pagination token, `@length 1..65535`
/// (`smithy_query(query="shape",shape="PaginationKey")`) — whose refusal quotes a value far
/// past the ceiling the framework's own walk quotes up to, on every operation that pages.
#[tokio::test]
async fn a_pagination_token_past_its_maximum_is_quoted_whole() {
    let emulator = Emulator::new();
    let pool_id = emulator.pool("whole-value-clause-token", true).await;

    // The modelled maximum of `PaginationKey`, and the values past it the rows send: one
    // character past, and a value whose characters vary so a cut-off prefix could not pass
    // for the whole of it.
    const PAGINATION_KEY_MAX: usize = 65_535;
    let values: Vec<(&str, String)> = vec![
        (
            "one character past the modelled maximum",
            "T".repeat(PAGINATION_KEY_MAX + 1),
        ),
        (
            "a value past the maximum whose characters vary",
            (0..=PAGINATION_KEY_MAX)
                .map(|at| char::from(b'a' + u8::try_from(at % 26).unwrap_or(0)))
                .collect(),
        ),
    ];

    for (operation, extra) in [
        ("LookupDeveloperIdentity", json!({})),
        ("ListIdentities", json!({"MaxResults": 60})),
    ] {
        for (value_case, value) in &values {
            let case = format!("{operation}.NextToken, {value_case}");
            let mut body = extra.as_object().cloned().unwrap_or_default();
            body.insert("IdentityPoolId".to_string(), json!(&pool_id));
            body.insert("NextToken".to_string(), json!(value));
            let (status, answered) = emulator.call(operation, &Value::Object(body)).await;
            assert_eq!(
                status, REFUSED_STATUS,
                "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status}"
            );
            let stated = message(&case, &answered);
            assert_eq!(
                stated,
                format!(
                    "1 validation error detected: Value '{value}' at 'nextToken' failed to \
                     satisfy constraint: Member must have length less than or equal to \
                     {PAGINATION_KEY_MAX}"
                ),
                "case {case:?}: expected the whole submitted token quoted, got a message of {} \
                 characters",
                stated.chars().count()
            );
            for marker in ELISION {
                assert!(
                    !stated.contains(marker),
                    "case {case:?}: the clause carries no {marker:?} marker, got a message of {} \
                     characters",
                    stated.chars().count()
                );
            }
        }
    }
}

/// RULE: when ONE member's value breaks its `@pattern` and a `@length` bound at once, both
/// clauses are stated — counted by the envelope's prefix — and WHICH comes first follows the
/// operation the request named together with the member the clause names: the pairs this
/// endpoint's refusals are recorded expression-first state the expression the value had to
/// match first, while every other pair states the `@length` floor first and keeps the
/// expression ahead of its other requirements (`crate::service::clause_order` in the crate owns
/// that table).
///
/// The rows span what the rule generalises over: the same MEMBER on another operation, another
/// member of the recorded operation, several different members on different operations, and the
/// same SHAPE recorded both ways on two operations — each value the empty string, which breaks
/// the floor and the expression of all of them (`PaginationKey @length 1..65535, pattern
/// ^[\S]+$`; `DeveloperProviderName @length 1..128, pattern ^[\w._-]+$`; `AccountId @length
/// 1..15, pattern ^\d+$`; `IdentityPoolId @length 1..55, pattern ^[\w-]+:[0-9a-f-]+$`;
/// `IdentityPoolName @length 1..128, pattern ^[\w\s+=,.@-]+$`,
/// `smithy_query(query="shape",shape="PaginationKey,DeveloperProviderName,AccountId,IdentityPoolId,IdentityPoolName")`).
#[tokio::test]
async fn the_clauses_of_one_member_are_ordered_by_the_operation_and_the_member() {
    let emulator = Emulator::new();
    let pool_id = emulator.pool("whole-value-clause-order", true).await;

    // (case, operation, the request, the wire member the clauses sit at, the expression the
    // value had to match, the length clause owed, whether the expression clause leads)
    type Row<'a> = (&'a str, &'a str, Value, &'a str, &'a str, &'a str, bool);
    let rows: Vec<Row<'_>> = vec![
        (
            "the empty account id of the identity resolution",
            "GetId",
            json!({"IdentityPoolId": &pool_id, "AccountId": ""}),
            "accountId",
            "\\d+",
            "Member must have length greater than or equal to 1",
            true,
        ),
        (
            "the empty pool id of the identity resolution",
            "GetId",
            json!({"IdentityPoolId": ""}),
            "identityPoolId",
            "[\\w-]+:[0-9a-f-]+",
            "Member must have length greater than or equal to 1",
            true,
        ),
        (
            "an empty developer provider on the merge of a developer identity",
            "MergeDeveloperIdentities",
            json!({
                "IdentityPoolId": &pool_id,
                "SourceUserIdentifier": "source-user",
                "DestinationUserIdentifier": "destination-user",
                "DeveloperProviderName": "",
            }),
            "developerProviderName",
            "[\\w._-]+",
            "Member must have length greater than or equal to 1",
            true,
        ),
        (
            "an empty developer provider on the unlink of a developer identity",
            "UnlinkDeveloperIdentity",
            json!({
                "IdentityPoolId": &pool_id,
                "IdentityId": "us-east-1:00000000-0000-0000-0000-000000000000",
                "DeveloperProviderName": "",
                "DeveloperUserIdentifier": "backend-user-1",
            }),
            "developerProviderName",
            "[\\w._-]+",
            "Member must have length greater than or equal to 1",
            true,
        ),
        (
            "an empty pool name on the update of a pool",
            "UpdateIdentityPool",
            json!({
                "IdentityPoolId": &pool_id,
                "IdentityPoolName": "",
                "AllowUnauthenticatedIdentities": true,
            }),
            "identityPoolName",
            "[\\w\\s+=,.@-]+",
            "Member must have length greater than or equal to 1",
            true,
        ),
        (
            "the empty page token of the developer-identity lookup",
            "LookupDeveloperIdentity",
            json!({"IdentityPoolId": &pool_id, "NextToken": ""}),
            "nextToken",
            "[\\S]+",
            "Member must have length greater than or equal to 1",
            true,
        ),
        (
            "the same member and value on the identity listing",
            "ListIdentities",
            json!({"IdentityPoolId": &pool_id, "MaxResults": 60, "NextToken": ""}),
            "nextToken",
            "[\\S]+",
            "Member must have length greater than or equal to 1",
            false,
        ),
        (
            "an empty developer provider on the create of a pool",
            "CreateIdentityPool",
            json!({
                "IdentityPoolName": "clause-order-pool",
                "AllowUnauthenticatedIdentities": true,
                "DeveloperProviderName": "",
            }),
            "developerProviderName",
            "[\\w._-]+",
            "Member must have length greater than or equal to 1",
            false,
        ),
    ];

    for (case, operation, body, member, expression, length_clause, expression_leads) in &rows {
        let (status, answered) = emulator.call(operation, body).await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS}, got {status} with {answered}"
        );
        let pattern_clause =
            format!("Member must satisfy regular expression pattern: {expression}");
        let (first, second) = if *expression_leads {
            (pattern_clause.as_str(), *length_clause)
        } else {
            (*length_clause, pattern_clause.as_str())
        };
        let stated = message(case, &answered);
        assert_eq!(
            stated,
            format!(
                "2 validation errors detected: Value '' at '{member}' failed to satisfy \
                 constraint: {first}; Value '' at '{member}' failed to satisfy constraint: \
                 {second}"
            ),
            "case {case:?}: expected the clauses in that order, got {stated:?}"
        );
    }
}

/// RULE: the bound itself still decides — a value AT the modelled maximum is not refused for
/// its length at all, so the clauses above are about the bound being broken and not about
/// every value.
#[tokio::test]
async fn a_value_at_the_modelled_maximum_draws_no_length_clause() {
    let emulator = Emulator::new();
    let pool_id = emulator.pool("whole-value-clause-bound", true).await;
    let identity_id = emulator.identity(&pool_id, None).await;
    let at_maximum = "u".repeat(DEVELOPER_USER_IDENTIFIER_MAX);

    for (operation, member) in [
        ("LookupDeveloperIdentity", "DeveloperUserIdentifier"),
        ("MergeDeveloperIdentities", "SourceUserIdentifier"),
        ("MergeDeveloperIdentities", "DestinationUserIdentifier"),
        ("UnlinkDeveloperIdentity", "DeveloperUserIdentifier"),
    ] {
        let case = format!("{operation}.{member} at the modelled maximum");
        let (_, body) = emulator
            .call(
                operation,
                &request(operation, member, &at_maximum, &pool_id, &identity_id),
            )
            .await;
        assert_ne!(
            body.get("__type").and_then(Value::as_str),
            Some(VALIDATION_EXCEPTION),
            "case {case:?}: a value at the modelled maximum satisfies the constraint, got {body}"
        );
        let stated = body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            !stated.contains("Member must have length"),
            "case {case:?}: expected no length clause, got {stated:?}"
        );
    }
}
