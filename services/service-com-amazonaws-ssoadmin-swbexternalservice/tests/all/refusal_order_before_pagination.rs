// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a paginated read answers when the request is wrong in TWO ways at once:
//! the enumeration's own target does not resolve (or is withdrawn), AND the request carries
//! a `NextToken` this service never issued.
//!
//! The rule under test: a pagination cursor is a position WITHIN one enumeration, so it is
//! read only once that enumeration is known to be SERVED. Every paginated operation of this
//! service therefore takes the decision its request's target earns first — the authorization
//! decision on the `InstanceArn`, the account-instance restriction, or the not-found of the
//! application or resource it walks — and reaches the cursor only after. A caller whose
//! cursor is stale otherwise re-mints it, retries, and is refused again without ever
//! learning the real cause.
//!
//! The table spans what the rule generalises over: EVERY paginated enumeration of this
//! service whose request names a target (the permission-set / account-assignment surface,
//! the instance-scoped enumerations, the application-scoped ones and the tag report),
//! crossed with the token forms the model's `Token` pattern (`^[-a-zA-Z0-9+=/_]*$`,
//! length 0..2048) admits: a string this service never minted, the empty token, and a token
//! this service DID mint — for another enumeration. The recorded cases (one
//! `ListAccountAssignmentDeletionStatus` and one `ListAccountAssignmentCreationStatus` with
//! an instance ARN and a cursor that both fail) are two rows of it.
//!
//! The CONTROL is the same requests with their target present: there the cursor refusal is
//! the answer, so the rows above are about the ORDER of the two decisions and not about a
//! cursor check that stopped working.
//!
//! Every call goes through `MultiServiceRouter::dispatch`, the one path a socket-served
//! request takes. The harness is the one `ssoadmin_permission_sets.rs` owns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::application_grants::create_application;
use crate::inline_policy::create_permission_set;
use crate::ssoadmin_permission_sets::{
    account_instance_router, call, error_code, organization_router, router, UNKNOWN_INSTANCE_ARN,
    UNKNOWN_PERMISSION_SET_ARN,
};

/// A pattern-valid `ApplicationArn` this account holds no application under. SOURCE: the
/// model's `ApplicationArn` pattern
/// `^arn:aws(-[a-z]{1,5}){0,3}:sso::\d{12}:application/(sso)?ins-[a-zA-Z0-9-.]{16}/apl-[a-zA-Z0-9]{16}$`.
const UNKNOWN_APPLICATION_ARN: &str =
    "arn:aws:sso::123456789012:application/ssoins-0000000000000000/apl-0000000000000000";

/// A 12-digit `AccountId` (`^\d{12}$`).
const ACCOUNT_ID: &str = "123456789012";

/// A `PrincipalId` the model's pattern admits.
const PRINCIPAL_ID: &str = "f81d4fae-7dec-11d0-a765-00a0c91e6bf6";

/// The refusal a `NextToken` this service did not issue earns, as this crate's one wording
/// for that condition — the answer the rows below must NOT be given.
const CURSOR_REFUSAL: &str =
    "NextToken is not a pagination token issued by this service for this enumeration";

/// One paginated enumeration: the operation, the request that names a target it cannot
/// resolve, and the wire code that target earns.
struct Enumeration {
    operation: &'static str,
    body: Value,
    expected: &'static str,
}

/// The `NextToken` values the rows are crossed with: strings the modelled `Token` pattern
/// admits that this service never minted for the enumeration being called. The third is a
/// real token OF THIS SERVICE, minted for another enumeration, which is the case a client
/// actually hits when it reuses a cursor.
async fn foreign_tokens(router: &MultiServiceRouter) -> Vec<(&'static str, String)> {
    let (status, body) = call(router, "ListInstances", &json!({"MaxResults": 1})).await;
    assert_eq!(
        status, 200,
        "ListInstances must answer 200 to mint a token of another enumeration, got \
         {status} {body}"
    );
    let minted = body["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("ListInstances carried no NextToken: {body}"))
        .to_string();
    vec![
        ("a token this service never minted", "not-a-token".to_string()),
        ("the empty token", String::new()),
        ("a token minted for another enumeration", minted),
    ]
}

/// Every paginated enumeration whose request names a target, with a target that resolves to
/// nothing.
///
/// The expected code is the decision that target earns: the permission-set /
/// account-assignment surface and the instance-scoped enumerations authorize the call
/// against the instance, so an `InstanceArn` nothing answers for is
/// `AccessDeniedException`; an application or a tagged resource that is simply absent is
/// `ResourceNotFoundException`.
fn unresolvable_enumerations() -> Vec<Enumeration> {
    let on_instance = json!({"InstanceArn": UNKNOWN_INSTANCE_ARN});
    let on_permission_set = json!({
        "InstanceArn": UNKNOWN_INSTANCE_ARN,
        "PermissionSetArn": UNKNOWN_PERMISSION_SET_ARN,
    });
    let on_application = json!({"ApplicationArn": UNKNOWN_APPLICATION_ARN});
    vec![
        Enumeration {
            operation: "ListPermissionSets",
            body: on_instance.clone(),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListAccountAssignmentCreationStatus",
            body: on_instance.clone(),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListAccountAssignmentDeletionStatus",
            body: on_instance.clone(),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListPermissionSetProvisioningStatus",
            body: on_instance.clone(),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListAccountAssignments",
            body: json!({
                "InstanceArn": UNKNOWN_INSTANCE_ARN,
                "AccountId": ACCOUNT_ID,
                "PermissionSetArn": UNKNOWN_PERMISSION_SET_ARN,
            }),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListAccountsForProvisionedPermissionSet",
            body: on_permission_set.clone(),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListManagedPoliciesInPermissionSet",
            body: on_permission_set.clone(),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListCustomerManagedPolicyReferencesInPermissionSet",
            body: on_permission_set,
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListPermissionSetsProvisionedToAccount",
            body: json!({"InstanceArn": UNKNOWN_INSTANCE_ARN, "AccountId": ACCOUNT_ID}),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListAccountAssignmentsForPrincipal",
            body: json!({
                "InstanceArn": UNKNOWN_INSTANCE_ARN,
                "PrincipalType": "USER",
                "PrincipalId": PRINCIPAL_ID,
            }),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListApplications",
            body: on_instance.clone(),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListRegions",
            body: on_instance.clone(),
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListTrustedTokenIssuers",
            body: on_instance,
            expected: "AccessDeniedException",
        },
        Enumeration {
            operation: "ListApplicationAssignmentsForPrincipal",
            body: json!({
                "InstanceArn": UNKNOWN_INSTANCE_ARN,
                "PrincipalType": "GROUP",
                "PrincipalId": PRINCIPAL_ID,
            }),
            expected: "ResourceNotFoundException",
        },
        Enumeration {
            operation: "ListApplicationAssignments",
            body: on_application.clone(),
            expected: "ResourceNotFoundException",
        },
        Enumeration {
            operation: "ListApplicationGrants",
            body: on_application.clone(),
            expected: "ResourceNotFoundException",
        },
        Enumeration {
            operation: "ListApplicationAuthenticationMethods",
            body: on_application.clone(),
            expected: "ResourceNotFoundException",
        },
        Enumeration {
            operation: "ListApplicationAccessScopes",
            body: on_application,
            expected: "ResourceNotFoundException",
        },
        Enumeration {
            operation: "ListTagsForResource",
            body: json!({"ResourceArn": UNKNOWN_APPLICATION_ARN}),
            expected: "ResourceNotFoundException",
        },
    ]
}

/// The detail text of a refusal, from either casing the envelope may carry it in.
fn message(body: &Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// Assert one call answered `expected`, at the HTTP 400 this awsJson1_1 service answers
/// every refusal of a request with, and NOT the cursor refusal.
fn assert_not_the_cursor_refusal(case: &str, expected: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body}"
    );
    let text = message(body);
    assert_ne!(
        text, CURSOR_REFUSAL,
        "case {case:?}: the cursor must not outrank the decision on the request's target, \
         got {body}"
    );
    assert_eq!(
        error_code(body),
        expected,
        "case {case:?}: expected {expected}, got {body}"
    );
}

/// THE RULE: with an unresolvable target AND a foreign cursor, every paginated enumeration
/// answers the target's own refusal.
#[tokio::test]
async fn the_target_refusal_outranks_the_cursor_on_every_enumeration() {
    let router = router();
    let tokens = foreign_tokens(&router).await;

    let table = unresolvable_enumerations();
    assert!(
        table.len() >= 19,
        "the table must cover every paginated enumeration that names a target, got {}",
        table.len()
    );
    for enumeration in table {
        for (token_case, token) in &tokens {
            let case = format!("{} with {token_case}", enumeration.operation);
            let mut body = enumeration.body.clone();
            body["NextToken"] = json!(token);
            let (status, answered) = call(&router, enumeration.operation, &body).await;
            assert_not_the_cursor_refusal(&case, enumeration.expected, status, &answered);
        }
    }
}

/// The SAME order on the other decision the permission-set surface takes before any lookup:
/// on an ACCOUNT instance the surface is withdrawn, and that is the answer whatever the
/// cursor says.
#[tokio::test]
async fn the_account_instance_restriction_outranks_the_cursor() {
    let (router, instance_arn) = account_instance_router().await;
    let tokens = foreign_tokens(&router).await;

    let operations = [
        "ListAccountAssignmentCreationStatus",
        "ListAccountAssignmentDeletionStatus",
        "ListPermissionSets",
        "ListPermissionSetProvisioningStatus",
    ];
    for operation in operations {
        for (token_case, token) in &tokens {
            let case = format!("{operation} on an account instance with {token_case}");
            let body = json!({"InstanceArn": instance_arn, "NextToken": token});
            let (status, answered) = call(&router, operation, &body).await;
            assert_not_the_cursor_refusal(&case, "ValidationException", status, &answered);
            assert!(
                message(&answered).contains("account instances"),
                "case {case:?}: expected the account-instance refusal, got {answered}"
            );
        }
    }
}

/// THE CONTROL: with the target PRESENT, the same foreign cursors are refused as cursors —
/// so the rows above are about the order of the two decisions, not about a cursor check
/// that no longer runs.
#[tokio::test]
async fn a_resolvable_target_still_refuses_the_foreign_cursor() {
    let (router, instance_arn) = organization_router();
    let tokens = foreign_tokens(&router).await;
    let permission_set_arn = create_permission_set(&router, &instance_arn, "Ordered").await;
    let application_arn = create_application(&router, &instance_arn, "Ordered").await;

    // One enumeration of each family the table above spans, with every resource it names
    // present. The empty token is NOT a row here: `Token`'s length admits it and this
    // service reads it as "no cursor", which is a served first page rather than a refusal.
    let served: Vec<(&str, Value)> = vec![
        ("ListPermissionSets", json!({"InstanceArn": instance_arn})),
        (
            "ListAccountAssignmentCreationStatus",
            json!({"InstanceArn": instance_arn}),
        ),
        (
            "ListAccountAssignmentDeletionStatus",
            json!({"InstanceArn": instance_arn}),
        ),
        (
            "ListManagedPoliciesInPermissionSet",
            json!({"InstanceArn": instance_arn, "PermissionSetArn": permission_set_arn}),
        ),
        ("ListApplications", json!({"InstanceArn": instance_arn})),
        (
            "ListApplicationGrants",
            json!({"ApplicationArn": application_arn}),
        ),
        (
            "ListTagsForResource",
            json!({"ResourceArn": application_arn}),
        ),
    ];
    for (operation, request) in served {
        for (token_case, token) in tokens.iter().filter(|(_, token)| !token.is_empty()) {
            let case = format!("{operation} on a resolved target with {token_case}");
            let mut body = request.clone();
            body["NextToken"] = json!(token);
            let (status, answered) = call(&router, operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {answered}"
            );
            assert_eq!(
                message(&answered),
                CURSOR_REFUSAL,
                "case {case:?}: expected the cursor refusal, got {answered}"
            );
        }
    }
}
