// SPDX-License-Identifier: CC0-1.0

//! What a boundary refusal of a value outside a modelled `@range` SAYS.
//!
//! Every case goes over the wire through the shared [`super::emulator`] harness — an
//! `awsJson1_1` `POST /` dispatched by the same `MultiServiceRouter` the production
//! router serves — so what is asserted is what a client sees: the HTTP status, the
//! error code and the `Message`.
//!
//! The rule under test: CloudTrail refuses a value outside a modelled `@range` with
//! `400 ValidationException` whose clause names the MEMBER PATH and the BOUND it broke
//! and quotes NOTHING of the rejected value — `1 validation error detected: Value at
//! '<member path>' failed to satisfy constraint: Member must have value {greater,less}
//! than or equal to <bound>` — the wording the recorded response to an
//! `UpdateEventDataStore` whose `RetentionPeriod` is above the modelled maximum carries.
//! It is a request-derived message, so the rule is the requirement rather than the one
//! recorded sentence; the rows below hold it over both bounds of two different range
//! members, on three operations, including one the recording never addressed.
//!
//! The control row pins the other half of the rule: a `@length` violation is stated the
//! SAME value-free way, naming the member and the bound — the recorded `ListChannels`
//! answer to a `NextToken` below the modelled minimum carries exactly that clause. The
//! member an operation declares as its `@paginated` `pageSize` is the
//! one range member that does NOT keep the generic CODE: its operation's model declares
//! `InvalidMaxResultsException` for a limit that is not valid, so that is the code it
//! carries — the same value-free clause, naming the member and the bound. A bounded
//! integer that is NOT such a page size keeps the generic code, which is what the
//! recorded answer to an out-of-range `GetQueryResults` `MaxQueryResults` carries. See
//! `EmulatedService::override_refusal` in `src/service.rs`.

use serde_json::{json, Value};

use super::emulator::Emulator;

/// The code and status AWS answers an input-constraint violation with on the JSON
/// protocols.
const VALIDATION_EXCEPTION: &str = "ValidationException";
/// See [`VALIDATION_EXCEPTION`].
const VALIDATION_STATUS: u16 = 400;

/// The code a paged operation whose model declares it answers a limit outside its
/// modelled range with, in place of [`VALIDATION_EXCEPTION`].
const INVALID_MAX_RESULTS_EXCEPTION: &str = "InvalidMaxResultsException";

/// The clause an out-of-range `member` whose broken bound is `bound` states, in the
/// envelope the framework renders around one violation.
fn clause(member: &str, bound: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must have value {bound}"
    )
}

/// The same clause for a PAGE-SIZE member, which the modelled
/// [`INVALID_MAX_RESULTS_EXCEPTION`] words as the limit it is: the member and the bound
/// it broke, and none of the rejected value.
fn limit_clause(member: &str, bound: &str) -> String {
    format!("The limit at '{member}' is not valid: it must have value {bound}.")
}

/// A value outside a modelled `@range` is refused naming the member and the bound,
/// without the value.
///
/// The ranges come from the model, not from this service's own code:
/// `smithy_query(query="operation", operation="UpdateEventDataStore")` gives
/// `RetentionPeriod` `@range{min:7,max:3653}`, and
/// `smithy_query(query="operation", operation="GetQueryResults")` gives
/// `MaxQueryResults` `@range{min:1,max:1000}` on an operation whose `@paginated` trait
/// names no page size at all — so that member is not the limit
/// `InvalidMaxResultsException` speaks for and keeps this generic envelope, which is
/// what the recorded answer to an out-of-range `MaxQueryResults` carries. Each member is
/// exercised on BOTH published bounds, one past it in each direction.
#[tokio::test]
async fn a_value_outside_a_modelled_range_is_refused_without_quoting_it() {
    let emulator = Emulator::new();

    // (case, operation, request, the clause the refusal must state)
    let rows = [
        (
            "retention period one below the minimum, on create",
            "CreateEventDataStore",
            json!({"Name": "range-low", "RetentionPeriod": 6}),
            clause("retentionPeriod", "greater than or equal to 7"),
        ),
        (
            "retention period one above the maximum, on create",
            "CreateEventDataStore",
            json!({"Name": "range-high", "RetentionPeriod": 3654}),
            clause("retentionPeriod", "less than or equal to 3653"),
        ),
        (
            "retention period far above the maximum, on update",
            "UpdateEventDataStore",
            json!({"EventDataStore": "no-such-store", "RetentionPeriod": 999_999}),
            clause("retentionPeriod", "less than or equal to 3653"),
        ),
        (
            "retention period one below the minimum, on update",
            "UpdateEventDataStore",
            json!({"EventDataStore": "no-such-store", "RetentionPeriod": 6}),
            clause("retentionPeriod", "greater than or equal to 7"),
        ),
        (
            "a bounded integer that is not a declared page size, above its maximum",
            "GetQueryResults",
            json!({"QueryId": "00000000-0000-4000-8000-000000000000", "MaxQueryResults": 1001}),
            clause("maxQueryResults", "less than or equal to 1000"),
        ),
        (
            "the same member below its minimum",
            "GetQueryResults",
            json!({"QueryId": "00000000-0000-4000-8000-000000000000", "MaxQueryResults": 0}),
            clause("maxQueryResults", "greater than or equal to 1"),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let reply = emulator.call(operation, &request).await;
        reply.expect_error(case, VALIDATION_STATUS, VALIDATION_EXCEPTION);
        assert_eq!(
            reply.message(),
            expected,
            "case {case}: expected the member and the bound without the value, got {:?}",
            reply.body
        );
    }

    // A value INSIDE the range is not refused by the boundary at all: the published
    // bounds themselves are accepted, so the rows above are about the values past them.
    for (case, retention) in [("the minimum itself", 7), ("the maximum itself", 3653)] {
        let reply = emulator
            .call(
                "CreateEventDataStore",
                &json!({"Name": format!("range-ok-{retention}"), "RetentionPeriod": retention}),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case}: expected a published bound to be accepted, got {:?}",
            reply.body
        );
    }
}

/// A declared page-size member outside its modelled `@range` keeps the value-free clause
/// but carries the code its OPERATION models for a limit that is not valid.
///
/// `InvalidMaxResultsException` is "thrown if the limit specified is not valid"
/// (`smithy_query(query="shape", shape="InvalidMaxResultsException")`), and every
/// operation below declares it, declares no `ValidationException`, and names the member
/// as its `@paginated` `pageSize` (`smithy_query(query="operation",
/// operation="ListEventDataStores,ListQueries")`) — so a client catching the modelled
/// error would miss a generic refusal altogether. The rows differ along the operation,
/// the page-size member's own range and which published bound is broken; each bound comes
/// from the model, not from this service's code.
#[tokio::test]
async fn a_page_size_outside_its_range_carries_the_code_its_operation_models() {
    let emulator = Emulator::new();

    // (case, operation, request, the clause the refusal must state)
    let rows = [
        (
            "max results one below the minimum",
            "ListEventDataStores",
            json!({"MaxResults": 0}),
            limit_clause("maxResults", "greater than or equal to 1"),
        ),
        (
            "max results one above the maximum",
            "ListEventDataStores",
            json!({"MaxResults": 1001}),
            limit_clause("maxResults", "less than or equal to 1000"),
        ),
        (
            "max results far above the maximum",
            "ListEventDataStores",
            json!({"MaxResults": 1_000_000}),
            limit_clause("maxResults", "less than or equal to 1000"),
        ),
        (
            "a query listing's max results below the minimum",
            "ListQueries",
            json!({"EventDataStore": "00000000-0000-4000-8000-000000000000", "MaxResults": 0}),
            limit_clause("maxResults", "greater than or equal to 1"),
        ),
        (
            "a query listing's max results above the maximum",
            "ListQueries",
            json!({"EventDataStore": "00000000-0000-4000-8000-000000000000", "MaxResults": 1001}),
            limit_clause("maxResults", "less than or equal to 1000"),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let reply = emulator.call(operation, &request).await;
        reply.expect_error(case, VALIDATION_STATUS, INVALID_MAX_RESULTS_EXCEPTION);
        assert_eq!(
            reply.message(),
            expected,
            "case {case}: expected the member and the bound without the value, got {:?}",
            reply.body
        );
    }

    // The published bounds themselves are served, so the rows above are about the
    // values past them.
    for (case, max_results) in [("the lowest page size", 1), ("the largest", 1000)] {
        let reply = emulator
            .call("ListEventDataStores", &json!({"MaxResults": max_results}))
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case}: expected a published bound to be accepted, got {:?}",
            reply.body
        );
    }
}

/// RULE: a `@length` violation is stated the same way a `@range` one is — the member and the
/// bound it broke, with nothing of the value in the slot — so the value-free rendering is the
/// whole envelope rather than one class of it.
///
/// The rows span the two bounds a `@length` declares and two operations' members, since the
/// rule is the service's and not one member's.
#[tokio::test]
async fn a_length_violation_states_the_bound_and_no_value() {
    let emulator = Emulator::new();

    // (case, the operation, the request, the member path, the requirement it broke)
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            // `Name` is `EventDataStoreName` @length 3..128 (model).
            "a name below the modelled minimum length",
            "CreateEventDataStore",
            json!({"Name": "ab"}),
            "name",
            "Member must have length greater than or equal to 3".to_string(),
        ),
        (
            "a name above the modelled maximum length",
            "CreateEventDataStore",
            json!({"Name": "n".repeat(129)}),
            "name",
            "Member must have length less than or equal to 128".to_string(),
        ),
        (
            // `NextToken` is `PaginationToken` @length 4..1000 (model).
            "a next token below the modelled minimum length",
            "ListEventDataStores",
            json!({"NextToken": "tk3"}),
            "nextToken",
            "Member must have length greater than or equal to 4".to_string(),
        ),
    ];

    for (case, operation, request, member, requirement) in &rows {
        let reply = emulator.call(operation, request).await;
        reply.expect_error(case, VALIDATION_STATUS, VALIDATION_EXCEPTION);
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             {requirement}"
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            reply.body
        );
    }
}
