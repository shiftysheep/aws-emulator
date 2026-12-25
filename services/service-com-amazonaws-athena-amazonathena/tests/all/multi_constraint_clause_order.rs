// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ORDER the clauses of ONE member are stated in when a single value
//! breaks more than one of that member's modelled constraints.
//!
//! THE RULE UNDER TEST: a value that breaks N of its member's constraints is refused with
//! `<N> validation errors detected: ` over one clause per broken constraint joined by `; `, and
//! within one member the `@pattern` clause is stated BEFORE the `@length` clause — the
//! expression is the shape of the value and the bound is a measure of it. The count is how many
//! constraints the value broke, so a value breaking one of the two is told that one alone.
//!
//! Which operation carried the member does not change any of it: the member's shape decides the
//! requirement and the rendering, so every operation that reaches one of those shapes is stated
//! alike. The rows therefore span the SHAPES that declare both a `@pattern` and a `@length`
//! together with the operations that carry them, and differ along the expression, the limit, how
//! far past the limit the value sits, which characters put it outside the expression, whether
//! the member travels in the path or in the body, and whether the service publishes the
//! expression unanchored or as the model declares it.
//!
//! Every bound and expression below is the model's, read with
//! `smithy_query(query="shape",shape="NotebookId,ClientRequestToken,StatementName,CapacityReservationName,S3Uri")`
//! and `smithy_query(query="operation",operation="CreateNotebook,ImportNotebook,UpdateNotebook,UpdateNotebookMetadata,DeleteNotebook,ExportNotebook,GetNotebookMetadata,ListNotebookSessions,GetPreparedStatement,GetCapacityReservation")`.
//!
//! Nothing here waits on the wall clock: every assertion is about what one call answers.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    ERROR_CODE_INVALID_INPUT, NOTEBOOK_TYPE_IPYNB,
};

use crate::harness::{assert_refusal, call, message, router};

/// The expression a clause about a `NotebookId` or a `ClientRequestToken` quotes: the modelled
/// one (`^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$`) as this service
/// publishes it, which is the expression inside its whole-value anchors.
///
/// Written out here rather than read off the implementation, so a clause that lost part of the
/// expression fails the row.
const PUBLISHED_UUID_PATTERN: &str =
    "[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}";

/// The modelled maximum both of those shapes declare (`@length min 1 max 36`).
const MAX_UUID_CHARS: usize = 36;

/// The expression a clause about a `StatementName` quotes, published the same way.
const PUBLISHED_STATEMENT_NAME_PATTERN: &str = "[a-zA-Z_][a-zA-Z0-9_@:]{1,256}";

/// The modelled maximum on `StatementName` (`@length min 1 max 256`).
const MAX_STATEMENT_NAME_CHARS: usize = 256;

/// The expression a clause about a `CapacityReservationName` quotes, published the same way.
const PUBLISHED_RESERVATION_NAME_PATTERN: &str = "[a-zA-Z0-9._-]+";

/// The modelled maximum on `CapacityReservationName` (`@length min 1 max 128`).
const MAX_RESERVATION_NAME_CHARS: usize = 128;

/// The expression a clause about an `S3Uri` quotes: this service publishes that one AS THE
/// MODEL DECLARES IT, anchors included.
const PUBLISHED_S3_URI_PATTERN: &str = "^(https|s3|S3)://([^/]+)/?(.*)$";

/// The modelled maximum on `S3Uri` (`@length min 0 max 1024`).
const MAX_S3_URI_CHARS: usize = 1024;

/// The workgroup a notebook request addresses. Which workgroup it names cannot matter to any
/// row: a request whose input breaks a modelled constraint is refused before any handler
/// resolves the workgroup.
const WORK_GROUP: &str = "spark-clause-order";

/// The clause stating that the value at `member` is outside the expression `pattern`.
fn pattern_clause(member: &str, pattern: &str) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {pattern}"
    )
}

/// The clause stating that the value at `member` is longer than `max`.
fn length_clause(member: &str, max: usize) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must have length less than \
         or equal to {max}"
    )
}

/// The envelope over ONE broken constraint.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The envelope over the two clauses of one member, in the order this service states them.
fn expression_then_length(member: &str, pattern: &str, max: usize) -> String {
    format!(
        "2 validation errors detected: {}; {}",
        pattern_clause(member, pattern),
        length_clause(member, max)
    )
}

/// A value of `count` characters that no expression under test admits: `x` is outside the
/// hexadecimal class the UUID expression names and the value carries none of the separators it
/// requires.
fn plain(count: usize) -> String {
    "x".repeat(count)
}

/// RULE: a member whose value breaks BOTH its `@pattern` and its `@length` is refused with two
/// clauses, the expression stated first and the bound second.
#[tokio::test]
async fn a_value_outside_both_its_expression_and_its_ceiling_states_the_expression_first() {
    let router = router();

    // One character past the maximum of `NotebookId` / `ClientRequestToken`, which is also one
    // past the only length the UUID expression admits — so every value here is outside both.
    let one_past_uuid = MAX_UUID_CHARS + 1;
    // (case, operation, request, the member a clause names, the expression it quotes, the
    // bound it states)
    let rows: Vec<(&str, &str, Value, &str, &str, usize)> = vec![
        (
            "a token of one character past the maximum, carried in the body",
            "CreateNotebook",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "clause-order",
                "ClientRequestToken": plain(one_past_uuid),
            }),
            "clientRequestToken",
            PUBLISHED_UUID_PATTERN,
            MAX_UUID_CHARS,
        ),
        (
            "a token that is a UUID with one character appended",
            "CreateNotebook",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "clause-order",
                "ClientRequestToken": "1234abcd-1111-2222-3333-444455556666f",
            }),
            "clientRequestToken",
            PUBLISHED_UUID_PATTERN,
            MAX_UUID_CHARS,
        ),
        (
            "a token of upper-case hexadecimal one character too long",
            "ImportNotebook",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "clause-order",
                "Type": NOTEBOOK_TYPE_IPYNB,
                "Payload": "{}",
                "ClientRequestToken": "1234ABCD-1111-2222-3333-444455556666F",
            }),
            "clientRequestToken",
            PUBLISHED_UUID_PATTERN,
            MAX_UUID_CHARS,
        ),
        (
            "a notebook id of one character past the maximum, carried in the path",
            "DeleteNotebook",
            json!({ "NotebookId": plain(one_past_uuid) }),
            "notebookId",
            PUBLISHED_UUID_PATTERN,
            MAX_UUID_CHARS,
        ),
        (
            "a notebook id far past the maximum",
            "ExportNotebook",
            json!({ "NotebookId": plain(200) }),
            "notebookId",
            PUBLISHED_UUID_PATTERN,
            MAX_UUID_CHARS,
        ),
        (
            "a notebook id of hexadecimal characters with no separators",
            "GetNotebookMetadata",
            json!({ "NotebookId": "0".repeat(one_past_uuid) }),
            "notebookId",
            PUBLISHED_UUID_PATTERN,
            MAX_UUID_CHARS,
        ),
        (
            "a notebook id addressed by a listing that also takes a page size",
            "ListNotebookSessions",
            json!({ "NotebookId": plain(one_past_uuid) }),
            "notebookId",
            PUBLISHED_UUID_PATTERN,
            MAX_UUID_CHARS,
        ),
        (
            "a notebook id beside a well-formed payload",
            "UpdateNotebook",
            json!({
                "NotebookId": plain(one_past_uuid),
                "Type": NOTEBOOK_TYPE_IPYNB,
                "Payload": "{}",
            }),
            "notebookId",
            PUBLISHED_UUID_PATTERN,
            MAX_UUID_CHARS,
        ),
        (
            "a notebook id beside a well-formed name",
            "UpdateNotebookMetadata",
            json!({
                "NotebookId": "1234abcd-1111-2222-3333-4444555566667",
                "Name": "clause-order",
            }),
            "notebookId",
            PUBLISHED_UUID_PATTERN,
            MAX_UUID_CHARS,
        ),
        (
            "a statement name one character past its maximum that also opens with a digit",
            "GetPreparedStatement",
            json!({
                "StatementName": format!("1{}", "x".repeat(MAX_STATEMENT_NAME_CHARS)),
                "WorkGroup": "primary",
            }),
            "statementName",
            PUBLISHED_STATEMENT_NAME_PATTERN,
            MAX_STATEMENT_NAME_CHARS,
        ),
        (
            "a reservation name one character past its maximum carrying a space",
            "GetCapacityReservation",
            json!({ "Name": format!("a {}", "a".repeat(MAX_RESERVATION_NAME_CHARS - 1)) }),
            "name",
            PUBLISHED_RESERVATION_NAME_PATTERN,
            MAX_RESERVATION_NAME_CHARS,
        ),
        (
            "a location one character past its maximum that is no URI at all",
            "ImportNotebook",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "clause-order",
                "Type": NOTEBOOK_TYPE_IPYNB,
                "NotebookS3LocationUri": plain(MAX_S3_URI_CHARS + 1),
            }),
            "notebookS3LocationUri",
            PUBLISHED_S3_URI_PATTERN,
            MAX_S3_URI_CHARS,
        ),
    ];

    for (case, operation, request, member, pattern, max) in rows {
        let (status, refused) = call(&router, operation, &request).await;
        assert_refusal(
            case,
            status,
            &refused,
            ERROR_CODE_INVALID_INPUT,
            &expression_then_length(member, pattern, max),
        );
    }
}

/// RULE: the envelope's count is how many constraints the value broke, so a value outside ONE of
/// the two is told that one clause alone — the ordering rule never adds a clause.
#[tokio::test]
async fn a_value_outside_one_constraint_is_told_that_one_clause_alone() {
    let router = router();

    // (case, operation, request, the one clause the refusal states)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            // The expression admits exactly 36 characters, so a value AT the maximum can only
            // be outside the expression.
            "a notebook id at the maximum that is not a UUID",
            "DeleteNotebook",
            json!({ "NotebookId": plain(MAX_UUID_CHARS) }),
            pattern_clause("notebookId", PUBLISHED_UUID_PATTERN),
        ),
        (
            "a token at the maximum that is not a UUID",
            "CreateNotebook",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "clause-order",
                "ClientRequestToken": plain(MAX_UUID_CHARS),
            }),
            pattern_clause("clientRequestToken", PUBLISHED_UUID_PATTERN),
        ),
        (
            // `^[a-zA-Z_][a-zA-Z0-9_@:]{1,256}$` admits a leading letter and 256 more admitted
            // characters, so a name of 257 of them is inside the expression and one past the
            // bound.
            "a statement name one character past its bound that the expression admits",
            "GetPreparedStatement",
            json!({
                "StatementName": format!("s{}", "x".repeat(MAX_STATEMENT_NAME_CHARS)),
                "WorkGroup": "primary",
            }),
            length_clause("statementName", MAX_STATEMENT_NAME_CHARS),
        ),
        (
            "a statement name inside its bound that opens with a digit",
            "GetPreparedStatement",
            json!({ "StatementName": "1bad-name", "WorkGroup": "primary" }),
            pattern_clause("statementName", PUBLISHED_STATEMENT_NAME_PATTERN),
        ),
        (
            "a reservation name one character past its bound that the expression admits",
            "GetCapacityReservation",
            json!({ "Name": "a".repeat(MAX_RESERVATION_NAME_CHARS + 1) }),
            length_clause("name", MAX_RESERVATION_NAME_CHARS),
        ),
        (
            "a reservation name inside its bound carrying a space",
            "GetCapacityReservation",
            json!({ "Name": "a reservation" }),
            pattern_clause("name", PUBLISHED_RESERVATION_NAME_PATTERN),
        ),
        (
            "a location one character past its bound that the expression admits",
            "ImportNotebook",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "clause-order",
                "Type": NOTEBOOK_TYPE_IPYNB,
                "NotebookS3LocationUri":
                    format!("s3://bucket/{}", "k".repeat(MAX_S3_URI_CHARS - 11)),
            }),
            length_clause("notebookS3LocationUri", MAX_S3_URI_CHARS),
        ),
        (
            "a location inside its bound that is no URI at all",
            "ImportNotebook",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "clause-order",
                "Type": NOTEBOOK_TYPE_IPYNB,
                "NotebookS3LocationUri": "not-a-uri",
            }),
            pattern_clause("notebookS3LocationUri", PUBLISHED_S3_URI_PATTERN),
        ),
    ];

    for (case, operation, request, clause) in rows {
        let (status, refused) = call(&router, operation, &request).await;
        assert_refusal(
            case,
            status,
            &refused,
            ERROR_CODE_INVALID_INPUT,
            &one_error(&clause),
        );
    }
}

/// RULE: a value INSIDE both constraints is not refused for either of them — the clause order is
/// about the requirements a value broke, not about every value.
#[tokio::test]
async fn a_value_inside_both_constraints_is_not_refused_for_either() {
    let router = router();

    // Rows differ along the shape and the operation, each carrying a value at or inside both
    // published bounds.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a well-formed notebook id of the one length the expression admits",
            "GetNotebookMetadata",
            json!({ "NotebookId": "1234abcd-1111-2222-3333-444455556666" }),
        ),
        (
            "a well-formed token beside a well-formed name",
            "CreateNotebook",
            json!({
                "WorkGroup": WORK_GROUP,
                "Name": "clause-order",
                "ClientRequestToken": "1234abcd-1111-2222-3333-444455556666",
            }),
        ),
        (
            "a statement name at its maximum that the expression admits",
            "GetPreparedStatement",
            json!({
                "StatementName": format!("s{}", "x".repeat(MAX_STATEMENT_NAME_CHARS - 1)),
                "WorkGroup": "primary",
            }),
        ),
        (
            "a reservation name at its maximum that the expression admits",
            "GetCapacityReservation",
            json!({ "Name": "a".repeat(MAX_RESERVATION_NAME_CHARS) }),
        ),
    ];

    for (case, operation, request) in rows {
        // Whatever the call then answers — served, or refused for a reason of its own, such as a
        // resource this account does not hold — it is not refused for either of the two
        // constraints the value is inside.
        let (status, answered) = call(&router, operation, &request).await;
        let stated = message(&answered);
        assert!(
            !stated.contains("validation error"),
            "case {case:?}: a value inside both constraints must not be refused for either, \
             got {status} with {stated:?}"
        );
    }
}
