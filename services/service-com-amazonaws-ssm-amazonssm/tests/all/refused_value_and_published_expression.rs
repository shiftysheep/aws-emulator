// SPDX-License-Identifier: CC0-1.0

//! Three things a constraint clause of this service states, end to end over the front door:
//! WHICH expression a `@pattern` requirement quotes, WHICH constraints of one member are
//! stated, and WHETHER the clause carries the value the caller sent.
//!
//! The rules, each over a TABLE whose rows differ along what the rule generalises over — the
//! operation, the member, the constraint class, and how the submitted value sits relative to
//! each constraint — rather than over the one request a recorded unit sent:
//!
//! 1. **A `@pattern` clause quotes the expression the live service PUBLISHES for the member's
//!    parameter**, which for the role ARN a host-management registration names and for the
//!    version a document read or an association write selects is wider than the text this
//!    checkout's model declares: the role ARN keeps the whole-value `^`…`$` pair it is written
//!    in, and the document version names the two DOCUMENT REVIEW labels beside the three
//!    branches the model spells. A parameter the recordings show the model's own text for (the
//!    execution preview's version) keeps it, so the expression belongs to the parameter.
//! 2. **A member outside SEVERAL constraints of the set the service enforces is stated against
//!    each of them**, in the order that set states them — for the id of one automation
//!    execution the expression FIRST and the length bound it broke second, where this
//!    checkout's model, declaring the length alone, stated one clause of the two.
//! 3. **A clause carries the value the caller sent except where the operation states none, and
//!    NEVER for a member the model marks `@sensitive`** — so the two automation-execution
//!    entry points, the window edit, the window-target register, the window read and its
//!    target's edit state the member and the requirement alone, a parameter's `Value` does too
//!    whatever else that put is refused for,
//!    and the operations outside that set quote what they refused.
//!
//! Every call goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — and the one row whose value is ADMITTED is answered by
//! the handler out of persisted state rather than by the boundary.

use serde_json::{json, Value};

use crate::constraint_set_refusal_wording::{
    at_least, at_most, clause, detected, pattern, refusal, valueless_clause,
};
use crate::parameter_store::{call, error_code, error_message, router};

/// The expression the live service publishes for the IAM role a Default Host Management
/// Configuration registration names: the text `DHMCRoleArn` declares
/// (`smithy_query(query="shape",shape="DHMCRoleArn")`), the whole-value pair included.
const DHMC_ROLE_ARN_EXPRESSION: &str = r"^arn:aws[a-z0-9-]*:iam::\d{12}:role/[\w+=,.@/-]+$";

/// The expression the live service publishes for the version of a document a parameter may
/// select UNDER REVIEW: the alternation `DocumentVersion` declares
/// (`smithy_query(query="shape",shape="DocumentVersion")`), widened by the two document review
/// labels and quoted without the pair the model writes around it.
const REVIEWED_DOCUMENT_VERSION_EXPRESSION: &str =
    r"([$]LATEST|[$]DEFAULT|[$]APPROVED|[$]PENDING_REVIEW|^[1-9][0-9]*$)";

/// The expression the service publishes for the version of a document at every other
/// parameter: the model's own three branches, the pair dropped.
const DOCUMENT_VERSION_EXPRESSION: &str = r"([$]LATEST|[$]DEFAULT|^[1-9][0-9]*$)";

/// The expression the live service publishes for the id of one automation execution. The
/// model bounds `AutomationExecutionId` by its length alone
/// (`smithy_query(query="shape",shape="AutomationExecutionId")`: `length 36..36`), and the
/// service holds it to the hyphenated hexadecimal form as well, published without the pair.
const AUTOMATION_EXECUTION_ID_EXPRESSION: &str =
    "[a-fA-F0-9]{8}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{12}";

/// The expression the service publishes for a `MaintenanceWindowId`
/// (`smithy_query(query="shape",shape="MaintenanceWindowId")`: `length 20..20` with this
/// pattern), the pair included.
const WINDOW_ID_EXPRESSION: &str = "^mw-[0-9a-f]{17}$";

/// The expression the service publishes for the id of one inventory deletion
/// (`smithy_query(query="shape",shape="InventoryDeletionId")`), published without the pair the
/// model wrote around it.
const DELETION_ID_EXPRESSION: &str =
    "[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}";

/// The expression the service publishes for the KMS key a `SecureString` is sealed under
/// (`smithy_query(query="shape",shape="PutParameterRequest",member="KeyId")`: the member
/// targets `ParameterKeyId`), the pair and the group inside it included.
const PARAMETER_KEY_ID_EXPRESSION: &str = "^([a-zA-Z0-9:/_-]+)$";

/// The exact length an automation execution id carries, both bounds of it.
const AUTOMATION_EXECUTION_ID_LENGTH: usize = 36;

/// The exact length a maintenance window id carries.
const WINDOW_ID_LENGTH: usize = 20;

/// An automation execution id of the published form, which every constraint of the set admits.
const AN_EXECUTION_ID: &str = "5d0c1e7a-93b4-4f28-a6e1-2b7c9d4e8f10";

/// An id of the published length that is NOT the published form: the value that breaks the
/// expression and nothing else.
const NOT_A_UUID_OF_THE_LENGTH: &str = "not-a-uuid-but-36-characters-long!!!";

/// An association id of the form `AssociationId` requires, so a refusal of another member of
/// the same request is reached with nothing else in question.
const AN_ASSOCIATION_ID: &str = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";

/// A document every case addresses by name, well inside the expression a document name is held
/// to.
const A_DOCUMENT: &str = "AWS-RunShellScript";

/// A document version that is neither a label the alternation names nor a version number, and
/// is inside the length band a version is held to — so a refusal of it is the expression clause
/// alone.
const NOT_A_VERSION: &str = "0";

/// A `WindowId` of the published form that no create has minted.
const A_WINDOW_ID: &str = "mw-0123456789abcdef0";

/// RULE 1: the expression a clause quotes, over the parameters whose published text is wider
/// than the model's and over a sibling parameter that keeps the model's own.
#[tokio::test]
async fn a_pattern_clause_quotes_the_expression_the_parameter_publishes() {
    // (case, operation, body, the clauses the refusal states, in order)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "a role ARN that is no ARN at all, on the host-management register",
            "RegisterDefaultHostManagementConfiguration",
            json!({ "PermissionModel": "SELF_MANAGED", "RoleArn": "role/not-an-iam-role-arn" }),
            vec![clause(
                "role/not-an-iam-role-arn",
                "roleArn",
                &pattern(DHMC_ROLE_ARN_EXPRESSION),
            )],
        ),
        (
            // The same expression over a value that IS an ARN and names no role of twelve
            // account digits: one parameter, one published text, whatever the value broke in
            // it.
            "a role ARN whose account is not twelve digits",
            "RegisterDefaultHostManagementConfiguration",
            json!({ "PermissionModel": "SELF_MANAGED", "RoleArn": "arn:aws:iam::12345:role/R" }),
            vec![clause(
                "arn:aws:iam::12345:role/R",
                "roleArn",
                &pattern(DHMC_ROLE_ARN_EXPRESSION),
            )],
        ),
        (
            "a document version, on the document read that states no value",
            "DescribeDocument",
            json!({ "Name": A_DOCUMENT, "DocumentVersion": NOT_A_VERSION }),
            vec![valueless_clause(
                "documentVersion",
                &pattern(REVIEWED_DOCUMENT_VERSION_EXPRESSION),
            )],
        ),
        (
            // The same parameter on the other document READ, whose clauses state no value:
            // one published text, and the value half the operation's own.
            "the same version parameter on the other document read",
            "GetDocument",
            json!({ "Name": A_DOCUMENT, "DocumentVersion": NOT_A_VERSION }),
            vec![valueless_clause(
                "documentVersion",
                &pattern(REVIEWED_DOCUMENT_VERSION_EXPRESSION),
            )],
        ),
        (
            "the version an association write binds",
            "UpdateAssociation",
            json!({ "AssociationId": AN_ASSOCIATION_ID, "DocumentVersion": NOT_A_VERSION }),
            vec![clause(
                NOT_A_VERSION,
                "documentVersion",
                &pattern(REVIEWED_DOCUMENT_VERSION_EXPRESSION),
            )],
        ),
        (
            "the same parameter on the association create",
            "CreateAssociation",
            json!({ "Name": A_DOCUMENT, "DocumentVersion": NOT_A_VERSION }),
            vec![clause(
                NOT_A_VERSION,
                "documentVersion",
                &pattern(REVIEWED_DOCUMENT_VERSION_EXPRESSION),
            )],
        ),
        (
            // The sibling parameter the recordings show the model's own three branches for:
            // the expression belongs to the parameter rather than to the shape they share.
            "the version the execution preview selects, which keeps the model's text",
            "StartExecutionPreview",
            json!({ "DocumentName": A_DOCUMENT, "DocumentVersion": NOT_A_VERSION }),
            vec![valueless_clause(
                "documentVersion",
                &pattern(DOCUMENT_VERSION_EXPRESSION),
            )],
        ),
        (
            "the id of an automation execution, published without its pair",
            "GetAutomationExecution",
            json!({ "AutomationExecutionId": NOT_A_UUID_OF_THE_LENGTH }),
            vec![valueless_clause(
                "automationExecutionId",
                &pattern(AUTOMATION_EXECUTION_ID_EXPRESSION),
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

/// RULE 2: the whole stated set of an automation execution id, over both entry points that
/// address one and over a value past the length, short of it, inside it, and one the set
/// admits.
#[tokio::test]
async fn an_automation_execution_id_states_every_constraint_it_broke() {
    let past_the_length = format!("{AN_EXECUTION_ID}f");
    let short_of_it = &AN_EXECUTION_ID[..AN_EXECUTION_ID.len() - 1];

    // (case, operation, the id the request carried, the clauses the refusal states, in order)
    let rows: Vec<(&str, &str, String, Vec<String>)> = vec![
        (
            "one character past the fixed length, on the execution read",
            "GetAutomationExecution",
            past_the_length.clone(),
            vec![
                valueless_clause(
                    "automationExecutionId",
                    &pattern(AUTOMATION_EXECUTION_ID_EXPRESSION),
                ),
                valueless_clause(
                    "automationExecutionId",
                    &at_most(AUTOMATION_EXECUTION_ID_LENGTH),
                ),
            ],
        ),
        (
            "the same id on the stop, which addresses the same execution",
            "StopAutomationExecution",
            past_the_length,
            vec![
                valueless_clause(
                    "automationExecutionId",
                    &pattern(AUTOMATION_EXECUTION_ID_EXPRESSION),
                ),
                valueless_clause(
                    "automationExecutionId",
                    &at_most(AUTOMATION_EXECUTION_ID_LENGTH),
                ),
            ],
        ),
        (
            "one character short of it, which breaks the other bound",
            "GetAutomationExecution",
            short_of_it.to_string(),
            vec![
                valueless_clause(
                    "automationExecutionId",
                    &pattern(AUTOMATION_EXECUTION_ID_EXPRESSION),
                ),
                valueless_clause(
                    "automationExecutionId",
                    &at_least(AUTOMATION_EXECUTION_ID_LENGTH),
                ),
            ],
        ),
        (
            "a value of the fixed length that is not the published form",
            "StopAutomationExecution",
            NOT_A_UUID_OF_THE_LENGTH.to_string(),
            vec![valueless_clause(
                "automationExecutionId",
                &pattern(AUTOMATION_EXECUTION_ID_EXPRESSION),
            )],
        ),
    ];

    for (case, operation, id, clauses) in rows {
        let body = json!({ "AutomationExecutionId": id });
        let stated = refusal(case, operation, &body).await;
        let expected = detected(&clauses);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The other direction: an id the whole set ADMITS is not refused by the boundary at all —
    // the read is answered about the EXECUTION no start has minted, so widening what a clause
    // states never widens what is refused.
    let router = router();
    let case = "an id of the published form that no start minted";
    let (status, response) = call(
        &router,
        "GetAutomationExecution",
        &json!({ "AutomationExecutionId": AN_EXECUTION_ID }),
    )
    .await;
    assert_ne!(
        error_code(&response),
        "ValidationException",
        "case {case:?}: the set admits this id, got {status} {response}"
    );
}

/// RULE 3: whether a clause carries the value — over the operations that state none, over the
/// `@sensitive` member that never carries one, and over the operations that quote what they
/// refused.
#[tokio::test]
async fn a_clause_carries_the_value_only_where_the_operation_and_the_member_allow_it() {
    let long_window_id = format!("{A_WINDOW_ID}1");

    // (case, operation, body, the clauses the refusal states, in order)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "the window id of the window EDIT, over an expression and a ceiling",
            "UpdateMaintenanceWindow",
            json!({ "WindowId": long_window_id }),
            vec![
                valueless_clause("windowId", &pattern(WINDOW_ID_EXPRESSION)),
                valueless_clause("windowId", &at_most(WINDOW_ID_LENGTH)),
            ],
        ),
        (
            "the name that edit renames the window to, past its own ceiling",
            "UpdateMaintenanceWindow",
            json!({ "WindowId": A_WINDOW_ID, "Name": "n".repeat(129) }),
            vec![
                valueless_clause("name", &pattern(r"^[a-zA-Z0-9_\-.]{3,128}$")),
                valueless_clause("name", &at_most(128)),
            ],
        ),
        (
            "the window id of the TARGET register, over an expression and a floor",
            "RegisterTargetWithMaintenanceWindow",
            json!({
                "WindowId": "mw-abc",
                "ResourceType": "INSTANCE",
                "Targets": [{ "Key": "InstanceIds", "Values": ["i-0123456789abcdef0"] }],
            }),
            vec![
                valueless_clause("windowId", &pattern(WINDOW_ID_EXPRESSION)),
                valueless_clause("windowId", &at_least(WINDOW_ID_LENGTH)),
            ],
        ),
        (
            // A member of ANOTHER operation, addressed by an expression of its own: the
            // decision is the operation's, so an operation outside that set quotes what it
            // refused over the same constraint class.
            "an id on an operation that quotes its values",
            "DescribeInventoryDeletions",
            json!({ "DeletionId": "not-a-valid-deletion-id" }),
            vec![clause(
                "not-a-valid-deletion-id",
                "deletionId",
                &pattern(DELETION_ID_EXPRESSION),
            )],
        ),
        (
            // The KMS key a put names is not `@sensitive`, so the put quotes it — the same
            // operation whose `Value` is withheld below.
            "a key id of a put, which is no sensitive member",
            "PutParameter",
            json!({
                "Name": "/sensitive/key-id",
                "Type": "SecureString",
                "Value": "a value",
                "KeyId": "not a key id",
            }),
            vec![clause(
                "not a key id",
                "keyId",
                &pattern(PARAMETER_KEY_ID_EXPRESSION),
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

    // The `@sensitive` member: `PutParameter$Value` targets `PSParameterValue`
    // (`smithy_query(query="shape",shape="PSParameterValue")`), so the clause about it names
    // the member and the requirement and nothing of what the caller sent — the empty value
    // being the one value under the floor Parameter Store holds one to.
    let router = router();
    let case = "the value of a put, which is a sensitive member";
    let (status, response) = call(
        &router,
        "PutParameter",
        &json!({ "Name": "/sensitive/value", "Type": "String", "Value": "" }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a value under the floor is refused, got {status} {response}"
    );
    let stated = error_message(&response);
    let expected = detected(&[valueless_clause(
        "value",
        &at_least(1),
    )]);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
}
