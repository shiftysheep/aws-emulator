// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the AUTHORIZATION of a data quality publish.
//!
//! RULE: a data quality result is registered only for a principal that holds the Glue data
//! quality runtime configuration action (`glue:AccessDataQualityRuntimeConfiguration`) on this
//! account's Data Catalog. A principal that does not is refused with `AccessDeniedException`
//! and nothing is recorded for it — so `ListDataQualityResultsV2` filtered on the evaluation
//! context such a call named lists nothing, however long a client waits.
//!
//! The rows differ along what the rule generalises over: how the publishing principal's
//! policies stand on that action — stated for it by name, stated for every action of this
//! service through a wildcard, stated for a DIFFERENT data quality action alone, stated and
//! then explicitly denied, stated for no action at all — and whether the caller is a role
//! session at all or the account's own long-term credential, which IAM holds no policies for.
//!
//! IAM and STS are mounted beside Glue on the SAME engine, because the publisher of a row is a
//! session of a role: what the gate reads is the documents `iam:PutRolePolicy` wrote for that
//! role, resolved through STS's own record of the access key id the call was signed with.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lake_formation_database_reads::{emulator_with_lake_formation, glue_as, query};
use crate::wire::{call, element, error_code, error_message, ok, ACCOUNT_ID, REGION};

/// The action a publish is authorized under. SOURCE: the Glue action a compute that evaluates
/// a ruleset in its own runtime holds to publish the result of that evaluation; it is no
/// operation of this service's model, so it is spelled here as the service publishes it.
const RUNTIME_CONFIGURATION_ACTION: &str = "glue:AccessDataQualityRuntimeConfiguration";

/// The other data quality action such a role is given, which alone authorizes no publish.
const PUBLISH_ACTION: &str = "glue:PublishDataQuality";

/// The resource the decision is taken on: this account's Data Catalog, as addressed in the
/// Region the call is made in.
fn catalog_arn() -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:catalog")
}

/// The trust policy each publishing role carries, so `sts:AssumeRole` mints a session of it.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT_ID}:root") },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// One row: the policy the publishing role carries, and what a publish signed as a session of
/// it must come to.
struct Row {
    case: &'static str,
    role: &'static str,
    /// The `Statement` list of the role's inline policy.
    statements: Value,
    /// Whether the publish must be served and its result listable under its own context.
    published: bool,
    /// The reason clause the refusal carries, for a row that is refused.
    reason: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role holding the runtime configuration action by name",
            role: "dq-granted",
            statements: json!([{
                "Effect": "Allow",
                "Action": [PUBLISH_ACTION, RUNTIME_CONFIGURATION_ACTION],
                "Resource": "*",
            }]),
            published: true,
            reason: "",
        },
        Row {
            case: "a role holding every action of this service through a wildcard",
            role: "dq-wildcard",
            statements: json!([{ "Effect": "Allow", "Action": "glue:*", "Resource": "*" }]),
            published: true,
            reason: "",
        },
        Row {
            case: "a role holding the runtime configuration action on the catalog itself",
            role: "dq-scoped",
            statements: json!([{
                "Effect": "Allow",
                "Action": RUNTIME_CONFIGURATION_ACTION,
                "Resource": catalog_arn(),
            }]),
            published: true,
            reason: "",
        },
        Row {
            case: "a role holding the publish action alone",
            role: "dq-withheld",
            statements: json!([{
                "Effect": "Allow",
                "Action": PUBLISH_ACTION,
                "Resource": "*",
            }]),
            published: false,
            reason: "because no identity-based policy allows the \
                     glue:AccessDataQualityRuntimeConfiguration action",
        },
        Row {
            case: "a role holding no action of this service at all",
            role: "dq-empty",
            statements: json!([{ "Effect": "Allow", "Action": "s3:GetObject", "Resource": "*" }]),
            published: false,
            reason: "because no identity-based policy allows the \
                     glue:AccessDataQualityRuntimeConfiguration action",
        },
        Row {
            case: "a role granted the action and then explicitly denied it",
            role: "dq-denied",
            statements: json!([
                { "Effect": "Allow", "Action": "glue:*", "Resource": "*" },
                {
                    "Effect": "Deny",
                    "Action": RUNTIME_CONFIGURATION_ACTION,
                    "Resource": "*",
                },
            ]),
            published: false,
            reason: "with an explicit deny in an identity-based policy",
        },
        Row {
            case: "a role whose grant its permissions boundary does not also allow",
            role: "dq-bounded",
            statements: json!([{ "Effect": "Allow", "Action": "glue:*", "Resource": "*" }]),
            published: false,
            reason: "because no permissions boundary allows the \
                     glue:AccessDataQualityRuntimeConfiguration action",
        },
    ]
}

/// The boundary the bounded row carries: it allows this service's reads and nothing of the
/// data quality publish path, so the grant above it is capped away.
const BOUNDED_ROLE: &str = "dq-bounded";

/// RULE: see the module docs — a publish is registered only for a principal that holds the
/// data quality runtime configuration action, and a refused publish leaves nothing to list.
#[tokio::test]
async fn a_result_is_published_only_for_a_principal_that_may_reach_the_runtime_configuration() {
    let router = emulator_with_lake_formation();

    for (index, row) in rows().iter().enumerate() {
        let role_arn = given_publishing_role(&router, row).await;
        let (session, session_arn) = session_of(&router, &role_arn, "dq-session").await;
        let context = format!("ctx-{}", row.role);
        let (status, answered) = glue_as(
            &router,
            &session,
            "PublishDataQualityResultV2",
            &json!({
                "ClientToken": format!("dq-authorization-{index}"),
                "Dimensions": { "cluster": "cluster-1" },
                "EvaluationContext": context,
                "Score": 0.5,
                "RuleResults": [],
            }),
        )
        .await;

        if row.published {
            assert_eq!(
                status, 200,
                "case {}: the publish must be served, got {status} with {answered}",
                row.case
            );
            assert!(
                answered["ResultId"].as_str().is_some_and(|id| !id.is_empty()),
                "case {}: the publish must answer a ResultId, got {answered}",
                row.case
            );
        } else {
            assert_eq!(
                status, 400,
                "case {}: the publish must be refused, got {status} with {answered}",
                row.case
            );
            assert_eq!(
                error_code(&answered),
                "AccessDeniedException",
                "case {}: expected the access-denied class, got {answered}",
                row.case
            );
            let session_arn = &session_arn;
            assert_eq!(
                error_message(&answered),
                format!(
                    "User: {session_arn} is not authorized to perform: \
                     {RUNTIME_CONFIGURATION_ACTION} on resource: {} {}",
                    catalog_arn(),
                    row.reason
                ),
                "case {}: expected the refusal to name the principal, the action and the \
                 resource, got {answered}",
                row.case
            );
        }

        // What a client observes afterwards: the listing filtered on the context this publish
        // named holds the result exactly when the publish was authorized, and nothing at all
        // when it was not.
        let listed = ok(
            &router,
            "ListDataQualityResultsV2",
            &json!({ "Filter": { "EvaluationContext": context } }),
        )
        .await;
        let results = listed["Results"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            results.len(),
            usize::from(row.published),
            "case {}: expected {} listed result(s) under its evaluation context, got {listed}",
            row.case,
            usize::from(row.published)
        );
    }
}

/// RULE, the other half: the account's own long-term credential is a principal IAM holds no
/// policies for, so nothing readable withholds the action from it and its publish is served.
#[tokio::test]
async fn the_accounts_own_credential_publishes() {
    let router = emulator_with_lake_formation();
    let published = ok(
        &router,
        "PublishDataQualityResultV2",
        &json!({
            "ClientToken": "dq-authorization-account",
            "Dimensions": { "cluster": "cluster-1" },
            "EvaluationContext": "ctx-account",
            "Score": 1.0,
            "RuleResults": [],
        }),
    )
    .await;
    assert!(
        published["ResultId"]
            .as_str()
            .is_some_and(|id| !id.is_empty()),
        "case the account's own credential: expected a ResultId, got {published}"
    );
    let listed = ok(
        &router,
        "ListDataQualityResultsV2",
        &json!({ "Filter": { "EvaluationContext": "ctx-account" } }),
    )
    .await;
    assert_eq!(
        listed["Results"].as_array().map(Vec::len).unwrap_or_default(),
        1,
        "case the account's own credential: expected its result to be listed, got {listed}"
    );
}

/// Create the row's role with the policy it carries, answering the ARN the account holds it
/// under.
async fn given_publishing_role(router: &MultiServiceRouter, row: &Row) -> String {
    let created = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", row.role.to_string()),
            ("AssumeRolePolicyDocument", trust_policy()),
        ],
    )
    .await;
    let arn = element(&created, "Arn");
    query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", row.role.to_string()),
            ("PolicyName", format!("{}-policy", row.role)),
            (
                "PolicyDocument",
                json!({ "Version": "2012-10-17", "Statement": row.statements }).to_string(),
            ),
        ],
    )
    .await;
    if row.role == BOUNDED_ROLE {
        let boundary = query(
            router,
            "iam",
            "2010-05-08",
            "CreatePolicy",
            &[
                ("PolicyName", format!("{}-boundary", row.role)),
                (
                    "PolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["glue:GetTable", "glue:GetDatabase"],
                            "Resource": "*",
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
        query(
            router,
            "iam",
            "2010-05-08",
            "PutRolePermissionsBoundary",
            &[
                ("RoleName", row.role.to_string()),
                ("PermissionsBoundary", element(&boundary, "Arn")),
            ],
        )
        .await;
    }
    arn
}

/// The access key id of a fresh session of `role_arn`, with the session principal STS reports
/// for it — the ARN a refusal of a call signed with that credential names.
async fn session_of(
    router: &MultiServiceRouter,
    role_arn: &str,
    session: &str,
) -> (String, String) {
    let assumed = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", role_arn.to_string()),
            ("RoleSessionName", session.to_string()),
        ],
    )
    .await;
    (element(&assumed, "AccessKeyId"), element(&assumed, "Arn"))
}

/// The listing every row reads is the same call the suite's own reads make, so a row that
/// published nothing cannot be confused with one whose result landed elsewhere: every result
/// this suite publishes is listed under its own evaluation context and under no other.
#[tokio::test]
async fn a_withheld_publish_leaves_the_whole_listing_untouched() {
    let router = emulator_with_lake_formation();
    let role_arn = given_publishing_role(
        &router,
        &Row {
            case: "a role holding the publish action alone",
            role: "dq-withheld-only",
            statements: json!([{
                "Effect": "Allow",
                "Action": PUBLISH_ACTION,
                "Resource": "*",
            }]),
            published: false,
            reason: "",
        },
    )
    .await;
    let (session, _) = session_of(&router, &role_arn, "dq-session").await;
    let (status, answered) = glue_as(
        &router,
        &session,
        "PublishDataQualityResultV2",
        &json!({
            "ClientToken": "dq-authorization-untouched",
            "Dimensions": { "cluster": "cluster-1" },
            "EvaluationContext": "ctx-untouched",
            "Score": 0.25,
            "RuleResults": [],
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case the withheld publish: expected a refusal, got {status} with {answered}"
    );
    let (status, listed) = call(&router, "ListDataQualityResultsV2", &json!({})).await;
    assert_eq!(
        status, 200,
        "case the whole listing: expected it to be served, got {status} with {listed}"
    );
    assert_eq!(
        listed["Results"].as_array().map(Vec::len).unwrap_or_default(),
        0,
        "case the whole listing: a refused publish records nothing, got {listed}"
    );
}
