// SPDX-License-Identifier: CC0-1.0

//! WHICH HALF of a boundary refusal's clause an operation states: the member and the
//! requirement alone, or those with the value the caller sent quoted in front of them.
//!
//! The rule pinned here: **whether a constraint clause quotes the value it refused belongs to
//! the OPERATION the request named, not to the member, the shape, the constraint class or the
//! position the member sat at** — so an operation that withholds the value withholds it in
//! every clause of every refusal it answers, while a sibling operation carrying the SAME shape
//! quotes the same value back.
//!
//! The rows span what that rule generalises over: five operations across three planes (the
//! document read and delete, the OpsItem related-item detach, and the window read and its
//! target's edit), the member each addresses its subject by, five constraint classes (a
//! regular expression, a length ceiling, a length floor, an enumerated value set and an absent
//! required member), and values that break one constraint of a member's set or two of them at
//! once — beside the operations outside that set, which quote the value over those same
//! classes, clause counts and member-path shapes.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — and the clause helpers are the ones the sibling refusal
//! suites word their sentences with (`all/constraint_set_refusal_wording.rs`).

use serde_json::{json, Value};

use crate::constraint_set_refusal_wording::{
    at_least, at_most, clause, detected, pattern, refusal, valueless_clause,
};

/// The expression the service publishes for a `MaintenanceWindowId`
/// (`smithy_query(query="shape",shape="MaintenanceWindowId")`: `length 20..20` and this text),
/// the whole-value pair included.
const WINDOW_ID_EXPRESSION: &str = "^mw-[0-9a-f]{17}$";

/// The length a `MaintenanceWindowId` is fixed at, from the same shape.
const WINDOW_ID_LENGTH: usize = 20;

/// The expression the service publishes for a `MaintenanceWindowName`
/// (`smithy_query(query="shape",shape="MaintenanceWindowName")`), the pair included.
const WINDOW_NAME_EXPRESSION: &str = r"^[a-zA-Z0-9_\-.]{3,128}$";

/// The expression the service publishes for the `Name` a document is DELETED by
/// (`smithy_query(query="shape",shape="DocumentName")`), the pair included.
const DOCUMENT_NAME_EXPRESSION: &str = r"^[a-zA-Z0-9_\-.]{3,128}$";

/// The expression the service publishes for the `Name` a document is READ by: the one it
/// publishes at every parameter that ADDRESSES a document
/// (`smithy-model/LOCAL-ADDITIONS.md`, which owns that width), the pair included.
const DOCUMENT_ARN_EXPRESSION: &str = r"^[a-zA-Z0-9_\-.:/]{3,200}$";

/// The expression the service publishes for an `OpsItemId`
/// (`smithy_query(query="shape",shape="OpsItemId")`), the pair included.
const OPS_ITEM_ID_EXPRESSION: &str = "^(oi)-[0-9a-f]{12}$";

/// The values `com.amazonaws.ssm#DocumentFormat` admits
/// (`smithy_query(query="shape",shape="DocumentFormat")`), in the order this service lists
/// them.
const DOCUMENT_FORMAT_VALUES: &str = "YAML, JSON, TEXT";

/// A `WindowId` of the published form that no create has minted, so a clause about ANOTHER
/// member of the same request is the only one the refusal states.
const A_WINDOW_ID: &str = "mw-0123456789abcdef0";

/// A `WindowTargetId` of the published 8-4-4-4-12 form that nothing has minted, on the same
/// terms.
const A_WINDOW_TARGET_ID: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";

/// An `OpsItemId` of the published form that no create has minted, on the same terms.
const AN_OPS_ITEM_ID: &str = "oi-0123456789ab";

/// A document name every character of both published document expressions admits.
const A_DOCUMENT_NAME: &str = "AWS-RunShellScript";

/// The requirement clause for a value outside an enumerated type's value set.
fn enum_set(values: &str) -> String {
    format!("Member must satisfy enum value set: [{values}]")
}

/// RULE: the operations that withhold the refused value state the member and the requirement
/// alone, in every clause, whatever constraint class the request broke.
#[tokio::test]
async fn a_withholding_operation_states_no_value_in_any_clause() {
    // A window id one character past the length a window id is fixed at, and so outside its
    // expression too: the shortest value that breaks BOTH constraints of the shape.
    let long_window_id = format!("{A_WINDOW_ID}1");
    // A window id of the fixed length whose hex digits are not all lowercase: the expression
    // alone.
    let miscased_window_id = "mw-0123456789abcdeF0";
    // One digit short of the fixed length: the expression and the floor.
    let short_window_id = "mw-0123456789abcde";

    // (case, operation, body, the clauses the refusal states, in order)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "a document name shorter than the delete's expression admits",
            "DeleteDocument",
            json!({ "Name": "ab" }),
            vec![valueless_clause("name", &pattern(DOCUMENT_NAME_EXPRESSION))],
        ),
        (
            "a document name carrying a character that expression refuses",
            "DeleteDocument",
            json!({ "Name": "my document" }),
            vec![valueless_clause("name", &pattern(DOCUMENT_NAME_EXPRESSION))],
        ),
        (
            "a document name past the width that expression admits",
            "DeleteDocument",
            json!({ "Name": "d".repeat(129) }),
            vec![valueless_clause("name", &pattern(DOCUMENT_NAME_EXPRESSION))],
        ),
        (
            "a format outside the enumerated type the read takes",
            "GetDocument",
            json!({ "Name": A_DOCUMENT_NAME, "DocumentFormat": "XML" }),
            vec![valueless_clause(
                "documentFormat",
                &enum_set(DOCUMENT_FORMAT_VALUES),
            )],
        ),
        (
            "another value outside the same enumerated type",
            "GetDocument",
            json!({ "Name": A_DOCUMENT_NAME, "DocumentFormat": "json" }),
            vec![valueless_clause(
                "documentFormat",
                &enum_set(DOCUMENT_FORMAT_VALUES),
            )],
        ),
        (
            "a document name shorter than the read's expression admits",
            "GetDocument",
            json!({ "Name": "no" }),
            vec![valueless_clause("name", &pattern(DOCUMENT_ARN_EXPRESSION))],
        ),
        (
            "an OpsItem id one character short of its expression, detached from",
            "DisassociateOpsItemRelatedItem",
            json!({ "OpsItemId": "oi-0123456789abc", "AssociationId": "an-association" }),
            vec![valueless_clause(
                "opsItemId",
                &pattern(OPS_ITEM_ID_EXPRESSION),
            )],
        ),
        (
            "an OpsItem id whose hex digits are not all lowercase",
            "DisassociateOpsItemRelatedItem",
            json!({ "OpsItemId": "oi-0123456789AB", "AssociationId": "an-association" }),
            vec![valueless_clause(
                "opsItemId",
                &pattern(OPS_ITEM_ID_EXPRESSION),
            )],
        ),
        (
            "a required member the same detach left out altogether",
            "DisassociateOpsItemRelatedItem",
            json!({ "OpsItemId": AN_OPS_ITEM_ID }),
            vec![valueless_clause("associationId", "Member must not be null")],
        ),
        (
            "a window id past the length the window read takes it at",
            "GetMaintenanceWindow",
            json!({ "WindowId": long_window_id }),
            vec![
                valueless_clause("windowId", &pattern(WINDOW_ID_EXPRESSION)),
                valueless_clause("windowId", &at_most(WINDOW_ID_LENGTH)),
            ],
        ),
        (
            "a window id of that length whose digits the expression refuses",
            "GetMaintenanceWindow",
            json!({ "WindowId": miscased_window_id }),
            vec![valueless_clause("windowId", &pattern(WINDOW_ID_EXPRESSION))],
        ),
        (
            "a window id one digit short of that length",
            "GetMaintenanceWindow",
            json!({ "WindowId": short_window_id }),
            vec![
                valueless_clause("windowId", &pattern(WINDOW_ID_EXPRESSION)),
                valueless_clause("windowId", &at_least(WINDOW_ID_LENGTH)),
            ],
        ),
        (
            "the same window id on the edit of a registered target",
            "UpdateMaintenanceWindowTarget",
            json!({
                "WindowId": miscased_window_id,
                "WindowTargetId": A_WINDOW_TARGET_ID,
            }),
            vec![valueless_clause("windowId", &pattern(WINDOW_ID_EXPRESSION))],
        ),
        (
            "a window id past its length on that same edit",
            "UpdateMaintenanceWindowTarget",
            json!({
                "WindowId": long_window_id,
                "WindowTargetId": A_WINDOW_TARGET_ID,
            }),
            vec![
                valueless_clause("windowId", &pattern(WINDOW_ID_EXPRESSION)),
                valueless_clause("windowId", &at_most(WINDOW_ID_LENGTH)),
            ],
        ),
        (
            "the NAME that edit gives the registration, under its floor",
            "UpdateMaintenanceWindowTarget",
            json!({
                "WindowId": A_WINDOW_ID,
                "WindowTargetId": A_WINDOW_TARGET_ID,
                "Name": "ab",
            }),
            vec![
                valueless_clause("name", &pattern(WINDOW_NAME_EXPRESSION)),
                valueless_clause("name", &at_least(3)),
            ],
        ),
        (
            "a required member that edit left out altogether",
            "UpdateMaintenanceWindowTarget",
            json!({ "WindowId": A_WINDOW_ID }),
            vec![valueless_clause("windowTargetId", "Member must not be null")],
        ),
    ];

    for (case, operation, body, clauses) in rows {
        let stated = refusal(case, operation, &body).await;
        let expected = detected(&clauses);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains("Value '"),
            "case {case:?}: no clause of this operation quotes a value, got {stated:?}"
        );
    }
}

/// THE OTHER SIDE of the rule: the operations outside that set quote the value they refused —
/// over the same constraint classes, the same clause counts and the same member-path shapes —
/// so the decision belongs to the operation rather than to the shape or the constraint class.
#[tokio::test]
async fn a_quoting_operation_states_the_value_over_the_same_shapes() {
    // (case, operation, body, the clauses the refusal states, in order)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            // An id addressed by an expression, as the window id and the OpsItem id above are:
            // one clause, the value quoted.
            "an identifier's expression on an operation that quotes its values",
            "DescribeInventoryDeletions",
            json!({ "DeletionId": "not-a-valid-deletion-id" }),
            vec![clause(
                "not-a-valid-deletion-id",
                "deletionId",
                &pattern("[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}"),
            )],
        ),
        (
            // TWO clauses about one member, as the window-id rows above state them: both quote
            // the value, so the count and the order are the shape's and the value half the
            // operation's.
            "two clauses about one member, both quoting the value",
            "ListInventoryEntries",
            json!({ "InstanceId": "i-zzz", "TypeName": "AWS:Application" }),
            vec![
                clause("i-zzz", "instanceId", &at_least(10)),
                clause(
                    "i-zzz",
                    "instanceId",
                    &pattern(r"(^i-(\w{8}|\w{17})$)|(^mi-\w{17}$)"),
                ),
            ],
        ),
        (
            // An enumerated type on an operation outside the set: the same clause shape the
            // document read states without a value.
            "an enumerated type on an operation that quotes its values",
            "PutParameter",
            json!({ "Name": "/withheld/type", "Value": "v", "Type": "Secret" }),
            vec![clause(
                "Secret",
                "type",
                &enum_set("SecureString, StringList, String"),
            )],
        ),
    ];

    for (case, operation, body, clauses) in rows {
        let stated = refusal(case, operation, &body).await;
        let expected = detected(&clauses);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}
