// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the CALLER of a request that addresses a machine learning TRANSFORM
//! perform the action it asks for, end to end over the wire.
//!
//! RULE: a machine learning transform is an IAM resource of this service
//! (`arn:aws:glue:<region>:<account>:mlTransform/<transform id>`), so every call that addresses
//! one is authorized against the identity-based policies in force on the principal that signed
//! it, against the action `glue:<OperationName>` and the ARN built from the `TransformId` AS
//! SENT — and that decision is taken BEFORE the request's own input is judged and before
//! anything is looked up. So a caller whose grant names one transform is refused
//! `AccessDeniedException` for every other id, whatever its length and whether or not a
//! transform exists under it, while a caller whose grant covers the id reaches the operation
//! itself — where an unknown id is the operation's own entity miss and an id past the modelled
//! bound is the constraint refusal.
//!
//! IAM and STS are mounted beside this service on ONE engine, because the policies the decision
//! is taken from are the records `iam:CreateRole` / `iam:PutRolePolicy` wrote and the principal
//! a request speaks for is the session `sts:AssumeRole` minted: what a row is judged against is
//! what those services persisted, never anything this suite handed Glue. The harness is the one
//! [`crate::catalog_identity_authorization`] already stands up for the Data Catalog half of the
//! same rule.
//!
//! The rows differ along what the rule generalises over: WHICH transform-addressed operation is
//! asked (every one of them — the reads of a transform and of its task runs, the write, the
//! delete and each task run started over one), WHICH id the request addresses (the granted one,
//! another transform this account really holds, an id of the longest admitted length no
//! transform exists under, and one byte past that bound), and WHOSE policy decides (a grant
//! scoped to one transform, a grant scoped to one action, a grant covering every transform, and
//! the account's own credential, which holds no IAM policies at all).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_identity_authorization::{
    account_id, allow, emulator, glue_as, query, session_of, ACCOUNT_KEY, REGION,
};
use crate::crawler_role_trust::glue_trust;

/// The longest `TransformId` the model admits: `HashString` is `@length` 1..255
/// (`smithy_query(query="operation",operation="StartMLEvaluationTaskRun")`).
const MAX_TRANSFORM_ID: usize = 255;

/// The role every transform below is created with: "the name or Amazon Resource Name (ARN) of
/// the IAM role with the required permissions" (`CreateMLTransform$Role`), which this account's
/// IAM has to hold with a trust document admitting the Glue service principal.
const ML_ROLE: &str = "glue-ml-transform-role";

/// The only `TransformType` the model publishes (`smithy_query(query="shape",
/// shape="TransformType")`, values `FIND_MATCHES`).
const TRANSFORM_TYPE: &str = "FIND_MATCHES";

/// The ARN of the machine learning transform `transform_id`, as AWS addresses one.
fn transform_arn(transform_id: &str) -> String {
    format!(
        "arn:aws:glue:{REGION}:{}:mlTransform/{transform_id}",
        account_id()
    )
}

/// An id of `width` bytes no create minted, so no transform of this account is held under it.
fn unheld_id(width: usize) -> String {
    let mut id = String::from("tfm");
    id.push_str(&"0".repeat(width - id.len()));
    id
}

/// The message a refusal carries, whatever member the envelope spells it in: a modelled error
/// carries `Message`, the constraint validator's `message`.
fn refusal_message(answered: &Value) -> String {
    answered["Message"]
        .as_str()
        .or_else(|| answered["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The awsJson error code of an answer, which may carry a namespace.
fn refusal_code(answered: &Value) -> String {
    answered["__type"].as_str().unwrap_or_default().to_string()
}

/// Create the service role every transform is registered with, and answer its ARN.
async fn given_service_role(router: &MultiServiceRouter) -> String {
    query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", ML_ROLE.to_string()),
            ("AssumeRolePolicyDocument", glue_trust()),
        ],
    )
    .await;
    format!("arn:aws:iam::{}:role/{ML_ROLE}", account_id())
}

/// Register one transform as the ACCOUNT itself — which holds no IAM policies and is therefore
/// not bounded by this decision — and answer the `TransformId` the create minted.
async fn given_transform(router: &MultiServiceRouter, name: &str, role: &str) -> String {
    let (status, created) = glue_as(
        router,
        ACCOUNT_KEY,
        "CreateMLTransform",
        &json!({
            "Name": name,
            "InputRecordTables": [],
            "Parameters": {
                "TransformType": TRANSFORM_TYPE,
                "FindMatchesParameters": { "PrimaryKeyColumnName": "vendor_id" },
            },
            "Role": role,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateMLTransform must be served, got {status} with {created}"
    );
    created["TransformId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateMLTransform must answer a TransformId, got {created}"))
        .to_string()
}

/// One operation that addresses a transform: the case, the operation, the members it carries
/// beside the `TransformId`, and the action a refusal of it names.
struct Call {
    case: &'static str,
    operation: &'static str,
    extra: Value,
    action: &'static str,
}

/// Every operation of this API whose input carries a `TransformId`, which is exactly the set the
/// rule covers (`smithy_query(query="digest")`: the reads of a transform and of its task runs,
/// the write, the delete, and each task run started over one).
fn transform_calls() -> Vec<Call> {
    vec![
        Call {
            case: "a transform read",
            operation: "GetMLTransform",
            extra: Value::Null,
            action: "glue:GetMLTransform",
        },
        Call {
            case: "a transform write",
            operation: "UpdateMLTransform",
            extra: json!({ "Description": "retuned" }),
            action: "glue:UpdateMLTransform",
        },
        Call {
            case: "its task run listing",
            operation: "GetMLTaskRuns",
            extra: Value::Null,
            action: "glue:GetMLTaskRuns",
        },
        Call {
            case: "one of its task runs",
            operation: "GetMLTaskRun",
            extra: json!({ "TaskRunId": "tsk-0000" }),
            action: "glue:GetMLTaskRun",
        },
        Call {
            case: "a task run cancellation",
            operation: "CancelMLTaskRun",
            extra: json!({ "TaskRunId": "tsk-0000" }),
            action: "glue:CancelMLTaskRun",
        },
        Call {
            case: "an evaluation task run",
            operation: "StartMLEvaluationTaskRun",
            extra: Value::Null,
            action: "glue:StartMLEvaluationTaskRun",
        },
        Call {
            case: "a labelling set generation task run",
            operation: "StartMLLabelingSetGenerationTaskRun",
            extra: json!({ "OutputS3Path": "s3://labels/out/" }),
            action: "glue:StartMLLabelingSetGenerationTaskRun",
        },
        Call {
            case: "a label export task run",
            operation: "StartExportLabelsTaskRun",
            extra: json!({ "OutputS3Path": "s3://labels/out/" }),
            action: "glue:StartExportLabelsTaskRun",
        },
        Call {
            case: "a label import task run",
            operation: "StartImportLabelsTaskRun",
            extra: json!({ "InputS3Path": "s3://labels/in/labels.csv" }),
            action: "glue:StartImportLabelsTaskRun",
        },
        Call {
            case: "a transform delete",
            operation: "DeleteMLTransform",
            extra: Value::Null,
            action: "glue:DeleteMLTransform",
        },
    ]
}

/// The body one of those calls sends for `transform_id`.
fn body_for(call: &Call, transform_id: &str) -> Value {
    let mut body = json!({ "TransformId": transform_id });
    if let Some(members) = call.extra.as_object() {
        for (member, value) in members {
            body[member] = value.clone();
        }
    }
    body
}

/// Assert `answered` is the authorization refusal naming `action` on `resource`.
fn assert_denied(case: &str, status: u16, answered: &Value, action: &str, resource: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected the authorization refusal at HTTP 400, got {status} with \
         {answered}"
    );
    assert_eq!(
        refusal_code(answered),
        "AccessDeniedException",
        "case {case:?}: expected AccessDeniedException, got {answered}"
    );
    let message = refusal_message(answered);
    let expected = format!(
        "is not authorized to perform: {action} on resource: {resource} because no \
         identity-based policy allows the {action} action"
    );
    assert!(
        message.contains(&expected) && message.starts_with("User: "),
        "case {case:?}: expected the refusal to carry {expected:?}, got {message:?}"
    );
}

/// RULE: a call that addresses a machine learning transform is decided against the caller's own
/// identity-based policies, on the action it asks for and the transform the request names — so a
/// grant written for ONE transform serves calls about that transform and refuses the identical
/// call about any other id, whether or not a transform exists under it.
#[tokio::test]
async fn a_transform_call_is_decided_by_the_callers_own_identity_policies() {
    let router = emulator();
    let role = given_service_role(&router).await;
    let granted = given_transform(&router, "granted", &role).await;
    let other = given_transform(&router, "other", &role).await;

    // Every Glue action, but only on ONE transform.
    let scoped = session_of(
        &router,
        "ml-one-transform",
        Some(allow(&["glue:*"], &[transform_arn(&granted)])),
    )
    .await;
    // Every Glue action on every resource of this account.
    let unscoped = session_of(
        &router,
        "ml-every-transform",
        Some(allow(&["glue:*"], &["*".to_string()])),
    )
    .await;

    for call in transform_calls() {
        let case = call.case;
        // (case, the id the request addresses, whether the grant covers it)
        let addressed: [(&str, String, bool); 4] = [
            ("the granted transform", granted.clone(), true),
            (
                "another transform this account holds",
                other.clone(),
                false,
            ),
            (
                "an id of the longest admitted length no transform is held under",
                unheld_id(MAX_TRANSFORM_ID),
                false,
            ),
            (
                "an id one byte past that bound",
                unheld_id(MAX_TRANSFORM_ID + 1),
                false,
            ),
        ];
        for (addressed_case, transform_id, covered) in addressed {
            let row = format!("{case} / {addressed_case}");
            let (status, answered) =
                glue_as(&router, &scoped, call.operation, &body_for(&call, &transform_id)).await;
            if covered {
                // The call is answered on its merits — whatever those are for a transform
                // nothing has taught — and not as an authorization refusal.
                assert_ne!(
                    refusal_code(&answered),
                    "AccessDeniedException",
                    "case {row:?}: a covered transform must be answered on its merits, got \
                     {status} with {answered}"
                );
                assert!(
                    !refusal_message(&answered).contains("is not authorized to perform"),
                    "case {row:?}: expected no authorization refusal, got {answered}"
                );
                continue;
            }
            assert_denied(
                &row,
                status,
                &answered,
                call.action,
                &transform_arn(&transform_id),
            );
            // ... and the same call made by a caller the grant DOES cover reaches the operation
            // itself, so the refusal above is the grant's scope and not the id's.
            let (status, answered) =
                glue_as(&router, &unscoped, call.operation, &body_for(&call, &transform_id)).await;
            assert_ne!(
                refusal_code(&answered),
                "AccessDeniedException",
                "case {row:?} / an unscoped grant: the call must reach the operation, got \
                 {status} with {answered}"
            );
        }
    }
}

/// RULE: the authorization decision precedes the request's own input validation and the entity
/// lookup — so an id the caller may not touch is refused `AccessDeniedException` whatever its
/// length, while for a caller the grant covers the same ids reach the operation: an unknown id
/// of the admitted length is the entity miss and one past the bound is the constraint refusal.
#[tokio::test]
async fn authorization_precedes_the_transform_id_bound_and_the_lookup() {
    let router = emulator();
    let role = given_service_role(&router).await;
    let granted = given_transform(&router, "granted", &role).await;

    let scoped = session_of(
        &router,
        "ml-one-transform",
        Some(allow(&["glue:*"], &[transform_arn(&granted)])),
    )
    .await;
    let unscoped = session_of(
        &router,
        "ml-every-transform",
        Some(allow(&["glue:*"], &["*".to_string()])),
    )
    .await;

    let admitted = unheld_id(MAX_TRANSFORM_ID);
    let past_the_bound = unheld_id(MAX_TRANSFORM_ID + 1);

    // The caller the grant does not cover: one refusal, whatever the id's length.
    for (case, transform_id) in [
        ("an id of the longest admitted length", &admitted),
        ("an id one byte past the bound", &past_the_bound),
    ] {
        let (status, answered) = glue_as(
            &router,
            &scoped,
            "StartMLEvaluationTaskRun",
            &json!({ "TransformId": transform_id }),
        )
        .await;
        assert_denied(
            case,
            status,
            &answered,
            "glue:StartMLEvaluationTaskRun",
            &transform_arn(transform_id),
        );
    }

    // The callers the decision does not refuse reach the operation and its boundary: the id of
    // the admitted length is the entity miss, and the one past the bound the constraint refusal
    // quoting the value the request carried.
    for (case, key) in [
        ("a grant covering every transform", unscoped.as_str()),
        ("the account's own credential", ACCOUNT_KEY),
    ] {
        let (status, answered) = glue_as(
            &router,
            key,
            "StartMLEvaluationTaskRun",
            &json!({ "TransformId": admitted }),
        )
        .await;
        assert_eq!(
            refusal_code(&answered),
            "EntityNotFoundException",
            "case {case:?}: an unknown id of the admitted length must be the entity miss, got \
             {status} with {answered}"
        );
        assert_eq!(
            refusal_message(&answered),
            format!(
                "Cannot find MLTransform in account {} with handle {admitted}",
                account_id()
            ),
            "case {case:?}: expected the service's own sentence for a transform miss, got \
             {answered}"
        );

        let (status, answered) = glue_as(
            &router,
            key,
            "StartMLEvaluationTaskRun",
            &json!({ "TransformId": past_the_bound }),
        )
        .await;
        assert!(
            refusal_code(&answered).ends_with("ValidationException"),
            "case {case:?}: an id past the bound must be the constraint refusal, got {status} \
             with {answered}"
        );
        let message = refusal_message(&answered);
        let expected = format!(
            "1 validation error detected: Value '{past_the_bound}' at 'transformId' failed to \
             satisfy constraint: Member must have length less than or equal to \
             {MAX_TRANSFORM_ID}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // Nothing the refusals above touched ran: the granted transform holds no task run, read
    // through the account's own credential.
    let (status, answered) = glue_as(
        &router,
        ACCOUNT_KEY,
        "GetMLTaskRuns",
        &json!({ "TransformId": granted }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the task run listing must be served, got {status} with {answered}"
    );
    let runs = answered["TaskRuns"].as_array().cloned().unwrap_or_default();
    assert!(
        runs.is_empty(),
        "no refused call may have started a task run, got {runs:?}"
    );
}

/// RULE: the decision is taken on the ACTION as well as the resource, so a grant naming one
/// action serves that action on the transform it covers and refuses every other action on the
/// same transform.
#[tokio::test]
async fn a_grant_scoped_by_action_decides_each_action_separately() {
    let router = emulator();
    let role = given_service_role(&router).await;
    let granted = given_transform(&router, "granted", &role).await;

    // One action, on every transform of this account.
    let reader = session_of(
        &router,
        "ml-reader",
        Some(allow(&["glue:GetMLTransform"], &["*".to_string()])),
    )
    .await;

    let (status, answered) = glue_as(
        &router,
        &reader,
        "GetMLTransform",
        &json!({ "TransformId": granted }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the granted action must be served, got {status} with {answered}"
    );

    // (case, the operation the same caller is refused, the action a refusal names)
    let refused: [(&str, &str, &str); 3] = [
        (
            "the evaluation task run",
            "StartMLEvaluationTaskRun",
            "glue:StartMLEvaluationTaskRun",
        ),
        ("the task run listing", "GetMLTaskRuns", "glue:GetMLTaskRuns"),
        (
            "the transform delete",
            "DeleteMLTransform",
            "glue:DeleteMLTransform",
        ),
    ];
    for (case, operation, action) in refused {
        let (status, answered) = glue_as(
            &router,
            &reader,
            operation,
            &json!({ "TransformId": granted }),
        )
        .await;
        assert_denied(case, status, &answered, action, &transform_arn(&granted));
    }

    // The transform the refused delete addressed is still there.
    let (status, answered) = glue_as(
        &router,
        ACCOUNT_KEY,
        "GetMLTransform",
        &json!({ "TransformId": granted }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a refused delete must leave the transform where it was, got {status} with {answered}"
    );
}
