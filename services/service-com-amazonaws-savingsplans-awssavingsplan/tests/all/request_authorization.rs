// SPDX-License-Identifier: CC0-1.0

//! WHO may reach this service's operations, driven end to end over the real wire path (a
//! restJson1 request through the multi-service router into the mounted service), so what is
//! asserted is what a client holding those credentials sees.
//!
//! THE RULE UNDER TEST: every API of AWS Savings Plans is authorized before the request is
//! executed, so EVERY operation evaluates the identity-based IAM policies in force on the
//! principal its credentials name against `savingsplans:<OperationName>` BEFORE it reads or
//! writes the plan store — a request no statement allows (IAM's default deny), or one an
//! explicit `Deny` covers, is answered HTTP 403 `AccessDeniedException` and changes nothing,
//! while a request a matching `Allow` covers reaches the operation's own answer. Because the
//! decision precedes the plan lookup, a caller with no grant for a plan ARN is told it is not
//! authorized and never whether a plan with that ARN exists.
//!
//! The refusal names the principal, the action and the resource the request addressed: the
//! ARN of the Savings Plan the input addresses, the account's `savingsplan/*` collection for a
//! request that addresses none — the bulk search, whose plan lists narrow the read, and the
//! purchase — and the operation's own ARN form for the two catalog searches, which AWS defines
//! over no resource type.
//!
//! The role, the user, their policies and the session live in the IAM and STS stores of the
//! SAME shared engine — the stores those services' own handlers write — so the documents
//! under test are the ones `iam:PutRolePolicy` stores and the principal a refusal blames is
//! the one `sts:GetCallerIdentity` answers for the key the request signed with.
//!
//! The tables span what the rule generalises over: the operation (a catalog search, a listing
//! of every plan, a read of one plan, a tag write, a rate query — each of the three resource
//! forms this service is judged on), the document in force (none at all, another service's
//! actions, another action of this service, an allow of exactly the action, of the whole
//! service, of everything, and an explicit deny beside a wildcard allow), the principal (an
//! assumed-role session, an IAM user's long-term access key and the account's own published
//! credential), the resource an allow is scoped to (every resource, one plan, another plan)
//! and the Region the call is signed for.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_savingsplans_awssavingsplan::{state, EmulatedService};
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

use crate::savings_plans_lifecycle::{text, Answer, ONE_YEAR};

/// The Region every call below is signed for; the refusal names the one Region this service
/// is reached in whatever a caller signs for, which the last suite below spans.
const REGION: &str = "us-east-1";

/// The one Region AWS Savings Plans is reached in — the service is not regionalized — and so
/// the Region of the operation ARN a catalog search is judged against.
const ENDPOINT_REGION: &str = "us-east-1";

/// The access key id of the account's own published credential: a key neither STS nor IAM
/// holds a record for, which is the position AWS account root credentials are in.
const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

/// The access key id of the assumed-role session the role rows sign with.
const SESSION_KEY_ID: &str = "ASIAEXAMPLESESSION01";

/// The access key id of the IAM user's long-term key the user rows sign with.
const USER_KEY_ID: &str = "AKIAEXAMPLEUSERKEY01";

/// The role the session is assumed from, the session's own name, and the IAM user.
const ROLE: &str = "savingsplans-operator";
const SESSION: &str = "savingsplans-session";
const USER_NAME: &str = "savingsplans-user";

/// The name of the inline policy the role and the user carry.
const POLICY_NAME: &str = "inline";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// The error shape an unauthorized request is refused with.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// A Savings Plan ARN of this account that no plan is held under: what a row uses to show
/// the decision is taken from the REQUEST rather than from a stored record.
fn absent_plan_arn() -> String {
    state::savings_plan_arn("11111111-1111-1111-8111-111111111111")
}

/// A second such ARN, for the rows about a grant scoped to one plan.
fn other_plan_arn() -> String {
    state::savings_plan_arn("22222222-2222-2222-9222-222222222222")
}

/// The ARN of the account's plan collection, which a request naming no single plan is judged
/// against.
fn plan_collection_arn() -> String {
    state::savings_plan_arn("*")
}

/// The operation ARN form a catalog search is judged against.
fn operation_arn(operation: &str) -> String {
    format!(
        "arn:aws:savingsplans:{ENDPOINT_REGION}:{}:/{operation}",
        ::engine::emulator_account_id()
    )
}

/// This service mounted beside the IAM and STS services on ONE shared engine, so the policies
/// and the session the cases seed are the ones those services hold.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite signs nothing, so take the authenticator out: it is about which
        // identity-based policy admits a request, not about SigV4.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// `POST /<operation>` signed with `access_key_id` for `region` — the key is what names
    /// the principal the request speaks for.
    async fn call_as(
        &self,
        access_key_id: &str,
        region: &str,
        operation: &str,
        body: Value,
    ) -> Answer {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("/{operation}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential={access_key_id}/20260101/{region}/savingsplans/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Answer { status, code, body }
    }

    /// The same call signed with the session key in [`REGION`].
    async fn call(&self, operation: &str, body: Value) -> Answer {
        self.call_as(SESSION_KEY_ID, REGION, operation, body).await
    }

    /// A Savings Plan of this account, purchased with the account's own credential (which no
    /// policy bounds) so that the rows about authorization start from a plan that exists.
    async fn given_plan(&self) -> String {
        let offerings = self
            .call_as(
                ACCOUNT_KEY_ID,
                REGION,
                "DescribeSavingsPlansOfferings",
                json!({
                    "planTypes": ["Compute"],
                    "paymentOptions": ["No Upfront"],
                    "durations": [ONE_YEAR],
                    "maxResults": 1,
                }),
            )
            .await;
        let offering = offerings
            .list("searchResults")
            .first()
            .cloned()
            .expect("the seeded catalog carries a Compute offering");
        let purchased = self
            .call_as(
                ACCOUNT_KEY_ID,
                REGION,
                "CreateSavingsPlan",
                json!({
                    "savingsPlanOfferingId": text(&offering, "offeringId"),
                    "commitment": "0.1",
                }),
            )
            .await;
        assert_eq!(
            purchased.status, 200,
            "seeding a plan: expected 200, got {} {:?}",
            purchased.status, purchased.body
        );
        text(&purchased.body, "savingsPlanId")
    }
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them.
fn given_session(engine: &Arc<engine::InMemoryEngine>) {
    let account = ::engine::emulator_account_id();
    let role_arn = role_arn();
    let iam_store = iam::service_state(&**engine).expect("the IAM store");
    iam_store.lock().roles.insert(
        iam::name_key(ROLE),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: ROLE.to_string(),
            role_id: "AROAEXAMPLESAVINGSPLAN".to_string(),
            arn: role_arn.clone(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    let vend = sts::NewSession {
        role_arn: Some(role_arn.clone()),
        ..sts::NewSession::new(
            sts::Identity {
                user_id: sts::role_id(&role_arn),
                account: account.to_string(),
                arn: session_arn(),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let store = sts::service_state(&**engine).expect("the STS store");
    store
        .lock()
        .insert(vend.into_session(SESSION_KEY_ID, SystemTime::now()))
        .expect("the session is recorded");
}

/// Record the IAM user [`USER_KEY_ID`] belongs to, as `iam:CreateUser` and
/// `iam:CreateAccessKey` record one: the user, and the key record that maps the access key id
/// to it. NO policy is attached.
fn given_user_key(engine: &Arc<engine::InMemoryEngine>) {
    let minted = ::aws_smithy_types::DateTime::from_secs(0);
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.users.insert(
        iam::name_key(USER_NAME),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
            path: "/".to_string(),
            user_name: USER_NAME.to_string(),
            user_id: "AIDAEXAMPLESAVINGSPLAN".to_string(),
            arn: user_arn(),
            create_date: minted,
            password_last_used: None,
            permissions_boundary: None,
            tags: None,
        },
    );
    store.access_keys.insert(
        USER_KEY_ID.to_string(),
        iam::AccessKeyRecord {
            user_key: iam::name_key(USER_NAME),
            status: iam::ACCESS_KEY_ACTIVE_STATUS.to_string(),
            create_date: minted,
        },
    );
}

/// The principal ARN the seeded session speaks for — what a refusal must name.
fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION}",
        ::engine::emulator_account_id()
    )
}

/// The ARN the account holds the role under, which is the identity whose policies an
/// assumed-role session's request is judged on.
fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/{ROLE}", ::engine::emulator_account_id())
}

/// The IAM user's ARN, as IAM holds it and `sts:GetCallerIdentity` reports it.
fn user_arn() -> String {
    format!(
        "arn:aws:iam::{}:user/{USER_NAME}",
        ::engine::emulator_account_id()
    )
}

/// One inline policy holding `document`, as `iam:PutRolePolicy` / `iam:PutUserPolicy` store
/// one.
fn inline(document: &Value) -> BTreeMap<String, iam::InlinePolicy> {
    BTreeMap::from([(
        iam::name_key(POLICY_NAME),
        iam::InlinePolicy {
            policy_name: POLICY_NAME.to_string(),
            policy_document: document.to_string(),
        },
    )])
}

/// Attach `document` to the role as its inline policy, replacing whatever it carried. `None`
/// takes every policy off it, as `iam:DeleteRolePolicy` does.
fn given_role_policy(engine: &Arc<engine::InMemoryEngine>, document: Option<&Value>) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.role_inline_policies.remove(&iam::name_key(ROLE));
    if let Some(document) = document {
        store
            .role_inline_policies
            .insert(iam::name_key(ROLE), inline(document));
    }
}

/// The same for the IAM user, as `iam:PutUserPolicy` / `iam:DeleteUserPolicy` do.
fn given_user_policy(engine: &Arc<engine::InMemoryEngine>, document: Option<&Value>) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.user_inline_policies.remove(&iam::name_key(USER_NAME));
    if let Some(document) = document {
        store
            .user_inline_policies
            .insert(iam::name_key(USER_NAME), inline(document));
    }
}

/// A policy allowing `actions` on every resource.
fn allow(actions: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": "*" }]
    })
}

/// A policy allowing `actions` on `resources` alone.
fn allow_on(actions: Value, resources: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resources }]
    })
}

/// Which of IAM's two refusals a row expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The request reaches the operation's own answer.
    Served,
    /// The default deny of a request no statement allows.
    DefaultDeny,
    /// The explicit deny of a request a `Deny` statement covers.
    ExplicitDeny,
}

impl Expected {
    /// The clause IAM closes the refusal with, or `None` for a request it permits.
    fn reason(self, action: &str) -> Option<String> {
        match self {
            Self::Served => None,
            Self::DefaultDeny => {
                Some(format!("because no identity-based policy allows the {action} action"))
            }
            Self::ExplicitDeny => {
                Some("with an explicit deny in an identity-based policy".to_string())
            }
        }
    }
}

/// Assert that `answer` is what `expected` says for `(principal, action, resource)`.
fn assert_decided(
    case: &str,
    answer: &Answer,
    expected: Expected,
    principal: &str,
    action: &str,
    resource: &str,
) {
    match expected.reason(action) {
        Some(reason) => {
            let message =
                format!("User: {principal} is not authorized to perform: {action} on resource: {resource} {reason}");
            assert_eq!(
                answer.status, 403,
                "case {case:?}: expected 403, got {} {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.code, ACCESS_DENIED,
                "case {case:?}: expected {ACCESS_DENIED}, got {:?}",
                answer.code
            );
            assert_eq!(
                text(&answer.body, "message"),
                message,
                "case {case:?}: expected {message:?}, got {:?}",
                answer.body
            );
        }
        None => {
            assert_ne!(
                answer.status, 403,
                "case {case:?}: expected the operation's own answer, got 403 {:?}",
                answer.body
            );
            assert_ne!(
                answer.code, ACCESS_DENIED,
                "case {case:?}: expected the operation's own answer, got {:?}",
                answer.body
            );
        }
    }
}

/// RULE: every operation is decided against `savingsplans:<OperationName>` on the resource the
/// request addresses, and a request no readable statement allows — or one an explicit `Deny`
/// covers — is refused with IAM's sentence instead of being served.
///
/// The rows span the three resource forms (a catalog search's operation ARN, the account's
/// plan collection, one plan's ARN) and every shape of document in force.
#[tokio::test]
async fn every_operation_is_decided_before_it_is_served() {
    let emulator = Emulator::new();
    given_session(&emulator.engine);
    let plan = absent_plan_arn();

    // (operation, the request body, the resource it addresses)
    let calls: Vec<(&str, Value, String)> = vec![
        (
            "DescribeSavingsPlansOfferingRates",
            json!({ "maxResults": 1 }),
            operation_arn("DescribeSavingsPlansOfferingRates"),
        ),
        (
            "DescribeSavingsPlansOfferings",
            json!({ "maxResults": 1 }),
            operation_arn("DescribeSavingsPlansOfferings"),
        ),
        ("DescribeSavingsPlans", json!({}), plan_collection_arn()),
        (
            "ListTagsForResource",
            json!({ "resourceArn": plan }),
            plan.clone(),
        ),
        (
            "TagResource",
            json!({ "resourceArn": plan, "tags": { "env": "test" } }),
            plan.clone(),
        ),
        (
            "DescribeSavingsPlanRates",
            json!({ "savingsPlanId": "11111111-1111-1111-8111-111111111111" }),
            plan.clone(),
        ),
    ];

    for (operation, body, resource) in calls {
        let action = format!("savingsplans:{operation}");
        // (case, the document in force, what IAM answers)
        let documents: Vec<(&str, Option<Value>, Expected)> =
            vec![
            ("no document at all", None, Expected::DefaultDeny),
            (
                "another service's actions",
                Some(allow(json!("s3:*"))),
                Expected::DefaultDeny,
            ),
            (
                "another action of this service",
                Some(allow(json!("savingsplans:ListTagsForResource"))),
                if operation == "ListTagsForResource" {
                    Expected::Served
                } else {
                    Expected::DefaultDeny
                },
            ),
            (
                "exactly this action",
                Some(allow(json!(action))),
                Expected::Served,
            ),
            (
                "every action of this service",
                Some(allow(json!("savingsplans:*"))),
                Expected::Served,
            ),
            ("every action", Some(allow(json!("*"))), Expected::Served),
            (
                "an explicit deny beside a wildcard allow",
                Some(json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        { "Effect": "Allow", "Action": "savingsplans:*", "Resource": "*" },
                        { "Effect": "Deny", "Action": action, "Resource": "*" },
                    ]
                })),
                Expected::ExplicitDeny,
            ),
        ];

        for (document_case, document, expected) in documents {
            given_role_policy(&emulator.engine, document.as_ref());
            let answer = emulator.call(operation, body.clone()).await;
            assert_decided(
                &format!("{operation} with {document_case}"),
                &answer,
                expected,
                &session_arn(),
                &action,
                &resource,
            );
        }
    }
}

/// RULE: the decision is taken against the resource the REQUEST addresses, so a grant scoped
/// to one plan's ARN covers the calls on that plan and refuses the calls that reach past it —
/// including the bulk search, which addresses the account's plan collection whichever plans
/// it names.
#[tokio::test]
async fn a_grant_scoped_to_one_plan_covers_that_plan_alone() {
    let emulator = Emulator::new();
    given_session(&emulator.engine);
    let granted = absent_plan_arn();
    let other = other_plan_arn();
    given_role_policy(
        &emulator.engine,
        Some(&allow_on(json!("savingsplans:*"), json!(granted))),
    );

    // (case, operation, the request body, the resource the refusal names — none when served)
    let rows: Vec<(&str, &str, Value, Option<String>)> = vec![
        (
            "the granted plan's tags",
            "ListTagsForResource",
            json!({ "resourceArn": granted }),
            None,
        ),
        (
            "another plan's tags",
            "ListTagsForResource",
            json!({ "resourceArn": other }),
            Some(other.clone()),
        ),
        (
            "a tag write on another plan",
            "TagResource",
            json!({ "resourceArn": other, "tags": { "env": "test" } }),
            Some(other.clone()),
        ),
        (
            "a bulk search naming the granted plan, which addresses the collection",
            "DescribeSavingsPlans",
            json!({ "savingsPlanArns": [granted] }),
            Some(plan_collection_arn()),
        ),
        (
            "a bulk search naming both plans",
            "DescribeSavingsPlans",
            json!({ "savingsPlanArns": [granted, other] }),
            Some(plan_collection_arn()),
        ),
        (
            "a bulk search naming every plan",
            "DescribeSavingsPlans",
            json!({}),
            Some(plan_collection_arn()),
        ),
        (
            "a catalog search, which addresses no plan",
            "DescribeSavingsPlansOfferings",
            json!({ "maxResults": 1 }),
            Some(operation_arn("DescribeSavingsPlansOfferings")),
        ),
    ];

    for (case, operation, body, refused) in rows {
        let action = format!("savingsplans:{operation}");
        let answer = emulator.call(operation, body).await;
        let expected = if refused.is_some() {
            Expected::DefaultDeny
        } else {
            Expected::Served
        };
        assert_decided(
            case,
            &answer,
            expected,
            &session_arn(),
            &action,
            refused.as_deref().unwrap_or_default(),
        );
    }
}

/// RULE: a grant narrowed by `aws:RequestTag/<key>` is decided on the tag the REQUEST itself
/// writes, so a call whose tag satisfies the clause is served and one whose tag does not —
/// another value, another key, or no tag at all — is refused.
#[tokio::test]
async fn a_request_tag_condition_decides_the_tag_the_request_writes() {
    let emulator = Emulator::new();
    given_session(&emulator.engine);
    let plan = absent_plan_arn();
    given_role_policy(
        &emulator.engine,
        Some(&json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "savingsplans:TagResource",
                "Resource": "*",
                "Condition": { "StringEquals": { "aws:RequestTag/env": "test" } },
            }]
        })),
    );

    // (case, the tags the request writes, whether the clause admits them)
    let rows: Vec<(&str, Value, Expected)> = vec![
        ("the admitted value", json!({ "env": "test" }), Expected::Served),
        (
            "another value under the named key",
            json!({ "env": "prod" }),
            Expected::DefaultDeny,
        ),
        (
            "the admitted value beside another tag",
            json!({ "env": "test", "team": "payments" }),
            Expected::Served,
        ),
        (
            "another key only",
            json!({ "team": "payments" }),
            Expected::DefaultDeny,
        ),
        ("no tag at all", json!({}), Expected::DefaultDeny),
        (
            "an empty value under the named key",
            json!({ "env": "" }),
            Expected::DefaultDeny,
        ),
    ];

    for (case, tags, expected) in rows {
        let answer = emulator
            .call("TagResource", json!({ "resourceArn": plan, "tags": tags }))
            .await;
        assert_decided(
            case,
            &answer,
            expected,
            &session_arn(),
            "savingsplans:TagResource",
            &plan,
        );
    }
}

/// RULE: the decision precedes the plan lookup, so an unauthorized caller naming a plan ARN
/// is told it is not authorized rather than whether that ARN names a plan — while the same
/// call with the grant in force reaches the operation's own answer, which for a plan the
/// store does not hold is the 404 and for one it holds is the tags.
#[tokio::test]
async fn authorization_precedes_the_plan_lookup() {
    let emulator = Emulator::new();
    given_session(&emulator.engine);
    let held = state::savings_plan_arn(&emulator.given_plan().await);
    let absent = absent_plan_arn();

    for arn in [&held, &absent] {
        given_role_policy(&emulator.engine, None);
        let refused = emulator
            .call("ListTagsForResource", json!({ "resourceArn": arn }))
            .await;
        assert_decided(
            &format!("no grant for {arn}"),
            &refused,
            Expected::DefaultDeny,
            &session_arn(),
            "savingsplans:ListTagsForResource",
            arn,
        );
    }

    given_role_policy(&emulator.engine, Some(&allow(json!("savingsplans:*"))));
    let found = emulator
        .call("ListTagsForResource", json!({ "resourceArn": held }))
        .await;
    assert_eq!(
        found.status, 200,
        "a granted read of a plan that exists: expected 200, got {} {:?}",
        found.status, found.body
    );
    let missing = emulator
        .call("ListTagsForResource", json!({ "resourceArn": absent }))
        .await;
    assert_eq!(
        missing.status, 404,
        "a granted read of a plan that does not exist: expected 404, got {} {:?}",
        missing.status, missing.body
    );
    assert_eq!(
        missing.code, "ResourceNotFoundException",
        "a granted read of a plan that does not exist: expected ResourceNotFoundException, \
         got {:?}",
        missing.code
    );
}

/// RULE: the principal the decision is made about — and the one a refusal blames — is the one
/// the credential the request signed with speaks for, and the account's own published
/// credential is bounded by no identity-based policy at all.
#[tokio::test]
async fn the_refusal_blames_the_principal_the_credential_speaks_for() {
    let emulator = Emulator::new();
    given_session(&emulator.engine);
    given_user_key(&emulator.engine);
    let plan = absent_plan_arn();
    let body = json!({ "resourceArn": plan });
    let action = "savingsplans:ListTagsForResource";

    // (case, the key the call signs with, the principal it speaks for, what IAM answers)
    let rows: Vec<(&str, &str, String, Expected)> = vec![
        (
            "an assumed-role session with no grant",
            SESSION_KEY_ID,
            session_arn(),
            Expected::DefaultDeny,
        ),
        (
            "an IAM user's long-term key with no grant",
            USER_KEY_ID,
            user_arn(),
            Expected::DefaultDeny,
        ),
        (
            "the account's own published credential",
            ACCOUNT_KEY_ID,
            String::new(),
            Expected::Served,
        ),
    ];

    for (case, key, principal, expected) in rows {
        let answer = emulator.call_as(key, REGION, "ListTagsForResource", body.clone()).await;
        assert_decided(case, &answer, expected, &principal, action, &plan);
    }

    // The same two principals, each with the grant in force on ITS OWN identity: a document
    // attached to the role does not admit the user, and one attached to the user does not
    // admit the session.
    given_role_policy(&emulator.engine, Some(&allow(json!("savingsplans:*"))));
    given_user_policy(&emulator.engine, None);
    for (case, key, principal, expected) in [
        (
            "the session, granted through its role",
            SESSION_KEY_ID,
            session_arn(),
            Expected::Served,
        ),
        (
            "the user, with only the role granted",
            USER_KEY_ID,
            user_arn(),
            Expected::DefaultDeny,
        ),
    ] {
        let answer = emulator.call_as(key, REGION, "ListTagsForResource", body.clone()).await;
        assert_decided(case, &answer, expected, &principal, action, &plan);
    }
}

/// RULE: the operation ARN a catalog search is judged against carries the one Region this
/// service is reached in — Savings Plans is not regionalized — so a refusal names that Region
/// whatever Region the caller signed for.
#[tokio::test]
async fn a_catalog_searchs_resource_names_the_services_own_region() {
    let emulator = Emulator::new();
    given_session(&emulator.engine);
    given_role_policy(&emulator.engine, None);

    for region in ["us-east-1", "eu-west-1", "ap-southeast-2"] {
        let answer = emulator
            .call_as(
                SESSION_KEY_ID,
                region,
                "DescribeSavingsPlansOfferingRates",
                json!({ "maxResults": 1 }),
            )
            .await;
        assert_decided(
            &format!("a search signed for {region}"),
            &answer,
            Expected::DefaultDeny,
            &session_arn(),
            "savingsplans:DescribeSavingsPlansOfferingRates",
            &operation_arn("DescribeSavingsPlansOfferingRates"),
        );
    }
}
